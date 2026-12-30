//! Explicit, local-only recall. Rebuild the authorized set even when the last
//! baseline matches: a digest is not proof of possession or continuing access.
use super::*;
use agent_proto::local_tasks::{disclosure_chars, memory_body};

const REQUIRED: &str = "required_context_unavailable";
const CAPS: [usize; 4] = [1024, 2048, 2048, 8192];
const COUNTS: [usize; 4] = [4, 2, 1, 1];

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    target: String,
    revision: i64,
    required: bool,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Budget {
    purpose: String,
    total: usize,
    execution: usize,
    output: usize,
    layers: [usize; 4],
    items: Vec<Selection>,
}
impl Budget {
    pub(super) fn valid(&self) -> bool {
        self.purpose == "local_review"
            && self.total <= 16384
            && self.execution > 0
            && self.output > 0
            && self.layers[0] > 0
            && self.layers.windows(2).all(|w| w[0] != 0 || w[1] == 0)
            && (1..=4).contains(&self.items.len())
            && self.items.iter().enumerate().all(|(i, item)| {
                hex(&item.target, 64)
                    && item.revision > 0
                    && !self.items[..i]
                        .iter()
                        .any(|first| first.target == item.target)
            })
    }
}

struct Source {
    content: String,
    usage: String,
    attribution: bool,
    // Only the immediate, accepted evidence may be opened. Restriction
    // edges still participate in d.live() but do not confer read access.
    credit: Option<(String, i64)>,
    result: Value,
}
impl Source {
    fn bind(d: &Domain, item: &Selection) -> Result<Self> {
        let missing = if item.required { REQUIRED } else { STALE };
        let head = d.head(&item.target)?.ok_or(missing)?;
        if head["revision"] != item.revision
            || !matches!(head["kind"].as_str(), Some("attribution" | "memory"))
            || !matches!(
                head["action"].as_str(),
                Some("learning.propose" | "memory.correct")
            )
        {
            return Err(missing);
        }
        let body = d.live(&head)?.ok_or(missing)?;
        let content = body["content"].as_str().ok_or(missing)?;
        if !memory_body(content) {
            return Err(missing);
        }
        let usage = body["conditions"].as_str().ok_or(missing)?;
        let credit = if head["kind"] == "attribution" {
            Some((item.target.clone(), item.revision))
        } else if let Some(source) = body["restrictions"].as_str().filter(|s| !s.is_empty()) {
            let rev: i64 = d.db.prepare_cached(
                "SELECT source_rev FROM learning_input WHERE owner_id=? AND space_id=? AND target=?
                 AND revision=? AND ordinal=1 AND purpose='evidence' AND source=?"
            ).map_err(db_error)?.query_row(
                params![d.owner,d.space,item.target,item.revision,source], |row|row.get(0)
            ).optional().map_err(db_error)?.ok_or(missing)?;
            let source_head = d.head(source)?.ok_or(missing)?;
            if source_head["kind"] != "attribution"
                || source_head["revision"] != rev
                || d.live(&source_head)?.is_none()
            {
                return Err(missing);
            }
            Some((source.to_owned(), rev))
        } else {
            None
        };
        if usage != "note" && !(usage == "detail" && credit.is_some()) {
            return Err(missing);
        }
        Ok(Self {
            content: content.to_owned(),
            usage: usage.to_owned(),
            attribution: head["kind"] == "attribution",
            credit,
            result: head["result"].clone(),
        })
    }

    fn payload(&self, d: &Domain, level: usize) -> Result<Value> {
        match level {
            0 => {
                let text = self
                    .content
                    .trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
                Ok(json!({"hint":text.chars().take(48).collect::<String>(),
                    "shortened":text.chars().count()>48}))
            }
            1 if !self.attribution => Ok(json!({"method":self.content})),
            1 => {
                let (root, _, _) = self.root(d)?;
                let (draft, execution, _) = lifecycle::current(d.db, d.owner, &d.space, &root)?;
                // Only the verified operation and tool sequence, never tool arguments.
                let mut q = d.db.prepare_cached(
                    "SELECT tool_name FROM tool_journal WHERE owner_id=? AND space_id=? AND task_id=?
                     AND execution_id=? AND privacy_mode='local_only' AND state='completed'
                     ORDER BY step,call_ordinal LIMIT 129"
                ).map_err(db_error)?;
                let steps = q
                    .query_map(params![d.owner, d.space, root, execution], |row| {
                        row.get::<_, String>(0)
                    })
                    .map_err(db_error)?
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .map_err(db_error)?;
                if steps.len() > 128 || !visible(&draft.action) || steps.iter().any(|s| !visible(s))
                {
                    return Err(REQUIRED);
                }
                Ok(json!({"method":draft.action,"steps":steps}))
            }
            2 => Ok(json!({
                "condition": if self.usage=="detail" {"local_checklist"} else if self.credit.is_some() {"accepted_group"} else {"local_note"},
                "except": if self.credit.is_some() {"withdrawn_source"} else {"different_scope"}
            })),
            3 if self.credit.is_none() => Ok(json!({"original":self.content})),
            3 => {
                let (root, acceptance, evaluation) = self.root(d)?;
                let detail = lifecycle::detail(d.db, d.owner, &d.space, &root)?;
                let goal = detail["goal"].as_str().ok_or(REQUIRED)?;
                let receipt = detail["evidence"].as_str().ok_or(REQUIRED)?;
                let count = detail["artifacts"].as_array().ok_or(REQUIRED)?.len();
                if !visible(goal) || !visible(receipt) || count == 0 {
                    return Err(REQUIRED);
                }
                Ok(json!({"goal":goal,"receipt":receipt,"count":count,
                    "acceptance":acceptance,"evaluation":evaluation}))
            }
            _ => Err(INVALID),
        }
    }

    fn root(&self, d: &Domain) -> Result<(String, i64, i64)> {
        let (id, rev) = self.credit.as_ref().ok_or(REQUIRED)?;
        d.db.prepare_cached(
            "SELECT root_id,acceptance_revision,evaluation_revision FROM learning_current
             WHERE owner_id=? AND space_id=? AND target=? AND revision=? AND root_id=task_id",
        )
        .map_err(db_error)?
        .query_row(params![d.owner, d.space, id, rev], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()
        .map_err(db_error)?
        .ok_or(REQUIRED)
    }
}

fn visible(s: &str) -> bool {
    disclosure_chars(s) && s.chars().any(|c| !c.is_whitespace() && c != '\u{feff}')
}

pub(super) fn explain(d: &Domain, c: &Caller) -> Result<Value> {
    if !c.enabled || !enabled(d.db)? {
        return Err(DENIED);
    }
    let b = d.request.budget.as_ref().ok_or(INVALID)?;
    // Check all heads and the entire upstream graph before revealing even a
    // coverage count. Required misses take precedence over stale optional
    // references, but frame indices and the baseline retain request order.
    let mut sources = Vec::with_capacity(b.items.len());
    for required in [true, false] {
        for (index, item) in b.items.iter().enumerate() {
            if item.required == required {
                sources.push((index, Source::bind(d, item)?));
            }
        }
    }
    sources.sort_unstable_by_key(|(index, _)| *index);
    // The JSON array itself is mandatory even when every optional frame
    // is omitted. Reserve its brackets from L0 and the total up front.
    const BRACKETS: usize = "[]".len();
    if b.layers[0] < BRACKETS {
        return Err(REQUIRED);
    }
    let mut remaining = b
        .total
        .checked_sub(b.execution)
        .and_then(|n| n.checked_sub(b.output))
        .and_then(|n| n.checked_sub(BRACKETS))
        .ok_or(REQUIRED)?;
    let mut bytes = [BRACKETS, 0, 0, 0];
    let mut counts = [0; 4];
    let mut depth = vec![0; b.items.len()];
    let mut frames = vec![];
    for required in [true, false] {
        for (level, limit) in b.layers.iter().enumerate().take_while(|(_, n)| **n > 0) {
            for (index, item) in b.items.iter().enumerate() {
                if item.required != required || depth[index] != level {
                    continue;
                }
                let available = (*limit).min(CAPS[level]) - bytes[level];
                if counts[level] < COUNTS[level] && available.min(remaining) > 0 {
                    let body = match sources[index].1.payload(d, level) {
                        Err(REQUIRED) if !required => continue,
                        v => v?,
                    };
                    let frame =
                        json!({"index":index,"revision":item.revision,"level":level,"body":body});
                    let cost = frame.to_string().len() + usize::from(!frames.is_empty());
                    if cost <= available.min(remaining) {
                        bytes[level] += cost;
                        counts[level] += 1;
                        remaining -= cost;
                        depth[index] += 1;
                        frames.push(frame);
                        continue;
                    }
                }
                if required {
                    return Err(REQUIRED);
                }
            }
        }
    }
    let revisions = sources.iter().map(|(_, s)| &s.result).collect::<Vec<_>>();
    let baseline = digest(&(
        "memory.local.v1",
        &c.workspace,
        &c.registration,
        d.seal(),
        d.session_generation,
        transition::gate(d.db, d.owner, &d.space)?,
        b,
        revisions,
        &frames,
    ));
    if !enabled(d.db)? {
        return Err(DENIED);
    }
    Ok(
        json!({"frames":frames,"coverage":counts,"bytes":bytes,"remaining":remaining,
        "baseline":baseline,"mode":"full"}),
    )
}
