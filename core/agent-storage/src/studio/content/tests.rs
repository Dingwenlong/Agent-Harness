use super::*;

pub(super) struct Profile(pub(super) PathBuf);

impl Profile {
    pub(super) fn new() -> Self {
        let mut nonce = [0; 16];
        getrandom::getrandom(&mut nonce).unwrap();
        let path = std::env::temp_dir().join(format!("centaurus-content-{}", sha256(&nonce)));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    pub(super) fn legacy(&self) -> PathBuf {
        self.0.join(LEGACY)
    }

    pub(super) fn seed(&self) -> Studio {
        Studio::open(
            &self.legacy(),
            vec![(
                Product {
                    name: "plan.md".into(),
                    mime: "text/markdown".into(),
                    bytes: b"draft".to_vec(),
                },
                0.,
                0.,
            )],
        )
        .unwrap()
    }

    pub(super) fn active(&self) -> Result<Studio> {
        open(&self.legacy(), vec![]).map(|(db, _)| db)
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        for path in [self.0.join(CURRENT).join(FILE), self.legacy()] {
            for suffix in SIDES.into_iter().chain([""]) {
                let mut file = path.as_os_str().to_owned();
                file.push(suffix);
                let _ = fs::remove_file(file);
            }
        }
        let _ = fs::remove_file(self.0.join("moved"));
        let _ = fs::remove_file(self.0.join(RECEIPT).join(IDENTITY));
        let _ = fs::remove_dir(self.0.join(RECEIPT));
        let _ = fs::remove_dir(self.0.join(CURRENT));
        let _ = fs::remove_dir(&self.0);
    }
}

fn status(db: &Connection) -> String {
    db.query_row("SELECT state FROM jobs WHERE id=1", [], |r| r.get(0))
        .unwrap()
}

#[test]
fn fresh_content_is_lazy_and_never_creates_legacy() {
    let p = Profile::new();
    assert!(read(&p.0).is_err());
    assert_eq!(fs::read_dir(&p.0).unwrap().count(), 0);
    let studio = p.active().unwrap();
    let (library, id) = read(&p.0).unwrap();
    assert!(library.is_readonly(rusqlite::DatabaseName::Main).unwrap());
    assert!(library.execute("UPDATE boards SET name='x'", []).is_err());
    assert!(studio
        .0
        .execute(
            "INSERT INTO jobs(operation,fingerprint,board,board_revision,kind,title,inputs,state)
        VALUES('new','x',1,1,'todo','new','[]','pending')",
            []
        )
        .is_err());
    assert!(!p.legacy().exists());
    drop(studio);
    drop(library);
    assert_eq!(read(&p.0).unwrap().1, id);
}

#[test]
fn version_one_upgrades_on_the_copy_only() {
    let p = Profile::new();
    let old = Connection::open(p.legacy()).unwrap();
    old.execute_batch("PRAGMA journal_mode=WAL;").unwrap();
    old.execute_batch(&SCHEMA.replace("\r\n", "\n").replace('\n', "\r\n"))
        .unwrap();
    old.execute_batch(
        "INSERT INTO boards(name,scene) VALUES('retained','{}');
        INSERT INTO jobs(operation,fingerprint,board,board_revision,kind,title,inputs,state)
        VALUES('old','x',1,1,'todo','old','[]','pending');",
    )
    .unwrap();
    drop(old);
    let original = fs::read(p.legacy()).unwrap();
    let active = p.active().unwrap();
    assert_eq!(status(&active.0), "pending");
    assert_eq!(
        active
            .0
            .query_row("SELECT default_task_mode FROM boards", [], |r| r
                .get::<_, String>(0))
            .unwrap(),
        "work"
    );
    assert_eq!(fs::read(p.legacy()).unwrap(), original);
}

#[test]
fn committed_wal_and_pending_job_keep_identity_and_settle_once_in_content_only() {
    let p = Profile::new();
    let original = p.seed();
    original
        .0
        .execute_batch("PRAGMA wal_autocheckpoint=0; PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
    original
        .0
        .execute_batch(
            "INSERT INTO jobs(operation,fingerprint,board,board_revision,kind,title,inputs,state)
        VALUES('old','x',1,1,'todo','old','[]','pending');
        INSERT INTO chief_runs(operation,fingerprint,board,task,state,summary)
        VALUES('running','x',1,'{}','running','{}');",
        )
        .unwrap();
    let before = fs::read(p.legacy()).unwrap();
    let wal = p.0.join("studio.sqlite3-wal");
    let changes = fs::read(&wal).unwrap();
    assert!(!changes.is_empty());
    let (_, identity) = read(&p.0).unwrap();
    let mut current = p.active().unwrap();
    assert_eq!(read(&p.0).unwrap().1, identity);
    assert_eq!(status(&current.0), "pending");
    current.recover_chief().unwrap();
    let accept = || Command::Decide {
        id: 1,
        accept: true,
    };
    current
        .apply(accept(), |_, _, _, _| unreachable!())
        .unwrap();
    assert!(current
        .apply(accept(), |_, _, _, _| unreachable!())
        .is_err());
    current
        .0
        .execute("UPDATE boards SET name='changed'", [])
        .unwrap();
    drop(current);
    let reopened = p.active().unwrap();
    assert_eq!(status(&reopened.0), "accepted");
    assert_eq!(
        reopened
            .0
            .query_row("SELECT name FROM boards", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "changed"
    );
    assert_eq!(
        reopened
            .0
            .query_row("SELECT state FROM chief_runs", [], |r| r
                .get::<_, String>(0))
            .unwrap(),
        "interrupted"
    );
    assert_eq!(status(&original.0), "pending");
    assert_eq!(fs::read(p.legacy()).unwrap(), before);
    assert_eq!(fs::read(wal).unwrap(), changes);
}

#[test]
fn rejected_database_never_publishes_or_repairs_the_source() {
    let p = Profile::new();
    let studio = p.seed();
    studio
        .0
        .execute_batch("DROP TRIGGER pinned_version")
        .unwrap();
    drop(studio);
    let bytes = fs::read(p.legacy()).unwrap();
    assert!(p.active().is_err());
    assert!(read(&p.0).is_err());
    assert_eq!(fs::read(p.legacy()).unwrap(), bytes);
    assert!(!fs::read_dir(&p.0)
        .unwrap()
        .any(|v| v.unwrap().file_type().unwrap().is_dir()));
}

#[test]
fn a_replaced_copy_or_missing_content_cannot_resurrect_the_old_catalog() {
    let p = Profile::new();
    drop(p.seed());
    drop(p.active().unwrap());
    let live = p.0.join(CURRENT).join(FILE);
    let moved = p.0.join("moved");
    fs::rename(&live, &moved).unwrap();
    assert!(p.active().is_err());
    assert!(read(&p.0).is_err());
    fs::copy(&moved, &live).unwrap();
    assert!(p.active().is_err());
    assert!(read(&p.0).is_err());
}

#[test]
fn linked_files_are_not_candidates_for_cutover() {
    let p = Profile::new();
    drop(p.seed());
    fs::hard_link(p.legacy(), p.0.join("moved")).unwrap();
    assert!(p.active().is_err());
    assert!(read(&p.0).is_err());
    assert!(!p.0.join(CURRENT).exists());
}

#[test]
fn missing_whole_directory_never_reimports_previously_settled_work() {
    let p = Profile::new();
    let old = p.seed();
    old.0
        .execute_batch(
            "INSERT INTO jobs(operation,fingerprint,board,board_revision,kind,title,inputs,state)
        VALUES('old','x',1,1,'todo','old','[]','pending');",
        )
        .unwrap();
    drop(old);
    let mut db = p.active().unwrap();
    db.apply(
        Command::Decide {
            id: 1,
            accept: true,
        },
        |_, _, _, _| unreachable!(),
    )
    .unwrap();
    drop(db);
    let selected = p.0.join(CURRENT);
    let detached = p.0.join("detached");
    fs::rename(&selected, &detached).unwrap();
    assert!(read(&p.0).is_err());
    assert!(p.active().is_err());
    assert!(!selected.exists());
    fs::rename(detached, selected).unwrap();
    assert_eq!(status(&p.active().unwrap().0), "accepted");
}

#[test]
fn previous_cutover_is_resealed_before_the_first_writer() {
    let p = Profile::new();
    drop(p.seed());
    let identity = read(&p.0).unwrap().1;
    publish(&p.0, vec![]).unwrap();
    // Simulate a pre-receipt cutover or process death after publication.
    assert_eq!(read(&p.0).unwrap().1, identity);
    assert_eq!(receipt(&p.0).unwrap(), None);
    drop(p.active().unwrap());
    let saved = receipt(&p.0).unwrap().unwrap();
    assert_eq!(read(&p.0).unwrap().1, identity);
    seal(&p.0, &saved).unwrap();
    assert!(seal(&p.0, &"e".repeat(64)).is_err());
    assert_eq!(receipt(&p.0).unwrap(), Some(saved));
    fs::remove_file(p.legacy()).unwrap();
    drop(p.active().unwrap());
    assert_eq!(read(&p.0).unwrap().1, identity);
}

#[test]
fn a_different_valid_directory_or_a_truncated_receipt_fails_closed() {
    let a = Profile::new();
    let b = Profile::new();
    drop(a.active().unwrap());
    drop(b.active().unwrap());
    let original = a.0.join(CURRENT);
    let moved = a.0.join("detached");
    fs::rename(&original, &moved).unwrap();
    fs::rename(b.0.join(CURRENT), &original).unwrap();
    assert!(a.active().is_err());
    assert!(read(&a.0).is_err());
    fs::rename(&original, b.0.join(CURRENT)).unwrap();
    fs::rename(moved, &original).unwrap();
    fs::write(a.0.join(RECEIPT).join(IDENTITY), b"partial").unwrap();
    assert!(a.active().is_err());
    assert!(read(&a.0).is_err());
}
