//! Both kinds of model reservations participate in one owner-wide lane.
//! Callers hold the ledger's IMMEDIATE transaction throughout admission.
use super::*;

const BUSY: &str = "ERR_PLAN_BUSY";

#[derive(Debug, PartialEq)]
enum Active {
    Formal(String, String),
    Trial(String, String),
}

fn active(db: &Connection, owner: &str) -> Result<Option<Active>> {
    let mut sql = String::from(
        "SELECT space_id,task_id,0 FROM personal_inference WHERE owner_id=?1 AND status='running'",
    );
    if member_ledger(db)? {
        sql.push_str(" UNION ALL SELECT space_id,request_id,1 FROM bot_trial_call WHERE owner_id=?1 AND status='running'");
    }
    sql.push_str(" LIMIT 2");
    let mut stmt = db.prepare(&sql).map_err(storage)?;
    let mut rows = stmt
        .query_map([owner], |r| {
            Ok(if r.get::<_, bool>(2)? {
                Active::Trial(r.get(0)?, r.get(1)?)
            } else {
                Active::Formal(r.get(0)?, r.get(1)?)
            })
        })
        .map_err(storage)?;
    let first = rows.next().transpose().map_err(storage)?;
    if rows.next().is_some() {
        return Err(UNAVAILABLE);
    }
    Ok(first)
}

pub(super) fn admit(db: &Connection, owner: &str, id: &str) -> Result<()> {
    if member_ledger(db)?
        && db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM personal_inference WHERE owner_id=?1 AND task_id=?2
        UNION ALL SELECT 1 FROM bot_trial_call WHERE owner_id=?1 AND request_id=?2)",
                [owner, id],
                |r| r.get::<_, bool>(0),
            )
            .map_err(storage)?
    {
        return Err(CONFLICT);
    }
    if active(db, owner)?.is_some() {
        return Err(BUSY);
    }
    Ok(())
}

pub(super) fn constraint(e: rusqlite::Error) -> &'static str {
    if let rusqlite::Error::SqliteFailure(code, Some(message)) = e {
        if code.code == rusqlite::ErrorCode::ConstraintViolation {
            match message.as_str() {
                "bot_request_conflict"|"UNIQUE constraint failed: personal_inference.owner_id, personal_inference.space_id, personal_inference.task_id"
                |"UNIQUE constraint failed: bot_trial_call.owner_id, bot_trial_call.request_id"=>return CONFLICT,
                "bot_owner_busy"|"UNIQUE constraint failed: personal_inference.owner_id"|"UNIQUE constraint failed: bot_trial_call.owner_id"=>return BUSY,
                _=>{}
            }
        }
    }
    UNAVAILABLE
}

pub(in crate::personal) fn unsettled(db: &Connection, owner: &str) -> Result<bool> {
    // Retain the old check for imported inferences as well as the home owner.
    if member_ledger(db)? {
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM personal_inference WHERE status='running')
               OR EXISTS(SELECT 1 FROM bot_trial_call WHERE owner_id=?1 AND status='running')",
            [owner],
            |r| r.get(0),
        )
    } else {
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM personal_inference WHERE status='running')",
            [],
            |r| r.get(0),
        )
    }
    .map_err(storage)
}

pub(super) fn recover(db: &Connection, owner: &str, space: &str) -> Result<Option<String>> {
    match active(db, owner)? {
        Some(Active::Formal(s, id)) if s == space => Ok(Some(id)),
        _ => Ok(None),
    }
}

// Only the exclusive executor may recover the owner's lane. A trial has
// no session. Require the exact frozen operation and never send or publish.
pub(in crate::personal) fn recover_trial(db: &mut Connection, owner: &str) -> Result<()> {
    if !member_ledger(db)? {
        return Ok(());
    }
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(storage)?;
    let Some(Active::Trial(space, id)) = active(&tx, owner)? else {
        return Ok(());
    };
    let (trial,reservation,request,route):(String,String,String,String)=tx.query_row(
        "SELECT c.trial_id,c.reservation_ref,c.request_digest,c.route_digest FROM bot_trial_call c
        JOIN bot_trial t USING(owner_id,space_id,trial_id) JOIN bot_operation o ON o.op_ref=t.op_ref
        WHERE c.owner_id=? AND c.space_id=? AND c.request_id=? AND c.status='running'
          AND c.owner_id=(SELECT owner_id FROM personal_home WHERE singleton=1)
          AND t.channel='model' AND o.action='bot.trial' AND o.owner_id=c.owner_id AND o.space_id=c.space_id
          AND o.bot_id=t.bot_id AND o.target_id=c.trial_id AND c.reservation_ref<>''
          AND c.started_ms>=o.accepted_ms AND c.started_ms<t.expires_ms
          AND NOT EXISTS(SELECT 1 FROM personal_inference i WHERE i.owner_id=c.owner_id AND i.task_id=c.request_id)
          AND c.route_digest=ctsk9_sha256(json_extract(t.config_json,'$.route'))",
        [owner,&space,&id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).map_err(storage)?;
    let receipt = digest(&(
        "bot.trial.interrupted",
        owner,
        &space,
        &id,
        &trial,
        &reservation,
        request,
        route,
    ));
    if tx.execute(
        "UPDATE bot_trial_call SET status='interrupted',receipt_digest=?,
         finished_ms=max(started_ms,?),usage_json='{}' WHERE owner_id=? AND space_id=? AND request_id=?
         AND trial_id=? AND reservation_ref=? AND status='running'",
        params![receipt, super::super::now()?, owner, space, id, trial, reservation],
    ).map_err(storage)? != 1 {
        return Err(UNAVAILABLE);
    }
    tx.commit().map_err(storage)?;
    agent_storage::local_tasks::store::events::notify();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_lane_distinguishes_cross_project_collisions_and_ambiguous_state() {
        for v in [10, 11] {
            check_lane(v);
        }
    }

    fn check_lane(v: i64) {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "PRAGMA application_id=0x4354534b; PRAGMA user_version=9;
            CREATE TABLE personal_inference(owner_id,space_id,task_id,status);
            INSERT INTO personal_inference VALUES('a','x','old','running');",
        )
        .unwrap();
        assert_eq!(admit(&db, "a", "new"), Err(BUSY));
        assert_eq!(unsettled(&db, "a"), Ok(true));
        assert_eq!(recover_trial(&mut db, "a"), Ok(()));
        assert_eq!(recover(&db, "a", "y"), Ok(None));
        assert_eq!(recover(&db, "a", "x"), Ok(Some("old".to_owned())));
        db.pragma_update(None, "user_version", v).unwrap();
        db.execute_batch(
            "CREATE TABLE bot_trial_call(owner_id,space_id,request_id,status);
            UPDATE personal_inference SET status='completed';
            INSERT INTO bot_trial_call VALUES('a','y','trial','running');",
        )
        .unwrap();
        assert_eq!(admit(&db, "a", "old"), Err(CONFLICT));
        assert_eq!(admit(&db, "a", "trial"), Err(CONFLICT));
        assert_eq!(admit(&db, "a", "new"), Err(BUSY));
        assert_eq!(admit(&db, "b", "new"), Ok(()));
        assert_eq!(recover(&db, "a", "x"), Ok(None));
        assert_eq!(recover(&db, "a", "y"), Ok(None));
        assert_eq!(recover_trial(&mut db, "a"), Err(UNAVAILABLE));
        db.execute_batch("UPDATE personal_inference SET status='running'")
            .unwrap();
        assert_eq!(admit(&db, "a", "new"), Err(UNAVAILABLE));
        assert_eq!(recover_trial(&mut db, "a"), Err(UNAVAILABLE));
    }

    #[test]
    fn incompatible_physical_store_cannot_bypass_the_member_lane() {
        let db = Connection::open_in_memory().unwrap();
        for (app, v) in [
            (0x4354534b, 12),
            (1129599041, 10),
            (1129599041, 11),
            (0x4354534b, 4),
        ] {
            db.pragma_update(None, "application_id", app).unwrap();
            db.pragma_update(None, "user_version", v).unwrap();
            assert!(member_ledger(&db).is_err());
        }
        for v in [4, 5] {
            db.pragma_update(None, "application_id", 1129599041)
                .unwrap();
            db.pragma_update(None, "user_version", v).unwrap();
            assert_eq!(member_ledger(&db), Ok(false));
        }
    }

    #[test]
    fn trial_recovery_uses_the_home_owner_and_original_project_without_a_session() {
        for v in [10, 11] {
            check_trial_recovery(v);
        }
    }

    fn check_trial_recovery(v: i64) {
        let mut db = Connection::open_in_memory().unwrap();
        db.create_scalar_function(
            "ctsk9_sha256",
            1,
            rusqlite::functions::FunctionFlags::SQLITE_UTF8,
            |ctx| Ok(agent_proto::sha256(ctx.get::<String>(0)?.as_bytes())),
        )
        .unwrap();
        db.pragma_update(None, "user_version", v).unwrap();
        db.execute_batch(r#"PRAGMA application_id=0x4354534b;
            CREATE TABLE personal_home(singleton,owner_id,space_id);
            INSERT INTO personal_home VALUES(1,'owner','home');
            CREATE TABLE personal_inference(owner_id,space_id,task_id,status);
            CREATE TABLE bot_operation(op_ref,owner_id,space_id,bot_id,action,target_id,accepted_ms);
            INSERT INTO bot_operation VALUES('op','owner','other','bot','bot.trial','trial',10);
            CREATE TABLE bot_trial(owner_id,space_id,trial_id,op_ref,channel,bot_id,expires_ms,config_json);
            INSERT INTO bot_trial VALUES('owner','other','trial','op','model','bot',30,'{"route":{"channel":"model"}}');
            CREATE TABLE bot_trial_call(owner_id,space_id,trial_id,request_id,status,reservation_ref,
                request_digest,route_digest,started_ms,receipt_digest,finished_ms,usage_json);
            INSERT INTO bot_trial_call VALUES('owner','other','trial','req','running','ref','digest',
                ctsk9_sha256('{"channel":"model"}'),20,NULL,NULL,NULL);"#).unwrap();
        assert_eq!(unsettled(&db, "owner"), Ok(true));
        assert_eq!(unsettled(&db, "unrelated"), Ok(false));
        recover_trial(&mut db, "unrelated").unwrap();
        assert_eq!(admit(&db, "owner", "next"), Err(BUSY));
        db.execute("UPDATE bot_operation SET target_id='other'", [])
            .unwrap();
        assert_eq!(recover_trial(&mut db, "owner"), Err(UNAVAILABLE));
        assert_eq!(unsettled(&db, "owner"), Ok(true));
        db.execute("UPDATE bot_operation SET target_id='trial'", [])
            .unwrap();
        recover_trial(&mut db, "owner").unwrap();
        assert_eq!(unsettled(&db, "owner"), Ok(false));
        let receipt =
            |db: &Connection| {
                db.query_row(
            "SELECT receipt_digest,finished_ms FROM bot_trial_call WHERE status='interrupted'
             AND usage_json='{}' AND length(receipt_digest)=64 AND finished_ms>=started_ms
             AND NOT EXISTS(SELECT 1 FROM personal_inference)",
            [], |r| Ok((r.get::<_, String>(0)?,r.get::<_, i64>(1)?))).unwrap()
            };
        let original = receipt(&db);
        recover_trial(&mut db, "owner").unwrap();
        assert_eq!(receipt(&db), original);
        assert_eq!(admit(&db, "owner", "req"), Err(CONFLICT));
        assert_eq!(admit(&db, "owner", "next"), Ok(()));
    }

    #[test]
    fn only_known_constraint_names_classify() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE t(id); CREATE TRIGGER deny BEFORE INSERT ON t BEGIN
            SELECT RAISE(ABORT,'bot_owner_busy') WHERE NEW.id=1;
            SELECT RAISE(ABORT,'bot_request_conflict') WHERE NEW.id=2;
            SELECT RAISE(ABORT,'other'); END;",
        )
        .unwrap();
        for (id, expected) in [(1, BUSY), (2, CONFLICT), (3, UNAVAILABLE)] {
            assert_eq!(
                constraint(db.execute("INSERT INTO t VALUES(?)", [id]).unwrap_err()),
                expected
            );
        }
    }
}
