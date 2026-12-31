//! Resolve only artifact keys required by a pin or an inherited source.
//! All statements share the caller's snapshot. Never retain producer bytes.
use super::*;
use std::collections::{BTreeSet, HashMap};

type Key = (String, String, i64);
type Saved = HashMap<(String, String), plans::Saved>;
type Map = HashMap<Key, Value>;

const EXTRA:&str=",d.space_id,d.deliverable_id,d.version,
       (SELECT m.body_json FROM messages m WHERE m.owner_id=d.owner_id AND m.space_id=d.space_id
         AND m.session_id=t.session_id AND m.turn_id=t.task_id AND m.message_id=r.input_ref
         AND m.role='human' AND m.scope_json=d.scope_json AND m.privacy_mode='local_only'
         AND m.revision=1 AND m.deleted_at_ms IS NULL),
       (SELECT m.body_json FROM messages m WHERE m.owner_id=d.owner_id AND m.space_id=d.space_id
         AND m.session_id=t.session_id AND m.turn_id=t.task_id AND m.message_id=d.resource_ref
         AND m.role='assistant' AND m.scope_json=d.scope_json AND m.privacy_mode='local_only'
         AND m.revision=1 AND m.deleted_at_ms IS NULL),
       EXISTS(SELECT 1 FROM feedback_events f WHERE f.owner_id=d.owner_id AND f.space_id=d.space_id
         AND f.task_id=d.task_id AND f.event_type='task.review'
         AND json_extract(f.payload_json,'$.acceptance_revision')=coalesce(a.attempt,d.version)
         AND json_extract(f.payload_json,'$.outcome')='accepted'
         AND json_extract(f.payload_json,'$.evidence_digest')=json_extract(t.evaluation_json,'$.evidence_digest')
         AND f.privacy_mode='local_only' AND f.scope_json=d.scope_json)";
const NEEDED: &str = "d.owner_id=?1 AND (d.space_id,d.deliverable_id,d.version) IN
    (SELECT value->>0,value->>1,value->>2 FROM json_each(?2))";

pub(in crate::local_tasks::store) fn read(
    db: &Connection,
    owner: &str,
    keys: &BTreeSet<Key>,
    plans: &Saved,
    knowledge: &context::knowledge::Visibility,
) -> Result<Map> {
    let mut result = Map::new();
    if keys.is_empty() {
        return Ok(result);
    }
    let mut q = db
        .prepare(&snapshot_sql(EXTRA, NEEDED, cloud::version(db)? == 11))
        .map_err(db_error)?;
    let mut rows = q
        .query(params![owner, json!(keys).to_string()])
        .map_err(db_error)?;
    let mut old = HashMap::new();
    while let Some(r) = rows.next().map_err(db_error)? {
        let row = parse(&r.get::<_, String>(0).map_err(db_error)?)?;
        let space: String = r.get(1).map_err(db_error)?;
        let artifact: String = r.get(2).map_err(db_error)?;
        let version: i64 = r.get(3).map_err(db_error)?;
        if !valid_id(&space) || !hex(&artifact, 64) || version < 1 {
            continue;
        }
        if row["run"].is_null() {
            if version == 1 && row["ref"] == artifact {
                old.insert((space, field(&row, "task")?.to_owned()), (artifact, row));
            }
        } else if let (Some(input), Some(body)) = (
            r.get::<_, Option<String>>(4).map_err(db_error)?,
            r.get::<_, Option<String>>(5).map_err(db_error)?,
        ) {
            let accepted = r.get::<_, bool>(6).map_err(db_error)?;
            if let Ok(v) = verify_run(
                db,
                owner,
                &space,
                &artifact,
                version,
                &row,
                &input,
                &body,
                |task| knowledge.check(&space, task),
                |_| Ok(accepted),
            ) {
                result.insert((space, artifact, version), metadata(v));
            }
        }
    }
    if !old.is_empty() {
        let mut q = db.prepare(LEGACY).map_err(db_error)?;
        let mut rows = q
            .query(params![
                owner,
                json!(old.keys().collect::<Vec<_>>()).to_string()
            ])
            .map_err(db_error)?;
        while let Some(r) = rows.next().map_err(db_error)? {
            let space: String = r.get(9).map_err(db_error)?;
            let id: String = r.get(10).map_err(db_error)?;
            let key = (space, id);
            let Some((artifact, row)) = old.get(&key) else {
                continue;
            };
            if let Ok(value) = legacy(r, owner, &key, plans.get(&key), artifact, row) {
                result.insert((key.0, artifact.clone(), 1), value);
            }
        }
    }
    Ok(result)
}

const LEGACY: &str = "WITH requested(space_id,task_id) AS MATERIALIZED (
    SELECT json_extract(value,'$[0]'),json_extract(value,'$[1]') FROM json_each(?2)
), entries AS (
    SELECT summary,draft,candidate,criterion,submit_hash,scope_json,evidence_json,grant_json,owner_id,space_id,task_id
    FROM local_entries JOIN requested USING(space_id,task_id) WHERE owner_id=?1
    UNION ALL SELECT summary,draft,candidate,criterion,submit_hash,scope_json,evidence_json,grant_json,owner_id,space_id,task_id
    FROM withdrawn_plan_entries JOIN requested USING(space_id,task_id) WHERE owner_id=?1
) SELECT e.summary,e.draft,e.candidate,e.criterion,e.submit_hash,e.scope_json,e.evidence_json,
    json_extract(e.grant_json,'$.candidate_digest'),json_extract(e.grant_json,'$.plan_ref'),e.space_id,e.task_id,
    (SELECT json_array(event_type,json_extract(payload_json,'$.run')) FROM audit_logs l
        WHERE l.owner_id=e.owner_id AND l.space_id=e.space_id AND l.task_id=e.task_id
          AND l.privacy_mode='local_only' AND event_type IN ('plan.authorized','loop.started')
          AND json_extract(payload_json,'$.policy')=json_extract(e.draft,'$.policy')
          AND json_extract(payload_json,'$.binding')=e.submit_hash),
    EXISTS(SELECT 1 FROM messages m WHERE m.owner_id=e.owner_id AND m.operation_id='plan:'||e.task_id)
    FROM entries e WHERE EXISTS (
      SELECT 1 FROM local_spaces JOIN visible_sessions USING(owner_id,space_id,session_id)
      WHERE owner_id=e.owner_id AND space_id=e.space_id
        AND session_id=json_extract(e.draft,'$.session') AND revision=json_extract(e.draft,'$.revision'))";

fn legacy(
    r: &rusqlite::Row<'_>,
    owner: &str,
    key: &(String, String),
    saved: Option<&plans::Saved>,
    artifact: &str,
    row: &Value,
) -> Result<Value> {
    let (space, id) = key;
    let (v, d, _, _, reference) = record::verify_entry(owner, space, id, r)?;

    if v["hash"] != row["hash"] || v["id"] != *id {
        return Err(DENIED);
    }
    if let Some(reference) = reference {
        let plan = saved.ok_or(DENIED)?;
        if plan.reference != reference
            || plan.session != d.session
            || plan.goal != d.goal
            || plan.action != d.action
        {
            return Err(DENIED);
        }
        if d.policy.is_some() {
            let audit = parse(&r.get::<_, String>(11).map_err(db_error)?)?;
            let run = plans::run_id(
                owner,
                &d,
                &r.get::<_, String>(4).map_err(db_error)?,
                audit[0].as_str().ok_or(DENIED)?,
            );
            let decision = match v["outcome"].as_str() {
                Some("accepted" | "rejected") => 1,
                Some("pending") => 0,
                Some("inconclusive") => 2,
                _ => return Err(DENIED),
            };

            if audit[1] != run
                || digest(&(owner, space, id, "output")) != artifact
                || row["decision"] != decision
            {
                return Err(DENIED);
            }
            let proof = digest(&(
                &parse(field(row, "evidence")?)?[0],
                parse(field(row, "scope")?)?,
            ));
            return Ok(
                json!({"task":id,"attempt":1,"hash":v["hash"],"decision":decision,"proof":proof,
                "status":if decision==2{json!("withdrawn")}else{v["outcome"].clone()},"usable":v["outcome"]=="accepted"}),
            );
        }
    } else if r.get::<_, bool>(12).map_err(db_error)? {
        return Err(DENIED);
    }
    Ok(json!({"task":id,"status":v["outcome"],"usable":false}))
}
