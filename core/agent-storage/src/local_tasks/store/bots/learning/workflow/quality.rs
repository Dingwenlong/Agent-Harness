//! The frozen bot eligibility view uses the stored state. Write stricter
//! floors in the transaction that changes visibility, including maintenance.
//! Never manufacture a verdict or silently relax a restriction on a read.
use super::*;

pub(super) fn method_id(o: &str, s: &str, slug: &str, v: i64, h: &str) -> String {
    digest(&("workflow.method.v1", o, s, slug, v, h))
}

pub(super) fn stricter(a: &str, b: &str) -> &'static str {
    match (a, b) {
        ("active", "active") => "active",
        ("downranked", "downranked" | "active") | ("active", "downranked") => "downranked",
        _ => "quarantined",
    }
}

pub(in crate::local_tasks::store) fn effective(
    db: &Connection,
    o: &str,
    s: &str,
    slug: &str,
    v: i64,
    h: &str,
    (state, rev): (&str, i64),
) -> Result<&'static str> {
    // Every verdict increments the revision, even when the state is unchanged.
    if rev == 0 || state == "quarantined" || !installed(db)? {
        return Ok(stricter(state, "active"));
    }
    Ok(stricter(
        state,
        Status::load(db, o, s, (slug, v, h), (state, rev), Inspection::Floor)?.quality(),
    ))
}

fn marker(method: &str, rev: i64) -> String {
    digest(&("workflow.reconcile.v1", method, rev))
}

// Preserve the independent quality writer's original floor across an
// automatic tightening. Only a marker for this exact revision can do so.
pub(super) fn reconciled_floor(
    db: &Connection,
    o: &str,
    s: &str,
    method: &str,
    rev: i64,
    state: &str,
) -> Result<Option<String>> {
    db.query_row(
        "SELECT json_extract(payload_json,'$.baseline') FROM feedback_events
        WHERE owner_id=? AND space_id=? AND event_id=? AND event_type='workflow.reconcile'
          AND privacy_mode='local_only' AND json_extract(payload_json,'$.method')=?
          AND json_extract(payload_json,'$.revision')=? AND json_extract(payload_json,'$.state')=?",
        params![o, s, marker(method, rev), method, rev, state],
        |row| row.get(0),
    )
    .optional()
    .map_err(db_error)
}

pub(in crate::local_tasks::store) fn reconcile(
    db: &Connection,
    o: &str,
    space: Option<&str>,
) -> Result<()> {
    if !installed(db)? {
        return Ok(());
    }
    // A success can depend on the retracted input through another task.
    // Re-evaluate the project's previously judged versions, not just skills
    // mentioned by the session being archived or by the withdrawn artifact.
    let mut q = db
        .prepare_cached(
            "SELECT space_id,slug,version,package_hash,quality_state,quality_revision
        FROM skills WHERE owner_id=?1 AND (?2 IS NULL OR space_id=?2)
        AND state IN ('active','archived') AND quality_revision>0 AND quality_state!='quarantined'",
        )
        .map_err(db_error)?;
    let candidates = q
        .query_map(params![o, space], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
            ))
        })
        .map_err(db_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_error)?;
    for (s, slug, v, h, state, rev) in candidates {
        let status = Status::load(db, o, &s, (&slug, v, &h), (&state, rev), Inspection::Floor)?;
        let after = stricter(&state, status.quality());
        if after == state {
            continue;
        }
        let next = rev.checked_add(1).ok_or(STALE)?;
        let method = method_id(o, &s, &slug, v, &h);
        if db
            .execute(
                "UPDATE skills SET quality_state=?,quality_revision=?
            WHERE owner_id=? AND space_id=? AND slug=? AND version=? AND package_hash=?
            AND quality_state=? AND quality_revision=?",
                params![after, next, o, s, slug, v, h, state, rev],
            )
            .map_err(db_error)?
            != 1
        {
            return Err(STALE);
        }
        let payload = json!({"method":method,"revision":next,"state":after,"baseline":status.baseline,
            "stamp":status.stamp,"failures":status.failures(),"success":status.success});
        db.execute("INSERT INTO feedback_events(owner_id,space_id,event_id,event_type,payload_json,privacy_mode,scope_json)
            VALUES(?,?,?,'workflow.reconcile',?,'local_only',?)",
            params![o,s,marker(&method,next),payload.to_string(),scope(o,&s,json!([])).to_string()]).map_err(db_error)?;
    }
    Ok(())
}
