//! The same task connection performs the scoped source reads and journal
//! transitions. Only the kernel can produce private planning RPCs.
use super::*;
use crate::desktop::Tasks;
use agent_kernel::orchestration::{self, Host};
use agent_storage::local_tasks::authority::Background;
struct Session<'a, 'b> {
    tasks: &'a Tasks,
    store: &'a mut Store,
    ui: &'a mut Native<'b>,
    work: &'a mut text::Runtime,
    approved: Option<channel::Peer>,
    pending: Option<Background>,
    foreground: Option<Foreground>,
    identity: Value,
}
impl Host for Session<'_, '_> {
    fn live(&self) -> bool {
        self.approved.is_some() || self.ui.live.load(Ordering::Acquire)
    }
    fn local(&mut self, op: Value) -> Result<Value> {
        let (space, sid) = self.store.selected()?;
        if op["space"] != space {
            return Err(STALE);
        }
        if op["op"] == "loop.source" {
            let stored=self.store.with_core(|db,c|db.query_row("SELECT session_id FROM messages WHERE owner_id=? AND space_id=? AND operation_id='plan:'||?",
                rusqlite::params![c.owner,space,op["id"].as_str().ok_or(INVALID)?],|r|r.get::<_,String>(0)).map_err(|_|STALE))?;
            if stored != sid {
                return Err(STALE);
            }
            let mut result = self.tasks.call(op)?;
            result["session"] = json!(stored);
            return Ok(result);
        }
        if op["op"] == "loop.start" {
            if op["id"] != self.identity["id"] || self.foreground.is_some() {
                return Err(STALE);
            }
            let background = self.pending.take().ok_or(STALE)?;
            let task = background.id.clone();
            let owner = self.tasks.owner()?;
            let (progress, run) = self.tasks.start_loop(op, background)?;
            let key = self
                .ui
                .authority
                .key(&owner, space, &task, &task, &run)
                .session(sid);
            self.foreground = Some(self.ui.foreground(key));
            self.work.plan_run = Some((task, run));
            return Ok(progress);
        }
        self.tasks.call(op)
    }
    fn before_send(&mut self) -> Result<()> {
        self.tasks
            .call(json!({"op":"loop.mark","space":self.identity["space"],
            "id":self.identity["id"],"stage":"sending"}))
            .map(|_| ())
    }
    fn rpc(&mut self, method: &str, params: Value) -> Result<Value> {
        if !matches!(
            method,
            "text.loop_open" | "text.loop_step" | "text.loop_result" | "text.stop"
        ) {
            return Err(INVALID);
        }
        if method != "text.stop" {
            if !self.live() {
                return Err(CANCEL);
            }
            self.work.settle(self.store)?;
        }
        let request = Request {
            request_id: id()?,
            method: method.to_owned(),
            params: serde_json::value::to_raw_value(&params).map_err(|_| INVALID)?,
        };
        if method == "text.loop_open" {
            if self.approved.is_some() {
                return Err(STALE);
            }
            let result = self.work.call(self.store, self.ui, &request)?;
            if result["ready"] != true || !self.ui.live.load(Ordering::Acquire) {
                return Err(CANCEL);
            }
            let permit = self.ui.peer.confirmed_loop()?;
            if !self.ui.live.load(Ordering::Acquire) {
                return Err(CANCEL);
            }
            // Consume the actual one-shot disclosure. Only the subsequent
            // validated loop.start commit installs the scoped background grant.
            self.pending = Some(Background {
                id: self.identity["id"].as_str().ok_or(INVALID)?.to_owned(),
                session: self.identity["session"].as_str().ok_or(INVALID)?.to_owned(),
                approval: self.ui.loop_approval.take().ok_or(STALE)?,
                remaining: 6,
                expires_at_ms: u64::try_from(now()?)
                    .map_err(|_| TIMEOUT)?
                    .saturating_add(600_000),
            });
            self.approved = Some(permit);
            Ok(result)
        } else {
            let permit = self.approved.ok_or(STALE)?;
            let original = std::mem::replace(&mut self.ui.peer, permit);
            let result = self.work.call(self.store, self.ui, &request);
            self.ui.peer = original;
            result
        }
    }
}

pub(super) fn run(
    tasks: &Tasks,
    s: &mut Store,
    ui: &mut Native,
    work: &mut text::Runtime,
    r: &Request,
) -> Result<Value> {
    if work.active() {
        return Err(BUSY);
    }
    let params: Value = r.params()?;
    let (space, sid) = s.selected()?;
    if params["space"] != space || params["session"] != sid {
        return Err(STALE);
    }
    s.ensure_send(ui, None)?;
    // One RPC owns its entire decision session. Settle any in-flight claim
    // even when a local step or UI approval fails before loop_result.
    let mut run = text::Runtime::default();
    let result = orchestration::run(
        &mut Session {
            tasks,
            store: s,
            ui,
            work: &mut run,
            approved: None,
            pending: None,
            foreground: None,
            identity: json!({"space":params["space"],"session":params["session"],"id":params["id"]}),
        },
        &tasks.control,
        params,
    );
    run.disconnect(s)?;
    result
}
