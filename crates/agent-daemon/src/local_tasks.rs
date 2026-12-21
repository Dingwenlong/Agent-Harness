//! Private task_space_v1 pipe. No Studio, model, filesystem or credential commands.
use agent_proto::{digest, sha256};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{self, BufRead, Read, Write};
use std::path::Path;

mod execute;
mod store;
use execute::{criterion, produce};
pub(crate) use store::context::valid_cases;
use store::Store;

type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "ERR_INVALID_REQUEST";

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    name: String,
    text: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OutcomeBinding {
    index: usize,
    artifact: String,
    version: i64,
    hash: String,
    decision: i64,
    purpose: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    generation: Option<i64>,
    id: String,
    space: String,
    session: String,
    revision: i64,
    mode: String,
    action: String,
    goal: String,
    sources: Vec<Source>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    bindings: Vec<OutcomeBinding>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    knowledge: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    delivery: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    policy: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    executor: Option<String>,
}
// Only the trusted personal channel may hand an accepted, re-read answer to
// the local ledger. No account label, credential or executable tool payload.
#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct PlanCopy {
    origin: String,
    goal: String,
    answer: String,
}
struct Output {
    output: String,
    filename: String,
    evidence: String,
}

#[derive(Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
enum Request {
    #[serde(rename = "task_space_v1")]
    Open { owner: String, create: bool },
    #[serde(rename = "space.list")]
    List {},
    #[serde(rename = "space.page")]
    TaskPage {
        after: Option<(i64, String, String)>,
    },
    #[serde(rename = "session.list")]
    Sessions {
        space: Option<String>,
        archived: bool,
        before: Option<i64>,
    },
    #[serde(rename = "session.open")]
    ReadSession {
        space: String,
        id: String,
        before: Option<i64>,
    },
    #[serde(rename = "session.save")]
    SaveSession { input: store::SessionWrite },
    #[serde(rename = "session.archive")]
    Archive {
        space: String,
        id: String,
        generation: i64,
        archived: bool,
    },
    #[serde(rename = "task.files")]
    Files {},
    #[serde(rename = "context.command")]
    Context { input: Value },
    #[serde(rename = "outcome.command")]
    Outcome { input: Value },
    #[serde(rename = "projection.command")]
    Projection { input: Value },
    #[serde(rename = "transition.command")]
    Transition { input: Value },
    #[serde(rename = "space.create")]
    Create { id: String, name: String },
    #[serde(rename = "task.mode.preview")]
    Preview { draft: Draft },
    #[serde(rename = "task.mode.submit")]
    Submit { draft: Draft, digest: String },
    #[serde(rename = "plan.permission")]
    PlanPermission {},
    #[serde(rename = "plan.save")]
    PlanSave { plan: PlanCopy },
    #[serde(rename = "plan.preview")]
    PlanPreview {
        id: String,
        space: String,
        sources: Vec<Source>,
    },
    #[serde(rename = "plan.submit")]
    PlanSubmit {
        id: String,
        space: String,
        sources: Vec<Source>,
        digest: String,
    },
    #[serde(rename = "loop.source")]
    LoopSource { id: String, space: String },
    #[serde(rename = "loop.start")]
    LoopStart {
        id: String,
        space: String,
        sources: Vec<Source>,
    },
    #[serde(rename = "loop.mark")]
    LoopMark {
        space: String,
        id: String,
        stage: String,
        step: Option<i64>,
    },
    #[serde(rename = "loop.step")]
    LoopStep {
        id: String,
        space: String,
        action: String,
        reason: Option<String>,
    },
    #[serde(rename = "task.receipt")]
    Receipt { input: store::Control },
    #[serde(rename = "task.control")]
    Control { input: store::Control },
    #[serde(rename = "task.detail")]
    Detail { space: String, id: String },
    #[serde(rename = "task.review")]
    Review {
        space: String,
        id: String,
        revision: i64,
        hash: String,
        accept: bool,
    },
}

fn hex(s: &str, size: usize) -> bool {
    s.len() == size
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
fn valid(d: &Draft) -> bool {
    [&d.id, &d.space, &d.session].iter().all(|s| hex(s, 32)) && d.revision > 0
}

fn request(db: &mut Option<Store>, path: &Path, r: Request) -> Result<Value> {
    use Request::*;
    if let Open { owner, create } = r {
        if db.is_some() || !hex(&owner, 32) {
            return Err(INVALID);
        }
        *db = Some(Store::open(path, &owner, create)?);
        return Ok(json!({"capability":"task_space_v1"}));
    }
    let db = db.as_mut().ok_or("ERR_SCOPE_INVALID")?;
    match r {
        List {} => db.list(),
        TaskPage { after } => db.list_page(after, true),
        Sessions {
            space,
            archived,
            before,
        } => db.sessions(space.as_deref(), archived, before),
        ReadSession { space, id, before } => db.open_session(&space, &id, before),
        SaveSession { input } => db.write_session(input),
        Archive {
            space,
            id,
            generation,
            archived,
        } => db.archive(&space, &id, generation, archived),
        Files {} => db.files(),
        Context { input } => db.context(input),
        Outcome { input } => db.outcomes(input),
        Projection { input } => db.projections(input),
        Transition { input } => db.transition(input),
        Create { id, name } if hex(&id, 32) => db.create_space(&id, &name),
        Preview { draft } if valid(&draft) && draft.generation.is_some() => {
            db.preview(&store::context::route(draft))
        }
        Submit { draft, digest }
            if valid(&draft) && draft.generation.is_some() && hex(&digest, 64) =>
        {
            db.submit(&store::context::route(draft), &digest)
        }
        PlanPermission {} => db.planning_permit(),
        PlanSave { plan } => db.save_plan(plan),
        PlanPreview { id, space, sources } if hex(&id, 32) && hex(&space, 32) => {
            db.preview_plan(&space, &id, sources)
        }
        PlanSubmit {
            id,
            space,
            sources,
            digest,
        } if hex(&id, 32) && hex(&space, 32) && hex(&digest, 64) => {
            db.submit_plan(&space, &id, sources, &digest)
        }
        LoopSource { id, space } if hex(&id, 32) && hex(&space, 32) => db.loop_source(&space, &id),
        LoopStart { id, space, sources } if hex(&id, 32) && hex(&space, 32) => {
            db.loop_start(&space, &id, sources)
        }
        LoopMark {
            space,
            id,
            stage,
            step,
        } if hex(&id, 32) && hex(&space, 32) => db.mark_loop(&space, &id, &stage, step),
        LoopStep {
            id,
            space,
            action,
            reason,
        } if hex(&id, 32) && hex(&space, 32) => {
            db.loop_step(&space, &id, &action, reason.as_deref())
        }
        Receipt { input } => db.receipt(input),
        Control { input } => db.control_async(input),
        Detail { space, id } if hex(&space, 32) && hex(&id, 32) => db.detail(&space, &id),
        Review {
            space,
            id,
            revision,
            hash,
            accept,
        } if hex(&space, 32) && hex(&id, 32) && hex(&hash, 64) && revision > 0 => {
            db.review(&space, &id, revision, &hash, accept)
        }
        _ => Err(INVALID),
    }
}

pub(super) fn serve(path: &Path) -> io::Result<()> {
    let mut db = None;
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    loop {
        let mut line = Vec::new();
        if input
            .by_ref()
            .take(8 * 1024 * 1024)
            .read_until(b'\n', &mut line)?
            == 0
        {
            return Ok(());
        }
        if line.last() != Some(&b'\n') {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let reply = serde_json::from_slice(&line)
            .map_err(|_| INVALID)
            .and_then(|r| request(&mut db, path, r));
        let encoded = match reply {
            Ok(data) => json!({"ok":data}),
            Err(code) => json!({"error":code}),
        };
        writeln!(output, "{encoded}")?;
        output.flush()?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_foreign_fields_and_rebinding() {
        for s in [
            r#"{"op":"space.list","owner":"forged"}"#,
            r#"{"op":"task.files","owner":"forged"}"#,
            r#"{"op":"task.files","path":"notes.txt"}"#,
            r#"{"op":"task.detail","id":"x","space":"y","board":9}"#,
            r#"{"op":"task.review","id":"x","space":"s","hash":"h","revision":1,"accept":true,"accept":false}"#,
            r#"{"op":"plan.connect"}"#,
            r#"{"op":"plan.preview","space":"x","id":"y","sources":[],"action":"report"}"#,
            r#"{"op":"plan.save","plan":{"origin":"x","goal":"x","answer":"x","accepted":true}}"#,
            r#"{"op":"plan.submit","space":"x","id":"y","sources":[],"digest":"d","approved":true}"#,
            r#"{"op":"loop.source","space":"x","id":"y","owner":"forged"}"#,
            r#"{"op":"loop.start","space":"x","id":"y","sources":[],"answer":"forged"}"#,
            r#"{"op":"loop.step","space":"x","id":"y","action":"finish","sources":[]}"#,
            r#"{"op":"loop.step","space":"x","id":"y","action":"verify","passed":true}"#,
        ] {
            assert!(serde_json::from_str::<Request>(s).is_err());
        }
        assert!(request(&mut None, Path::new(":memory:"), Request::List {}).is_err());
        assert!(request(&mut None, Path::new(":memory:"), Request::Files {}).is_err());
    }
}
