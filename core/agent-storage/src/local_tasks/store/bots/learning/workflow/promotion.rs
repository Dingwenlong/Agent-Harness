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
fn probe(checks: &Value) -> Option<[bool; 5]> {
    if checks.as_array().is_none_or(|a| a.is_empty()) {
        return None;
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
        return None;
    }
    Some(
        [
            "- [ ] B\n- [ ] A",
            "- [ ] A\n- [ ] A\n- [ ] B",
            "- [ ] A",
            "- [ ] A\n- [ ] C",
            "- [ ] A\n- [ ] B\n- [ ] C",
        ]
        .map(|text| !passes(text)),
    )
}

fn compare(checks: &Value, prior: [bool; 5]) -> Option<&'static str> {
    let Some(rejected) = probe(checks) else {
        return Some("counterexample");
    };
    if prior
        .into_iter()
        .zip(rejected)
        .any(|(before, now)| before && !now)
    {
        return Some("regression");
    }
    // A method that accepts an extra, out-of-scope item cannot be
    // recommended regardless of how many positive examples it has.
    (!rejected[4]).then_some("counterexample")
}

// Read only the immutable publication records in this snapshot. Archived
// checks can restrict promotion, never provide a positive sample or a load.
// Walk the actual links, allowing gaps left by cancelled drafts. A missing
// receipt, broken link or cycle must not reset the regression baseline.
struct Publication {
    state: String,
    revision: i64,
    checks: Value,
    previous: Value,
    rejected: [bool; 5],
}

fn publication(
    db: &Connection,
    o: &str,
    s: &str,
    slug: &str,
    v: i64,
    h: &str,
) -> Result<Publication> {
    let mut q = db.prepare_cached(
        "SELECT k.version,k.previous_active_version,k.quality_state,k.quality_revision,
                coalesce(json_extract(j.request_json,'$.checks'),'[]')
         FROM skills k JOIN tool_journal j ON j.execution_id=k.publish_id
          AND j.owner_id=k.owner_id AND j.space_id=k.space_id
         JOIN approvals a ON a.owner_id=k.owner_id AND a.space_id=k.space_id AND a.approval_id=k.approval_id
          AND a.execution_id=j.execution_id AND a.actor_id=k.owner_id AND a.state='consumed'
         WHERE k.owner_id=?1 AND k.space_id=?2 AND k.slug=?3 AND k.version<=?4
          AND (k.state='archived' OR (k.version=?4 AND k.state='active'))
          AND (k.version<>?4 OR k.package_hash=?5)
          AND j.state='completed' AND j.result_hash=k.package_hash AND j.result_ref=k.archive_ref
          AND j.tool_name='skill.publish' AND j.tool_version='1' AND j.privacy_mode='local_only'
          AND k.privacy_mode='local_only' AND k.scope_json=j.scope_json
          AND j.request_hash=a.request_hash AND j.request_hash=ctsk9_sha256(j.request_json)
          AND json_extract(j.request_json,'$.slug')=k.slug AND json_extract(j.request_json,'$.version')=k.version
          AND json_extract(j.request_json,'$.package_hash')=k.package_hash
          AND json_extract(j.request_json,'$.previous_active_version') IS k.previous_active_version
          AND coalesce(json_type(j.request_json,'$.checks'),'array')='array'
         ORDER BY k.version DESC",
    ).map_err(db_error)?;
    let mut rows = q.query(params![o, s, slug, v, h]).map_err(db_error)?;
    let current = rows.next().map_err(db_error)?.ok_or(DENIED)?;
    if current.get::<_, i64>(0).map_err(db_error)? != v {
        return Err(DENIED);
    }
    let mut expected: Option<i64> = current.get(1).map_err(db_error)?;
    let mut result = Publication {
        state: current.get(2).map_err(db_error)?,
        revision: current.get(3).map_err(db_error)?,
        checks: record::parse(&current.get::<_, String>(4).map_err(db_error)?)?,
        previous: json!([]),
        rejected: [false; 5],
    };
    let mut first = true;
    while let Some(r) = rows.next().map_err(db_error)? {
        if Some(r.get::<_, i64>(0).map_err(db_error)?) != expected {
            return Err(DENIED);
        }
        expected = r.get(1).map_err(db_error)?;
        // Keep the exact v1 proof input for existing grants. Earlier versions
        // only veto a regression and never replace the immediate predecessor.
        if first || !result.rejected.iter().all(|b| *b) {
            let prior = record::parse(&r.get::<_, String>(4).map_err(db_error)?)?;
            if let Some(old) = probe(&prior) {
                for (seen, rejected) in result.rejected.iter_mut().zip(old) {
                    *seen |= rejected;
                }
            }
            if first {
                result.previous = prior;
                first = false;
            }
        }
    }
    if expected.is_some() {
        return Err(DENIED);
    }
    Ok(result)
}

pub(in super::super::super) fn gate(
    db: &Connection,
    o: &str,
    s: &str,
    slug: &str,
    v: i64,
    h: &str,
) -> Result<Gate> {
    let Publication {
        state,
        revision: rev,
        checks,
        previous,
        rejected,
    } = publication(db, o, s, slug, v, h)?;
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
    let quality = super::effective(db, o, s, slug, v, h, (&state, rev))?;
    let status = if quality != "active" {
        "blocked"
    } else if let Some(status) = compare(&checks, rejected) {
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
        WHERE owner_id=? AND space_id=? AND event_type IN ('workflow.quality','workflow.reconcile') AND privacy_mode='local_only'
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
            compare(&json!(["coverage"]), probe(&json!(["order"])).unwrap()),
            Some("regression")
        );
        assert_eq!(
            compare(&json!(["order"]), probe(&json!(["coverage"])).unwrap()),
            None
        );
        assert_eq!(compare(&json!([]), [false; 5]), Some("counterexample"));
        assert_eq!(
            compare(&json!(["unknown"]), probe(&json!(["order"])).unwrap()),
            Some("counterexample")
        );
    }
}
