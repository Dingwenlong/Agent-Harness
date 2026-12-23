//! Static, local packages only. The desktop main process owns the picker and
//! the confirmation. No renderer paths, overwrites, execution or Git operations.
use super::*;

const CONFLICT: &str = "ERR_PACKAGE_EXISTS";
const WRITE: &str = "ERR_PACKAGE_WRITE";
type Files = BTreeMap<String, String>;

#[derive(Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
enum Operation {
    #[serde(rename = "directory.portable")]
    Portable { space: String },
    #[serde(rename = "directory.board")]
    Board { space: String, board: i64 },
    #[serde(rename = "directory.package")]
    Package { space: String, path: String },
    #[serde(rename = "directory.target")]
    Target { space: String, target: Target },
    #[serde(rename = "directory.publish")]
    Publish {
        space: String,
        target: Target,
        stamp: String,
        files: Files,
    },
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Target {
    root: String,
    mode: String,
    name: String,
}

pub(super) fn allowed(rel: &str) -> bool {
    let parts: Vec<_> = rel.split('/').collect();
    if parts.len() > 7 || rel.len() > 260 || !parts.iter().all(|s| safe(s) && !s.starts_with('.')) {
        return false;
    }
    let name = parts.last().unwrap();
    if matches!(
        *name,
        "SKILL.md"
            | "tool.json"
            | "plugin.json"
            | "centaurus.json"
            | "LICENSE"
            | "README.md"
            | "DEPENDENCIES.md"
    ) {
        return true;
    }
    let ext = name.rsplit_once('.').map(|(_, v)| v).unwrap_or("");
    (parts.iter().any(|s| {
        matches!(
            *s,
            "references" | "docs" | "assets" | "schemas" | "examples"
        )
    }) && matches!(ext, "txt" | "md" | "json" | "csv" | "yml" | "yaml"))
        || parts.contains(&"scripts") && matches!(ext, "py" | "sh" | "ps1" | "js" | "mjs" | "ts")
}

fn capture(path: &Path) -> Result<Package> {
    let mut pkg = Package {
        capture: true,
        ..Default::default()
    };
    pkg.visit(path, "", 0, &mut Budget::default())?;
    if pkg.entries.is_empty() || pkg.entries.len() > 32 {
        return Err(LIMIT);
    }
    Ok(pkg)
}

fn absent(p: &Path) -> Result<bool> {
    match fs::symlink_metadata(p) {
        Ok(_) => Ok(false),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
        _ => Err(BLOCK),
    }
}

struct Destination {
    pins: Vec<File>,
    parent: PathBuf,
    missing: Vec<PathBuf>,
    stamp: String,
    exists: bool,
    identity: String,
}

fn destination(t: &Target, scope: &Value) -> Result<Destination> {
    let parts: &[&str] = match t.mode.as_str() {
        "userSkill" => &[".centaurus", "skills"],
        "projectSkill" => &[".agents", "skills"],
        "tool" => &[".centaurus", "tools"],
        "custom" | "plugin" => &[],
        _ => return Err(INVALID),
    };
    if !safe(&t.name)
        || t.name.starts_with('.')
        || !t
            .name
            .bytes()
            .all(|x| x.is_ascii_alphanumeric() || b"._-+".contains(&x))
    {
        return Err(BLOCK);
    }
    // Windows also uses READONLY for folder customization. Keep the identity
    // pins and let creation and rename enforce directory access rights.
    let (mut pins, identity) = root(&t.root)?;
    let mut parent = PathBuf::from(&t.root);
    if parent.iter().any(|s| {
        matches!(
            s.to_string_lossy().to_ascii_lowercase().as_str(),
            ".git"
                | ".ssh"
                | ".gnupg"
                | ".codex"
                | "windows"
                | "system32"
                | "startup"
                | "start menu"
                | "project-tasks"
        )
    }) {
        return Err(BLOCK);
    }
    let mut ids = vec![identity.clone()];
    let mut missing = Vec::new();
    for part in parts {
        parent.push(part);
        if absent(&parent)? {
            missing.push(parent.clone())
        } else {
            let (file, id) = plain(&parent, Some(true)).map_err(|_| BLOCK)?;
            pins.push(file);
            ids.push(id)
        }
    }
    let exists = !absent(&parent.join(&t.name))?;
    let stamp = agent_proto::digest(&(scope, t, ids, exists));
    Ok(Destination {
        pins,
        parent,
        missing,
        stamp,
        exists,
        identity,
    })
}

// Cleanup only entries we created. Never follow a junction or recursively
// remove a pre-existing destination.
#[derive(Default)]
struct Stage {
    files: Vec<PathBuf>,
    dirs: Vec<PathBuf>,
}
impl Stage {
    fn mkdir(&mut self, path: &Path) -> Result<()> {
        fs::create_dir(path).map_err(|_| WRITE)?;
        self.dirs.push(path.to_owned());
        Ok(())
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        for path in self.files.iter().rev() {
            let _ = fs::remove_file(path);
        }
        for path in self.dirs.iter().rev() {
            let _ = fs::remove_dir(path);
        }
    }
}

fn publish(
    t: &Target,
    dest: Destination,
    files: Files,
    verify: impl FnOnce() -> Result<()>,
) -> Result<()> {
    if dest.exists {
        return Err(CONFLICT);
    }
    if files.is_empty()
        || files.len() > 32
        || files.values().map(String::len).sum::<usize>() > 768 * 1024
    {
        return Err(LIMIT);
    }
    let mut names = BTreeSet::new();
    for (name, body) in &files {
        if !allowed(name)
            || !names.insert(name.to_lowercase())
            || body.trim().is_empty()
            || body.len() > 65536
            || body.contains('\0')
        {
            return Err(BLOCK);
        }
    }
    let mut stage = Stage::default();
    let mut pins = dest.pins;
    for path in &dest.missing {
        stage.mkdir(path)?;
        pins.push(plain(path, Some(true)).map_err(|_| BLOCK)?.0);
    }
    let mut id = [0; 16];
    getrandom::getrandom(&mut id).map_err(|_| WRITE)?;
    let path = dest
        .parent
        .join(format!(".package-{:x}", u128::from_le_bytes(id)));
    stage.mkdir(&path)?;
    let mut held = vec![plain(&path, Some(true)).map_err(|_| BLOCK)?.0];
    let mut dirs = BTreeSet::new();
    for (name, body) in &files {
        let mut part = path.clone();
        for segment in name.split('/').take(name.matches('/').count()) {
            part.push(segment);
            if dirs.insert(part.clone()) {
                stage.mkdir(&part)?;
                held.push(plain(&part, Some(true)).map_err(|_| BLOCK)?.0);
            }
        }
        let entry = path.join(name);
        let mut f = OpenOptions::new()
            .create_new(true)
            .write(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&entry)
            .map_err(|_| WRITE)?;
        stage.files.push(entry);
        f.write_all(body.as_bytes())
            .and_then(|_| f.sync_all())
            .map_err(|_| WRITE)?;
    }
    let check = capture(&path)?;
    if check.entries != files {
        return Err(CHANGED);
    }
    verify()?;
    let target = dest.parent.join(&t.name);
    if !absent(&target)? {
        return Err(CONFLICT);
    }
    drop(check);
    drop(held);
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    // SAFETY: pinned parent, same-volume sibling rename. Do not set
    // REPLACE_EXISTING or COPY_ALLOWED, even on a racing creation.
    if unsafe {
        MoveFileExW(
            wide(&path).as_ptr(),
            wide(&target).as_ptr(),
            MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        return Err(WRITE);
    }
    stage.files.clear();
    stage.dirs.clear();
    Ok(())
}

pub(super) fn handle(
    raw: &str,
    profile: &Path,
    authorize: impl Fn(&str) -> Result<Value>,
) -> Result<Value> {
    if raw.len() > 2 * 1024 * 1024 {
        return Err(LIMIT);
    }
    let action: Operation = serde_json::from_str(raw).map_err(|_| INVALID)?;
    let space = match &action {
        Operation::Portable { space }
        | Operation::Board { space, .. }
        | Operation::Package { space, .. }
        | Operation::Target { space, .. }
        | Operation::Publish { space, .. } => space.clone(),
    };
    let scope = authorize(&space)?;
    let verify = || {
        if authorize(&space)? == scope {
            Ok(())
        } else {
            Err(CHANGED)
        }
    };
    if !matches!(action, Operation::Portable { .. } | Operation::Board { .. })
        && scope["enabled"] != true
    {
        return Err(BLOCK);
    }
    let value = match action {
        Operation::Portable { .. } => {
            agent_storage::studio::portable_directory(profile).map_err(|_| BLOCK)?
        }
        Operation::Board { board, .. } => {
            let row = agent_storage::studio::directory_board(profile, board).map_err(|_| BLOCK)?;
            if row["space"] != space && !(row["space"].is_null() && scope["home"] == true) {
                return Err(BLOCK);
            }
            json!({"library":row["library"],"revision":row["revision"]})
        }
        Operation::Package { path, .. } => {
            let (_held, identity) = root(&path)?;
            let pkg = capture(Path::new(&path))?;
            let readonly = pkg.guards.iter().any(|f| {
                f.metadata()
                    .map_or(true, |m| m.is_file() && m.permissions().readonly())
            });
            json!({"identity":identity,"hash":agent_proto::digest(&pkg.hashes),"files":pkg.entries,"readonly":readonly})
        }
        Operation::Target { target, .. } => {
            let d = destination(&target, &scope)?;
            json!({"identity":d.identity,"stamp":d.stamp,"exists":d.exists})
        }
        Operation::Publish {
            target,
            stamp,
            files,
            ..
        } => {
            let dest = destination(&target, &scope)?;
            if dest.stamp != stamp {
                return Err(CHANGED);
            }
            publish(&target, dest, files, verify)?;
            return Ok(json!({"published":true}));
        }
    };
    verify()?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            assert_eq!(self.0.parent(), Some(std::env::temp_dir().as_path()));
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
    fn fixture() -> Fixture {
        let mut id = [0; 16];
        getrandom::getrandom(&mut id).unwrap();
        let path = std::env::temp_dir().join(format!("publish-{:x}", u128::from_le_bytes(id)));
        fs::create_dir(&path).unwrap();
        Fixture(path)
    }

    #[test]
    fn readonly_directory_attributes_allow_export_but_readonly_files_are_reported() {
        let root = fixture();
        let folder = root.0.join(".agents").join("skills");
        fs::create_dir_all(&folder).unwrap();
        struct Attributes(Vec<(PathBuf, fs::Permissions)>);
        impl Drop for Attributes {
            fn drop(&mut self) {
                for (path, original) in self.0.drain(..).rev() {
                    fs::set_permissions(path, original).unwrap();
                }
            }
        }
        let mut restore = Attributes(Vec::new());
        let mut mark = |path: &Path| {
            let mut permissions = fs::metadata(path).unwrap().permissions();
            restore.0.push((path.to_owned(), permissions.clone()));
            permissions.set_readonly(true);
            fs::set_permissions(path, permissions).unwrap();
            assert!(fs::metadata(path).unwrap().permissions().readonly());
        };
        mark(&root.0);
        mark(&folder);
        let target = Target {
            root: root.0.to_str().unwrap().into(),
            mode: "projectSkill".into(),
            name: "demo".into(),
        };
        let state = json!({"enabled": true});
        let files = Files::from([
            ("SKILL.md".into(), "review".into()),
            ("references/a.txt".into(), "a".into()),
        ]);
        publish(
            &target,
            destination(&target, &state).unwrap(),
            files,
            || Ok(()),
        )
        .unwrap();
        let package = folder.join("demo");
        mark(&package);
        mark(&package.join("references"));
        let request = json!({"op":"directory.package","space":"test","path":package}).to_string();
        let inspect = || handle(&request, &root.0, |_| Ok(state.clone())).unwrap();
        let result = inspect();
        assert_eq!(result["files"]["SKILL.md"], "review");
        assert_eq!(result["readonly"], false);
        mark(&package.join("references/a.txt"));
        assert_eq!(inspect()["readonly"], true);
    }

    #[test]
    fn failed_final_check_leaves_no_manifest_or_ancestors_and_never_replaces() {
        let root = fixture();
        let path = &root.0;
        let t = Target {
            root: path.to_str().unwrap().to_owned(),
            mode: "projectSkill".into(),
            name: "demo".into(),
        };
        let state = json!({});
        let files = Files::from([
            ("SKILL.md".into(), "review".into()),
            ("references/a.txt".into(), "a".into()),
        ]);
        let dest = || destination(&t, &state).unwrap();
        assert_eq!(
            publish(&t, dest(), files.clone(), || Err(CHANGED)),
            Err(CHANGED)
        );
        assert_eq!(fs::read_dir(path).unwrap().count(), 0);
        publish(&t, dest(), files.clone(), || Ok(())).unwrap();
        assert_eq!(publish(&t, dest(), files, || Ok(())), Err(CONFLICT));
        assert_eq!(
            fs::read_to_string(path.join(".agents/skills/demo/SKILL.md")).unwrap(),
            "review"
        );
        assert!(!allowed("../SKILL.md"));
        assert!(!allowed("scripts/../../startup/a.ps1"));
        assert!(!allowed("tools/x/scripts/start.exe"));
        assert!(!allowed("references/.git/config.txt"));
    }
}
