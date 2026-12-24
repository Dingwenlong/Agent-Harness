//! Exercise the desktop branch of the common startup guard on synthetic profiles.
//! Only this unit-test module can supply a decision instead of asking the user.
use super::{root, tests::Temp, Ledger, Root, DENIED, RECOVER};
use crate::{local_tasks::Service, personal::vault::secure};
use serde_json::{json, Value};
use std::{fs, path::Path};

fn profile() -> (Temp, Root, String) {
    let tmp = Temp::new();
    let root = tmp.root();
    fs::write(root.path.join("Local State"), b"{}").unwrap();
    secure::create_new_private(&root.path.join("Cache")).unwrap();
    let info = secure::info(&root::directory(&root.path).unwrap()).unwrap();
    let ino = u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow);
    (tmp, root, format!("{}-{ino}", info.dwVolumeSerialNumber))
}

fn open_home(root: &Root, ledger: Ledger) -> Value {
    let owner = ledger.owner.clone();
    let mut tasks = Service::new(root.path.join("project-tasks/tasks.sqlite3"));
    tasks.attach(ledger);
    assert_eq!(
        tasks.handle(br#"{"op":"profile.prepare"}"#).unwrap(),
        json!({"ready":true})
    );
    let open = json!({"op":"task_space_v1","owner":owner,"create":false});
    tasks.handle(open.to_string().as_bytes()).unwrap();
    let list = tasks.handle(br#"{"op":"space.list"}"#).unwrap();
    assert_eq!(list["spaces"].as_array().unwrap().len(), 1);
    assert_eq!(list["home"], list["spaces"][0]["id"]);
    list
}

fn never_ask(_: &Path) -> super::Result<()> {
    panic!("ineligible first launch requested approval")
}

#[test]
fn first_profile_publishes_once_and_reopens_the_same_project() {
    let (_tmp, root, proof) = profile();
    let _writer = root.lock().unwrap();
    let before = root::first_layout(&root, true).unwrap();
    let mut presented = false;
    let ui = super::lite::Lite::automated().unwrap();
    let ledger = root::init_checked(&root, Some(&proof), |p| {
        assert_eq!(p, root.path);
        assert!(!p.join("project-tasks").exists());
        assert!(!p.join(".init-staging").exists());
        presented = true;
        super::lite::first_with(&ui, p)
    })
    .unwrap();
    assert!(presented);
    assert!(!root.path.join(".init-staging").exists());
    for (name, id) in before {
        let path = root.path.join(name);
        let file = if path.is_dir() {
            root::directory(&path)
        } else {
            root::checked(&path)
        };
        assert_eq!(root::key(&file.unwrap()).unwrap(), id);
    }
    let identity = ledger.workspace.clone();
    let initial = open_home(&root, ledger);
    assert_eq!(
        root::init_checked(&root, Some(&proof), never_ask).err(),
        Some("already_initialized")
    );
    let ledger = Ledger::open(&root).unwrap();
    assert_eq!(ledger.workspace, identity);
    assert_eq!(open_home(&root, ledger), initial);
}

#[test]
fn first_profile_cancel_or_changed_identity_leaves_no_ledger() {
    let (_tmp, root, proof) = profile();
    let _writer = root.lock().unwrap();
    let (_other, _root, foreign) = profile();
    assert_eq!(
        root::init_checked(&root, Some(&foreign), never_ask).err(),
        Some(DENIED)
    );
    assert_eq!(
        root::init_checked(&root, Some(&proof), |_| Err(DENIED)).err(),
        Some(DENIED)
    );
    assert!(Ledger::open(&root).is_err());
    // Replace an allowed directory by another of the same name while the
    // user is reading the disclosure. Name-only comparison would accept it.
    assert_eq!(
        root::init_checked(&root, Some(&proof), |p| {
            fs::rename(p.join("Cache"), _other.0.join("previous")).unwrap();
            secure::create_new_private(&p.join("Cache")).unwrap();
            Ok(())
        })
        .err(),
        Some(RECOVER)
    );
    assert!(!root.path.join(".init-staging").exists());
    assert!(!root.path.join("project-tasks").exists());
}

#[test]
#[ignore = "requires a person at the interactive Windows desktop"]
fn first_profile_confirm_in_native_window() {
    let (_tmp, root, proof) = profile();
    let _writer = root.lock().unwrap();
    let ledger = root::init(&root, Some(&proof)).unwrap();
    let initial = open_home(&root, ledger);
    assert_eq!(open_home(&root, Ledger::open(&root).unwrap()), initial);
}
