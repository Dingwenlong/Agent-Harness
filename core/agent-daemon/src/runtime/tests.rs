use super::*;
use crate::personal::vault::secure;
use rusqlite::Connection;
use std::{
    fs,
    os::windows::fs::OpenOptionsExt,
    sync::{atomic::AtomicBool, Arc},
    time::{Duration, Instant},
};
pub(super) struct Temp(pub(super) PathBuf);
impl Temp {
    pub(super) fn new() -> Self {
        let p = std::env::temp_dir().join(format!("r11-{}", random(16).unwrap()));
        secure::create_new_private(&p).unwrap();
        Self(p)
    }
    pub(super) fn root(&self) -> Root {
        Root::resolve(&self.0).unwrap()
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        assert_eq!(self.0.parent(), Some(std::env::temp_dir().as_path()));
        fs::remove_dir_all(&self.0).unwrap()
    }
}
#[test]
fn history_upgrade_atomic_send_and_lost_reply() {
    let profile = Temp::new();
    let scratch = Temp::new();
    let root = profile.root();
    let file = profile.0.join("project-tasks/tasks.sqlite3");
    let owner = {
        let _guard = root.lock().unwrap();
        let owner = root::init(&root, None).unwrap().owner;
        crate::personal::seed_ctsk9(&scratch.0, &file, &owner);
        owner
    };
    assert_eq!(root::migrate_9(&root, false), Ok(9));
    let _guard = root.lock().unwrap();
    crate::personal::exercise_history(&scratch.0, &file, &owner);
    assert_eq!(Ledger::open(&root).unwrap().owner, owner);
}

#[test]
fn root_identity_and_binding() {
    use windows_sys::Win32::Storage::FileSystem::*;
    let tmp = Temp::new();
    let child = tmp.0.join("独立 资料");
    secure::create_new_private(&child).unwrap();
    let r = Root::resolve(&child).unwrap();
    let _guard = r.lock().unwrap();
    let access = |p: &Path| {
        fs::OpenOptions::new()
            .access_mode(DELETE)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(p)
    };
    assert!(access(&tmp.0).is_ok());
    assert!(access(&child).is_err());
    assert_eq!(Root::resolve(&child.join(".")).unwrap().id, r.id);
    assert_eq!(r.lock().unwrap_err(), BUSY);
    let db = root::init(&r, None).unwrap();
    let dir = child.join("project-tasks");
    let info = secure::info(&File::open(dir.join("tasks.sqlite3")).unwrap()).unwrap();
    let ino = u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow);
    assert_eq!(
        fs::read_to_string(dir.join("binding")).unwrap(),
        agent_proto::sha256(format!("{}:{}-{ino}", db.owner, info.dwVolumeSerialNumber).as_bytes())
    );
    assert!(access(&dir).is_err());
    drop(db);
    fs::write(dir.join("binding"), "0".repeat(64)).unwrap();
    assert_eq!(Ledger::open(&r).err(), Some("binding_mismatch"));
    assert_eq!(
        fs::read_to_string(dir.join("binding")).unwrap(),
        "0".repeat(64)
    );
}
#[test]
fn root_entry_retarget_stops_admission_without_unlocking_original() {
    let tmp = Temp::new();
    for name in ["one", "two"] {
        secure::create_new_private(&tmp.0.join(name)).unwrap();
    }
    // In restricted build sessions the parent can prepare the same three
    // junctions (tests/junction.ps1). Only this test chooses the private root.
    let links = [("first", "one"), ("second", "two"), ("third", "one")];
    if std::env::var_os("CENTAURUS_TEST_JUNCTION_PARENT").is_some() {
        println!(
            "\njunction-fixture {}",
            tmp.0.file_name().unwrap().to_str().unwrap()
        );
        let deadline = Instant::now() + Duration::from_secs(20);
        while !tmp.0.join("ready").is_file() {
            assert!(Instant::now() < deadline, "parent fixture timed out");
            std::thread::sleep(Duration::from_millis(25));
        }
    } else {
        let shell = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32")
            .join("cmd.exe");
        for (name, target) in links {
            let result = std::process::Command::new(&shell)
                .current_dir(&tmp.0)
                .args(["/d", "/c", "mklink", "/J", name, target])
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "mklink /J {name} {target}: {} (try tests/junction.ps1)",
                String::from_utf8_lossy(&result.stderr)
            );
        }
    }
    let entry = tmp.0.join("entry");
    let junction = |(name, target): (&str, &str)| {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::*;
        const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xa0000003;
        let source = tmp.0.join(name);
        let link = fs::OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .open(&source)
            .unwrap();
        let mut tag = FILE_ATTRIBUTE_TAG_INFO {
            FileAttributes: 0,
            ReparseTag: 0,
        };
        // SAFETY: the open reparse point and the output buffer are live.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                link.as_raw_handle(),
                FileAttributeTagInfo,
                (&mut tag as *mut FILE_ATTRIBUTE_TAG_INFO).cast(),
                std::mem::size_of_val(&tag) as u32,
            )
        };
        assert_ne!(ok, 0);
        assert_eq!(tag.ReparseTag, IO_REPARSE_TAG_MOUNT_POINT);
        drop(link);
        fs::rename(source, &entry).unwrap();
        assert_eq!(
            entry.canonicalize().unwrap(),
            tmp.0.join(target).canonicalize().unwrap()
        );
    };
    junction(links[0]);
    let root = Root::resolve(&entry).unwrap();
    let original = Root::resolve(&tmp.0.join("one")).unwrap();
    assert_eq!(original.id, root.id);
    let _guard = root.lock().unwrap();
    let ledger = root::init(&root, None).unwrap();
    #[cfg(all(debug_assertions, feature = "runtime-isolation"))]
    {
        // Reuse the verified second junction without asking the parent
        // fixture to create extra links or passing it a user-supplied path.
        let app = tmp.0.canonicalize().unwrap();
        let workspace =
            agent_proto::digest(&("learning-workspace-v1", &ledger.workspace, &ledger.owner));
        let id = "1".repeat(64);
        let mut leaf = app.clone();
        for part in ["pending-learning-v1", &workspace, &id, &id] {
            leaf.push(part);
            root::private(&leaf).unwrap();
        }
        let source = app.join("second");
        let before = root::audit_candidate(&ledger, &app).unwrap();
        for name in ["centaurus.lock", &format!("{}.tmp", "a".repeat(32))] {
            let path = leaf.join(name);
            fs::rename(&source, &path).unwrap();
            assert_eq!(path.canonicalize().unwrap(), app.join("two"));
            assert!(root::audit_candidate(&ledger, &app).is_err());
            fs::rename(&path, &source).unwrap();
            assert_eq!(root::audit_candidate(&ledger, &app), Ok(before.clone()));
        }
    }
    fs::remove_dir(&entry).unwrap();
    junction(links[1]);
    assert!(ledger.pins.verify().is_err());
    assert_eq!(original.lock().unwrap_err(), BUSY);
    assert!(!tmp.0.join("two/project-tasks").exists());
    fs::remove_dir(&entry).unwrap();
    junction(links[2]);
    root.verify().unwrap();
    assert!(ledger.pins.verify().is_err());
    fs::remove_dir(entry).unwrap();
}

#[test]
fn first_profile_whitelist() {
    let tmp = Temp::new();
    let r = tmp.root();
    let _guard = r.lock().unwrap();
    fs::write(tmp.0.join("Local State"), "{}").unwrap();
    secure::create_new_private(&tmp.0.join("Cache")).unwrap();
    let before = root::first_layout(&r, true).unwrap();
    assert_eq!(before.len(), 2);
    assert!(root::first_layout(&r, false).is_err());
    assert_eq!(root::init(&r, Some("incorrect")).err(), Some(DENIED));
    fs::write(tmp.0.join("studio.sqlite3"), "old").unwrap();
    assert!(root::first_layout(&r, true).is_err());
    assert!(!tmp.0.join("project-tasks").exists());
}
#[test]
fn first_profile_accepts_only_typed_chromium_entries() {
    let tmp = Temp::new();
    let r = tmp.root();
    let _guard = r.lock().unwrap();
    let singleton = tmp.0.join("lockfile");
    let _lock = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(&singleton)
        .unwrap();
    for name in [
        "Cache",
        "Network",
        "Shared Dictionary",
        "Dictionaries",
        "Extension State",
        "GPUPersistentCache",
        "GrShaderCache",
    ] {
        fs::create_dir(tmp.0.join(name)).unwrap();
    }
    for (aux, parent) in [
        (
            "declarative_performance_observer.db-journal",
            "declarative_performance_observer.db",
        ),
        ("DIPS-wal", "DIPS"),
    ] {
        fs::write(tmp.0.join(aux), []).unwrap();
        assert!(root::first_layout(&r, true).is_err());
        fs::write(tmp.0.join(parent), []).unwrap();
    }
    assert_eq!(root::first_layout(&r, true).unwrap().len(), 12);
    assert!(root::first_layout(&r, false).is_err());
    fs::remove_dir(tmp.0.join("Network")).unwrap();
    fs::write(tmp.0.join("Network"), []).unwrap();
    assert!(root::first_layout(&r, true).is_err());
    fs::remove_file(tmp.0.join("Network")).unwrap();
    fs::hard_link(tmp.0.join("DIPS"), tmp.0.join("Preferences")).unwrap();
    assert!(root::first_layout(&r, true).is_err());
    assert!(!tmp.0.join("project-tasks").exists());
}
#[test]
fn init_publish() {
    let tmp = Temp::new();
    let r = tmp.root();
    let _guard = r.lock().unwrap();
    assert_eq!(Ledger::open(&r).err(), Some(RECOVER));
    fs::create_dir(tmp.0.join(".init-staging")).unwrap();
    assert_eq!(root::init(&r, None).err(), Some(RECOVER));
    assert!(!tmp.0.join("project-tasks").exists());
    fs::remove_dir(tmp.0.join(".init-staging")).unwrap();
    let ledger = root::init(&r, None).unwrap();
    let expected = ledger.workspace.clone();
    drop(ledger);
    assert!(!tmp.0.join(".init-staging").exists());
    assert_eq!(Ledger::open(&r).unwrap().workspace, expected);
    assert_eq!(root::init(&r, None).err(), Some("already_initialized"));
    let dir = tmp.0.join("project-tasks");
    fs::hard_link(dir.join("tasks.sqlite3"), tmp.0.join("other")).unwrap();
    assert!(Ledger::open(&r).is_err());
}
#[test]
fn init_publish_rechecks_root_staging_and_exclusive_sidecars() {
    let tmp = Temp::new();
    let r = tmp.root();
    let _guard = r.lock().unwrap();
    let before = root::first_layout(&r, false).unwrap();
    let stage = tmp.0.join(".init-staging");
    let ledger = stage.join("project-tasks");
    secure::create_new_private(&stage).unwrap();
    secure::create_new_private(&ledger).unwrap();
    let pin = root::directory(&stage).unwrap();
    let check = || root::before_publish(&r, false, &before, &pin);
    fs::write(ledger.join("tasks.sqlite3"), "staged").unwrap();
    check().unwrap();
    for path in [
        tmp.0.join("project-tasks"),
        stage.join("another"),
        ledger.join("unexpected"),
    ] {
        fs::write(&path, "keep").unwrap();
        assert_eq!(check(), Err(RECOVER));
        assert_eq!(fs::read_to_string(&path).unwrap(), "keep");
        fs::remove_file(path).unwrap();
    }
    for name in ["tasks.sqlite3", "tasks.sqlite3-wal", "tasks.sqlite3-shm"] {
        let path = ledger.join(name);
        fs::write(&path, "busy").unwrap();
        let held = File::open(&path).unwrap();
        assert_eq!(check(), Err(RECOVER));
        drop(held);
        check().unwrap();
    }
    assert_eq!(Ledger::open(&r).err(), Some(RECOVER));
    assert!(!tmp.0.join("project-tasks").exists());
}

#[test]
fn strict_open_v8() {
    let tmp = Temp::new();
    let r = tmp.root();
    let _lock = r.lock().unwrap();
    drop(root::init(&r, None).unwrap());
    let p = tmp.0.join("project-tasks/tasks.sqlite3");
    let db = Connection::open(&p).unwrap();
    db.execute_batch("PRAGMA user_version=7").unwrap();
    assert_eq!(Ledger::open(&r).err(), Some("schema_incompatible"));
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        7
    );
    db.execute_batch("PRAGMA user_version=8; CREATE TABLE unexpected(x INTEGER)")
        .unwrap();
    assert!(Ledger::open(&r).is_err());
    assert!(db.prepare("SELECT * FROM unexpected").is_ok());
}
#[test]
fn workspace_shutdown_recovery_and_revocation() {
    use registry::*;
    let tmp = Temp::new();
    let id = "e".repeat(64);
    let start = || {
        Registry::start(
            Config::open(Some(&tmp.0)).unwrap(),
            &id,
            &"b".repeat(32),
            &random(16).unwrap(),
        )
        .unwrap()
    };
    let mut db = start();
    let key = "native";
    let first = db.pair(key, None, now().unwrap() + TTL).unwrap();
    db.finish().unwrap();
    drop(db);
    let db = start();
    assert_eq!(db.active(key).unwrap(), first);
    drop(db); // Unclean writer exit, no shutdown marker.
    let mut db = start();
    let frozen = db.lookup(key).unwrap().unwrap();
    assert_eq!(frozen.state, "frozen");
    assert!(db.active(key).is_err());
    assert!(db.pair(key, None, frozen.until).is_err());
    assert!(db.pair(key, Some(&first), first.until).is_err());
    db.finish().unwrap();
    drop(db);
    let mut db = start();
    assert_eq!(db.lookup(key).unwrap().unwrap(), frozen);
    let restored = db.pair(key, Some(&frozen), frozen.until).unwrap();
    assert_eq!(restored.id, first.id);
    assert_eq!(restored.epoch, first.epoch + 2);
    assert!(db.revoke(key, &first).is_err());
    db.revoke(key, &restored).unwrap();
    drop(db);
    let mut db = start();
    assert_eq!(db.lookup(key).unwrap().unwrap().state, "revoked");
    assert!(db.pair(key, Some(&frozen), first.until).is_err());
    assert!(db.pair(key, None, first.until).is_err());
    let replacement = db.pair("new", None, now().unwrap() + TTL).unwrap();
    assert_ne!(replacement.id, first.id);
    db.finish().unwrap();
}
#[test]
fn project_grants_recover_independently_across_revoke_crash_boundaries() {
    use registry::*;
    let temp = Temp::new();
    let workspace = random(32).unwrap();
    let owner = random(16).unwrap();
    let a = random(16).unwrap();
    let b = random(16).unwrap();
    let start = || {
        Registry::start(
            Config::open(Some(&temp.0)).unwrap(),
            &workspace,
            &owner,
            &random(16).unwrap(),
        )
        .unwrap()
    };
    let mut db = start();
    let until = now().unwrap() + TTL;
    let legacy = db.pair("native", None, until).unwrap();
    let first = db
        .commit_pair("A", Some(&a), None, until, Decision::Fixture)
        .unwrap();
    let second = db
        .commit_pair("B", Some(&b), None, until, Decision::Fixture)
        .unwrap();
    assert_eq!(db.current(None).unwrap().as_ref(), Some(&legacy));
    assert_eq!(db.current(Some(&a)).unwrap().as_ref(), Some(&first));
    assert!(db
        .commit_pair("A", Some(&b), None, until, Decision::Fixture)
        .is_err());
    assert_eq!(db.active("B").unwrap(), second);
    // Interrupt the revocation before COMMIT. No clean shutdown record.
    let conn = Connection::open(
        temp.0
            .join("runtime")
            .join(&workspace)
            .join("registrations-v1.sqlite3"),
    )
    .unwrap();
    conn.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(conn.execute("UPDATE registrations SET state='revoked',auth_epoch=auth_epoch+1 WHERE registration_id=?",[&first.id]).unwrap(),1);
    drop(conn);
    drop(db);
    let mut db = start();
    for key in ["A", "B", "native"] {
        assert!(db.active(key).is_err());
        assert_eq!(db.lookup(key).unwrap().unwrap().state, "frozen");
    }
    let frozen = db.current(Some(&a)).unwrap().unwrap();
    assert!(db
        .commit_pair("A", Some(&b), Some(&frozen), until, Decision::Fixture)
        .is_err());
    assert!(db.pair("A", Some(&frozen), until).is_err());
    let restored = db
        .commit_pair("A", Some(&a), Some(&frozen), until, Decision::Fixture)
        .unwrap();
    assert_eq!(restored.id, first.id);
    assert!(db.active("B").is_err());
    let frozen_b = db.current(Some(&b)).unwrap().unwrap();
    db.commit_pair("B", Some(&b), Some(&frozen_b), until, Decision::Fixture)
        .unwrap();
    // Committed revocation, reply lost. Drop again during cleanup: an
    // already frozen registration must not be silently restored or re-keyed.
    db.revoke("A", &restored).unwrap();
    drop(db);
    let db = start();
    let frozen_b = db.current(Some(&b)).unwrap().unwrap();
    assert_eq!(frozen_b.state, "frozen");
    assert_eq!(frozen_b.epoch, second.epoch + 3);
    assert_eq!(db.lookup("A").unwrap().unwrap().state, "revoked");
    drop(db);
    let mut db = start();
    assert_eq!(db.current(Some(&b)).unwrap().as_ref(), Some(&frozen_b));
    assert!(db
        .commit_pair("A", Some(&a), Some(&restored), until, Decision::Fixture)
        .is_err());
    let active = db
        .commit_pair("B", Some(&b), Some(&frozen_b), until, Decision::Fixture)
        .unwrap();
    assert_eq!(active.id, second.id);
    let new = db
        .commit_pair("A2", Some(&a), None, until, Decision::Fixture)
        .unwrap();
    assert_ne!(new.id, first.id);
    assert_eq!(db.active("B").unwrap(), active);
    assert!(db.active("native").is_err());
    db.finish().unwrap();
}

#[test]
fn observation_only_pairing_cannot_gain_checklist_on_reopen_or_restore() {
    use registry::*;
    let tmp = Temp::new();
    let id = "f".repeat(64);
    let start = || {
        Registry::start(
            Config::open(Some(&tmp.0)).unwrap(),
            &id,
            &"c".repeat(32),
            &random(16).unwrap(),
        )
        .unwrap()
    };
    let mut db = start();
    let original = db.pair("old", None, now().unwrap() + TTL).unwrap();
    db.finish().unwrap();
    drop(db);
    // First recreate R1.3. Even after a crash, a checklist-only grant stays narrow.
    let file = tmp
        .0
        .join("runtime")
        .join(&id)
        .join("registrations-v1.sqlite3");
    Connection::open(&file)
        .unwrap()
        .execute_batch("DROP TABLE history_grants")
        .unwrap();
    let db = start();
    let old = db.active("old").unwrap();
    assert!(old.checklist && !old.history);
    drop(db);
    let mut db = start();
    let frozen = db.lookup("old").unwrap().unwrap();
    assert!(!db.pair("old", Some(&frozen), old.until).unwrap().history);
    db.finish().unwrap();
    drop(db);
    // Recreate the R1.1 observation-only registry.
    Connection::open(&file)
        .unwrap()
        .execute_batch("DROP TABLE history_grants; DROP TABLE local_grants")
        .unwrap();
    let db = start();
    let old = db.active("old").unwrap();
    assert_eq!(old.id, original.id);
    assert!(!old.checklist && !old.history);
    drop(db);
    let mut db = start();
    let frozen = db.lookup("old").unwrap().unwrap();
    assert!(!db.pair("old", Some(&frozen), old.until).unwrap().checklist);
    db.finish().unwrap();
}
#[test]
fn lost_registry_is_not_recreated() {
    use registry::*;
    let tmp = Temp::new();
    let id = "1".repeat(64);
    let start = || {
        Registry::start(
            Config::open(Some(&tmp.0)).unwrap(),
            &id,
            &"c".repeat(32),
            &random(16).unwrap(),
        )
    };
    let mut db = start().unwrap();
    db.finish().unwrap();
    drop(db);
    let dir = tmp.0.join("runtime").join(&id);
    fs::rename(&dir, tmp.0.join("detached")).unwrap();
    assert!(start().is_err());
    assert!(!dir.join("registrations-v1.sqlite3").exists());
}
#[test]
fn revoke_failure_fences_access_before_commit() {
    use registry::*;
    let tmp = Temp::new();
    let id = "a".repeat(64);
    let start = || {
        Registry::start(
            Config::open(Some(&tmp.0)).unwrap(),
            &id,
            &"c".repeat(32),
            &random(16).unwrap(),
        )
        .unwrap()
    };
    let mut db = start();
    let grant = db.pair("key", None, now().unwrap() + TTL).unwrap();
    let other = Connection::open(
        tmp.0
            .join("runtime")
            .join(&id)
            .join("registrations-v1.sqlite3"),
    )
    .unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert!(db.revoke("key", &grant).is_err());
    assert!(db.active("key").is_err());
    assert!(db.finish().is_err());
    other.execute_batch("ROLLBACK").unwrap();
    drop(other);
    drop(db);
    let mut db = start();
    assert_eq!(db.lookup("key").unwrap().unwrap().state, "frozen");
    db.finish().unwrap();
}
#[test]
fn instance_limits() {
    let l = limits::Limits::default();
    let mut tickets = (0..3)
        .map(|_| l.admit(limits::SESSION, false, true).unwrap())
        .collect::<Vec<_>>();
    assert!(l.admit(1, false, true).is_err());
    let control = l.admit(limits::SESSION, true, true).unwrap();
    assert!(l.admit(1, true, true).is_err());
    assert_eq!(
        l.usage(),
        (4, 4, 4 * limits::SESSION, 4 * limits::SESSION, 2)
    );
    drop(control);
    for t in &mut tickets {
        t.authenticated()
    }
    for _ in 3..15 {
        let mut t = l.admit(limits::SESSION, false, true).unwrap();
        t.authenticated();
        tickets.push(t)
    }
    assert!(l.admit(1, false, true).is_err());
    let control = l.admit(limits::SESSION, true, true).unwrap();
    assert!(l.admit(1, true, true).is_err());
    assert_eq!(
        l.usage(),
        (16, 1, 16 * limits::SESSION, 16 * limits::SESSION, 4)
    );
    drop((control, tickets));
    let chunk = 4 * 1024 * 1024;
    let queued = l.queued(12 * 1024 * 1024).unwrap();
    assert!(l.queued(17 * 1024 * 1024).is_err());
    drop(queued);
    let pool = (0..7)
        .map(|_| l.admit(chunk, false, false).unwrap())
        .collect::<Vec<_>>();
    assert!(l.admit(1, false, false).is_err());
    let reserved = l.admit(chunk, true, false).unwrap();
    assert!(l.admit(1, true, false).is_err());
    assert_eq!(l.usage(), (0, 0, 8 * chunk, 8 * chunk, 7));
    drop((reserved, pool));
    assert_eq!(l.usage(), (0, 0, 0, 8 * chunk, 7));
    assert!(l.admit(chunk, false, false).is_ok())
}
#[test]
fn lite_queue() {
    use std::sync::{atomic::Ordering, Mutex};
    static START: AtomicBool = AtomicBool::new(false);
    static GO: AtomicBool = AtomicBool::new(false);
    static ORDER: Mutex<Vec<String>> = Mutex::new(Vec::new());
    fn fake(q: &lite::Question) -> bool {
        ORDER.lock().unwrap().push(q.text.clone());
        if q.text == "first" {
            START.store(true, Ordering::Release);
            while !GO.load(Ordering::Acquire) {
                std::thread::yield_now()
            }
        }
        if q.text == "panic" {
            panic!("test callback")
        }
        true
    }
    let ui = lite::Lite::spawn(fake).unwrap();
    let q = |s: &str| lite::Question {
        chrome: ["test", "cancel", "ok"],
        text: s.into(),
        live: Arc::new(AtomicBool::new(true)),
        until: Instant::now() + Duration::from_secs(3),
    };
    let first = ui.submit(q("first")).unwrap();
    while !START.load(Ordering::Acquire) {
        std::thread::yield_now()
    }
    let cancelled = q("cancelled");
    cancelled.live.store(false, Ordering::Release);
    let skip = ui.submit(cancelled).unwrap();
    let fails = ui.submit(q("panic")).unwrap();
    let rest = (0..6)
        .map(|i| ui.submit(q(&i.to_string())).unwrap())
        .collect::<Vec<_>>();
    let full = ui.submit(q("overflow")).is_err();
    GO.store(true, Ordering::Release);
    assert!(full && first.recv().unwrap());
    assert!(!skip.recv().unwrap() && !fails.recv().unwrap());
    for r in rest {
        assert!(!r.recv().unwrap())
    }
    assert!(ui.submit(q("disabled")).is_err());
    assert_eq!(*ORDER.lock().unwrap(), ["first", "panic"]);
}
