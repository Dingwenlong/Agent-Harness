//! Rebuild the entire reviewed group, not a positive vote per artifact.
use super::*;

pub(super) fn group(db: &Connection, o: &str, s: &str, t: &str) -> Result<Value> {
    let (sid,event,attempt,evaluation,proof,facts,set):(String,String,i64,i64,String,String,String)=db.query_row(
        "SELECT a.session_id,a.event_id,a.acceptance_revision,a.evaluation_revision,a.evidence_digest,t.evidence_json,
           json_extract(f.payload_json,'$.candidate_set')
         FROM learning_accepted a JOIN tasks t USING(owner_id,space_id,task_id)
         JOIN feedback_events f USING(owner_id,space_id,event_id,task_id)
         WHERE a.owner_id=? AND a.space_id=? AND a.task_id=? AND a.root_id=a.task_id",
         [o,s,t],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?)))
         .optional().map_err(db_error)?.ok_or(STALE)?;
    let entry = lifecycle::detail(db, o, s, t)?;
    let group = entry["artifacts"].as_array().ok_or(DENIED)?;
    if entry["managed"] != 1
        || entry["invalidated"] == true
        || entry["session"] != sid
        || group.is_empty()
        || group
            .iter()
            .any(|a| a["usable"] != true || a["complete"] != true)
    {
        return Err(DENIED);
    }
    // The seal was captured before the review transitioned the group.
    let mut pending = group.clone();
    for item in &mut pending {
        item["status"] = json!("pending");
        item["decision"] = json!(0);
        item["usable"] = json!(false);
    }
    if digest(&pending) != set {
        return Err(DENIED);
    }
    let (draft, _, _) = lifecycle::current(db, o, s, t)?;
    outcomes::validate(db, o, &draft)?;
    let facts = serde_json::from_str(&facts).map_err(|_| DENIED)?;
    if outcomes::evidence_digest(o, s, t, attempt, &facts, &entry)?.0 != proof {
        return Err(STALE);
    }
    Ok(
        json!({"root":t,"session":sid,"event":event,"attempt":attempt,"evaluation":evaluation,
      "evidence":proof,"group":set,"count":group.len(),"learning":entry["routing"]["turn"]["learning"],
      "title":draft.goal.chars().take(80).collect::<String>()}),
    )
}

pub(super) fn preview(tx: &Transaction, d: &Domain) -> Result<Value> {
    let r = d.request;
    let (o, s, t) = (d.owner, d.space.as_str(), r.task.as_deref().ok_or(INVALID)?);
    let mut data = group(tx, o, s, t)?;
    if !data["learning"].is_null() {
        let source =
            authorized_detail(tx, o, s, data["session"].as_str().ok_or(DENIED)?)?.ok_or(STALE)?;
        if data["learning"] != digest(&source) {
            return Err(STALE);
        }
        let head = d.head(&source.0)?.ok_or(DENIED)?;
        if head["revision"] != source.1 || d.live(&head)?.is_none() {
            return Err(STALE);
        }
        data["dependency"] = json!({"target":source.0,"revision":source.1,"digest":head["result"]});
    }
    if r.session
        .as_ref()
        .is_some_and(|sid| data["session"] != *sid)
    {
        return Err(DENIED);
    }
    let delegated = assignment::reserved(tx, o, s, t)?;
    if delegated {
        let (draft, run, _) = lifecycle::current(tx, o, s, t)?;
        review::check(tx, o, &draft, &run, &lifecycle::detail(tx, o, s, t)?)?;
    }
    if let Some(bot) = &r.bot_id {
        if !delegated
            || !tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM assignment WHERE owner_id=?
          AND space_id=? AND task_id=? AND bot_id=? AND binding_rev=? AND version=?)",
                    params![
                        o,
                        s,
                        t,
                        bot,
                        d.binding["binding_rev"].as_i64(),
                        d.binding["version"].as_i64()
                    ],
                    |r| r.get::<_, bool>(0),
                )
                .map_err(db_error)?
        {
            return Err(DENIED);
        }
    }
    let (kind, subject, version) = if let Some(id) = &r.use_id {
        let (sub, version): (String, String) = tx
            .query_row(
                "SELECT ctsk9_sha256(json_array(m.kind,m.object_id)),
          json_array(m.method_version,m.digest) FROM method_use_eligible u JOIN assignment_method m
          USING(owner_id,space_id,assignment_id,ordinal) JOIN method_scope s
          ON (s.owner_id,s.space_id,s.kind,s.object_id,s.method_version,s.digest)
           = (m.owner_id,m.space_id,m.kind,m.object_id,m.method_version,m.digest)
          WHERE u.owner_id=? AND u.space_id=? AND u.task_id=? AND u.use_id=?
          AND u.action IN ('adopt','check') AND (s.bot_id IS NULL OR s.bot_id=?)",
                params![o, s, t, id, r.bot_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(db_error)?
            .ok_or(DENIED)?;
        ("method", sub, version)
    } else {
        (
            "task",
            digest(&("local.group.v1", o, s, t)),
            data["group"].as_str().ok_or(DENIED)?.to_owned(),
        )
    };
    let key = digest(&(o, s, t, kind, &subject, &version));
    let current = d.head(&key)?;
    let rev = current
        .as_ref()
        .and_then(|v| v["revision"].as_i64())
        .unwrap_or(0);
    data["kind"] = json!(kind);
    data["subject"] = json!(subject);
    data["version"] = json!(version);
    data["target"] = json!(key);
    data["expected"] = json!(rev);
    data["use_id"] = json!(r.use_id);
    Ok(data)
}

// All materialized restrictions are necessary. The immutable SQL graph
// cannot on its own establish the present readability of a source file.
pub(super) fn still_readable(d: &Domain, target: &str, rev: i64) -> Result<bool> {
    let mut q=d.db.prepare("WITH RECURSIVE dep(id,rev) AS (
      SELECT ?3,?4 UNION SELECT i.source,i.source_rev FROM learning_input i JOIN dep
        ON i.target=dep.id AND i.revision=dep.rev WHERE i.owner_id=?1 AND i.space_id=?2)
        SELECT root_id,evidence_digest FROM dep JOIN learning_credit c ON c.target=dep.id AND c.revision=dep.rev
        WHERE c.owner_id=?1 AND c.space_id=?2").map_err(db_error)?;
    let mut rows = q
        .query(params![d.owner, d.space, target, rev])
        .map_err(db_error)?;
    while let Some(row) = rows.next().map_err(db_error)? {
        let task: String = row.get(0).map_err(db_error)?;
        let proof: String = row.get(1).map_err(db_error)?;
        match group(d.db, d.owner, &d.space, &task) {
            Ok(g) if g["evidence"] == proof => {
                if assignment::reserved(d.db, d.owner, &d.space, &task)? {
                    let (draft, run, _) = lifecycle::current(d.db, d.owner, &d.space, &task)?;
                    let detail = lifecycle::detail(d.db, d.owner, &d.space, &task)?;
                    match review::check(d.db, d.owner, &draft, &run, &detail) {
                        Ok(()) => (),
                        Err(UNAVAILABLE) => return Err(UNAVAILABLE),
                        Err(_) => return Ok(false),
                    }
                }
            }
            Err(UNAVAILABLE) => return Err(UNAVAILABLE),
            _ => return Ok(false),
        }
    }
    Ok(true)
}

pub(super) fn credit(d: &Domain, decision: &Value, rev: i64) -> Result<()> {
    let (db, o, s) = (d.db, d.owner, d.space.as_str());
    let p = &decision["proof"];
    let field = |k: &str| p[k].as_str().ok_or(DENIED);
    let root = field("root")?;
    let kind = field("kind")?;
    let subject = field("subject")?;
    let version = field("version")?;
    let object = digest(&(kind, subject, version));
    let independent = digest(&(o, s, root));
    let candidate = digest(&("learning.subject.v1", &object, &independent));
    let event = field("event")?;
    db.execute(
        "INSERT INTO evidence_candidates(owner_id,space_id,candidate_id,source_event_id,
        target_ref,signal,independence_key,evidence_json,privacy_mode,scope_json)
        SELECT owner_id,space_id,?,?,?,'learning.subject.v1',?,?,'local_only',scope_json FROM tasks
        WHERE owner_id=? AND space_id=? AND task_id=?
        ON CONFLICT(owner_id,space_id,target_ref,signal,independence_key) DO NOTHING",
        params![
            candidate,
            event,
            object,
            independent,
            json!({"root":root,"proof":p["evidence"]}).to_string(),
            o,
            s,
            root
        ],
    )
    .map_err(db_error)?;
    db.execute("INSERT INTO learning_credit(owner_id,space_id,root_id,task_id,kind,subject,version,rev,
        decision,target,revision,event_id,acceptance_revision,evaluation_revision,evidence_digest,candidate,use_id)
        VALUES(?1,?2,?3,?3,?4,?5,?6,(SELECT coalesce(max(rev),0)+1 FROM learning_credit
        WHERE owner_id=?1 AND space_id=?2 AND target=?7),'grant',?7,?8,?9,?10,?11,?12,?13,?14)",
        params![o,s,root,kind,subject,version,field("target")?,rev,event,p["attempt"].as_i64(),
            p["evaluation"].as_i64(),field("evidence")?,candidate,d.request.use_id]).map_err(db_error)?;
    Ok(())
}
