//! Explicit message corrections are separate from feedback and learning votes.
//! Resolve every opaque key from current authority, including on the second read.
use super::*;
use agent_proto::local_tasks::{correction_body, disclosure_chars};

pub(super) fn validate(r: &Request, value: &Value) -> Result<()> {
    let fields: &[&str] = match r.action.as_str() {
        "history.list"
            if r.page.unwrap_or(0) <= 1_000_000
                && r.query
                    .as_ref()
                    .is_none_or(|q| q.chars().count() <= 128 && disclosure_chars(q)) =>
        {
            &["query", "page"]
        }
        "history.correct"
            if r.source.as_ref().is_some_and(|v| hex(v, 64))
                && r.source != r.target
                && r.source_rev.is_some_and(|n| n >= 0) =>
        {
            &["target", "expected", "source", "source_rev"]
        }
        "history.withdraw" if r.expected.is_some_and(|n| n > 0) => &["target", "expected"],
        _ => return Err(INVALID),
    };
    if r.domain != "project"
        || value
            .as_object()
            .ok_or(INVALID)?
            .keys()
            .any(|k| !matches!(k.as_str(), "action" | "domain") && !fields.contains(&k.as_str()))
        || r.action != "history.list"
            && (!r.target.as_ref().is_some_and(|v| hex(v, 64))
                || !r.expected.is_some_and(|n| (0..i64::MAX).contains(&n)))
    {
        return Err(INVALID);
    }
    Ok(())
}

// The frozen anchor includes the exact session, position, role, version,
// content digest, bound task and source epoch. Never accept a supplied tuple.
#[derive(Clone)]
struct Message {
    raw: String,
    recipient: String,
    residence: String,
    purpose: String,
    scope: String,
    text: String,
    session: String,
    pos: i64,
    version: i64,
    role: String,
    revision: i64,
    replacement: Option<String>,
    choice: bool,
}

fn handle(o: &str, s: &str, recipient: &str, raw: &str) -> String {
    digest(&("history.message.v1", o, s, recipient, raw))
}
impl Message {
    fn shares_scope(&self, other: &Self) -> bool {
        self.session == other.session || (self.scope == "project" && other.scope == "project")
    }
    fn key(&self, d: &Domain) -> String {
        handle(d.owner, &d.space, &self.recipient, &self.raw)
    }
    fn local(&self) -> bool {
        self.residence == "local_only"
    }
    fn readable(&self, d: &Domain) -> Result<bool> {
        if !correction_body(&self.text) {
            return Ok(false);
        }
        if !self.local() {
            return history::correction_readable(
                d.db,
                d.owner,
                &d.space,
                &self.recipient,
                &self.raw,
            );
        }
        Ok(checklist::history::correction_goal(
            d.db,
            d.owner,
            &d.space,
            &self.session,
            self.pos,
            self.version,
        )?
        .as_ref()
            == Some(&self.text))
    }
    fn item(&self, d: &Domain) -> Value {
        let mut item = json!({"target":self.key(d),"session":self.session,"position":self.pos,
            "version":self.version,"role":self.role,"text":self.text,"scope":self.scope,
            "audience":digest(&self.recipient),"revision":self.revision,"selectable":self.choice,
            "state":if self.replacement.is_some() {"replaced"} else if self.revision>0 {"withdrawn"} else {"current"},
            "residence":if self.local() {"local"}else{"cloud"}});
        if let Some(ref raw) = self.replacement {
            item["replacement"] = json!(handle(d.owner, &d.space, &self.recipient, raw));
        }
        item
    }
}

// Select through the authorization view, not the effective-choice view: a
// superseded original may still be inspected, but cannot be the new answer.
// The optional key filter and list query run before pulling text into Rust.
const MESSAGES: &str = "
WITH candidates AS MATERIALIZED (
 SELECT a.*,json_extract(a.anchor,'$[1]') AS pos,json_extract(a.anchor,'$[2]') AS v,
    json_extract(a.anchor,'$[3]') AS role,
    ctsk9_sha256(json_array('history.message.v1',a.owner_id,a.space_id,a.recipient,a.anchor)) AS handle
 FROM history_anchor a WHERE a.owner_id=?1 AND a.space_id=?2
), authorized AS (
 SELECT a.*,CASE a.role WHEN 'goal' THEN t.goal ELSE t.response END AS body,
    coalesce(h.revision,0) AS head_rev, CASE WHEN h.decision='replace' THEN h.replacement END AS newer
 FROM candidates a JOIN session_turns t USING(owner_id,space_id,session_id)
 LEFT JOIN history_heads h ON h.owner_id=a.owner_id AND h.space_id=a.space_id
   AND h.recipient=a.recipient AND h.residence=a.residence AND h.purpose=a.purpose AND h.original=a.anchor
 WHERE t.position=a.pos AND t.version=a.v AND (?3 IS NULL OR a.handle=?3)
)
SELECT a.anchor,a.recipient,a.residence,a.purpose,a.future_scope,a.body,a.session_id,a.pos,a.v,
 a.role,a.head_rev,a.newer,
 CASE WHEN a.head_rev<>0 THEN 0 WHEN a.residence='local_only' THEN
 EXISTS(SELECT 1 FROM history_local_choice l WHERE l.owner_id=?1 AND l.space_id=?2 AND l.anchor=a.anchor)
 ELSE EXISTS(SELECT 1 FROM history_eligible e WHERE e.owner_id=?1 AND e.space_id=?2
    AND e.recipient=a.recipient AND e.anchor=a.anchor) END
 FROM authorized a
 WHERE (?4=0 OR a.newer IS NOT NULL)
 AND (?5='' OR instr(lower(a.body),lower(?5))>0)
 ORDER BY a.pos DESC,a.session_id,a.role,a.handle";

fn messages(
    d: &Domain,
    key: Option<&str>,
    maintenance: bool,
    query: &str,
    mut visit: impl FnMut(Message) -> Result<bool>,
) -> Result<()> {
    let mut q = d.db.prepare_cached(MESSAGES).map_err(db_error)?;
    let rows = q
        .query_map(params![d.owner, d.space, key, maintenance, query], |r| {
            Ok(Message {
                raw: r.get(0)?,
                recipient: r.get(1)?,
                residence: r.get(2)?,
                purpose: r.get(3)?,
                scope: r.get(4)?,
                text: r.get(5)?,
                session: r.get(6)?,
                pos: r.get(7)?,
                version: r.get(8)?,
                role: r.get(9)?,
                revision: r.get(10)?,
                replacement: r.get(11)?,
                choice: r.get(12)?,
            })
        })
        .map_err(db_error)?;
    for row in rows {
        let message = row.map_err(db_error)?;
        if message.readable(d)? && !visit(message)? {
            break;
        }
    }
    Ok(())
}
fn resolve(d: &Domain, key: &str) -> Result<Message> {
    let mut found = None;
    messages(d, Some(key), false, "", |m| {
        if m.key(d) != key || found.is_some() {
            return Err(DENIED);
        }
        found = Some(m);
        Ok(true)
    })?;
    found.ok_or(STALE)
}

pub(super) fn list(d: &Domain, maintenance: bool) -> Result<Value> {
    let page = d.request.page.unwrap_or(0);
    let mut skip = page * 12;
    let mut items = vec![];
    let mut more = false;
    messages(
        d,
        None,
        maintenance,
        d.request.query.as_deref().unwrap_or("").trim(),
        |m| {
            if maintenance {
                let raw = m.replacement.as_deref().ok_or(DENIED)?;
                if resolve(d, &handle(d.owner, &d.space, &m.recipient, raw)).is_err() {
                    return Ok(true);
                }
            }
            if skip != 0 {
                skip -= 1;
                return Ok(true);
            }
            if items.len() == 12 {
                more = true;
                return Ok(false);
            }
            items.push(m.item(d));
            Ok(true)
        },
    )?;
    let mut out = json!({"items":items});
    if more {
        out["next"] = json!(page + 1)
    }
    Ok(out)
}

// A -> B -> C and A cited by B are separate graphs. Re-read the incoming
// correction paths including receipt/manifest checks that SQL alone cannot
// perform. A terminal choice has no successor. Avoid counting an existing
// A -> B path twice when retargeting A directly to its current terminal.
fn check_incoming(d: &Domain, old: &Message, new: &Message) -> Result<()> {
    let mut stmt =
        d.db.prepare_cached(
            "SELECT original,max(depth+(replacement=?5))
        FROM history_paths WHERE owner_id=?1 AND space_id=?2 AND recipient=?3 AND residence=?4
        AND replacement IN (?5,?6) AND purpose=?7 GROUP BY original LIMIT 256",
        )
        .map_err(db_error)?;
    let rows = stmt
        .query_map(
            params![
                d.owner,
                d.space,
                old.recipient,
                old.residence,
                old.raw,
                new.raw,
                old.purpose
            ],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
        )
        .map_err(db_error)?;
    let mut count = 1;
    for entry in rows {
        let (raw, depth) = entry.map_err(db_error)?;
        if raw == old.raw {
            continue;
        }
        count += 1;
        if count >= 256 || depth > 16 || raw == new.raw {
            return Err(DENIED);
        }
        let prior = resolve(d, &handle(d.owner, &d.space, &old.recipient, &raw))?;
        if !prior.shares_scope(new) {
            return Err(DENIED);
        }
    }
    Ok(())
}

pub(super) fn plan(d: &Domain) -> Result<Value> {
    let r = d.request;
    let old = resolve(d, r.target.as_deref().ok_or(INVALID)?)?;
    if Some(old.revision) != r.expected {
        return Err(STALE);
    }
    let prior = old
        .replacement
        .as_deref()
        .map(|raw| handle(d.owner, &d.space, &old.recipient, raw));
    let new = if r.action == "history.withdraw" {
        resolve(d, prior.as_deref().ok_or(STALE)?)?
    } else {
        let new = resolve(d, r.source.as_deref().ok_or(INVALID)?)?;
        if r.source_rev != Some(new.revision) || !new.choice || prior == r.source {
            return Err(STALE);
        }
        new
    };
    if new.raw == old.raw
        || old.residence != new.residence
        || old.purpose != new.purpose
        || old.recipient != new.recipient
        || !old.shares_scope(&new)
    {
        return Err(DENIED);
    }
    if r.action == "history.correct" {
        check_incoming(d, &old, &new)?
    }
    // Fence changes to any incoming edge while Lite is displaying the pair.
    let epoch: i64 =
        d.db.query_row(
            "SELECT count(*) FROM history_corrections WHERE owner_id=? AND space_id=?",
            params![d.owner, d.space],
            |row| row.get(0),
        )
        .map_err(db_error)?;
    let seal = digest(&(d.seal(), epoch, &old.raw, &new.raw, &old.recipient));
    Ok(
        json!({"action":r.action,"kind":"history","domain":"project","space":d.space,"project":d.project,
      "target":old.key(d),"source":new.key(d),"expected":old.revision,"revision":old.revision+1,"policy":d.policy,
      "network":false,"fee":0,"sources":2,"seal":seal,"previous":old.text,"content":new.text,
      "proof":{"original":old.raw,"replacement":new.raw,"recipient":old.recipient,"residence":old.residence,
          "purpose":old.purpose,"old_scope":old.scope,"new_scope":new.scope,"source_rev":new.revision,"prior":prior}}),
    )
}

// The immutable edge is the operation record. Store only the bound receipt
// (no message bodies or session locators) in the same transaction's local audit.
pub(super) fn record(d: &Domain, c: &Caller, i: &Intent, decision: &str, now: i64) -> Result<()> {
    let p = &i.disclosure;
    let field = |name: &str| p["proof"][name].as_str().ok_or(INVALID);
    let kind = if i.action == "history.correct" {
        "replace"
    } else {
        "withdraw"
    };
    let edge:String=d.db.query_row("INSERT INTO history_corrections
        (owner_id,space_id,residence,purpose,recipient,original,replacement,revision,previous,decision,
         registration_id,op_key,decision_digest)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8+1,?8,?9,?10,?11,
         ctsk9_sha256(json_array('ctsk11.correction',?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)))
        RETURNING decision_digest",
        params![d.owner,d.space,field("residence")?,field("purpose")?,field("recipient")?,field("original")?,
          field("replacement")?,d.request.expected,kind,c.registration,i.key],|r|r.get(0)).map_err(db_error)?;
    let receipt = json!({"target":p["target"],"revision":p["revision"],"request_digest":i.request_digest,
        "accepted_ms":now,"result_digest":digest(&(&edge,&i.request_digest,&p["seal"],decision,now))});
    event(
        d.db,
        d.owner,
        &d.space,
        None,
        &format!("{}.{}", i.action, edge),
        receipt,
    )
}

pub(super) fn lookup(
    db: &Connection,
    o: &str,
    c: &Caller,
    action_name: &str,
    key: &str,
    hash: &str,
) -> Result<Value> {
    let s = c.space.as_deref().ok_or(DENIED)?;
    let row = db
        .query_row(
            "SELECT decision_digest,decision,recipient,original,revision FROM history_corrections
        WHERE owner_id=? AND space_id=? AND registration_id=? AND op_key=?",
            params![o, s, c.registration, key],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            },
        )
        .optional()
        .map_err(db_error)?;
    let Some((edge, kind, recipient, raw, revision)) = row else {
        return Ok(Value::Null);
    };
    if (action_name == "history.correct") != (kind == "replace") {
        return Err(CONFLICT);
    }
    let name = format!("{action_name}.{edge}");
    let id = digest(&(o, s, None::<&str>, &name));
    let body: String = db
        .query_row(
            "SELECT payload_json FROM audit_logs WHERE owner_id=? AND space_id=?
        AND audit_id=? AND event_type=? AND task_id IS NULL AND privacy_mode='local_only'",
            params![o, s, id, name],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    let v: Value = serde_json::from_str(&body).map_err(|_| DENIED)?;
    let target = handle(o, s, &recipient, &raw);
    if v["request_digest"] != hash {
        return Err(CONFLICT);
    }
    if v["target"] != target
        || v["revision"] != revision
        || !v["accepted_ms"].is_i64()
        || !v["result_digest"].as_str().is_some_and(|a| hex(a, 64))
    {
        return Err(DENIED);
    }
    Ok(
        json!({"status":"accepted","target":target,"revision":revision,"request_digest":hash,
        "accepted_ms":v["accepted_ms"],"result_digest":v["result_digest"]}),
    )
}
