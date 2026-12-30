use super::*;
use std::sync::{atomic::Ordering, Barrier};

fn fixture() -> (ExecutionAuthority, RunKey) {
    let a = ExecutionAuthority::desktop("workspace", "owner").unwrap();
    let k = a
        .key("owner", "space", "root", "task", "1:execution")
        .session("session");
    (a, k)
}
fn grant() -> Background {
    Background {
        session: "session".into(),
        id: "task".into(),
        approval: "confirmed-approval".into(),
        remaining: 6,
        expires_at_ms: wall() + 600_000,
    }
}

#[test]
fn center_presence_during_commit_keeps_writers_fenced_and_expires_leases() {
    use std::sync::mpsc::channel;
    use std::time::Duration;
    let (a, k) = fixture();
    a.acquire(&k, 1, 1, None, || Ok(())).unwrap();
    let (entered, ready) = channel();
    let (release, finish) = channel();
    std::thread::scope(|s| {
        let authority = &a;
        let write = s.spawn(move || {
            authority.commit_if_current(|| {
                entered.send(()).unwrap();
                finish.recv_timeout(Duration::from_secs(5)).unwrap();
                Ok(())
            })
        });
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        // Fail explicitly on exclusive observation, without hanging CI.
        assert!(a.host.state.try_read().is_ok());
        assert!(a.host.state.try_write().is_err());
        assert!(a.host.committing.try_lock().is_err());
        assert_eq!(a.check(), Ok(()));
        assert!(a.presence().unwrap().live.contains(&k.run_ref));
        a.host.offset.fetch_add(TTL + 1, Ordering::Relaxed);
        assert!(!a.presence().unwrap().live.contains(&k.run_ref));
        release.send(()).unwrap();
        write.join().unwrap().unwrap();
    });
    a.disconnect();
    assert_eq!(a.commit_if_current(|| panic!()), Err(RELEASED));
}

#[test]
fn closing_one_document_fences_unsent_work_before_and_after_proof_delivery() {
    let (a, k) = fixture();
    let new = || a.document(Arc::new(AtomicBool::new(true)));
    let doc = new();
    let other = new();
    let l = doc.acquire(&k, 1, 1, None, || Ok(())).unwrap();
    let local = a.key("owner", "space", "local", "task", "original");
    a.acquire(&local, 1, 1, None, || Ok(())).unwrap();
    a.renew(&k.run_ref, l.control_epoch, &l.renewal_proof)
        .unwrap();
    assert!(other.authorize(&k, || panic!()).is_err());
    assert!(a.authorize(&k, || panic!()).is_err());
    doc.close_document();
    assert!(doc.authorize(&k, || panic!()).is_err());
    assert!(a
        .renew(&k.run_ref, l.control_epoch, &l.renewal_proof)
        .is_err());
    let late = a.key("owner", "space", "late", "task", "late");
    assert!(doc.acquire(&late, 1, 1, None, || panic!()).is_err());
    a.authorize(&local, || Ok(())).unwrap();
    other
        .acquire(&late, 1, 1, Some(grant()), || Ok(()))
        .unwrap();
    other.close_document();
    other.charge(&late, || Ok(())).unwrap();
}

#[test]
fn leases_bind_the_original_actor_run_epoch_and_confirmation() {
    let (a, k) = fixture();
    let observer = a.reconnect().unwrap();
    assert!(a.acquire(&k, 1, 1, None, || Err("rollback")).is_err());
    assert_eq!(a.inspect(&k), Ok((0, false)));
    let l = a.acquire(&k, 2, 3, None, || Ok(())).unwrap();
    assert!(observer.lease(&k).is_none());
    assert!(observer.renew(&k.run_ref, 1, &l.renewal_proof).is_err());
    assert!(observer.authorize(&k, || panic!()).is_err());
    assert!(a.renew(&k.run_ref, l.control_epoch, "fake").is_err());
    assert!(a
        .claim(&k, Some((l.control_epoch, 1, 3)), false, || panic!())
        .is_err());
    assert!(a
        .authorize(&k.clone().session("other"), || panic!())
        .is_err());
    assert!(a.takeover(&k, 1, 2, 3, || panic!()).is_err());
    a.host.offset.fetch_add(20_000, Ordering::Relaxed);
    a.renew(&k.run_ref, l.control_epoch, &l.renewal_proof)
        .unwrap();
    a.host.offset.fetch_add(20_000, Ordering::Relaxed);
    a.claim(&k, Some((1, 2, 3)), false, || Ok(())).unwrap();
    a.host.offset.fetch_add(10_000, Ordering::Relaxed);
    assert_eq!(a.renew(&k.run_ref, 1, &l.renewal_proof), Err(RELEASED));
    assert_eq!(observer.inspect(&k), Ok((2, false)));
    let next = observer.takeover(&k, 2, 2, 3, || Ok(())).unwrap();
    assert_ne!(next.renewal_proof, l.renewal_proof);
    a.release(&k.run_ref, 1).unwrap();
    assert!(a.authorize(&k, || panic!()).is_err());
    observer.authorize(&k, || Ok(())).unwrap();
    observer.release(&k.run_ref, next.control_epoch).unwrap();
    observer.release(&k.run_ref, next.control_epoch).unwrap();
    assert!(observer.authorize(&k, || panic!()).is_err());
}

#[test]
fn explicit_background_has_its_own_limit_expiration_and_revocation() {
    for outcome in ["budget", "deadline", "revoke"] {
        let (a, k) = fixture();
        let watcher = a.reconnect().unwrap();
        assert!(a
            .acquire(
                &k,
                1,
                1,
                Some(Background {
                    remaining: 7,
                    ..grant()
                }),
                || panic!()
            )
            .is_err());
        a.acquire(&k, 1, 1, Some(grant()), || Ok(())).unwrap();
        a.disconnect();
        assert!(a.check().is_err());
        assert_eq!(watcher.background().unwrap()["id"], "task");
        assert!(watcher.authorize(&k, || panic!()).is_err());
        assert!(a.claim(&k, Some((1, 1, 1)), false, || panic!()).is_err());
        assert_eq!(a.charge(&k, || Err("rollback")), Err("rollback"));
        match outcome {
            "budget" => {
                for _ in 0..6 {
                    a.charge(&k, || Ok(())).unwrap();
                }
                a.authorize(&k, || Ok(())).unwrap();
            }
            "deadline" => {
                a.host.offset.fetch_add(600_000, Ordering::Relaxed);
            }
            _ => {
                a.revoke(a.registration(), 1).unwrap();
                assert!(watcher.reconnect().is_err());
            }
        }
        assert_eq!(a.charge(&k, || panic!()), Err(RELEASED));
    }
}

#[test]
fn two_confirmed_takeovers_at_one_epoch_have_only_one_winner() {
    let (a, k) = fixture();
    a.acquire(&k, 1, 1, None, || Ok(())).unwrap();
    a.disconnect();
    let barrier = Arc::new(Barrier::new(2));
    let jobs = [a.reconnect().unwrap(), a.reconnect().unwrap()].map(|peer| {
        let b = barrier.clone();
        let k = k.clone();
        std::thread::spawn(move || {
            b.wait();
            peer.takeover(&k, 2, 1, 1, || Ok(())).is_ok()
        })
    });
    assert_eq!(
        jobs.into_iter()
            .map(|j| j.join().unwrap() as usize)
            .sum::<usize>(),
        1
    );
}

#[test]
fn disconnect_before_commit_rolls_back_and_claim_first_only_settles_once() {
    use rusqlite::Connection;
    for claim_first in [false, true] {
        let (a, k) = fixture();
        a.acquire(&k, 1, 1, None, || Ok(())).unwrap();
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE units(id INTEGER PRIMARY KEY,claimed INTEGER,settled INTEGER);INSERT INTO units VALUES(1,0,0);").unwrap();
        let tx = db.unchecked_transaction().unwrap();
        tx.execute("UPDATE units SET claimed=1", []).unwrap();
        let peer = a.clone();
        let b = Arc::new(Barrier::new(2));
        let ready = b.clone();
        let job = std::thread::spawn(move || {
            ready.wait();
            peer.disconnect()
        });
        let commit = || tx.commit().map_err(|_| "db");
        if claim_first {
            a.authorize(&k, || {
                b.wait();
                commit()
            })
            .unwrap();
            job.join().unwrap();
        } else {
            b.wait();
            job.join().unwrap();
            assert_eq!(a.authorize(&k, commit), Err(RELEASED));
        }
        let settle = || {
            db.execute(
                "UPDATE units SET settled=1 WHERE id=1 AND claimed=1 AND settled=0",
                [],
            )
            .unwrap()
        };
        assert_eq!(settle(), claim_first as usize);
        assert_eq!(settle(), 0);
        assert_eq!(a.authorize(&k, || panic!()), Err(RELEASED));
    }
}
