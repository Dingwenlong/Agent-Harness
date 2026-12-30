use super::*;

#[test]
fn workflow_rechecks_recall_after_recording_before_commit() {
    let (_profile, mut db, c, _, live) = fixture();
    let first = local(&mut db, 11, false);
    let second = local(&mut db, 12, false);
    submit(&mut db, &c, proposal(&first, "failure"));
    for (request, before, after) in [
        (proposal(&second, "failure"), "active", "downranked"),
        (withdraw(&second), "downranked", "active"),
    ] {
        let pending = prepare(&db, &c, &request).unwrap();
        let key = pending.key.clone();
        let hash = pending.request_digest.clone();
        assert_eq!(pending.disclosure["proof"]["before"], before);
        assert_eq!(pending.disclosure["proof"]["after"], after);
        let stamp = now(&db);
        // Invalidate the negotiated document gate only at the final fence,
        // after both the quality change and the receipt have been staged.
        let result = db.commit_learning_if_current(&c, pending, &nonce().unwrap(), stamp, || {
            live.store(false, Ordering::Release);
            true
        });
        assert!(!live.load(Ordering::Acquire));
        assert_eq!(result, Err(DENIED));
        live.store(true, Ordering::Release);
        assert_eq!(
            db.learning_receipt(&c, request["action"].as_str().unwrap(), &key, &hash),
            Ok(Value::Null)
        );
        assert_eq!(list(&db, &c)[0]["state"], before);
        submit(&mut db, &c, request);
        assert_eq!(list(&db, &c)[0]["state"], after);
    }
}
