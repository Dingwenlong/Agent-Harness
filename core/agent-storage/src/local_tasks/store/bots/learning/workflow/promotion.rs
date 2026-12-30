//! Promotion is a separate permission, never a side effect of publication.
//! No admission tokens supplied by a renderer count as samples.
use super::*;

pub(in super::super::super) struct Gate {
    pub status: &'static str,
    pub scenarios: usize,
    pub revision: i64,
    proof: String,
}

impl Gate {
    pub(in super::super::super) fn require(&self) -> Result<&str> {
        (self.status == "eligible")
            .then_some(self.proof.as_str())
            .ok_or(DENIED)
    }
}

// Same question and engine as actual execution. A missing rule is not a
// rejection. Require the positive control too, so a broken rule cannot win.
fn probe(checks: &Value) -> Result<Option<Vec<bool>>> {
    if checks.as_array().is_none_or(|a| a.is_empty()) {
        return Ok(None);
    }
    let methods = json!([{"checks":checks,"name":"test","version":1,"digest":"test"}]);
    let passes = |output: &str| {
        assignment::verify_methods(
            &methods,
            "A；B；A",
            &mut crate::local_tasks::Output {
                output: output.into(),
                filename: String::new(),
                evidence: String::new(),
            },
        )
        .is_ok()
    };
    if !passes("- [ ] A\n- [ ] B") {
        return Ok(None);
    }
    Ok(Some(
        [
            "- [ ] B\n- [ ] A",
            "- [ ] A\n- [ ] A\n- [ ] B",
            "- [ ] A",
            "- [ ] A\n- [ ] C",
            "- [ ] A\n- [ ] B\n- [ ] C",
        ]
        .iter()
        .map(|text| !passes(text))
        .collect(),
    ))
}

fn compare(checks: &Value, previous: &Value) -> Result<Option<&'static str>> {
    let Some(rejected) = probe(checks)? else {
        return Ok(Some("counterexample"));
    };
    if let Some(old) = probe(previous)? {
        if old
            .iter()
            .zip(&rejected)
            .any(|(&before, &now)| before && !now)
        {
            return Ok(Some("regression"));
        }
    }
    // A method that accepts an extra, out-of-scope item cannot be
    // recommended regardless of how many positive examples it has.
    Ok((!rejected[4]).then_some("counterexample"))
}

pub(in super::super::super) fn gate(
    db: &Connection,
    o: &str,
    s: &str,
    slug: &str,
    v: i64,
    h: &str,
) -> Result<Gate> {
    let (state,rev,checks,previous):(String,i64,String,Option<String>)=db.query_row(
        "SELECT k.quality_state,k.quality_revision,coalesce(json_extract(j.request_json,'$.checks'),'[]'),
         CASE WHEN k.previous_active_version IS NULL THEN '[]' ELSE coalesce(json_extract(b.request_json,'$.checks'),
          CASE WHEN b.execution_id IS NOT NULL THEN '[]' END) END
         FROM skills k JOIN tool_journal j ON j.execution_id=k.publish_id AND j.owner_id=k.owner_id AND j.space_id=k.space_id
         LEFT JOIN skills a ON a.owner_id=k.owner_id AND a.space_id=k.space_id AND a.slug=k.slug AND a.version=k.previous_active_version AND a.state='archived'
         LEFT JOIN tool_journal b ON b.execution_id=a.publish_id AND b.owner_id=a.owner_id AND b.space_id=a.space_id AND b.result_hash=a.package_hash AND b.state='completed'
         WHERE k.owner_id=? AND k.space_id=? AND k.slug=? AND k.version=? AND k.package_hash=? AND k.state IN ('active','archived')
         AND j.state='completed' AND j.result_hash=k.package_hash",
         params![o,s,slug,v,h], |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))
         .optional().map_err(db_error)?.ok_or(DENIED)?;
    let mut samples = Vec::<(String, String)>::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut q = db
        .prepare_cached(&format!(
            "{ROOTS}
        AND r.outcome='accepted' AND k.slug=?3 AND k.version=?4 AND k.package_hash=?5
        ORDER BY r.seq"
        ))
        .map_err(db_error)?;
    let mut rows = q.query(params![o, s, slug, v, h]).map_err(db_error)?;
    while let Some(r) = rows.next().map_err(db_error)? {
        let root: String = r.get(0).map_err(db_error)?;
        let goal: String = r.get(2).map_err(db_error)?;
        let (items, repeats) = agent_proto::local_tasks::checklist(&goal)?;
        // Count input shape and the deduplication precondition, never a
        // project name, free text, session, or a new ID for the same shape.
        let scenario = digest(&("checklist", items.len() > 1, repeats > 0));
        if !seen.insert(root.clone()) || samples.iter().any(|s| s.0 == scenario) {
            continue;
        }
        let group = match evidence::group(db, o, s, &root) {
            Ok(g) => g,
            Err(STALE | DENIED) => continue,
            Err(e) => return Err(e),
        };
        samples.push((scenario, digest(&group)));
        if samples.len() == 2 {
            break;
        }
    }
    let checks = record::parse(&checks)?;
    let previous = record::parse(&previous.ok_or(DENIED)?)?;
    let status = if state != "active" {
        "blocked"
    } else if let Some(status) = compare(&checks, &previous)? {
        status
    } else if samples.len() < 2 {
        "examples"
    } else {
        "eligible"
    };
    // Revocation must not silently substitute a newer pair for the pair the
    // user saw. Preserve the first independent pair when later samples arrive.
    // A single failure is not a suspension. Keep the original grant valid
    // through a non-blocking report but never revive it after a suspension.
    let method = digest(&("workflow.method.v1", o, s, slug, v, h));
    let last_block:i64=db.query_row(
        "SELECT coalesce(max(json_extract(payload_json,'$.revision')),0) FROM feedback_events
        WHERE owner_id=? AND space_id=? AND event_type='workflow.quality' AND privacy_mode='local_only'
        AND json_extract(payload_json,'$.method')=? AND json_extract(payload_json,'$.state')!='active'",
        params![o,s,method],|r|r.get(0)).map_err(db_error)?;
    Ok(Gate {
        status,
        scenarios: samples.len(),
        revision: rev,
        proof: digest(&(
            "workflow.promotion.v1",
            o,
            s,
            slug,
            v,
            h,
            last_block,
            &samples,
            checks,
            previous,
        )),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compare_same_input_catches_wider_matching_and_no_op_checks() {
        assert_eq!(
            compare(&json!(["coverage"]), &json!(["order"])).unwrap(),
            Some("regression")
        );
        assert_eq!(
            compare(&json!(["order"]), &json!(["coverage"])).unwrap(),
            None
        );
        assert_eq!(
            compare(&json!([]), &json!([])).unwrap(),
            Some("counterexample")
        );
        assert_eq!(
            compare(&json!(["unknown"]), &json!(["order"])).unwrap(),
            Some("counterexample")
        );
    }
}
