//! A package has exactly one immutable, bounded, plain UTF-8 file. All path
//! components are service-generated. Never execute, import or follow attachments.
use super::*;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::PathBuf,
};

fn directory(path: &Path, create: bool) -> Result<File> {
    if create {
        let builder = fs::DirBuilder::new();
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = builder;
            builder.mode(0o700);
            builder
        };
        if let Err(e) = builder.create(path) {
            if e.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(UNAVAILABLE);
            }
        }
    }
    if !path
        .symlink_metadata()
        .is_ok_and(|m| m.is_dir() && !m.is_symlink())
    {
        return Err(DENIED);
    }
    let mut options = OpenOptions::new();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::*;
        options
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE);
    }
    let dir = options.read(true).open(path).map_err(|_| DENIED)?;
    let meta = dir.metadata().map_err(|_| DENIED)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes()
            & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
            != 0
        {
            return Err(DENIED);
        }
    }
    if !meta.is_dir() {
        return Err(DENIED);
    }
    Ok(dir)
}

fn parent(db: &Connection) -> Result<PathBuf> {
    let db_path = Path::new(db.path().ok_or(DENIED)?);
    if !db_path.is_absolute() || !db_path.ends_with("project-tasks/tasks.sqlite3") {
        return Err(DENIED);
    }
    let root = db_path.parent().and_then(Path::parent).ok_or(DENIED)?;
    // A redirected user profile must never redirect an archive write.
    if !root.is_dir() || root.parent().is_none() {
        return Err(DENIED);
    }
    Ok(root.to_owned())
}

impl Snapshot {
    pub(super) fn archive(&self) -> String {
        format!("skills/{}/archive/v{}/SKILL.md", self.slug, self.version)
    }
    pub(super) fn package(&self, db: &Connection, archive: bool, create: bool) -> Result<()> {
        if !valid_id(&self.slug) || self.version < 1 || self.body.len() > 8192 {
            return Err(DENIED);
        }
        let mut path = parent(db)?;
        // On Windows an open handle without DELETE sharing pins each directory.
        // On Linux address the next component relative to the open descriptor.
        let mut guards = vec![directory(&path, false)?];
        let version = format!("v{}", self.version);
        let parts = if archive {
            ["skills", &self.slug, "archive", &version]
        } else {
            ["skills", "drafts", &self.slug, &version]
        };
        for part in parts {
            #[cfg(target_os = "linux")]
            {
                use std::os::fd::AsRawFd;
                path = PathBuf::from(format!(
                    "/proc/self/fd/{}",
                    guards.last().ok_or(DENIED)?.as_raw_fd()
                ));
            }
            path.push(part);
            guards.push(directory(&path, create)?);
        }
        #[cfg(target_os = "linux")]
        {
            use std::os::fd::AsRawFd;
            path = PathBuf::from(format!(
                "/proc/self/fd/{}",
                guards.last().ok_or(DENIED)?.as_raw_fd()
            ));
        }
        let file = path.join("SKILL.md");
        let entries = || -> Result<usize> {
            let mut count = 0;
            for entry in fs::read_dir(&path).map_err(|_| DENIED)? {
                if entry.map_err(|_| DENIED)?.file_name() != "SKILL.md" {
                    return Err(DENIED);
                }
                count += 1;
            }
            Ok(count)
        };
        if create && entries()? == 0 {
            let mut options = OpenOptions::new();
            options.create_new(true).write(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                options.share_mode(0);
            }
            let mut output = options.open(&file).map_err(|_| UNAVAILABLE)?;
            output
                .write_all(self.body.as_bytes())
                .map_err(|_| UNAVAILABLE)?;
            let mut perms = output.metadata().map_err(|_| UNAVAILABLE)?.permissions();
            perms.set_readonly(true);
            output
                .set_permissions(perms)
                .and_then(|_| output.sync_all())
                .map_err(|_| UNAVAILABLE)?;
            #[cfg(unix)]
            guards
                .last()
                .ok_or(DENIED)?
                .sync_all()
                .map_err(|_| UNAVAILABLE)?;
        }
        // Same file-identity check as the content store, including NTFS reparse
        // points and multi-link files. A missing active archive is never recreated.
        let physical = || crate::studio::content::physical(&file).map_err(|_| DENIED);
        let before = physical()?;
        let mut options = OpenOptions::new();
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::*;
            options
                .share_mode(FILE_SHARE_READ)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        }
        let input = options.read(true).open(&file).map_err(|_| DENIED)?;
        let meta = input.metadata().map_err(|_| DENIED)?;
        if !meta.is_file() || !meta.permissions().readonly() || meta.len() != self.body.len() as u64
        {
            return Err(DENIED);
        }
        let mut bytes = Vec::new();
        input
            .take(8193)
            .read_to_end(&mut bytes)
            .map_err(|_| DENIED)?;
        if bytes != self.body.as_bytes() || before != physical()? || entries()? != 1 {
            return Err(DENIED);
        }
        Ok(())
    }
}
