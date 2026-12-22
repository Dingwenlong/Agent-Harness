//! The same task connection performs the scoped source reads and journal
//! transitions. Only the kernel can produce private planning RPCs.
use super::*;
use crate::desktop::Tasks;
use agent_kernel::orchestration::{self, Host};
struct Session<'a, 'b> {
    tasks: &'a Tasks,
    store: &'a mut Store,
    ui: &'a mut Native<'b>,
    work: &'a mut text::Runtime,
    approved: Option<channel::Peer>,
    identity: Value,
}
impl Drop for Session<'_, '_> {
    fn drop(&mut self) {
        if self.approved.is_some() {
            self.tasks.release_background();
        }
    }
}
impl Host for Session<'_, '_> {
    fn live(&self) -> bool {
        self.approved.is_some() || self.ui.live.load(Ordering::Acquire)
    }
    fn local(&mut self, mut op: Value) -> Result<Value> {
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
            op["controlled"] = json!(true)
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
            self.tasks.authorize_background(self.identity.clone())?;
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
            identity: json!({"space":params["space"],"session":params["session"],"id":params["id"]}),
        },
        &tasks.control,
        params,
    );
    run.disconnect(s)?;
    result
}
