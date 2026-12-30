//! Authenticated, stop-and-wait local checklist channel. The pipe owner never
//! lends a file or a responder to the write service. Reads use bounded WAL workers.
use super::*;
use agent_storage::local_tasks::{
    authority::ExecutionAuthority,
    store::{
        checklist::{
            self as local,
            reader::{Reader, Readers},
            recovery::Takeover,
        },
        dispatch, Store,
    },
};
use std::collections::HashMap;

mod events;
#[cfg(test)]
mod tests;
mod write;
pub(super) struct Work {
    service: Service,
    pub(super) readers: Readers,
    pub(super) owner: String,
    pending: Mutex<HashMap<String, String>>,
    #[cfg(test)]
    pub(super) lose_reply: AtomicBool,
    #[cfg(test)]
    pub(super) accepted: Mutex<Vec<(String, String, String, String)>>,
}
impl Work {
    pub(super) fn new(ledger: &Ledger, service: Service) -> Result<Self> {
        Ok(Self {
            service,
            readers: ledger.store.as_ref().ok_or(DENIED)?.checklist_readers()?,
            owner: ledger.owner.clone(),
            pending: Default::default(),
            #[cfg(test)]
            lose_reply: AtomicBool::new(false),
            #[cfg(test)]
            accepted: Default::default(),
        })
    }
    fn write<T>(
        &self,
        actor: &ExecutionAuthority,
        call: impl FnOnce(&mut Store) -> Result<T>,
    ) -> Result<T> {
        let mut service = self.service.lock().map_err(|_| DENIED)?;
        let db = service.checklist()?;
        actor.check()?;
        db.bind_authority(actor.clone());
        call(db)
    }
    fn write_with_methods<T>(
        &self,
        actor: &ExecutionAuthority,
        space: &str,
        call: impl FnOnce(&mut Store) -> Result<T>,
    ) -> Result<T> {
        actor.inspect(&actor.key(&self.owner, space, "", "", ""))?;
        let access = self
            .service
            .lock()
            .map_err(|_| DENIED)?
            .checklist()?
            .method_access(space)?;
        // Never retain the service lock over package reads or reuse the
        // preview snapshot across the native decision and step admission.
        let _prepared = access.map(|a| a.prepare(space)).transpose()?;
        self.write(actor, call)
    }
    pub(super) fn drain(&self) -> Result<()> {
        let mut service = self.service.lock().map_err(|_| DENIED)?;
        if let Ok(db) = service.checklist() {
            db.checklist_drain()?;
        }
        Ok(())
    }
    pub(super) fn transfer_ready(&self) -> Result<()> {
        if !self.pending.lock().map_err(|_| DENIED)?.is_empty() {
            return Err(BUSY);
        }
        let mut service = self.service.lock().map_err(|_| DENIED)?;
        if !service.checklist()?.checklist_transfer_ready()? {
            return Err(BUSY);
        }
        Ok(())
    }
}
#[derive(Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
enum Frame {
    #[serde(rename = "conversation.find")]
    Find { query: local::history::Query },
    #[serde(rename = "project.open")]
    Project {
        space: Option<String>,
        after_task: Option<String>,
        after_session: Option<String>,
    },
    #[serde(rename = "project.snapshot")]
    Snapshot { space: String },
    #[serde(rename = "events.next")]
    Next {
        space: String,
        cursor: String,
        wait_ms: u64,
    },
    #[serde(rename = "events.cancel")]
    Cancel { space: String, cursor: String },
    #[serde(rename = "input.stage")]
    Stage {
        space: String,
        mode: String,
        text: String,
        session_ref: Option<String>,
    },
    #[serde(rename = "task.prepare")]
    Prepare {
        space: String,
        input_ref: String,
        op_key: String,
    },
    #[serde(rename = "task.submit")]
    Submit {
        space: String,
        intent_ref: String,
        op_key: String,
        request_digest: String,
        intent_summary: Value,
    },
    #[serde(rename = "task.get")]
    Task {
        space: String,
        task_ref: String,
        takeover_op_key: Option<String>,
    },
    #[serde(rename = "artifact.get")]
    Artifact {
        space: String,
        task_ref: String,
        version: i64,
        hash: String,
    },
    #[serde(rename = "operation.get")]
    Operation {
        space: String,
        action: String,
        op_key: String,
        request_digest: String,
    },
    #[serde(rename = "dispatch.inspect")]
    Inspect {
        space: String,
        task_ref: String,
        op_key: String,
    },
    #[serde(rename = "dispatch.release")]
    Unhold {
        space: String,
        task_ref: String,
        op_key: String,
        request_digest: String,
        control_epoch: u64,
    },
    #[serde(rename = "dispatch.receipt")]
    DispatchReceipt {
        space: String,
        op_key: String,
        request_digest: String,
    },
    #[serde(rename = "task.takeover")]
    Takeover {
        space: String,
        task_ref: String,
        run_ref: String,
        expected_task_revision: i64,
        expected_gate_revision: i64,
        expected_control_epoch: u64,
        op_key: String,
        request_digest: String,
    },
    #[serde(rename = "run.renew")]
    Renew {
        run_ref: String,
        control_epoch: u64,
        proof: String,
    },
    #[serde(rename = "run.release")]
    Release { run_ref: String, control_epoch: u64 },
}
struct Input {
    key: String,
    session: Option<String>,
    text: String,
    until: Instant,
}
struct Intent {
    key: String,
    input: String,
    op: String,
    prepared: local::Prepared,
    until: Instant,
}
#[derive(Default)]
struct View {
    stream: Option<events::Stream>,
    history: local::history::History,
    session_until: Option<Instant>,
    space: String,
    refs: HashMap<String, (&'static str, String)>,
    input: Option<Input>,
    intent: Option<Intent>,
    leases: HashMap<String, u64>,
}
impl View {
    fn issue(&mut self, kind: &'static str, id: &str) -> Result<String> {
        if self.refs.len() >= 64 {
            return Err(BUSY);
        }
        let key = random(16)?;
        self.refs.insert(key.clone(), (kind, id.to_owned()));
        Ok(key)
    }
    fn resolve(&self, kind: &str, key: &str) -> Result<String> {
        self.refs
            .get(key)
            .filter(|(k, _)| *k == kind)
            .map(|(_, v)| v.clone())
            .ok_or(DENIED)
    }
    fn inside(&self, space: &str) -> Result<()> {
        if space.is_empty() || self.space != space {
            return Err(DENIED);
        }
        Ok(())
    }
    fn receipt(&mut self, mut v: Value) -> Result<Value> {
        if v.is_null() {
            return Ok(json!({"status":"unknown"}));
        }
        let id = v["task_id"].as_str().ok_or(DENIED)?;
        let token = self.issue("task_ref", id)?;
        v["task_ref"] = json!(token);
        v["status"] = json!("accepted");
        Ok(v)
    }
}
struct Session<'a> {
    state: &'a State,
    grant: Grant,
    pid: u32,
    actor: ExecutionAuthority,
    view: View,
}
impl Session<'_> {
    fn read<T: Send + 'static>(
        &self,
        call: impl FnOnce(Reader) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let pool = self.state.work.readers.clone();
        let a = self.actor.clone();
        self.state.reads.read(move || call(pool.open(&a)?))
    }
    fn project(
        &mut self,
        space: Option<String>,
        task: Option<String>,
        session: Option<String>,
    ) -> Result<Value> {
        let owner = &self.state.work.owner;
        let space = match &self.grant.project {
            Some(id) if space.as_ref().is_some_and(|s| s != id) => return Err(DENIED),
            Some(id) => id.clone(),
            None => space.unwrap_or_else(|| {
                agent_proto::digest(&("task_space_v1", owner, "home"))[..32].to_owned()
            }),
        };
        if task.is_some() || session.is_some() {
            self.view.inside(&space)?;
        }
        let t = task
            .map(|k| self.view.resolve("after_task", &k))
            .transpose()?;
        let s = session
            .map(|k| self.view.resolve("after_session", &k))
            .transpose()?;
        if !self.view.space.is_empty() && self.view.space != space {
            for (run, epoch) in std::mem::take(&mut self.view.leases) {
                self.actor.release(&run, epoch)?;
            }
            self.view = View::default();
        }
        let id = space.clone();
        let page = self.read(move |r| r.project_open(&id, t.as_deref(), s.as_deref(), 8))?;
        self.publish(space, page)
    }
    fn publish(&mut self, space: String, mut page: Value) -> Result<Value> {
        let mut view = View {
            space: space.clone(),
            session_until: Some(Instant::now() + Duration::from_secs(120)),
            ..Default::default()
        };
        for (items, field, cursor) in [
            ("sessions", "session_ref", "after_session"),
            ("tasks", "task_ref", "after_task"),
        ] {
            for row in page[items].as_array_mut().ok_or(DENIED)? {
                let token = view.issue(field, row["id"].as_str().ok_or(DENIED)?)?;
                row[field] = json!(token);
            }
            if let Some(id) = page[cursor].as_str() {
                page[cursor] = json!(view.issue(cursor, id)?)
            }
        }
        page["scope_id"] = json!(dispatch::project_scope(
            self.actor.workspace(),
            &self.state.work.owner,
            &space,
            self.actor.registration()
        ));
        view.leases = std::mem::take(&mut self.view.leases);
        self.view = view;
        Ok(page)
    }
    fn handle(&mut self, frame: Frame) -> Result<Value> {
        self.actor.check()?;
        match frame {
            Frame::Find { mut query } => {
                let mut history = std::mem::take(&mut self.view.history);
                let read = || {
                    if !self.grant.history {
                        return Err(DENIED);
                    }
                    self.view.inside(&query.project_ref)?;
                    if let Some(key) = &query.source_session_ref {
                        if !self.view.session_until.is_some_and(|t| Instant::now() < t) {
                            return Err(DENIED);
                        }
                        query.source_session_ref = Some(self.view.resolve("session_ref", key)?);
                    }
                    self.read(move |r| {
                        let page = history.find(&r, query)?;
                        Ok((page, history))
                    })
                };
                match read() {
                    Ok((page, history)) => {
                        self.view.history = history;
                        Ok(page)
                    }
                    Err(_) => Ok(json!({"type":"error","code":"unavailable"})),
                }
            }
            Frame::Project {
                space,
                after_task,
                after_session,
            } => self.project(space, after_task, after_session),
            Frame::Snapshot { space } => self.snapshot(space),
            Frame::Next {
                space,
                cursor,
                wait_ms,
            } => self.next(&space, cursor, wait_ms),
            Frame::Cancel { space, cursor } => self.cancel(&space, &cursor),
            Frame::Stage {
                space,
                mode,
                text,
                session_ref,
            } => {
                self.view.inside(&space)?;
                if text.trim().is_empty() || text.chars().count() > 500 {
                    return Err(INVALID);
                }
                let session = match (mode.as_str(), session_ref) {
                    ("new", None) => None,
                    ("existing", Some(k)) => Some(self.view.resolve("session_ref", &k)?),
                    _ => return Err(INVALID),
                };
                let key = random(16)?;
                self.view.input = Some(Input {
                    key: key.clone(),
                    session,
                    text,
                    until: Instant::now() + Duration::from_secs(120),
                });
                self.view.intent = None;
                Ok(json!({"input_ref":key}))
            }
            Frame::Prepare {
                space,
                input_ref,
                op_key,
            } => self.prepare(space, input_ref, op_key),
            Frame::Submit {
                space,
                intent_ref,
                op_key,
                request_digest,
                intent_summary,
            } => {
                self.view.inside(&space)?;
                let request = local::request_digest(
                    &self.actor,
                    &self.state.work.owner,
                    &space,
                    &op_key,
                    &intent_summary,
                )
                .and_then(|d| {
                    if d != request_digest {
                        return Err("idempotency_conflict");
                    }
                    Ok(write::Request::New {
                        intent_ref,
                        intent_summary,
                    })
                });
                self.commit(&space, &op_key, &request_digest, "task.submit", request)
            }
            Frame::Takeover {
                space,
                task_ref,
                run_ref,
                expected_task_revision,
                expected_gate_revision,
                expected_control_epoch,
                op_key,
                request_digest,
            } => {
                self.view.inside(&space)?;
                let request = self.view.resolve("task_ref", &task_ref).and_then(|id| {
                    let input = Takeover {
                        space: space.clone(),
                        id,
                        run_ref,
                        expected_task_revision,
                        expected_gate_revision,
                        expected_control_epoch,
                        op_key: op_key.clone(),
                        request_digest: request_digest.clone(),
                    };
                    input.verify(&self.actor, &self.state.work.owner)?;
                    Ok(write::Request::Resume(input))
                });
                self.commit(&space, &op_key, &request_digest, "task.takeover", request)
            }
            Frame::Inspect {
                space,
                task_ref,
                op_key,
            } => {
                self.view.inside(&space)?;
                let id = self.view.resolve("task_ref", &task_ref)?;
                let v = self.read(move |r| r.inspect_release(&space, &id, &op_key))?;
                Ok(
                    json!({"task_id":v["task_id"],"request_digest":v["request_digest"],"control_epoch":v["control_epoch"]}),
                )
            }
            Frame::Unhold {
                space,
                task_ref,
                op_key,
                request_digest,
                control_epoch,
            } => {
                self.view.inside(&space)?;
                let request = self
                    .view
                    .resolve("task_ref", &task_ref)
                    .map(|id| write::Request::Unhold { id, control_epoch });
                self.commit(
                    &space,
                    &op_key,
                    &request_digest,
                    "dispatch.release",
                    request,
                )
            }
            Frame::DispatchReceipt {
                space,
                op_key,
                request_digest,
            } => {
                self.view.inside(&space)?;
                self.recover(&space, "dispatch.release", &op_key, &request_digest)
            }
            Frame::Task {
                space,
                task_ref,
                takeover_op_key,
            } => {
                self.view.inside(&space)?;
                let id = self.view.resolve("task_ref", &task_ref)?;
                self.read(move |r| r.task_get(&space, &id, takeover_op_key.as_deref()))
            }
            Frame::Artifact {
                space,
                task_ref,
                version,
                hash,
            } => {
                self.view.inside(&space)?;
                let id = self.view.resolve("task_ref", &task_ref)?;
                self.read(move |r| r.artifact_get(&space, &id, version, &hash))
            }
            Frame::Operation {
                space,
                action,
                op_key,
                request_digest,
            } => {
                self.view.inside(&space)?;
                // The only C2 decision this registration can make is a
                // restricted release. Reuse the R1 receipt and reservation.
                if !matches!(
                    action.as_str(),
                    "task.submit" | "task.takeover" | "dispatch.release"
                ) {
                    return Err(INVALID);
                }
                self.recover(&space, &action, &op_key, &request_digest)
            }
            Frame::Renew {
                run_ref,
                control_epoch,
                proof,
            } => {
                self.actor.renew(&run_ref, control_epoch, &proof)?;
                Ok(json!({"status":"ok"}))
            }
            Frame::Release {
                run_ref,
                control_epoch,
            } => {
                self.actor.release(&run_ref, control_epoch)?;
                if self.view.leases.get(&run_ref) == Some(&control_epoch) {
                    self.view.leases.remove(&run_ref);
                }
                Ok(json!({"status":"ok"}))
            }
        }
    }
}
struct Disconnect<'a>(&'a AtomicBool, &'a ExecutionAuthority);
impl Drop for Disconnect<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
        self.1.disconnect()
    }
}
impl State {
    pub(super) fn checklist(
        &self,
        f: &mut File,
        peer: &Peer,
        key: &str,
        grant: Grant,
        actor: ExecutionAuthority,
        observe: bool,
    ) -> Result<()> {
        let mut channel = Session {
            state: self,
            grant,
            pid: identity(peer).0,
            actor: actor.clone(),
            view: View::default(),
        };
        let done = AtomicBool::new(false);
        let watch = f.try_clone().map_err(|_| DENIED)?;
        thread::scope(|scope| {
            let _release = Disconnect(&done, &actor);
            thread::Builder::new()
                .name("runtime-eof".into())
                .spawn_scoped(scope, || {
                    while !done.load(Ordering::Acquire)
                        && self.open()
                        && peer.alive()
                        && !disconnected(&watch)
                        && actor.check().is_ok()
                    {
                        thread::sleep(TICK)
                    }
                    actor.disconnect();
                })
                .map_err(|_| BUSY)?;
            let mut next_frame = Instant::now();
            let idle = Duration::from_secs(if observe { 30 } else { 135 });
            loop {
                let frame: Frame = recv(f, idle, || self.open() && actor.check().is_ok())
                    .map_err(|e| if actor.check().is_err() { DENIED } else { e })?;
                // The authenticated operation selects the connection's ceiling.
                // A consumer cannot upgrade a read channel by crafting a frame.
                if observe
                    && !matches!(
                        &frame,
                        Frame::Project {
                            after_task: None,
                            after_session: None,
                            ..
                        } | Frame::Snapshot { .. }
                            | Frame::Next { .. }
                            | Frame::Cancel { .. }
                    )
                {
                    return Err("capability_unavailable");
                }
                // R2 is stop-and-wait: one frame, one stream and no push queue.
                // Pace on the connection thread before reserving any read job.
                if channel.grant.project.is_some() {
                    if let Some(delay) = next_frame.checked_duration_since(Instant::now()) {
                        thread::sleep(delay);
                    }
                    actor.check()?;
                    next_frame = Instant::now() + Duration::from_millis(32);
                }
                let history = matches!(frame, Frame::Find { .. });
                let bytes = self.limits.queued(if history { 65536 * 2 } else { 8192 });
                self.pins.verify()?;
                if self.grant(key)?.as_ref() != Some(&channel.grant) {
                    return Err(DENIED);
                }
                let reply = match (&bytes, &frame) {
                    (
                        Err("busy"),
                        Frame::Submit {
                            space,
                            request_digest,
                            ..
                        }
                        | Frame::Takeover {
                            space,
                            request_digest,
                            ..
                        }
                        | Frame::Unhold {
                            space,
                            request_digest,
                            ..
                        },
                    ) if channel.view.inside(space).is_ok()
                        && agent_proto::local_tasks::hex(request_digest, 64) =>
                    {
                        write::rejected(request_digest, "busy")
                    }
                    (Err(e), _) => return Err(*e),
                    (Ok(_), _) => channel.handle(frame)?,
                };
                self.pins.verify()?;
                actor.check()?;
                if !self.open()
                    || !peer.alive()
                    || self.grant(key)?.as_ref() != Some(&channel.grant)
                {
                    return Err(DENIED);
                }
                if observe && reply.get("tasks").is_some() {
                    send(f, &observer::page(reply)?)?
                } else if history {
                    history_reply(f, &reply)?
                } else {
                    send(f, &reply)?
                }
            }
        })
    }
}
