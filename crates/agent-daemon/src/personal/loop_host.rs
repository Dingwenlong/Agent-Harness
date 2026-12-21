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
}
impl Host for Session<'_, '_> {
    fn live(&self) -> bool {
        self.ui.live.load(Ordering::Acquire)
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
        self.tasks.call(op)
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
        self.work.call(self.store, self.ui, &request)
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
        },
        &tasks.control,
        params,
    );
    run.disconnect(s)?;
    result
}
