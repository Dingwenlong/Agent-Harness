//! Real, unmodified Electron mains reopen one synthetic CTSK 11 between a
//! test-only personal issuer's claim and its late settlement. No provider I/O.
use super::*;
use crate::runtime::{
    root::{with_directory_root, Ledger, Root},
    BUSY,
};
use agent_storage::local_tasks::store::cloud;
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const ACTION: &str = "assignment.request";

struct Outstanding {
    issuer: Example,
    member: Member,
    task: String,
    hash: String,
    receipt: Value,
}

fn exclusive<T>(root: &Root, f: impl FnOnce(&mut Ledger, &mut Connection) -> T) -> T {
    let until = Instant::now() + Duration::from_secs(10);
    let _lock = loop {
        match root.lock() {
            Ok(lock) => break lock,
            Err(BUSY) if Instant::now() < until => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => panic!("pair lock: {e}"),
        }
    };
    let mut ledger = Ledger::open(root).unwrap();
    assert_eq!(ledger.store.as_ref().unwrap().schema_version(), Ok(11));
    let path = root.path.join("project-tasks/tasks.sqlite3");
    let mut db = cloud::connection(&path, &ledger.owner).unwrap();
    let result = f(&mut ledger, &mut db);
    assert_eq!(count(&db, "pragma_foreign_key_check"), 0);
    result
}

fn claim(root: &Root) -> Outstanding {
    exclusive(root, |ledger, db| {
        let path = root.path.join("project-tasks/tasks.sqlite3");
        let (_pin, file) = crate::personal::vault::project_file(&path).unwrap();
        let owner = ledger.owner.clone();
        let init = id().unwrap();
        cloud::Binding {
            owner: &owner,
            profile: &id().unwrap(),
            init: &init,
            file: &file,
            old: None,
        }
        .migrate(db, None)
        .unwrap();
        let (space, sid) = cloud::target(db, &owner, None, None).unwrap();
        let permit = cloud::permit(db, &owner, &space, &sid).unwrap();
        cloud::grant(db, &owner, &space, &sid, &permit).unwrap();
        let scope = Scope {
            project: Some((space, sid)),
            owner,
            init,
            config: 3,
        };
        let store = ledger.store.as_mut().unwrap();
        let issuer = activate(
            true,
            &[],
            store,
            db,
            scope,
            ledger.authority.clone(),
            permit,
        );
        let p = issuer.prepare(db, ID).unwrap();
        let (_, _, member) = issuer.dispatch(db, &p).unwrap().unwrap();
        let task = p.task().to_owned();
        issuer
            .run(&task)
            .member(&member)
            .claim(
                db,
                1,
                &digest(&"attempt"),
                &issuer.route,
                ("USD", 5),
                timestamp(),
            )
            .unwrap();
        let hash: String = db
            .query_row(
                "SELECT request_digest FROM bot_operation WHERE action=?1 AND op_key=?2",
                [ACTION, ID],
                |r| r.get(0),
            )
            .unwrap();
        let receipt = store.bot_receipt(&issuer.ctx, ACTION, ID, &hash).unwrap();
        assert_eq!(receipt["status"], "accepted");
        issuer.authority.disconnect();
        Outstanding {
            issuer,
            member,
            task,
            hash,
            receipt,
        }
    })
}

impl Outstanding {
    fn check(&self, ledger: &Ledger, db: &Connection) {
        let e = &self.issuer;
        let store = ledger.store.as_ref().unwrap();
        let ctx = store.bot_caller(e.ctx.space.clone(), false).unwrap();
        assert_eq!(
            store.bot_receipt(&ctx, ACTION, ID, &self.hash).unwrap(),
            self.receipt
        );
        assert!(store
            .bot_receipt(&ctx, ACTION, ID, &digest(&"wrong"))
            .is_err());
        assert!(model_assignment::prepare(
            db,
            &e.scope.owner,
            &ctx,
            &ledger.authority,
            SECOND,
            &e.body,
            &e.route,
            &e.label,
            e.cap(),
            timestamp()
        )
        .is_err());
        for table in [
            "assignment",
            "assignment_claim",
            "assignment_attempt",
            "bot_operation WHERE action='assignment.request'",
            "api_rounds",
        ] {
            assert_eq!(count(db, table), 1, "{table}");
        }
    }

    fn settle(&self, root: &Root) {
        exclusive(root, |ledger, db| {
            self.check(ledger, db);
            assert_eq!(count(db, "api_rounds WHERE state='claimed'"), 1);
            assert_eq!(
                count(
                    db,
                    "personal_inference WHERE status='running' AND answer IS NULL"
                ),
                1
            );
            let e = &self.issuer;
            assert_eq!(
                db.execute("DELETE FROM model_access WHERE permit=?", [&e.permit])
                    .unwrap(),
                1
            );
            let run = e.run(&self.task);
            let call = run.member(&self.member);
            assert!(call.check(db, timestamp()).is_err());
            call.returned(
                db,
                1,
                "answer",
                &json!({"input":4,"output":1,"total":5,"currency":"USD","cost_micros":2}),
            )
            .unwrap();
            assert!(!e.finish(db, &self.task, &self.member).unwrap());
            assert!(e.finish(db, &self.task, &self.member).is_err());
        });
    }

    fn verify(&self, root: &Root) {
        exclusive(root, |ledger, db| {
            self.check(ledger, db);
            assert_eq!(count(db,"personal_inference WHERE status='failed' AND answer IS NULL AND error_code='ERR_POLICY_CHANGED'"),1);
            assert_eq!(count(db,"api_rounds WHERE state='answer' AND json_extract(usage,'$.total')=5 AND json_extract(usage,'$.cost_micros')=2 AND json_extract(usage,'$.currency')='USD'"),1);
            assert_eq!(count(db,"tasks WHERE json_extract(budget_json,'$.attempts.'||task_id||'.usage.total')=5"),1);
        });
    }
}

#[test]
#[ignore = "requires a paired debug isolation daemon, Node and Electron"]
fn isolated_desktop_member_pair() {
    let daemon = std::env::var_os("CENTAURUS_TEST_DAEMON").expect("set CENTAURUS_TEST_DAEMON");
    assert!(Path::new(&daemon).is_absolute() && Path::new(&daemon).is_file());
    with_directory_root(|root| {
        let pending = claim(root);
        let mut child = Command::new("node")
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop"))
            .args(["test/learningPair.mjs", "--isolated"])
            .arg(daemon)
            .arg("--member-pair")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let e = &pending.issuer;
            let info = json!({
                "profile":root.path.file_name().unwrap().to_str().unwrap(),
                "client":{"client_id":e.authority.client_id(),"registration_ref":e.authority.registration()},
                "workspace":agent_proto::digest(&("bot-workspace-v1",e.authority.workspace(),&e.scope.owner)),
                "op_key":ID,"request_digest":pending.hash,"space":e.ctx.space,
                "subject":e.body["bot_id"]
            });
            writeln!(input, "{info}").unwrap();
            let mut phase = 0;
            for line in output.lines() {
                let line = line.unwrap();
                println!("{line}");
                match line.as_str() {
                    "B3-MEMBER-PENDING" => {
                        assert_eq!(phase, 0);
                        pending.settle(root);
                        writeln!(input, "settled").unwrap();
                        phase = 1;
                    }
                    "B3-MEMBER-SETTLED" => {
                        assert_eq!(phase, 1);
                        phase = 2;
                    }
                    _ => {}
                }
            }
            phase
        }));
        drop(input);
        let result = child.wait().unwrap();
        let phase = run.unwrap_or_else(|e| std::panic::resume_unwind(e));
        assert!(result.success());
        assert_eq!(phase, 2);
        pending.verify(root);
        println!("Original issuer only: 1 claim, 1 late receipt, 5 synthetic tokens, 2 USD micros, no published answer.");
    });
}
