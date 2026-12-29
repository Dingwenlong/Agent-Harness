//! Shared offline fixtures for CTSK 10 and 11. Never bind a user's vault.
use super::*;
use crate::personal::{id, vault};
use agent_storage::local_tasks::store::{cloud, Store};

// Migrate an empty synthetic profile once per test process. Each case gets
// a separate private file and independent owner-bound personal origin.
type Image = (String, Vec<u8>);
fn pristine() -> &'static [Image] {
    static IMAGE: std::sync::OnceLock<Vec<Image>> = std::sync::OnceLock::new();
    IMAGE.get_or_init(|| {
        let mut clean = Vec::new();
        crate::runtime::root::with_learning_profile(|root, ledger, version| {
            if matches!(version, 10 | 11) {
                let path = root.join("project-tasks/tasks.sqlite3");
                let owner = ledger.owner.clone();
                drop(ledger);
                let db = cloud::connection(&path, &owner).unwrap();
                let checkpoint: i64 = db
                    .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))
                    .unwrap();
                assert_eq!(checkpoint, 0);
                drop(db);
                clean.push((owner, std::fs::read(path).unwrap()));
            }
        });
        assert_eq!(clean.len(), 2);
        clean
    })
}
struct FileRoot(std::path::PathBuf);
impl Drop for FileRoot {
    fn drop(&mut self) {
        assert_eq!(self.0.parent(), Some(std::env::temp_dir().as_path()));
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}
pub(super) fn each(
    mut exercise: impl FnMut(i64, &mut Store, &mut Connection, Scope, ExecutionAuthority, String),
) {
    for (version, image) in [10, 11].into_iter().zip(pristine()) {
        open(version, image, &mut exercise)
    }
}

fn open(
    version: i64,
    (owner, empty): &Image,
    exercise: impl FnOnce(i64, &mut Store, &mut Connection, Scope, ExecutionAuthority, String),
) {
    let dir = std::env::temp_dir().join(format!("member-{}", id().unwrap()));
    vault::secure::create_new_private(&dir).unwrap();
    let root = FileRoot(dir);
    let path = root.0.join("tasks.sqlite3");
    std::fs::write(&path, empty).unwrap();
    let (_pin, file) = vault::project_file(&path).unwrap();
    let executors = agent_kernel::local_tasks::executors(crate::chief::project_cases);
    let store = &mut Store::existing(&path, owner, executors).unwrap();
    let mut db = cloud::connection(&path, owner).unwrap();
    let init = id().unwrap();
    cloud::Binding {
        owner,
        profile: &id().unwrap(),
        init: &init,
        file: &file,
        old: None,
    }
    .migrate(&mut db, None)
    .unwrap();
    let authority = ExecutionAuthority::desktop(&digest(&"isolated"), owner).unwrap();
    store.bind_authority(authority.clone());
    let (space, sid) = cloud::target(&db, owner, None, None).unwrap();
    let permit = cloud::permit(&db, owner, &space, &sid).unwrap();
    cloud::grant(&mut db, owner, &space, &sid, &permit).unwrap();
    assert_eq!(store.schema_version(), Ok(version));
    let scope = Scope {
        project: Some((space, sid)),
        owner: owner.clone(),
        init,
        config: 3,
    };
    exercise(version, store, &mut db, scope, authority, permit);
    assert_eq!(store.schema_version(), Ok(version));
    assert!(db
        .query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
            [],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
}
