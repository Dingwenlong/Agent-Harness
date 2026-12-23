//! Additional Windows checks for paths returned by the native picker.
//! No file data, names or caller-controlled error text leave this guard.
use super::*;
use std::fs::{read_dir, File, OpenOptions};
use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle};
use std::path::{Component, Prefix};
use windows_sys::Win32::Storage::FileSystem::*;

const BLOCK: &str = "ERR_TOOL_SELECTION";

pub(super) fn plain(path: &Path, directory: Option<bool>) -> Result<(File, String)> {
    // Pin each parent without FILE_SHARE_DELETE while checking the descendant.
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| BLOCK)?;
    // SAFETY: the structure contains only integer fields and integer FILETIMEs.
    let mut meta: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the handle remains open, the output buffer is writable.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut meta) } == 0 {
        return Err(BLOCK);
    }
    let attrs = meta.dwFileAttributes;
    let dir = attrs & FILE_ATTRIBUTE_DIRECTORY != 0;
    if attrs
        & (FILE_ATTRIBUTE_REPARSE_POINT
            | FILE_ATTRIBUTE_OFFLINE
            | FILE_ATTRIBUTE_RECALL_ON_OPEN
            | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
            | FILE_ATTRIBUTE_DEVICE)
        != 0
        || directory.is_some_and(|expected| expected != dir)
        || (!dir && meta.nNumberOfLinks != 1)
        || meta.dwVolumeSerialNumber == 0
        || (meta.nFileIndexHigh == 0 && meta.nFileIndexLow == 0)
    {
        return Err(BLOCK);
    }
    let id = agent_proto::digest(&(
        meta.dwVolumeSerialNumber,
        meta.nFileIndexHigh,
        meta.nFileIndexLow,
        meta.ftCreationTime.dwHighDateTime,
        meta.ftCreationTime.dwLowDateTime,
        attrs,
    ));
    Ok((file, id))
}

fn check(root: &Path, raw: &str, dir: bool) -> Result<String> {
    let path = Path::new(raw);
    if raw.len() > 4096
        || !path.is_absolute()
        || !matches!(path.components().next(),
        Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
        || raw[2..].contains([':', '/', '\0'])
        || raw[2..].split('\\').skip(1).any(|s| {
            s.is_empty()
                || s.starts_with('.')
                || s.ends_with([' ', '.'])
                || s.eq_ignore_ascii_case("appdata")
        })
        || path.parent().is_none()
        || root.as_os_str().is_empty()
    {
        return Err(BLOCK);
    }
    let drive = path.ancestors().last().ok_or(BLOCK)?;
    let wide = drive
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    // SAFETY: NUL-terminated local DOS drive root. Refuse mapped/network drives.
    if unsafe { GetDriveTypeW(wide.as_ptr()) } != 3 {
        return Err(BLOCK);
    }
    let mut held = Vec::new();
    let mut ids = Vec::new();
    let mut chain = path.ancestors().take(65).collect::<Vec<_>>();
    if chain.len() > 64 {
        return Err(BLOCK);
    }
    chain.reverse();
    for part in chain {
        if part
            .to_string_lossy()
            .eq_ignore_ascii_case(&root.to_string_lossy())
        {
            return Err(BLOCK);
        }
        let (handle, id) = plain(part, Some(part != path || dir))?;
        held.push(handle);
        ids.push(id);
    }
    if dir {
        let mut children = Vec::new();
        for entry in read_dir(path).map_err(|_| BLOCK)? {
            if children.len() >= 32 {
                return Err("ERR_TOOL_DIRECTORY_LIMIT");
            }
            let entry = entry.map_err(|_| BLOCK)?;
            let name = entry.file_name().into_string().map_err(|_| BLOCK)?;
            let (handle, id) = plain(&entry.path(), None)?;
            held.push(handle);
            children.push((name, id));
        }
        children.sort_unstable();
        ids.push(agent_proto::digest(&children));
    }
    Ok(agent_proto::digest(&(raw, dir, ids)))
}
pub(super) fn guard(root: &Path, files: &[String], directory: Option<&str>) -> Result<Value> {
    if files.len() > 8 || (files.is_empty() && directory.is_none()) {
        return Err(BLOCK);
    }
    let mut selected = files
        .iter()
        .map(|file| check(root, file, false))
        .collect::<Result<Vec<_>>>()?;
    if let Some(dir) = directory {
        selected.push(check(root, dir, true)?)
    }
    Ok(json!(agent_proto::digest(&selected)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn denies_device_unc_dot_segments_and_private_trees() {
        for path in [
            r"\\server\share\file.txt",
            r"\\?\C:\one.txt",
            r"C:\one.txt:stream",
            r"C:\an\..\file.txt",
            r"C:\AppData\secret.txt",
            r"C:\.ssh\note.txt",
            r"relative.txt",
        ] {
            assert_eq!(check(Path::new(r"C:\private"), path, false), Err(BLOCK))
        }
    }
    #[test]
    fn only_opaque_identity_leaves_the_guard() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let paths = [file.to_string_lossy().into_owned()];
        let private = Path::new(r"C:\private");
        let stamp = guard(private, &paths, None).unwrap();
        assert!(hex(stamp.as_str().unwrap(), 64));
        assert_eq!(stamp, guard(private, &paths, None).unwrap());
        assert_eq!(guard(file.parent().unwrap(), &paths, None), Err(BLOCK));
    }
}
