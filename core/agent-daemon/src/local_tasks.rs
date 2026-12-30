//! Private task_space_v1 pipe. The native picker guard returns identity only.
#[cfg(windows)]
pub(crate) mod directory;
#[cfg(windows)]
mod selection;
use agent_proto::local_tasks::{hex, Draft, PlanCopy, Result, Source};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};

pub(crate) use agent_storage::local_tasks::store::context::valid_cases;
use agent_storage::local_tasks::store::{self, Store};

const INVALID: &str = "ERR_INVALID_REQUEST";

#[cfg(windows)]
pub(crate) fn detached_learning(
    tasks: &crate::desktop::Tasks,
    body: &str,
) -> Result<Option<Value>> {
    if body.len() > 8 * 1024 * 1024 {
        return Err(INVALID);
    }
    let Request::Learning {
        space,
        session,
        kind,
        input,
    } = serde_json::from_str(body).map_err(|_| INVALID)?
    else {
        return Err(INVALID);
    };
    let Some(access) = tasks.method_access(&space)? else {
        return Ok(None);
    };
    let row = access.learning(&tasks.authority, &space, &session, &kind, input)?;
    store::events::notify();
    Ok(Some(row))
}

pub(crate) fn capabilities() -> Value {
    json!({"capability":"task_space_v1","capabilities":["agent_console_read_v1","conversation_read_v1"]})
}

#[derive(Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
enum Request {
    #[cfg(windows)]
    #[serde(rename = "profile.prepare")]
    Prepare {},
    #[serde(rename = "task_space_v1")]
    Open { owner: String, create: bool },
    #[serde(rename = "dispatch.inspect")]
    DispatchInspect { space: String, id: String },
    #[serde(rename = "dispatch.receipt")]
    DispatchReceipt {
        hold: bool,
        input: store::dispatch::Command,
    },
    #[serde(rename = "space.list")]
    List {},
    #[serde(rename = "directory.scope")]
    DirectoryScope { space: String },
    #[serde(rename = "console.snapshot")]
    ConsoleSnapshot {
        space: String,
        filter: store::console::Filter,
        cursor: Option<store::console::Cursor>,
    },
    #[serde(rename = "console.detail")]
    ConsoleDetail {
        space: String,
        filter: store::console::Filter,
        cursor: store::console::Cursor,
        id: String,
    },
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
    #[serde(rename = "session.conversations")]
    ProjectConversations {
        space: String,
        archived: bool,
        before: Option<i64>,
    },
    #[serde(rename = "session.open")]
    ReadSession {
        space: String,
        id: String,
        before: Option<i64>,
    },
    #[serde(rename = "session.execution")]
    Execution {
        space: String,
        session: String,
        id: String,
        turn: Option<(i64, i64)>,
        records: bool,
    },
    #[serde(rename = "session.excerpts")]
    Excerpts {
        space: String,
        session: String,
        ranges: Vec<store::conversation::TextRange>,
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
    #[cfg(windows)]
    #[serde(rename = "selection.guard")]
    Guard {
        space: Option<String>,
        session: Option<String>,
        permit: String,
        files: Vec<String>,
        directory: Option<String>,
    },
    #[serde(rename = "context.command")]
    Context { input: Value },
    #[serde(rename = "personal.memory")]
    PersonalMemory { input: Value },
    #[serde(rename = "session.learning")]
    Learning {
        space: String,
        session: String,
        kind: String,
        input: Value,
    },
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
    PlanPermission {
        space: Option<String>,
        session: Option<String>,
    },
    #[serde(rename = "plan.save")]
    PlanSave {
        plan: PlanCopy,
        space: Option<String>,
        session: Option<String>,
    },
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
        #[serde(default)]
        controlled: bool,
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

fn valid(d: &Draft) -> bool {
    [&d.id, &d.space, &d.session].iter().all(|s| hex(s, 32)) && d.revision > 0
}

fn request(db: &mut Option<Store>, path: &Path, r: Request) -> Result<Value> {
    use Request::*;
    #[cfg(windows)]
    if let Prepare {} = r {
        if !path.ends_with("project-tasks/tasks.sqlite3") || !path.is_absolute() {
            return Err(INVALID);
        }
        crate::personal::vault::prepare_tasks(path.parent().ok_or(INVALID)?)?;
        return Ok(json!({"ready":true}));
    }
    if let Open { owner, create } = r {
        if db.is_some() || !hex(&owner, 32) {
            return Err(INVALID);
        }
        *db = Some(Store::open_with(
            path,
            &owner,
            create,
            agent_kernel::local_tasks::executors(crate::chief::project_cases),
        )?);
        return Ok(capabilities());
    }
    let db = db.as_mut().ok_or("ERR_SCOPE_INVALID")?;
    match r {
        #[cfg(windows)]
        Prepare {} => Err(INVALID),
        List {} => db.list(),
        DirectoryScope { space } => db.directory_scope(&space),
        ConsoleSnapshot {
            space,
            filter,
            cursor,
        } => db.console_snapshot(&space, filter, cursor),
        ConsoleDetail {
            space,
            filter,
            cursor,
            id,
        } => db.console_detail(&space, filter, cursor, &id),
        TaskPage { after } => db.list_page(after, true),
        Sessions {
            space,
            archived,
            before,
        } => db.sessions(space.as_deref(), archived, before),
        ProjectConversations {
            space,
            archived,
            before,
        } => db.project_conversations(&space, archived, before),
        ReadSession { space, id, before } => db.open_session(&space, &id, before),
        Execution {
            space,
            session,
            id,
            turn,
            records,
        } => db.execution(&space, &session, &id, turn, records),
        Excerpts {
            space,
            session,
            ranges,
        } => db.excerpts(&space, &session, &ranges),
        SaveSession { input } => db.write_session(input),
        Archive {
            space,
            id,
            generation,
            archived,
        } => db.archive(&space, &id, generation, archived),
        Files {} => db.files(),
        #[cfg(windows)]
        Guard {
            space,
            session,
            permit,
            files,
            directory,
        } => {
            if !hex(&permit, 64)
                || db.planning_permit_for(space.as_deref(), session.as_deref())? != permit
            {
                return Err("ERR_POLICY_CHANGED");
            }
            let root = path.parent().and_then(Path::parent).ok_or(INVALID)?;
            selection::guard(root, &files, directory.as_deref())
        }
        Context { input } => db.context(input),
        PersonalMemory { input } => db.personal_memory(input),
        Learning {
            space,
            session,
            kind,
            input,
        } => db.learning(&space, &session, &kind, input),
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
        PlanPermission { space, session } => {
            db.planning_permit_for(space.as_deref(), session.as_deref())
        }
        PlanSave {
            plan,
            space,
            session,
        } => db.save_plan_for(plan, space.as_deref(), session.as_deref()),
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
        DispatchInspect { space, id } if hex(&space, 32) && hex(&id, 32) => {
            db.dispatch_inspect(&space, &id)
        }
        DispatchReceipt { hold, input } => db.dispatch(hold, input, true),
        LoopStart {
            id,
            space,
            sources,
            controlled,
        } if hex(&id, 32) && hex(&space, 32) => db.start_loop(&space, &id, sources, controlled),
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

/// One owner-bound task ledger, shared by the daemon's multiplexed service
/// and the standalone compatibility pipe.
pub(crate) struct Service {
    path: PathBuf,
    db: Option<Store>,
    // Rotated under the same catalog lock as Studio's first open. The
    // event pump only keeps the old flag, never a reference to the lock.
    pub(crate) studio_epoch: std::sync::Arc<std::sync::atomic::AtomicBool>,
    #[cfg(windows)]
    linked: Option<crate::runtime::Ledger>,
}
impl Service {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self {
            path,
            db: None,
            studio_epoch: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
            #[cfg(windows)]
            linked: None,
        }
    }
    #[cfg(windows)]
    pub fn attach(&mut self, ledger: crate::runtime::Ledger) {
        self.linked = Some(ledger)
    }
    pub(crate) fn store(&self) -> Result<&Store> {
        self.db.as_ref().ok_or("ERR_SCOPE_INVALID")
    }
    #[cfg(windows)]
    pub(crate) fn checklist(&mut self) -> Result<&mut Store> {
        let ledger = self.linked.as_mut().ok_or("ERR_SCOPE_INVALID")?;
        ledger.pins.verify()?;
        self.db
            .as_mut()
            .or(ledger.store.as_mut())
            .ok_or("ERR_SCOPE_INVALID")
    }
    pub(crate) fn store_mut(&mut self) -> Result<&mut Store> {
        #[cfg(windows)]
        if let Some(ledger) = self.linked.as_ref() {
            ledger.pins.verify().map_err(|_| "ERR_SCOPE_INVALID")?;
        }
        self.db.as_mut().ok_or("ERR_SCOPE_INVALID")
    }
    pub(crate) fn handle_as(
        &mut self,
        input: &[u8],
        caller: &agent_storage::local_tasks::authority::ExecutionAuthority,
    ) -> Result<Value> {
        if let Some(db) = self.db.as_mut() {
            db.bind_authority(caller.clone());
        }
        self.handle(input)
    }
    pub(crate) fn binding(&self) -> Option<String> {
        self.db.as_ref().map(|s| s.owner().to_owned())
    }
    pub(crate) fn handle(&mut self, input: &[u8]) -> Result<Value> {
        if input.len() > 8 * 1024 * 1024 {
            return Err(INVALID);
        }
        let command = serde_json::from_slice(input).map_err(|_| INVALID)?;
        #[cfg(windows)]
        if let Some(ledger) = self.linked.as_mut() {
            ledger.pins.verify().map_err(|_| "ERR_SCOPE_INVALID")?;
            match &command {
                Request::Prepare {} => return Ok(json!({"ready":true})),
                Request::Open { owner, create } => {
                    if self.db.is_some() {
                        return Err(INVALID);
                    }
                    if *create || *owner != ledger.owner {
                        return Err("ERR_SCOPE_INVALID");
                    }
                    let store = ledger.store.as_mut().ok_or(INVALID)?;
                    store.bind_authority(ledger.authority.clone());
                    // CTSK 11 may need a live Lite gate and a directory
                    // reader. Channel::negotiate also runs on reattachment.
                    if store.schema_version()? != 11 {
                        store.resume_verified_desktop()?;
                    }
                    self.db = ledger.store.take();
                    return Ok(capabilities());
                }
                _ => {}
            }
        }
        let result = request(&mut self.db, &self.path, command);
        if result.is_ok() {
            store::events::notify();
        }
        result
    }
}

pub(super) fn serve(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    let (root, _guard, ledger) = crate::runtime::managed(path, false).map_err(io::Error::other)?;
    #[cfg(windows)]
    let path = root.path.join("project-tasks/tasks.sqlite3");
    let mut service = Service::new(path.to_owned());
    #[cfg(windows)]
    struct End(agent_storage::local_tasks::authority::ExecutionAuthority);
    #[cfg(windows)]
    impl Drop for End {
        fn drop(&mut self) {
            self.0.disconnect()
        }
    }
    #[cfg(windows)]
    let _end = End(ledger.authority.clone());
    #[cfg(windows)]
    service.attach(ledger);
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
        let reply = service.handle(&line);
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
    fn service_is_send_and_rejects_unbound_commands() {
        fn assert_send<T: Send>() {}
        assert_send::<Service>();
        let mut service = Service::new(":memory:".into());
        assert_eq!(service.binding(), None);
        assert_eq!(
            service.handle(br#"{"op":"space.list"}"#),
            Err("ERR_SCOPE_INVALID")
        );
        assert_eq!(
            service.handle(br#"{"op":"personal.memory","input":{"action":"read"}}"#),
            Err("ERR_SCOPE_INVALID")
        );
        assert_eq!(
            service.handle(br#"{"op":"task_space_v1","owner":"x","create":true}"#),
            Err(INVALID)
        );
        assert_eq!(service.binding(), None);
    }
    #[test]
    fn rejects_foreign_fields_and_rebinding() {
        for s in [
            r#"{"op":"personal.memory","input":{"action":"read"},"owner":"forged"}"#,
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
