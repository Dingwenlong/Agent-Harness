//! Only the two host-derived roots and the build-time manifest are trusted.
//! A selected folder is never an execution path. User files live outside both roots.
use super::*;
use agent_proto::workspace::ModelSource;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::Read,
    sync::OnceLock,
};

fn manifest() -> &'static BTreeMap<String, String> {
    static FILES: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    FILES.get_or_init(|| {
        serde_json::from_str(include_str!("../../../../apps/desktop/models-win.json"))
            .expect("packaged model manifest must be valid")
    })
}
fn invalid() -> Error {
    Error::Storage("model-pack".into())
}

fn metadata(path: &Path) -> Result<fs::Metadata> {
    let m = fs::symlink_metadata(path).map_err(|_| invalid())?;
    if m.is_symlink() {
        return Err(invalid());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(invalid());
        }
    }
    Ok(m)
}

pub(super) fn check_directory(dir: &Path) -> Result<()> {
    if !metadata(dir)?.is_dir() {
        return Err(invalid());
    }
    let mut matched = 0;
    for path in fs::read_dir(dir).map_err(|_| invalid())? {
        let entry = path.map_err(|_| invalid())?;
        let name = entry.file_name().into_string().map_err(|_| invalid())?;
        if !metadata(&entry.path())?.is_file() {
            return Err(invalid());
        }
        if manifest().contains_key(&name) {
            matched += 1;
        } else if !matches!(
            name.as_str(),
            "MODELS.md"
                | "models-win.json"
                | "LICENSE-Qwen"
                | "LICENSE-LLVM-OpenMP"
                | "LICENSE-llama.cpp"
        ) {
            return Err(invalid());
        }
    }
    if matched != manifest().len() {
        return Err(invalid());
    }
    Ok(())
}

fn pin(dir: &Path, stop: &AtomicBool) -> Result<Vec<File>> {
    check_directory(dir)?;
    let mut pinned = vec![];
    let mut buf = vec![0u8; 1024 * 1024];
    for (name, expected) in manifest() {
        let path = dir.join(name);
        let mut opts = OpenOptions::new();
        opts.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // Readers only. No sharing for write/delete for the lifetime of this task.
            opts.share_mode(1).custom_flags(0x00200000);
        }
        let mut f = opts.open(&path).map_err(|_| invalid())?;
        let mut hash = Sha256::new();
        let mut count = 0u64;
        loop {
            if stop.load(Ordering::Acquire) {
                return Err(Error::Denied);
            }
            let n = f.read(&mut buf).map_err(|_| invalid())?;
            if n == 0 {
                break;
            }
            count += n as u64;
            if count > 1_200_000_000 {
                return Err(invalid());
            }
            hash.update(&buf[..n]);
        }
        if format!("{:x}", hash.finalize()) != *expected {
            return Err(invalid());
        }
        pinned.push(f);
    }
    check_directory(dir)?;
    Ok(pinned)
}

pub(super) struct Packs {
    bundled: PathBuf,
    installed: PathBuf,
    source: ModelSource,
    blocked: Arc<AtomicBool>,
}
impl Packs {
    pub(super) fn new(path: &Path, source: ModelSource) -> Result<Self> {
        Ok(Self {
            bundled: std::env::current_exe()
                .map_err(|_| Error::Invalid)?
                .parent()
                .ok_or(Error::Invalid)?
                .join("models"),
            installed: path.parent().ok_or(Error::Invalid)?.join("qwen-pack-v1"),
            source,
            blocked: Arc::new(AtomicBool::new(false)),
        })
    }
    fn path(&self, source: ModelSource) -> Option<&Path> {
        match source {
            ModelSource::Bundled => Some(&self.bundled),
            ModelSource::Installed => Some(&self.installed),
            ModelSource::Off => None,
        }
    }
    pub(super) fn status(&self) -> Value {
        json!({"source":self.source,"installed":self.installed.is_dir(),"bundled":self.bundled.is_dir(),
               "blocked":self.blocked.load(Ordering::Acquire)})
    }
    pub(super) fn select(&mut self, db: &mut Studio, source: ModelSource) -> Result<()> {
        if let Some(dir) = self.path(source) {
            let _files = pin(dir, &AtomicBool::new(false)).map_err(|err| {
                if source == self.source {
                    self.blocked.store(true, Ordering::Release);
                }
                err
            })?;
        }
        db.set_model_source(source)?;
        self.source = source;
        self.blocked.store(false, Ordering::Release);
        Ok(())
    }
    pub(super) fn active(&self) -> Option<PathBuf> {
        if self.blocked.load(Ordering::Acquire) {
            return None;
        }
        self.path(self.source)
            .filter(|dir| available(dir))
            .map(Path::to_path_buf)
    }
    pub(super) fn guard(&self) -> impl FnOnce(&Path, &AtomicBool) -> Result<Vec<File>> + 'static {
        let blocked = self.blocked.clone();
        move |dir, stop| {
            pin(dir, stop).map_err(|e| {
                if !stop.load(Ordering::Acquire) {
                    blocked.store(true, Ordering::Release);
                }
                e
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manifest_pins_both_models_and_the_engine() {
        for item in [
            ENGINE,
            "qwen2.5-1.5b-instruct-q4_k_m.gguf",
            "qwen2.5-0.5b-instruct-q4_k_m.gguf",
        ] {
            assert_eq!(manifest()[item].len(), 64);
        }
        assert!(manifest()
            .keys()
            .all(|n| !n.contains(['/', '\\', ':']) && !n.contains("..")));
    }
}
