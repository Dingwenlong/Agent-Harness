//! Session-local search. Handles point only to a range and its digest; no
//! selection is persisted, sent to the model, or converted into a send ticket.
use super::{reader::Reader, *};
use conversation::TextRange;
use std::collections::VecDeque;

mod source;
#[cfg(test)]
mod tests;

const HIDDEN: &str = "unavailable";
const TTL: Duration = Duration::from_secs(120);
const MAX_PROOFS: usize = 128;
const PAGE_BYTES: usize = 60 * 1024;

/// Recheck original access independently of the current correction head.
/// A superseded local goal can still be inspected or corrected again.
pub(in crate::local_tasks::store) fn correction_goal(
    db: &Connection,
    owner: &str,
    space: &str,
    session: &str,
    position: i64,
    version: i64,
) -> Result<Option<String>> {
    let anchored: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM history_local_anchor
           WHERE owner_id=?1 AND space_id=?2 AND session_id=?3
             AND json_extract(anchor,'$[1]')=?4 AND json_extract(anchor,'$[2]')=?5)",
            params![owner, space, session, position, version],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    if !anchored {
        return Ok(None);
    }
    Ok(source::visible(db, owner, space, session, position, version)?.map(source::Turn::into_goal))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Query {
    pub project_ref: String,
    pub source_session_ref: Option<String>,
    pub mode: String,
    pub query: Option<String>,
    pub cursor: Option<String>,
    pub source_ref: Option<String>,
    pub limit: usize,
}

#[derive(Clone)]
struct Position {
    priority: i64,
    touched: i64,
    session: String,
    position: i64,
    version: i64,
    role: usize,
}
enum Point {
    Page(Position),
    Message(TextRange),
}
struct Handle {
    key: String,
    until: Instant,
    point: Point,
}
#[derive(Default)]
pub struct History {
    scope: String,
    condition: String,
    handles: VecDeque<Handle>,
}

fn response(items: Vec<Value>, cursor: Option<String>, reason: &str) -> Value {
    let (provenance, availability) = match reason {
        "previous_missing" => ("unknown", "missing"),
        "version_changed" => ("unknown", "stale"),
        "source_unverified" => ("unverified", "available"),
        _ if items.is_empty() => ("unknown", "available"),
        _ => ("verified", "available"),
    };
    json!({"items":items,"cursor":cursor,"local_only":true,
        "provenance":provenance,"availability":availability,"reason_code":reason})
}

fn page(items: Vec<Value>, cursor: Option<String>) -> Value {
    let unverified = items.iter().any(|x| x["provenance"] != "verified");
    response(
        items,
        cursor,
        if unverified {
            "source_unverified"
        } else {
            "ok"
        },
    )
}

impl History {
    fn issue(&mut self, point: Point) -> Result<String> {
        let key = nonce()?;
        if self.handles.len() >= MAX_PROOFS {
            self.handles.pop_front();
        }
        self.handles.push_back(Handle {
            key: key.clone(),
            point,
            until: Instant::now() + TTL,
        });
        Ok(key)
    }
    fn get(&self, key: &str) -> Result<&Point> {
        self.handles
            .iter()
            .find(|h| h.key == key && h.until > Instant::now())
            .map(|h| &h.point)
            .ok_or(HIDDEN)
    }
    pub fn find(&mut self, reader: &Reader, q: Query) -> Result<Value> {
        let result = reader.read(&q.project_ref, |s, db, a| {
            let scope = digest(&(
                "history.read.v1",
                a.workspace(),
                a.instance_epoch(),
                a.connection_id(),
                a.registration(),
                a.authorization_epoch(),
                a.expires_at(),
                &s.owner,
                &q.project_ref,
            ));
            if scope != self.scope {
                *self = Self {
                    scope,
                    ..Default::default()
                };
            }
            self.handles.retain(|h| h.until > Instant::now());
            self.resolve(db, &s.owner, &q)
        });
        if result.is_err() {
            *self = Self::default()
        }
        result.map_err(|_| HIDDEN)
    }

    fn resolve(&mut self, db: &Connection, owner: &str, q: &Query) -> Result<Value> {
        let space = &q.project_ref;
        if !valid_id(space) || !(1..=20).contains(&q.limit) {
            return Err(HIDDEN);
        }
        if let Some(key) = &q.source_ref {
            if q.cursor.is_some() || q.query.is_some() || q.source_session_ref.is_some() {
                return Err(HIDDEN);
            }
            let Point::Message(range) = self.get(key)? else {
                return Err(HIDDEN);
            };
            if q.mode == "only_this" {
                self.handles.retain(|h| &h.key != key);
                return Ok(page(vec![], None));
            }
            if q.mode != "search" {
                return Err(HIDDEN);
            }
            return match source::locate(db, owner, space, range, key) {
                Ok(item) => Ok(page(vec![item], None)),
                Err(STALE) => {
                    self.handles.clear();
                    Ok(response(vec![], None, "version_changed"))
                }
                Err(e) => Err(e),
            };
        }
        if q.mode == "only_this"
            && q.cursor.is_none()
            && q.query.is_none()
            && q.source_session_ref.is_none()
        {
            *self = Self::default();
            return Ok(page(vec![], None));
        }
        let term = q.query.as_deref().unwrap_or_default();
        if term.len() > 256 || term.chars().any(char::is_control) {
            return Err(HIDDEN);
        }
        let condition = digest(&(&q.mode, &q.source_session_ref, term, q.limit));
        if q.cursor.is_none() {
            self.condition = condition;
            self.handles.clear();
        } else if self.condition != condition {
            return Err(HIDDEN);
        }
        match (q.mode.as_str(), &q.source_session_ref) {
            ("previous", Some(session))
                if q.limit >= 2 && q.query.is_none() && q.cursor.is_none() && valid_id(session) =>
            {
                self.previous(db, owner, space, session)
            }
            ("search", None) => self.search(db, owner, space, term, q),
            _ => Err(HIDDEN),
        }
    }

    fn previous(
        &mut self,
        db: &Connection,
        owner: &str,
        space: &str,
        session: &str,
    ) -> Result<Value> {
        db.query_row("SELECT 1 FROM visible_sessions WHERE owner_id=? AND space_id=? AND session_id=? AND archived=0",
            [owner,space,session],|_|Ok(())).optional().map_err(db_error)?.ok_or(HIDDEN)?;
        // Select the physical tail before any source eligibility test.
        let tail=db.query_row("SELECT position,version FROM session_turns WHERE owner_id=? AND space_id=? AND session_id=?
             ORDER BY position DESC,version DESC LIMIT 1",[owner,space,session],
             |r| Ok((r.get(0)?,r.get(1)?))).optional().map_err(db_error)?;
        if let Some((pos, version)) = tail {
            // A visible CTSK 8 turn can prove a task input or two legacy
            // strings, but never a receipt binding a complete Q/A pair.
            // Only search may offer the individually eligible originals.
            source::visible(db, owner, space, session, pos, version)?;
        }
        Ok(response(vec![], None, "previous_missing"))
    }

    fn search(
        &mut self,
        db: &Connection,
        owner: &str,
        space: &str,
        term: &str,
        q: &Query,
    ) -> Result<Value> {
        let start = match &q.cursor {
            Some(key) => match self.get(key)? {
                Point::Page(p) => Some(p.clone()),
                _ => return Err(HIDDEN),
            },
            None => None,
        };
        // The cursor refers to the last inspected role, not a count or an
        // offset. Include that turn once more if it has another role.
        // A local correction promotes only the goal. Split that turn into
        // two visits: its goal in the priority pass and its unverified
        // response in chronological order. Keep ordinary turns together.
        let corrected = if db
            .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .map_err(db_error)?
            == 11
        {
            "SELECT c.session_id,json_extract(c.anchor,'$[1]'),json_extract(c.anchor,'$[2]')
             FROM history_local_choice c JOIN history_heads d USING(owner_id,space_id,residence,purpose,recipient)
             WHERE c.owner_id=?1 AND c.space_id=?2 AND d.decision='replace' AND d.replacement=c.anchor"
        } else {
            "SELECT NULL,NULL,NULL WHERE 0"
        };
        let mut select=db.prepare(&format!("WITH matches AS (
           SELECT h.touched,t.session_id,t.position,t.version,
             (t.session_id,t.position,t.version) IN ({corrected}) AS promoted
           FROM visible_sessions h JOIN session_turns t USING(owner_id,space_id,session_id)
           WHERE h.owner_id=?1 AND h.space_id=?2 AND h.archived=0
           AND t.version=(SELECT max(v.version) FROM session_turns v
             WHERE v.owner_id=t.owner_id AND v.space_id=t.space_id AND v.session_id=t.session_id AND v.position=t.position)
           )
           SELECT touched,session_id,position,version,priority,promoted FROM matches
           CROSS JOIN (SELECT 1 AS priority UNION ALL SELECT 0)
           WHERE (priority=0 OR promoted)
             AND (?3 IS NULL OR (priority,touched,session_id,position,version)<=(?3,?4,?5,?6,?7))
           ORDER BY priority DESC,touched DESC,session_id DESC,position DESC,version DESC LIMIT 256")).map_err(db_error)?;
        let mut rows = select
            .query(params![
                owner,
                space,
                start.as_ref().map(|s| s.priority),
                start.as_ref().map(|s| s.touched),
                start.as_ref().map(|s| &s.session),
                start.as_ref().map(|s| s.position),
                start.as_ref().map(|s| s.version)
            ])
            .map_err(db_error)?;
        let mut last = None;
        let mut items = vec![];
        let mut scanned = 0;
        let mut bytes = 0;
        while let Some(r) = rows.next().map_err(db_error)? {
            scanned += 1;
            let mut p = Position {
                priority: r.get(4).map_err(db_error)?,
                touched: r.get(0).map_err(db_error)?,
                session: r.get(1).map_err(db_error)?,
                position: r.get(2).map_err(db_error)?,
                version: r.get(3).map_err(db_error)?,
                role: 0,
            };
            let Some(turn) = source::visible(db, owner, space, &p.session, p.position, p.version)?
            else {
                p.role = 1;
                last = Some(p);
                continue;
            };
            let promoted: bool = r.get(5).map_err(db_error)?;
            let first = start
                .as_ref()
                .filter(|s| {
                    s.priority == p.priority
                        && s.touched == p.touched
                        && s.session == p.session
                        && s.position == p.position
                        && s.version == p.version
                })
                .map_or(usize::from(promoted && p.priority == 0), |s| s.role + 1);
            let end = if p.priority == 1 { 1 } else { 2 };
            for role in first..end {
                p.role = role;
                if let Some((mut item, range)) = turn.fragment(db, owner, space, role, term)? {
                    let n = serde_json::to_vec(&item).map_err(|_| HIDDEN)?.len() + 100;
                    if items.len() == q.limit || bytes + n > PAGE_BYTES {
                        return Ok(page(
                            items,
                            Some(self.issue(Point::Page(last.ok_or(HIDDEN)?))?),
                        ));
                    }
                    bytes += n;
                    item["source_ref"] = json!(self.issue(Point::Message(range))?);
                    items.push(item);
                }
                last = Some(p.clone());
            }
        }
        let cursor = if scanned == 256 {
            last.map(|p| self.issue(Point::Page(p))).transpose()?
        } else {
            None
        };
        Ok(page(items, cursor))
    }
}
