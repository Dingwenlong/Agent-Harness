//! CTSK 11 commits the *effective* source chain, including correction
//! generations. The pre-v11 manifest, wire bytes and digests keep their
//! original definitions. The chain is local and never enters the model wire.
use super::*;

#[derive(Clone)]
pub(super) struct Proof {
    request_base: String,
    approval_base: String,
    digest: String,
    items: Vec<Value>,
}

pub(super) fn required(db: &Connection) -> Result<bool> {
    // Callers have already checked Target and the writer / reader binding.
    match db
        .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
        .map_err(db_error)?
    {
        9 | 10 => Ok(false),
        11 => Ok(true),
        _ => Err(DENIED),
    }
}

pub(super) fn bind(db: &Connection, t: &Target, mut frozen: Frozen) -> Result<Frozen> {
    if !required(db)? || !frozen.enabled {
        return Ok(frozen);
    }
    let recipient = t.recipient();
    let mut items = Vec::with_capacity(frozen.parts.len());
    if !frozen.parts.is_empty() {
        // One query per manifest, never one full history walk per slice.
        let mut query = db
            .prepare_cached(
                "SELECT p.key,e.chain FROM json_each(?1) p JOIN history_eligible e
             ON e.owner_id=?2 AND e.space_id=?3 AND e.recipient=?4
               AND e.task_id=json_extract(p.value,'$[1]') AND e.role=json_extract(p.value,'$[2]')
               AND e.source_epoch=json_extract(p.value,'$[6]') ORDER BY p.key",
            )
            .map_err(db_error)?;
        let parts = serde_json::to_string(&frozen.parts).map_err(|_| DENIED)?;
        let mut rows = query
            .query(params![parts, t.owner, t.space, recipient])
            .map_err(db_error)?;
        for (index, source) in frozen.parts.iter().enumerate() {
            let row = rows.next().map_err(db_error)?.ok_or(ABSENT)?;
            if row.get::<_, usize>(0).map_err(db_error)? != index {
                return Err(ABSENT);
            }
            let mut item = source.clone();
            let chain: String = row.get(1).map_err(db_error)?;
            item.as_array_mut()
                .ok_or(DENIED)?
                .push(record::parse(&chain)?);
            items.push(item);
        }
        if rows.next().map_err(db_error)?.is_some() {
            return Err(ABSENT);
        }
    }
    let proof = Proof {
        request_base: frozen.request_digest,
        approval_base: frozen.approval_digest,
        digest: digest(&("ctsk11.proof", &items)),
        items,
    };
    frozen.request_digest = digest(&(
        "ctsk11.request",
        &proof.request_base,
        t.owner,
        t.space,
        t.session,
        recipient,
        &frozen.read,
        &frozen.future,
        digest(&frozen.parts),
        sha256(&frozen.wire),
        frozen.parts.len(),
        &proof.digest,
    ));
    frozen.approval_digest = digest(&(
        "ctsk11.approval",
        &proof.approval_base,
        &frozen.request_digest,
        &proof.digest,
    ));
    frozen.proof = Some(proof);
    Ok(frozen)
}

pub(super) fn seal(db: &Connection, t: &Target, task: &str, frozen: &Frozen) -> Result<()> {
    if !required(db)? {
        return Ok(());
    }
    let proof = frozen.proof.as_ref().ok_or(DENIED)?;
    if db
        .execute(
            "INSERT INTO history_proof SELECT owner_id,space_id,task_id,op_ref,request_digest,
             recipient,read_scope,future_scope,manifest_digest,wire_digest,source_count,?,?,?
         FROM history_attempts WHERE owner_id=? AND space_id=? AND task_id=? AND request_digest=?",
            params![
                proof.digest,
                proof.request_base,
                proof.approval_base,
                t.owner,
                t.space,
                task,
                frozen.request_digest
            ],
        )
        .map_err(db_error)?
        != 1
    {
        return Err(STALE);
    }
    if !proof.items.is_empty() {
        let items = serde_json::to_string(&proof.items).map_err(|_| DENIED)?;
        if db
            .execute(
                "INSERT INTO history_proof_items SELECT ?1,?2,?3,key+1,value FROM json_each(?4)",
                params![t.owner, t.space, task, items],
            )
            .map_err(db_error)?
            != frozen.parts.len()
        {
            return Err(STALE);
        }
    }
    Ok(())
}

/// A historical receipt can expose the selected sources only while the
/// actual decision chains still match. A sealed pre-11 use knew no decisions.
pub(super) fn recheck(db: &Connection, t: &Target, task: &str) -> Result<()> {
    if !required(db)? {
        return Ok(());
    }
    let checked = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM history_certified
            WHERE owner_id=?1 AND space_id=?2 AND task_id=?3 AND recipient=?4)
         OR EXISTS(SELECT 1 FROM history_legacy l
            WHERE l.owner_id=?1 AND l.space_id=?2 AND l.task_id=?3 AND NOT EXISTS(
                SELECT 1 FROM history_sources s LEFT JOIN history_eligible e
                 ON e.owner_id=s.owner_id AND e.space_id=s.space_id AND e.recipient=?4
                AND e.task_id=s.source_task AND e.role=s.role AND e.source_epoch=s.source_epoch
                WHERE s.owner_id=?1 AND s.space_id=?2 AND s.consumer_task=?3
                  AND e.chain IS NOT json_array(e.anchor,0,json('[]'),0)))",
            params![t.owner, t.space, task, t.recipient()],
            |r| r.get::<_, bool>(0),
        )
        .map_err(db_error)?;
    if checked {
        Ok(())
    } else {
        Err(ABSENT)
    }
}
