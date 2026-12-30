//! A human attribution to an actual rejected workflow, never a positive
//! learning_credit. Neither the caller nor the UI supplies the skill identity.
use super::*;
mod promotion;
mod quality;
pub(in super::super) use promotion::gate;
use quality::stricter;
pub(in crate::local_tasks::store) use quality::{effective, reconcile};
use std::collections::BTreeMap;

pub(super) fn validate(r: &Request) -> bool {
    r.domain == "project"
        && r.source.is_none()
        && r.recipient.is_none()
        && r.method.is_none()
        && r.use_id.is_none()
        && r.target.is_none()
        && match r.action.as_str() {
            "learning.list" => {
                r.task.is_none() && r.expected.is_none() && r.usage.is_none() && r.content.is_none()
            }
            "learning.propose" => {
                r.task.is_some()
                    && r.expected.is_some()
                    && matches!(r.usage.as_deref(), Some("failure" | "veto"))
                    && matches!(
                        r.content.as_deref(),
                        Some("order" | "coverage" | "duplicates")
                    )
            }
            "learning.withdraw" => {
                r.task.is_some()
                    && r.expected.is_some_and(|n| n > 0)
                    && r.usage.is_none()
                    && r.content.is_none()
            }
            _ => false,
        }
}

// Never backfill a pre-upgrade opinion, reinterpret a member receipt as an
// ordinary one, or attribute a policy, network or execution failure to a skill.
const ROOTS:&str="SELECT r.task_id,r.seq,t.goal,r.event_id,r.evidence_digest,k.slug,k.version,k.package_hash,
        k.quality_state,k.quality_revision,json_extract(j.request_json,'$.name'),json_extract(j.request_json,'$.policy'),
        r.session_id,json_extract(f.payload_json,'$.hash'),t.evidence_json,k.state,
        (json_extract(e.route,'$.executor') IS 'tool' AND json_extract(e.route,'$.units[0].unit') IS 'checklist') AS checklist_run
    FROM review_live r JOIN tasks t USING(owner_id,space_id,task_id,session_id)
    JOIN task_runs x USING(owner_id,space_id,task_id,session_id)
    JOIN execution_routes e ON e.execution_id=x.execution_id
    JOIN task_writers w USING(owner_id,space_id,task_id)
    JOIN feedback_events f USING(owner_id,space_id,task_id,event_id)
    JOIN skills k ON k.owner_id=r.owner_id AND k.space_id=r.space_id AND k.slug=json_extract(e.route,'$.turn.skill.slug')
       AND k.version=json_extract(e.route,'$.turn.skill.version') AND k.package_hash=json_extract(e.route,'$.turn.skill.digest')
    JOIN tool_journal j ON j.owner_id=k.owner_id AND j.space_id=k.space_id AND j.execution_id=k.publish_id
    WHERE r.owner_id=?1 AND r.space_id=?2 AND w.writer='core' AND r.root_id=r.task_id
      AND r.acceptance_revision=1 AND x.attempt=1 AND t.evaluation_revision=1
      AND json_extract(t.grant_json,'$.action')='checklist' AND json_type(e.route,'$.turn.learning') IS NULL
      AND (r.outcome='rejected' OR checklist_run)
      AND j.tool_name='skill.publish' AND j.state='completed' AND j.result_hash=k.package_hash
      AND json_extract(j.request_json,'$.name')=json_extract(e.route,'$.turn.skill.name')
      AND k.state IN ('active','archived')
      AND NOT EXISTS(SELECT 1 FROM review_legacy_root l WHERE l.owner_id=r.owner_id AND l.space_id=r.space_id AND l.root_id=r.task_id)
      AND NOT EXISTS(SELECT 1 FROM assignment_origin a WHERE a.owner_id=r.owner_id AND a.space_id=r.space_id AND a.task_id=r.task_id)
      AND NOT EXISTS(SELECT 1 FROM task_operations p WHERE p.owner_id=r.owner_id AND p.space_id=r.space_id AND p.task_id=r.task_id AND p.kind='b2.assignment.v1')
      AND NOT EXISTS(SELECT 1 FROM unsettled_roots u WHERE u.owner_id=r.owner_id AND u.space_id=r.space_id AND u.task_id=r.task_id)";

#[derive(Clone, Copy)]
struct Access {
    changed: bool,
    allowed: bool,
}

struct Review {
    task: String,
    seq: i64,
    title: String,
    event: String,
    evidence: String,
    slug: String,
    v: i64,
    hash: String,
    state: String,
    rev: i64,
    name: String,
    policy: String,
    sid: String,
    output: String,
    facts: String,
    active: bool,
    checklist: bool,
}
impl Review {
    fn read(r: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self{ task:r.get(0)?,seq:r.get(1)?,title:r.get::<_,String>(2)?.chars().take(80)
                .map(|c|if c.is_control()||matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}'){' '}else{c}).collect(),
            event:r.get(3)?,evidence:r.get(4)?,slug:r.get(5)?,v:r.get(6)?,hash:r.get(7)?,
            state:r.get(8)?,rev:r.get(9)?,name:r.get(10)?,policy:r.get(11)?,sid:r.get(12)?,
            output:r.get(13)?,facts:r.get(14)?,active:r.get::<_,String>(15)?=="active",checklist:r.get(16)?})
    }
    fn id(&self, d: &Domain) -> String {
        quality::method_id(d.owner, &d.space, &self.slug, self.v, &self.hash)
    }
    fn target(&self, d: &Domain) -> String {
        digest(&("workflow.verdict.v1", self.id(d), &self.task))
    }
    fn check(&self, d: &Domain) -> Result<()> {
        let (db, o, s) = (d.db, d.owner, d.space.as_str());
        let row = lifecycle::detail(db, o, s, &self.task)?;
        let (draft, run, _) = lifecycle::current(db, o, s, &self.task)?;
        if row["invalidated"] == true
            || row["managed"] != 1
            || row["outcome"] != "rejected"
            || row["hash"] != self.output
            || row["session"] != self.sid
            || row["routing"]["turn"]["skill"]["digest"] != self.hash
            || outcomes::evidence_digest(o, s, &self.task, 1, &record::parse(&self.facts)?, &row)?.0
                != self.evidence
        {
            return Err(DENIED);
        }
        let text = |k: &str| row[k].as_str().map(str::to_owned).ok_or(DENIED);
        context::verify_units(
            db,
            &draft,
            &run,
            &row["routing"],
            &crate::local_tasks::Output {
                output: text("output")?,
                filename: text("filename")?,
                evidence: text("evidence")?,
            },
        )
    }
    fn status(&self, d: &Domain) -> Result<Status> {
        Status::load(
            d.db,
            d.owner,
            &d.space,
            (&self.slug, self.v, &self.hash),
            (&self.state, self.rev),
            Inspection::Attribution,
        )
    }
    fn access(&self, d: &Domain, quality: &str) -> Result<Access> {
        let changed = !self.checklist
            || !self.active
            || self.policy != digest(&(d.policy, transition::gate(d.db, d.owner, &d.space)?.1));
        if changed || quality == "quarantined" {
            return Ok(Access {
                changed,
                allowed: false,
            });
        }
        let pinned = json!({"slug":self.slug,"version":self.v,"digest":self.hash,"name":self.name});
        let allowed = match learn::can_restrict(d.db, d.owner, &d.space, &self.sid, &pinned) {
            Ok(active) => active,
            Err(DENIED | STALE) => false,
            Err(err) => return Err(err),
        };
        Ok(Access {
            changed: !allowed,
            allowed,
        })
    }
}

#[derive(Clone, serde::Serialize)]
struct Judgment {
    seq: i64,
    when: i64,
    kind: String,
    reason: String,
}
struct Status {
    judgments: BTreeMap<String, Judgment>,
    success: i64,
    baseline: String,
    stamp: String,
}
const MONTH: i64 = 30 * 86_400_000;
#[cfg(test)]
#[test]
fn workflow_window_is_half_open_and_independent_of_veto_or_different_cause() {
    let mut status = Status {
        judgments: BTreeMap::new(),
        success: 0,
        stamp: String::new(),
        baseline: "active".into(),
    };
    let now = 2 * MONTH;
    for (k, when, kind, reason) in [
        ("a", now, "failure", "coverage"),
        ("b", now - MONTH, "failure", "coverage"),
        ("c", now, "failure", "duplicates"),
        ("d", now, "veto", "coverage"),
        ("e", now + 1, "failure", "coverage"),
    ] {
        status.judgments.insert(
            k.into(),
            Judgment {
                seq: 1,
                when,
                kind: kind.into(),
                reason: reason.into(),
            },
        );
    }
    assert!(!status.candidate("a", now));
    status.judgments.get_mut("b").unwrap().when += 1;
    assert!(status.candidate("a", now));
    assert!(!status.candidate("b", now));
    assert!(!status.candidate("c", now));
    assert!(!status.candidate("d", now));
    status.judgments.remove("a");
    assert!(!status.candidate("b", now));
}

#[cfg(test)]
#[test]
fn workflow_never_interprets_free_text_or_member_receipts_as_failure_reasons() {
    let valid = json!({"action":"learning.propose","kind":"workflow","domain":"project","usage":"failure",
        "expected":0,"task":"a".repeat(32),"content":"order"});
    assert!(Request::parse(&valid).is_ok());
    for k in [
        "task",
        "usage",
        "content",
        "use_id",
        "method",
        "recipient",
        "source",
        "bot_id",
    ] {
        for input in [
            "order\r\n",
            "\u{0000}",
            "\u{007f}",
            "\u{0085}",
            "\u{061c}",
            "\u{200e}",
            "\u{200f}",
            "\u{2028}",
            "\u{202e}",
            "\u{2066}",
            "\u{2069}",
            "\u{feff}",
            " ",
            "short",
            &"a".repeat(4096),
            &"a".repeat(4097),
        ] {
            let mut bad = valid.clone();
            bad[k] = json!(input);
            assert!(Request::parse(&bad).is_err());
        }
    }
}
enum Inspection {
    Attribution,
    Floor,
}
impl Status {
    fn load(
        db: &Connection,
        o: &str,
        s: &str,
        (slug, v, h): (&str, i64, &str),
        (state, rev): (&str, i64),
        inspection: Inspection,
    ) -> Result<Self> {
        let method = quality::method_id(o, s, slug, v, h);
        let mut q=db.prepare_cached("SELECT d.target,d.action,d.accepted_ms,json_extract(d.draft_json,'$.conditions'),
            json_extract(d.draft_json,'$.content'),json_extract(f.payload_json,'$.seq'),
            json_extract(f.payload_json,'$.baseline'),json_extract(f.payload_json,'$.revision'),
            json_extract(f.payload_json,'$.state'),d.rowid,
            EXISTS(SELECT 1 FROM review_live a
             WHERE a.owner_id=f.owner_id AND a.space_id=f.space_id AND a.task_id=f.task_id
             AND a.root_id=a.task_id AND a.outcome='rejected'
             AND a.acceptance_revision=1 AND a.evaluation_revision=1
             AND a.event_id=json_extract(f.payload_json,'$.event')
             AND a.seq=json_extract(f.payload_json,'$.seq')
             AND a.evidence_digest=json_extract(f.payload_json,'$.evidence'))
            FROM learning_decision d JOIN feedback_events f ON f.owner_id=d.owner_id AND f.space_id=d.space_id
                AND f.event_id=ctsk9_sha256(json_array('workflow.quality.v1',d.result_digest))
            WHERE d.owner_id=? AND d.space_id=? AND d.kind='method' AND d.domain='project'
                AND f.event_type='workflow.quality' AND f.privacy_mode='local_only'
                AND json_extract(f.payload_json,'$.method')=? ORDER BY d.rowid").map_err(db_error)?;
        let mut rows = q.query(params![o, s, method]).map_err(db_error)?;
        let mut judgments = BTreeMap::new();
        let mut stamp = 0i64;
        let mut baseline = state.to_owned();
        while let Some(row) = rows.next().map_err(db_error)? {
            let target: String = row.get(0).map_err(db_error)?;
            let action: String = row.get(1).map_err(db_error)?;
            // Replaying a quality decision is not a fresh grant to count its
            // original rejection. Recheck the exact review, not another event
            // on the same root. An explicit prohibition is never released by
            // hiding its source; only its own authorized withdrawal may do so.
            let kind: String = row.get(3).map_err(db_error)?;
            if action == "learning.withdraw"
                || (kind != "veto" && !row.get::<_, bool>(10).map_err(db_error)?)
            {
                judgments.remove(&target);
            } else {
                judgments.insert(
                    target,
                    Judgment {
                        when: row.get(2).map_err(db_error)?,
                        kind,
                        reason: row.get(4).map_err(db_error)?,
                        seq: row.get(5).map_err(db_error)?,
                    },
                );
            }
            // A change by any other quality writer establishes a new floor.
            stamp = row.get(9).map_err(db_error)?;
            if row.get::<_, i64>(7).map_err(db_error)? == rev
                && row.get::<_, String>(8).map_err(db_error)? == state
            {
                baseline = row.get(6).map_err(db_error)?;
            }
        }
        if rev > 0 && stamp > 0 {
            if let Some(floor) = quality::reconciled_floor(db, o, s, &method, rev, state)? {
                baseline = floor;
            }
        }
        // Neither zero nor one non-veto judgment can impose a floor, at
        // any success watermark. Don't re-open unrelated evidence while
        // loading a skill or reconciling an archive in that case.
        if matches!(inspection, Inspection::Floor)
            && judgments.len() < 2
            && !judgments.values().any(|j| j.kind == "veto")
        {
            return Ok(Self {
                judgments,
                success: 0,
                baseline,
                stamp: String::new(),
            });
        }
        let mut latest=db.prepare_cached(&format!("{ROOTS} AND r.outcome='accepted' AND k.slug=?3 AND k.version=?4 AND k.package_hash=?5 ORDER BY r.seq DESC")).map_err(db_error)?;
        let mut rows = latest.query(params![o, s, slug, v, h]).map_err(db_error)?;
        let mut success = 0;
        while let Some(row) = rows.next().map_err(db_error)? {
            match evidence::group(db, o, s, &row.get::<_, String>(0).map_err(db_error)?) {
                Ok(_) => {
                    success = row.get(1).map_err(db_error)?;
                    break;
                }
                Err(STALE | DENIED) => continue,
                Err(e) => return Err(e),
            }
        }
        // Archive and restoration can swap the independent roots without
        // changing their count, or the latest learning decision's rowid.
        let stamp = digest(&(stamp, success, &judgments));
        Ok(Self {
            judgments,
            success,
            baseline,
            stamp,
        })
    }
    fn failures(&self) -> usize {
        self.judgments
            .values()
            .filter(|j| j.kind == "failure" && j.seq > self.success)
            .count()
    }
    fn quality(&self) -> &'static str {
        if self.baseline == "quarantined"
            || self.judgments.values().any(|j| j.kind == "veto")
            || self.failures() >= 3
        {
            "quarantined"
        } else if self.baseline == "downranked" || self.failures() >= 2 {
            "downranked"
        } else {
            "active"
        }
    }
    fn candidate(&self, target: &str, now: i64) -> bool {
        let Some(j) = self.judgments.get(target) else {
            return false;
        };
        if j.kind != "failure" {
            return false;
        }
        // One representative per project, immutable version, checklist step
        // and cause. Cross-page and cross-session duplicates share this head.
        let mut hits = self.judgments.iter().filter(|(_, x)| {
            x.kind == "failure" && x.reason == j.reason && x.when > now - MONTH && x.when <= now
        });
        let first = hits.next();
        let second = hits.next();
        second.is_some() && first.is_some_and(|(key, _)| key == target)
    }
}

pub(super) fn list(d: &Domain) -> Result<Value> {
    let page = d.request.page.unwrap_or(0);
    let now: i64 =
        d.db.query_row(
            "SELECT CAST(unixepoch('subsec')*1000 AS INTEGER)",
            [],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    let mut q =
        d.db.prepare_cached(&format!(
            "{ROOTS} AND r.outcome='rejected' ORDER BY r.seq DESC LIMIT 65 OFFSET ?3"
        ))
        .map_err(db_error)?;
    let rows = q
        .query_map(params![d.owner, d.space, page], Review::read)
        .map_err(db_error)?;
    let mut cache = BTreeMap::new();
    let mut access = BTreeMap::new();
    let mut items = vec![];
    let mut out = json!({});
    for (i, row) in rows.enumerate() {
        if i == 64 {
            out["next"] = json!(page.checked_add(64).ok_or(INVALID)?);
            break;
        }
        let r = row.map_err(db_error)?;
        let target = r.target(d);
        let head = d.head(&target)?;
        let live = head
            .as_ref()
            .is_some_and(|h| h["action"] == "learning.propose");
        if !live && (!r.active || r.state == "quarantined") {
            continue;
        }
        match r.check(d) {
            Ok(()) => (),
            Err(DENIED | STALE) => continue,
            Err(e) => return Err(e),
        }
        let (status, gate) = match cache.entry(r.id(d)) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => entry.insert((
                r.status(d)?,
                gate(d.db, d.owner, &d.space, &r.slug, r.v, &r.hash)?,
            )),
        };
        let state = stricter(&r.state, status.quality());
        let key = (r.id(d), r.sid.clone(), r.policy.clone(), r.checklist);
        let Access { changed, allowed } = *match access.entry(key) {
            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::btree_map::Entry::Vacant(e) => e.insert(r.access(d, state)?),
        };
        if !live && !allowed {
            continue;
        }
        let verdict = status.judgments.get(&target);
        let mut item = json!({"task":r.task,"name":r.name,"version":r.v,"title":r.title,"revision":head.map_or(json!(0),|h|h["revision"].clone()),
            "state":state,"failures":status.failures(),"scenarios":gate.scenarios,"candidate":!changed&&status.candidate(&target,now),
            "gate":if changed{"blocked"}else{gate.status},"changed":changed,"checks":["order","coverage","duplicates"],
            "stamp":digest(&(&r.event,&status.stamp,d.policy,r.rev))});
        if let Some(j) = verdict {
            item["verdict"] = json!(j.kind);
            item["reason"] = json!(j.reason)
        }
        items.push(item);
    }
    out["items"] = json!(items);
    Ok(out)
}

pub(super) fn plan(d: &Domain) -> Result<Value> {
    let req = d.request;
    let r =
        d.db.prepare_cached(&format!(
            "{ROOTS} AND r.outcome='rejected' AND r.task_id=?3"
        ))
        .map_err(db_error)?
        .query_row(params![d.owner, d.space, req.task], Review::read)
        .optional()
        .map_err(db_error)?
        .ok_or(STALE)?;
    r.check(d)?;
    let target = r.target(d);
    let old = d.head(&target)?;
    let expected = req.expected.ok_or(INVALID)?;
    let closing = req.action == "learning.withdraw";
    if old
        .as_ref()
        .and_then(|row| row["revision"].as_i64())
        .unwrap_or(0)
        != expected
        || closing
            != old
                .as_ref()
                .is_some_and(|row| row["action"] == "learning.propose")
    {
        return Err(STALE);
    }
    let mut status = r.status(d)?;
    let before = stricter(&r.state, status.quality());
    let access = r.access(d, before)?;
    if !closing && !access.allowed {
        return Err(STALE);
    }
    let verdict = if closing {
        status.judgments.remove(&target).ok_or(STALE)?
    } else {
        let j = Judgment {
            seq: r.seq,
            when: 0,
            kind: req.usage.clone().ok_or(INVALID)?,
            reason: req.content.clone().ok_or(INVALID)?,
        };
        if status.judgments.insert(target.clone(), j.clone()).is_some() {
            return Err(STALE);
        }
        j
    };
    // Only a deliberate withdrawal can relax an existing restriction.
    let after = if closing {
        status.quality()
    } else {
        stricter(before, status.quality())
    };
    let proof = json!({"workflow":true,"target":target,"method_id":r.id(d),"slug":r.slug,"version":r.v,
        "digest":r.hash,"name":r.name,"title":r.title,"task":r.task,"event":r.event,"seq":r.seq,"evidence":r.evidence,
        "step":"checklist","reason":verdict.reason,"verdict":verdict.kind,"success":status.success,"failures":status.failures(),
        "before":r.state,"after":after,"baseline":status.baseline,"quality_revision":r.rev,
        "stamp":status.stamp,"changed":access.changed,"policy":r.policy});
    Ok(
        json!({"action":req.action,"domain":"project","space":d.space,"project":d.project,"bot_id":null,
      "bot_label":null,"session":null,"session_generation":null,"binding_rev":null,"version":null,
      "expected":expected,"revision":expected+1,"target":target,"kind":"method",
      "previous":if !closing&&expected>0{json!("withdrawn")}else{Value::Null},
      "content":if closing{"withdrawn"}else{&verdict.reason},"usage":verdict.kind,
      "sources":1,"proof":proof,"policy":d.policy,"source":null,"source_rev":null,"source_digest":null,
      "seal":d.seal(),"network":false,"fee":0}),
    )
}

pub(super) fn apply(d: &Domain, p: &Value, result: &str) -> Result<()> {
    let x = &p["proof"];
    let rev = x["quality_revision"]
        .as_i64()
        .and_then(|n| n.checked_add(1))
        .ok_or(STALE)?;
    if d.db.execute("UPDATE skills SET quality_state=?,quality_revision=quality_revision+1
        WHERE owner_id=? AND space_id=? AND slug=? AND version=? AND package_hash=? AND quality_state=? AND quality_revision=?",
        params![x["after"].as_str(),d.owner,d.space,x["slug"].as_str(),x["version"].as_i64(),x["digest"].as_str(),
            x["before"].as_str(),rev-1]).map_err(db_error)?!=1{return Err(STALE)}
    let payload = json!({"method":x["method_id"],"seq":x["seq"],"event":x["event"],"step":x["step"],
        "state":x["after"],"baseline":x["baseline"],"revision":rev,"evidence":x["evidence"],"policy":x["policy"]});
    d.db.execute("INSERT INTO feedback_events(owner_id,space_id,event_id,task_id,event_type,payload_json,privacy_mode,scope_json)
        VALUES(?,?,?,?,'workflow.quality',?,'local_only',?)",
        params![d.owner,d.space,digest(&("workflow.quality.v1",result)),d.request.task,payload.to_string(),
           scope(d.owner,&d.space,json!([])).to_string()]).map_err(db_error)?;
    Ok(())
}
