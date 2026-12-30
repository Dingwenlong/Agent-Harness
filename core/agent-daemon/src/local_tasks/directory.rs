//! Windows-only, private desktop discovery. Only fixed directory layouts and
//! manifest text cross the pipe. No traversal of paths supplied by a manifest.
use super::selection::plain;
use super::*;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt};
use std::path::{Component, Prefix};
use windows_sys::Win32::Storage::FileSystem::*;
mod distribution;

const BLOCK: &str = "ERR_DIRECTORY_ROOT";
const LIMIT: &str = "ERR_DIRECTORY_LIMIT";
const CHANGED: &str = "ERR_APPROVAL_STALE";
const ROOT_BYTES: usize = 1024 * 1024;
const READ_BYTES: usize = 4 * ROOT_BYTES;

#[derive(Default)]
struct Budget {
    accepted: usize,
    read: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    op: String,
    space: String,
    path: String,
    mode: String,
    identity: Option<String>,
}

pub(crate) fn is_gateway(raw: &str) -> bool {
    #[derive(Deserialize)]
    struct Op<'a> {
        op: &'a str,
    }
    serde_json::from_str::<Op>(raw).is_ok_and(|v| v.op == "directory.gateway")
}

pub(crate) fn matches(raw: &str) -> bool {
    #[derive(Deserialize)]
    struct Op<'a> {
        op: &'a str,
    }
    raw.contains("directory.")
        && serde_json::from_str::<Op>(raw).is_ok_and(|v| {
            matches!(
                v.op,
                "directory.scan"
                    | "directory.gateway"
                    | "directory.portable"
                    | "directory.board"
                    | "directory.package"
                    | "directory.target"
                    | "directory.publish"
            )
        })
}

fn safe(name: &str) -> bool {
    let base = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let base = base.trim_end();
    !name.is_empty()
        && name.len() <= 180
        && !name.ends_with([' ', '.'])
        && !name.contains([':', '\\', '/', '*', '?', '"', '|', '>', '<', '~'])
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        && !matches!(base, "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        && !["COM", "LPT"].iter().any(|prefix| {
            base.strip_prefix(prefix)
                .is_some_and(|n| n.chars().count() == 1 && n.chars().all(char::is_numeric))
        })
}

fn root(raw: &str) -> Result<(Vec<File>, String)> {
    let path = Path::new(raw);
    if raw.len() > 4096
        || !path.is_absolute()
        || path.parent().is_none()
        || !matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
        || !raw[3..].split('\\').all(safe)
        || raw.as_bytes()[2] != b'\\'
    {
        return Err(BLOCK);
    }
    let mut parts = path.ancestors().take(65).collect::<Vec<_>>();
    if parts.len() > 64 {
        return Err(BLOCK);
    }
    parts.reverse();
    let drive = parts[0]
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    // SAFETY: NUL-terminated local drive root. Refuse mapped/network drives.
    if unsafe { GetDriveTypeW(drive.as_ptr()) } != 3 {
        return Err(BLOCK);
    }
    let mut held = Vec::new();
    let mut identity = None;
    for part in parts {
        let (f, id) = plain(part, Some(true)).map_err(|_| BLOCK)?;
        held.push(f);
        identity = Some(id);
    }
    let real = fs::canonicalize(path).map_err(|_| BLOCK)?;
    let actual = real
        .to_str()
        .and_then(|s| s.strip_prefix(r"\\?\"))
        .ok_or(BLOCK)?;
    if actual.to_lowercase() != raw.to_lowercase() {
        return Err(BLOCK);
    }
    Ok((held, identity.ok_or(BLOCK)?))
}

fn children(path: &Path, limit: usize) -> Result<Vec<(String, PathBuf)>> {
    let mut names = BTreeSet::new();
    let mut values = Vec::new();
    for item in fs::read_dir(path).map_err(|_| BLOCK)? {
        if values.len() >= limit {
            return Err(LIMIT);
        }
        let item = item.map_err(|_| BLOCK)?;
        let name = item.file_name().into_string().map_err(|_| BLOCK)?;
        if !names.insert(name.to_lowercase()) {
            return Err(BLOCK);
        }
        values.push((name, item.path()));
    }
    values.sort();
    Ok(values)
}

#[derive(Default)]
struct Package {
    capture: bool,
    guards: Vec<File>,
    hashes: BTreeMap<String, String>,
    entries: BTreeMap<String, String>,
    bytes: usize,
    nodes: usize,
}

impl Package {
    fn visit(
        &mut self,
        path: &Path,
        prefix: &str,
        depth: usize,
        budget: &mut Budget,
    ) -> Result<()> {
        if depth > 6 {
            return Err(LIMIT);
        }
        let children = children(path, 64)?;
        self.nodes += children.len();
        if self.nodes > 64 {
            return Err(LIMIT);
        }
        for (name, child) in &children {
            if !safe(name) {
                return Err(BLOCK);
            }
            let rel = format!("{prefix}{name}");
            if rel.len() > 260 {
                return Err(LIMIT);
            }
            let (guard, _) = plain(child, None).map_err(|_| BLOCK)?;
            let info = guard.metadata().map_err(|_| BLOCK)?;
            self.guards.push(guard);
            if info.is_dir() {
                self.visit(child, &format!("{rel}/"), depth + 1, budget)?;
                continue;
            }
            if !info.is_file() || info.len() > 262144 {
                return Err(LIMIT);
            }
            let len = info.len() as usize;
            if self.bytes + len > 768 * 1024
                || budget.accepted + self.bytes + len > ROOT_BYTES
                || budget.read + len > READ_BYTES
            {
                return Err(LIMIT);
            }
            let mut file = OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(child)
                .map_err(|_| BLOCK)?;
            if file.metadata().map_err(|_| BLOCK)?.len() != info.len() {
                return Err(CHANGED);
            }
            // Reserve before reading. Failed reads and rejected packages still
            // consume I/O, but never reduce the space for accepted packages.
            budget.read += len;
            let mut data = vec![0; len];
            file.read_exact(&mut data).map_err(|_| BLOCK)?;
            self.guards.push(file);
            self.bytes += len;
            self.hashes
                .insert(rel.clone(), format!("{:x}", Sha256::digest(&data)));
            // A private script is covered by the digest but never returned,
            // turned into a tool, loaded as code or passed to a subprocess.
            if self.capture
                || matches!(
                    rel.as_str(),
                    "plugin.json" | "SKILL.md" | "skill/SKILL.md" | "tool.json"
                )
                || matches!(
                    rel.split('/').collect::<Vec<_>>().as_slice(),
                    ["skills", _, "SKILL.md"] | ["tools", _, "tool.json"]
                )
            {
                if data.is_empty()
                    || data.len() > 65536
                    || self.capture && !distribution::allowed(&rel)
                {
                    return Err(LIMIT);
                }
                self.entries
                    .insert(rel, String::from_utf8(data).map_err(|_| BLOCK)?);
            }
        }
        if children != self::children(path, 64)? {
            return Err(CHANGED);
        }
        Ok(())
    }

    fn validate_entry(&self, kind: &str) -> Result<()> {
        let name = match kind {
            "plugins" => "plugin.json",
            "skills" => "SKILL.md",
            "tools" => "tool.json",
            _ => return Err(INVALID),
        };
        let text = self
            .entries
            .get(name)
            .ok_or(BLOCK)?
            .trim_start_matches('\u{feff}')
            .trim();
        if text.is_empty()
            || (kind != "skills"
                && !serde_json::from_str::<Value>(text).is_ok_and(|v| v.is_object()))
        {
            return Err(BLOCK);
        }
        Ok(())
    }
}

fn folder(
    path: &Path,
    components: &[&str],
    kind: &str,
    budget: &mut Budget,
    result: &mut Vec<Value>,
    issues: &mut Vec<&'static str>,
) -> Result<()> {
    let mut dir = path.to_owned();
    let mut guards = Vec::new();
    for name in components {
        dir.push(name);
        match fs::symlink_metadata(&dir) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(_) => return Err(BLOCK),
            Ok(_) => guards.push(plain(&dir, Some(true)).map_err(|_| BLOCK)?.0),
        }
    }
    for (name, entry) in children(&dir, 64)? {
        let mut read = || -> Result<Value> {
            if !safe(&name) || name.starts_with('.') {
                return Err(BLOCK);
            }
            let _package = plain(&entry, Some(true)).map_err(|_| BLOCK)?;
            let mut package = Package::default();
            package.visit(&entry, "", 0, budget)?;
            if kind == "skills" && package.entries.contains_key("skill/SKILL.md") {
                let body = package.entries.remove("skill/SKILL.md").ok_or(BLOCK)?;
                if package.entries.insert("SKILL.md".into(), body).is_some() {
                    return Err(BLOCK);
                }
            }
            package.validate_entry(kind)?;
            budget.accepted += package.bytes;
            Ok(
                json!({"kind":kind,"folder":name,"hash":agent_proto::digest(&package.hashes),
                "entries":package.entries}),
            )
        };
        match read() {
            Ok(value) => result.push(value),
            Err(e) => issues.push(e),
        }
    }
    Ok(())
}

pub(crate) fn read(
    raw: &str,
    profile: &Path,
    authorize: impl Fn(&str) -> Result<Value>,
) -> Result<Value> {
    if serde_json::from_str::<Request>(raw).is_ok() {
        return scan(raw, |space| authorize(space).map(|_| ()));
    }
    distribution::handle(raw, profile, authorize)
}

#[cfg(any(feature = "runtime-isolation", test))]
fn user_root(profile: &Path) -> Result<PathBuf> {
    // Tests may only resolve a synthetic sibling of their isolated profile.
    let home = profile.parent().ok_or(BLOCK)?.join("home");
    // Root::resolve canonicalizes the private profile. Only unwrap a trusted
    // local drive here; root() must still reject verbatim paths from IPC.
    if matches!(home.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::VerbatimDisk(_)))
    {
        return Ok(home
            .to_str()
            .and_then(|p| p.strip_prefix(r"\\?\"))
            .ok_or(BLOCK)?
            .into());
    }
    Ok(home)
}

#[cfg(not(any(feature = "runtime-isolation", test)))]
fn user_root(_: &Path) -> Result<PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, ptr::null_mut};
    use windows_sys::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_Profile, SHGetKnownFolderPath},
    };
    // SAFETY: the shell returns a NUL-terminated path owned by the caller.
    // Copy it once, then release the COM allocation even on failure.
    unsafe {
        let mut p = null_mut();
        let result = SHGetKnownFolderPath(&FOLDERID_Profile, 0, null_mut(), &mut p);
        if p.is_null() {
            return Err(BLOCK);
        }
        if result < 0 {
            CoTaskMemFree(p.cast());
            return Err(BLOCK);
        }
        let mut n = 0;
        while *p.add(n) != 0 {
            n += 1;
        }
        let path = OsString::from_wide(std::slice::from_raw_parts(p, n));
        CoTaskMemFree(p.cast());
        Ok(PathBuf::from(path))
    }
}

/// Internal callback on the pinned writer only. Never route these requests
/// through the public IPC parser or acquire the task mutex recursively.
pub(crate) fn gateway_source(profile: &Path, q: &Value) -> Result<Value> {
    let mode = q["mode"].as_str().ok_or(INVALID)?;
    let path = match mode {
        "portable" => return agent_storage::studio::portable_directory(profile).map_err(|_| BLOCK),
        "board" => {
            return agent_storage::studio::directory_board(
                profile,
                q["board"].as_i64().ok_or(INVALID)?,
            )
            .map_err(|_| BLOCK)
        }
        "deleted" => {
            return agent_storage::studio::directory_deleted(
                profile,
                q["board"].as_i64().ok_or(INVALID)?,
            )
            .map_err(|_| BLOCK)
        }
        "probe" | "project" => PathBuf::from(q["path"].as_str().ok_or(INVALID)?),
        "user" => user_root(profile)?,
        _ => return Err(INVALID),
    };
    let raw = path.to_str().ok_or(BLOCK)?;
    let (_pins, identity) = root(raw)?;
    match mode {
        "probe" => return Ok(json!({"identity":identity})),
        "project" if q["identity"] == identity => (),
        "user" if q["source"] == agent_proto::digest(&("personal", &identity)) => (),
        _ => return Err(CHANGED),
    }
    #[cfg(test)]
    let start = std::time::Instant::now();
    let rows = discover(&path, mode, &identity);
    #[cfg(test)]
    if mode == "project" && rows.is_ok() {
        DISCOVERY.with(|m| {
            let (n, us) = m.get();
            m.set((n + 1, us + start.elapsed().as_micros()));
        });
    }
    rows
}

#[cfg(test)]
thread_local! {
    pub(crate) static DISCOVERY: std::cell::Cell<(usize, u128)> = const { std::cell::Cell::new((0, 0)) };
}

fn scan(raw: &str, authorize: impl Fn(&str) -> Result<()>) -> Result<Value> {
    if raw.len() > 32768 {
        return Err(INVALID);
    }
    let input: Request = serde_json::from_str(raw).map_err(|_| INVALID)?;
    if input.op != "directory.scan"
        || !matches!(input.mode.as_str(), "probe" | "project" | "user")
        || (input.mode == "project") != input.identity.is_some()
    {
        return Err(INVALID);
    }
    authorize(&input.space)?;
    let (_pins, id) = root(&input.path)?;
    if input.mode == "probe" {
        return Ok(json!({"identity":id}));
    }
    if input.identity.is_some_and(|expected| expected != id) {
        return Err(CHANGED);
    }
    let result = discover(Path::new(&input.path), &input.mode, &id)?;
    authorize(&input.space)?;
    Ok(result)
}

fn discover(path: &Path, mode: &str, id: &str) -> Result<Value> {
    let mut rows = Vec::new();
    let mut issues = Vec::new();
    let mut budget = Budget::default();
    for kind in ["plugins", "skills", "tools"] {
        let base = if kind == "skills" && mode == "project" {
            ".agents"
        } else {
            ".centaurus"
        };
        if let Err(e) = folder(
            path,
            &[base, kind],
            kind,
            &mut budget,
            &mut rows,
            &mut issues,
        ) {
            issues.push(e);
        }
    }
    let result = json!({"identity":id,"packages":rows,"issues":issues});
    if result.to_string().len() > 2 * 1024 * 1024 {
        return Err(LIMIT);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejected_packages_only_spend_the_read_budget() {
        struct Fixture(PathBuf);
        impl Drop for Fixture {
            fn drop(&mut self) {
                assert_eq!(self.0.parent(), Some(std::env::temp_dir().as_path()));
                fs::remove_dir_all(&self.0).unwrap();
            }
        }
        let mut id = [0; 16];
        getrandom::getrandom(&mut id).unwrap();
        let path = std::env::temp_dir().join(format!("directory-{:x}", u128::from_le_bytes(id)));
        fs::create_dir(&path).unwrap();
        let root = Fixture(path);
        let plugins = root.0.join("plugins");
        // Both failures occur after the assets have been read and hashed.
        for (name, body) in [("a", b"\xff"), ("b", b"{")] {
            let dir = plugins.join(name);
            fs::create_dir_all(dir.join("assets")).unwrap();
            for part in ["one", "two"] {
                fs::write(dir.join("assets").join(part), vec![0; 256 * 1024]).unwrap();
            }
            fs::write(dir.join("plugin.json"), body).unwrap();
        }
        fs::create_dir(plugins.join("missing")).unwrap();
        fs::create_dir(plugins.join("valid")).unwrap();
        let valid = br#"{"version":"1"}"#;
        fs::write(plugins.join("valid/plugin.json"), valid).unwrap();
        let mut budget = Budget::default();
        let mut rows = Vec::new();
        let mut issues = Vec::new();
        folder(
            &root.0,
            &["plugins"],
            "plugins",
            &mut budget,
            &mut rows,
            &mut issues,
        )
        .unwrap();
        assert_eq!(issues, [BLOCK, BLOCK, BLOCK]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["folder"], "valid");
        assert_eq!(budget.accepted, valid.len());
        assert_eq!(budget.read, ROOT_BYTES + 2 + valid.len());

        // A later category shares both caps. Neither cap permits partial reads.
        fs::create_dir_all(root.0.join("skills/last")).unwrap();
        fs::write(root.0.join("skills/last/SKILL.md"), "ok").unwrap();
        for mut limited in [
            Budget {
                accepted: ROOT_BYTES - 1,
                read: ROOT_BYTES,
            },
            Budget {
                accepted: 0,
                read: READ_BYTES - 1,
            },
        ] {
            let before = (limited.accepted, limited.read);
            issues.clear();
            folder(
                &root.0,
                &["skills"],
                "skills",
                &mut limited,
                &mut rows,
                &mut issues,
            )
            .unwrap();
            assert_eq!(issues, [LIMIT]);
            assert_eq!(rows.len(), 1);
            assert_eq!((limited.accepted, limited.read), before);
        }
    }

    #[test]
    fn gateway_scan_verifies_root_identity_before_rechecking_files() {
        let mut random = [0u8; 16];
        getrandom::getrandom(&mut random).unwrap();
        let dir = std::env::temp_dir().join(format!("directory-{:x}", u128::from_le_bytes(random)));
        fs::create_dir(&dir).unwrap();
        let profile = dir.join("profile");
        let file = dir.join(".agents/skills/test/SKILL.md");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "# Test").unwrap();
        let probe = gateway_source(&profile, &json!({"mode":"probe","path":dir})).unwrap();
        let q = json!({"mode":"project","path":dir,"identity":probe["identity"]});
        let first = gateway_source(&profile, &q).unwrap();
        assert_eq!(first["packages"][0]["entries"]["SKILL.md"], "# Test");
        fs::write(&file, "# Changed").unwrap();
        let next = gateway_source(&profile, &q).unwrap();
        assert_ne!(first["packages"][0]["hash"], next["packages"][0]["hash"]);
        let mut rejected = q.clone();
        rejected["identity"] = json!("f".repeat(64));
        assert_eq!(gateway_source(&profile, &rejected), Err(CHANGED));
        assert!(gateway_source(&profile, &json!({"mode":"deleted","board":1})).is_err());
        assert!(!profile.exists());
        fs::remove_file(file).unwrap();
        assert!(gateway_source(&profile, &q).unwrap()["packages"]
            .as_array()
            .unwrap()
            .is_empty());
        assert_eq!(dir.parent(), Some(std::env::temp_dir().as_path()));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn gateway_scan_uses_isolated_home_for_canonical_profile() {
        let mut bytes = [0; 16];
        getrandom::getrandom(&mut bytes).unwrap();
        let dir = std::env::temp_dir().join(format!("home-{:x}", u128::from_le_bytes(bytes)));
        fs::create_dir(&dir).unwrap();
        let home = dir.join("home");
        let file = home.join(".centaurus/skills/test/SKILL.md");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "# Isolated").unwrap();
        let profile = dir.canonicalize().unwrap().join("profile");
        let probe = gateway_source(&profile, &json!({"mode":"probe","path":home})).unwrap();
        let source = agent_proto::digest(&("personal", &probe["identity"]));
        let reply = gateway_source(&profile, &json!({"mode":"user","source":source})).unwrap();
        assert_eq!(reply["packages"][0]["entries"]["SKILL.md"], "# Isolated");
        assert!(!profile.exists());
        assert_eq!(dir.parent(), Some(std::env::temp_dir().as_path()));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn strict_scope_and_nonlocal_roots_are_refused_before_traversal() {
        for raw in [
            r"\\server\share\apps",
            r"\\?\C:\tmp",
            r"C:\work\..\docs",
            r"C:\work\X~1",
            r"C:\work\run:name",
            r"C:\work\NUL.txt",
            r"C:\work\CON ",
            r"C:\",
        ] {
            assert!(root(raw).is_err(), "{raw}");
        }
        let mut input =
            json!({"op":"directory.scan","space":"a".repeat(32),"mode":"project","path":"bad"});
        assert_eq!(scan(&input.to_string(), |_| panic!()), Err(INVALID));
        input["identity"] = json!("a".repeat(64));
        assert_eq!(scan(&input.to_string(), |_| Err("denied")), Err("denied"));
        input["script"] = json!("run");
        assert_eq!(scan(&input.to_string(), |_| panic!()), Err(INVALID));
    }
}
