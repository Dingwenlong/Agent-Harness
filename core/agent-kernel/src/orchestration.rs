//! Accepted ChatGPT project plans. No renderer decisions, arbitrary arguments,
//! files, or previous outputs cross into the model channel. The daemon owns
//! the native challenge, persistent journal and cancellation of network I/O.
use crate::tool_calling::{Policy, ProjectAnalysis, StepGuard};
use agent_proto::{
    local_tasks::{hex, Result, Source},
    sha256,
    workspace::{valid_target, PROJECT_BYTES},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard},
    thread,
    time::{Duration, Instant},
};

const HELD: &str = "ERR_DISPATCH_HELD";
const INVALID: &str = "ERR_LOOP_INVALID";
const MODEL: &str = "ERR_LOOP_MODEL";
const STOPPED: &str = "ERR_LOOP_STOPPED";
const TIMEOUT: &str = "ERR_LOOP_TIMEOUT";
const STALE: &str = "ERR_POLICY_CHANGED";
const CALLS: usize = crate::tool_calling::LIMIT as usize;
const LIMIT: Duration = Duration::from_secs(600);

pub trait Host {
    /// Private in-process calls only. loop_open succeeds only after validating
    /// the accepted account, plan, grant and native one-shot approval.
    fn rpc(&mut self, method: &str, params: Value) -> Result<Value>;
    fn local(&mut self, command: Value) -> Result<Value>;
    fn live(&self) -> bool;
    fn before_send(&mut self) -> Result<()> {
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    id: String,
    space: String,
    session: String,
    hash: String,
    sources: Vec<Source>,
}

impl Request {
    fn valid(&self) -> bool {
        [&self.id, &self.space, &self.session]
            .iter()
            .all(|s| hex(s, 32))
            && hex(&self.hash, 64)
            && self.sources.len() <= 8
            && self.sources.iter().all(|s| {
                valid_target(&s.name)
                    && s.text.len() <= PROJECT_BYTES
                    && !s.text.trim().is_empty()
                    && !s.text.contains('\0')
            })
    }

    fn permit(&self, host: &mut impl Host) -> Result<String> {
        let key =
            host.local(json!({"op":"plan.permission","space":self.space,"session":self.session}))?;
        key.as_str()
            .filter(|v| hex(v, 64))
            .map(str::to_owned)
            .ok_or(INVALID)
    }

    fn local(&self, host: &mut impl Host, mut fields: Value) -> Result<Value> {
        fields["space"] = json!(self.space);
        fields["id"] = json!(self.id);
        host.local(fields)
    }

    fn mark(&self, host: &mut impl Host, stage: &str, step: Option<usize>) -> Result<()> {
        let mut op = json!({"op":"loop.mark","stage":stage});
        if let Some(n) = step {
            op["step"] = json!(n);
        }
        if self.local(host, op)? != true {
            return Err(INVALID);
        }
        Ok(())
    }

    fn finish(&self, host: &mut impl Host) -> Result<Value> {
        let task = match self.local(host, json!({"op":"loop.step","action":"finish"})) {
            Ok(mut reply) => reply.get_mut("task").ok_or(INVALID)?.take(),
            Err(HELD) => return Err(HELD),
            // Only a read may reconcile an uncertain commit. Never repeat a
            // finish, or issue a stop that could overwrite its receipt.
            Err(original) => self
                .local(host, json!({"op":"task.detail"}))
                .map_err(|_| original)?,
        };
        let output = task["output"].as_str().ok_or(INVALID)?;
        if task["id"] != self.id
            || task["space"] != self.space
            || task["session"] != self.session
            || task["plan"]["hash"] != self.hash
            || task["outcome"] != "pending"
            || task["hash"] != sha256(output.as_bytes())
        {
            return Err(INVALID);
        }
        Ok(task)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Inspect,
    Measure,
    Dedupe,
    Prepare,
    Verify,
    Finish,
    Stop,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
struct Fact {
    action: Action,
    count: u32,
    extra: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    index: Option<u8>,
}

#[derive(Clone, Copy)]
struct Decision {
    action: Action,
    index: Option<u8>,
}

#[derive(Serialize, Deserialize)]
struct Menu {
    allowed: Vec<Action>,
    facts: Vec<Fact>,
}

impl Menu {
    // Explicit projection of the *entire* next turn. Additional fields in
    // local responses are discarded by decoding into these closed types.
    fn project(
        raw: Value,
        prior: &[Fact],
        last: Option<Decision>,
        sources: &[Source],
    ) -> Result<Self> {
        use Action::*;
        let menu: Menu = serde_json::from_value(raw).map_err(|_| INVALID)?;
        let facts = &menu.facts;
        if facts.len() >= CALLS
            || !facts.starts_with(prior)
            || facts.len() != prior.len() + usize::from(last.is_some())
            || facts.last().map(|f| f.action) != last.map(|v| v.action)
            || facts.last().and_then(|f| f.index) != last.and_then(|v| v.index)
            || prior
                .iter()
                .any(|f| Some(f.action) == last.map(|v| v.action))
        {
            return Err(INVALID);
        }
        let mut expected = vec![];
        if let Some(f) = facts.last() {
            let first = &facts[0];
            let ok = match f.action {
                Inspect => {
                    prior.is_empty()
                        && if sources.is_empty() {
                            (1..=12).contains(&f.count) && f.extra == 0
                        } else {
                            let (_, duplicates) = ProjectAnalysis::GroupItems
                                .summary(sources)
                                .map_err(|_| INVALID)?;
                            f.count as usize == sources.len() && f.extra as usize == duplicates
                        }
                }
                Dedupe => {
                    f.extra == first.extra
                        && first.count.checked_sub(first.extra) == Some(f.count)
                        && ProjectAnalysis::GroupItems.summary(sources)
                            == Ok((f.count as usize, f.extra as usize))
                }
                Measure if !sources.is_empty() => {
                    ProjectAnalysis::TextStats(f.index).summary(sources)
                        == Ok((f.count as usize, f.extra as usize))
                }
                Measure | Prepare => {
                    (1..=1_048_576).contains(&f.count) && (1..=1_048_576).contains(&f.extra)
                }
                Verify => f.count == first.count && f.extra == f.count,
                _ => false,
            };
            if !ok {
                return Err(INVALID);
            }
            if f.action == Verify {
                expected.push(Finish);
            } else {
                let seen = |action| facts.iter().any(|f| f.action == action);
                if !seen(Measure) {
                    expected.push(Measure);
                }
                if first.extra > 0 && !seen(Dedupe) {
                    expected.push(Dedupe);
                }
                expected.push(if seen(Prepare) { Verify } else { Prepare });
            }
        } else {
            expected.push(Inspect);
        }
        expected.push(Stop);
        if menu.allowed != expected {
            return Err(INVALID);
        }
        Ok(menu)
    }
}

#[derive(Clone, Default)]
pub struct Control(Arc<Mutex<Slot>>);
#[derive(Default)]
struct Slot {
    disconnected: bool,
    active: Option<Active>,
}
struct Active {
    space: String,
    id: String,
    stage: &'static str,
    facts: Vec<Fact>,
    tool: Option<Action>,
    paused: bool,
    changes: VecDeque<bool>,
    stopped: bool,
}

#[derive(Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
enum Command {
    #[serde(rename = "agent.progress")]
    Progress { space: String, id: String },
    #[serde(rename = "agent.hold")]
    Hold {
        space: String,
        id: String,
        paused: bool,
    },
    #[serde(rename = "agent.stop")]
    Stop { space: String, id: String },
}

impl Control {
    fn lock(&self) -> Result<MutexGuard<'_, Slot>> {
        self.0.lock().map_err(|_| STOPPED)
    }

    fn stopped(&self) -> Result<bool> {
        let slot = self.lock()?;
        Ok(slot.disconnected || slot.active.as_ref().is_none_or(|a| a.stopped))
    }

    pub fn command(&self, body: &str) -> Result<Value> {
        use Command::*;
        let cmd: Command = serde_json::from_str(body).map_err(|_| INVALID)?;
        let (space, id) = match &cmd {
            Progress { space, id } | Hold { space, id, .. } | Stop { space, id } => (space, id),
        };
        if !hex(space, 32) || !hex(id, 32) {
            return Err(INVALID);
        }
        let mut slot = self.lock()?;
        let Some(active) = slot
            .active
            .as_mut()
            .filter(|a| a.id == *id && a.space == *space)
        else {
            return Ok(if matches!(cmd, Progress { .. }) {
                Value::Null
            } else {
                json!(false)
            });
        };
        match cmd {
            Progress { .. } => {
                let stage = if active.stopped {
                    "stopping"
                } else if active.paused {
                    "paused"
                } else {
                    active.stage
                };
                let mut progress = json!({"stage":stage,"facts":active.facts});
                if let Some(action) = active.tool {
                    progress["tool"] = json!(action);
                }
                Ok(progress)
            }
            _ if active.stopped || active.stage == "saving" => Ok(json!(false)),
            Stop { .. } => {
                active.stopped = true;
                Ok(json!(true))
            }
            Hold { paused, .. } => {
                if active.stage == "authorizing"
                    || active.paused == paused
                    || active.changes.len() >= 8
                {
                    return Ok(json!(false));
                }
                // The worker persists each transition in order before another
                // dispatch, even for a fast pause/resume pair during a call.
                active.changes.push_back(paused);
                active.paused = paused;
                Ok(json!(true))
            }
        }
    }

    pub fn disconnect(&self) {
        if let Ok(mut slot) = self.lock() {
            slot.disconnected = true;
        }
    }

    fn claim(&self, req: &Request) -> Result<Lease<'_>> {
        let mut slot = self.lock()?;
        if slot.disconnected {
            return Err(STOPPED);
        }
        if slot.active.is_some() {
            return Err("ERR_PLAN_BUSY");
        }
        slot.active = Some(Active {
            space: req.space.clone(),
            id: req.id.clone(),
            stage: "authorizing",
            facts: vec![],
            tool: None,
            paused: false,
            changes: VecDeque::new(),
            stopped: false,
        });
        Ok(Lease(self))
    }
}

struct Lease<'a>(&'a Control);
impl Drop for Lease<'_> {
    fn drop(&mut self) {
        if let Ok(mut slot) = self.0.lock() {
            slot.active = None;
        }
    }
}

struct Run<'a> {
    request: &'a Request,
    ctrl: &'a Control,
    permit: String,
    deadline: Instant,
    started: bool,
    saving: bool,
    declined: bool,
}

impl Run<'_> {
    fn check(&self, host: &impl Host) -> Result<()> {
        StepGuard::check(
            self.deadline,
            host.live() && !self.ctrl.stopped()?,
            STOPPED,
            TIMEOUT,
        )
    }

    // No lock is held around a host call. While paused we still poll an
    // already dispatched model request, but never send another one.
    fn sync(&self, host: &mut impl Host, wait: bool) -> Result<()> {
        loop {
            self.check(host)?;
            let change = {
                let mut slot = self.ctrl.lock()?;
                let state = slot.active.as_mut().ok_or(STOPPED)?;
                match state.changes.pop_front() {
                    Some(paused) => Some(paused),
                    None if wait && state.paused => None,
                    None => return Ok(()),
                }
            };
            if let Some(paused) = change {
                self.request
                    .mark(host, if paused { "pause" } else { "resume" }, None)?;
            } else {
                thread::sleep(Duration::from_millis(50));
            }
        }
    }

    fn gate(
        &self,
        host: &mut impl Host,
        stage: &'static str,
        menu: Option<&Menu>,
        tool: Option<Action>,
    ) -> Result<()> {
        loop {
            self.sync(host, true)?;
            if self.request.permit(host)? != self.permit {
                return Err(STALE);
            }
            self.check(host)?;
            let mut slot = self.ctrl.lock()?;
            if slot.disconnected {
                return Err(STOPPED);
            }
            let state = slot.active.as_mut().ok_or(STOPPED)?;
            if state.stopped {
                return Err(STOPPED);
            }
            if state.paused || !state.changes.is_empty() {
                continue;
            }
            state.stage = stage;
            state.tool = tool;
            if let Some(m) = menu {
                state.facts.clone_from(&m.facts);
            }
            return Ok(());
        }
    }

    fn rules(&self, host: &mut impl Host) -> Result<[Option<Policy>; 4]> {
        self.check(host)?;
        let allow = |b: bool| Some(if b { Policy::Allow } else { Policy::Deny });
        Ok([
            allow(self.started),
            allow(self.request.permit(host)? == self.permit),
            allow(!self.saving && !self.declined),
            allow(host.live() && !self.ctrl.stopped()?),
        ])
    }
    // Only this pre-claim denial guarantees nothing was sent or consumed.
    // Preserve the same menu, approval, guard and decision across a hold.
    fn dispatch<H: Host, T>(
        &self,
        host: &mut H,
        mut claim: impl FnMut(&mut H) -> Result<T>,
    ) -> Result<T> {
        loop {
            self.check(host)?;
            match claim(host) {
                Err(HELD) => thread::sleep(Duration::from_millis(100)),
                result => return result,
            }
        }
    }

    fn decide(&self, host: &mut impl Host, menu: &Menu, guard: &mut StepGuard) -> Result<Decision> {
        let step = guard.begin(self.rules(host)?)? as usize;
        self.dispatch(host, |h| self.request.mark(h, "request", Some(step)))?;
        // A hold, revocation or timeout can arrive after the reservation.
        if let Err(e) = self.gate(host, "planning", Some(menu), None) {
            let _ = self.request.mark(host, "failed", Some(step));
            return Err(e);
        }
        // A pause can also win the final metered claim after before_send.
        // Only its explicit pre-send denial permits retrying the same menu
        // and reservation. Every other RPC error remains an uncertain send.
        let mut uncertain = false;
        let call = self.dispatch(host, |h| {
            h.before_send()?;
            let result = h.rpc("text.loop_step", json!(menu));
            uncertain = !matches!(result, Err(HELD));
            result
        });
        if call.is_err() && !uncertain {
            let _ = self.request.mark(host, "failed", Some(step));
        }
        let call = call?;
        let id = call["id"].as_str().filter(|v| hex(v, 32)).ok_or(INVALID)?;
        if call["status"] != "running" {
            return Err(INVALID);
        }
        let result = loop {
            if let Err(e) = self.sync(host, false) {
                let _ = host.rpc("text.stop", json!({"id":id}));
                return Err(e);
            }
            let answer = match host.rpc("text.loop_result", json!({})) {
                Ok(value) => value,
                Err(e) => {
                    let _ = host.rpc("text.stop", json!({"id":id}));
                    return Err(e);
                }
            };
            if answer["status"] != "running" {
                break answer;
            }
            thread::sleep(Duration::from_millis(120));
        };
        if result["status"] == "failed" {
            self.request.mark(host, "failed", Some(step))?;
            return Err(if result["error"] == "ERR_PLAN_LIMIT" {
                "ERR_PLAN_LIMIT"
            } else {
                MODEL
            });
        }
        let action: Action =
            serde_json::from_value(result["action"].clone()).map_err(|_| INVALID)?;
        if result["status"] != "done" || !menu.allowed.contains(&action) {
            return Err(INVALID);
        }
        let index = match result.get("index") {
            None => None,
            Some(v) if action == Action::Measure => Some(
                v.as_u64()
                    .filter(|n| (1..=self.request.sources.len() as u64).contains(n))
                    .ok_or(INVALID)? as u8,
            ),
            _ => return Err(INVALID),
        };
        if guard.finish(step as u32, id, Policy::Allow, self.rules(host)?)? != Policy::Allow {
            return Err(STALE);
        }
        self.request.mark(host, "completed", Some(step))?;
        Ok(Decision { action, index })
    }

    fn execute(&mut self, host: &mut impl Host) -> Result<Value> {
        let req = self.request;
        self.gate(host, "authorizing", None, None)?;
        let initial = req.local(host, json!({"op":"loop.start","sources":req.sources}))?;
        self.started = true;
        let mut menu = Menu::project(initial, &[], None, &req.sources)?;
        let mut guard = StepGuard::new(self.deadline);
        for _ in 1..=CALLS {
            self.gate(host, "planning", Some(&menu), None)?;
            let decision = self.decide(host, &menu, &mut guard)?;
            let action = decision.action;
            match action {
                Action::Stop => {
                    self.declined = true;
                    return Ok(Value::Null);
                }
                Action::Finish => {
                    if menu.facts.last().map(|f| f.action) != Some(Action::Verify) {
                        return Err(INVALID);
                    }
                    loop {
                        self.gate(host, "saving", Some(&menu), None)?;
                        let result = req.finish(host);
                        if !matches!(result, Err(HELD)) {
                            // A possible commit cannot be cancelled or repeated.
                            self.saving = true;
                            return result;
                        }
                        // A hold won before the write began. Stop is still safe
                        // until the next attempt enters the saving section.
                        self.gate(host, "executing", Some(&menu), None)?;
                        thread::sleep(Duration::from_millis(100));
                    }
                }
                _ => {
                    self.gate(host, "executing", Some(&menu), Some(action))?;
                    let command = match decision.index {
                        Some(index) => json!(format!("measure:{index}")),
                        None => json!(action),
                    };
                    let next = self.dispatch(host, |h| {
                        req.local(h, json!({"op":"loop.step","action":command}))
                    })?;
                    menu = Menu::project(next, &menu.facts, Some(decision), &req.sources)?;
                }
            }
        }
        Err(TIMEOUT)
    }
}

pub fn run(host: &mut impl Host, ctrl: &Control, request: Value) -> Result<Value> {
    let req: Request = serde_json::from_value(request).map_err(|_| INVALID)?;
    if !req.valid() {
        return Err(INVALID);
    }
    let _lease = ctrl.claim(&req)?;
    if !host.live() {
        return Err(STOPPED);
    }
    let permit = req.permit(host)?;
    let source = req.local(host, json!({"op":"loop.source"}))?;
    if source["hash"] != req.hash
        || source["session"] != req.session
        || !source["origin"].as_str().is_some_and(|s| hex(s, 64))
    {
        return Err(INVALID);
    }
    if !host.live() || ctrl.stopped()? {
        return Ok(Value::Null);
    }
    let grant = match host.rpc(
        "text.loop_open",
        json!({"origin":source["origin"],"hash":req.hash,"permit":permit}),
    ) {
        Err("ERR_PLAN_CANCELLED") => return Ok(Value::Null),
        other => other?,
    };
    if grant["ready"] != true {
        return Err(INVALID);
    }
    let mut active = Run {
        request: &req,
        ctrl,
        permit,
        deadline: Instant::now() + LIMIT,
        started: false,
        saving: false,
        declined: false,
    };
    let result = active.execute(host);
    if active.started && !active.saving {
        let mut stop = json!({"op":"loop.step","action":"stop"});
        if result != Err(STOPPED) {
            stop["reason"] = json!(if active.declined {
                "declined"
            } else {
                "failed"
            });
        }
        // Settling the local attempt is safe even when the external reply is
        // unknown. The corresponding dispatched model receipt remains pending.
        let settlement = req.local(host, stop);
        if result.is_ok() {
            settlement?;
        }
    }
    match result {
        Err(STOPPED) => Ok(Value::Null),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_proto::local_tasks::PlanCopy;
    use agent_storage::local_tasks::store::Store;

    struct Temp(std::path::PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            for suffix in ["", "-wal", "-shm", "-journal"] {
                let mut path = self.0.as_os_str().to_owned();
                path.push(suffix);
                let _ = std::fs::remove_file(path);
            }
        }
    }

    // Use a real scoped plan, local tools, permission checks and journal.
    // Only the network and the native prompt are simulated.
    struct Fixture {
        db: Store,
        _path: Temp,
        request: Value,
        ctrl: Control,
        mode: &'static str,
        rpc: Vec<String>,
        local: Vec<String>,
        turns: usize,
    }
    impl Fixture {
        fn new(mode: &'static str) -> Self {
            let mut seed = [0; 16];
            getrandom::fill(&mut seed).unwrap();
            let path = Temp(std::env::temp_dir().join(format!("loop-{}.sqlite3", sha256(&seed))));
            let backends =
                crate::local_tasks::executors(|_, _, _, _, _| Err(agent_proto::Error::Denied));
            let mut db = Store::open_with(&path.0, &"a".repeat(32), true, backends).unwrap();
            let plan = db
                .save_plan(PlanCopy {
                    origin: "d".repeat(64),
                    goal: "一份报告".into(),
                    answer: r#"[["materials","*"],["report","标题"]]"#.into(),
                })
                .unwrap();
            let request = json!({
                "id":plan["id"],"space":plan["space"],"session":plan["session"],"hash":plan["hash"],
                "sources":[{"name":"private1.txt","text":"机密"},{"name":"private2.txt","text":"机密"}]
            });
            Self {
                db,
                _path: path,
                request,
                ctrl: Control::default(),
                mode,
                rpc: vec![],
                local: vec![],
                turns: 0,
            }
        }
        fn run(&mut self) -> Result<Value> {
            run(self, &self.ctrl.clone(), self.request.clone())
        }
        fn command(&self, op: &str, paused: Option<bool>) -> Value {
            let mut command =
                json!({"op":op,"id":self.request["id"],"space":self.request["space"]});
            if let Some(v) = paused {
                command["paused"] = json!(v);
            }
            self.ctrl.command(&command.to_string()).unwrap()
        }
        fn controlled(&self) -> bool {
            matches!(self.mode, "controlled" | "stop before save")
        }
        fn toggle(&self, hold: bool) {
            let space = self.request["space"].as_str().unwrap();
            let id = self.request["id"].as_str().unwrap();
            let mut c = self.db.dispatch_inspect(space, id).unwrap()["dispatch"].clone();
            assert_eq!(c["action"], if hold { "hold" } else { "release" });
            c.as_object_mut().unwrap().remove("action");
            c["space_id"] = json!(space);
            c["task_id"] = json!(id);
            c["operation_id"] = json!(format!(
                "{:032x}",
                c["expected_gate_revision"].as_u64().unwrap()
            ));
            self.db
                .dispatch(hold, serde_json::from_value(c).unwrap(), false)
                .unwrap();
        }
        fn detail(&self) -> Value {
            self.db
                .detail(
                    self.request["space"].as_str().unwrap(),
                    self.request["id"].as_str().unwrap(),
                )
                .unwrap()
        }
    }
    impl Host for Fixture {
        fn live(&self) -> bool {
            true
        }
        fn before_send(&mut self) -> Result<()> {
            if !self.controlled() {
                return Ok(());
            }
            let space = self.request["space"].as_str().unwrap();
            let id = self.request["id"].as_str().unwrap();
            let first = !self.local.iter().any(|s| s == "sending");
            self.local.push("sending".into());
            if first {
                self.toggle(true);
                let result = self.db.mark_loop(space, id, "sending", None);
                assert_eq!(result, Err(HELD));
                self.toggle(false);
                return Err(HELD);
            }
            self.db.mark_loop(space, id, "sending", None).map(|_| ())
        }
        fn local(&mut self, op: Value) -> Result<Value> {
            let space = self.request["space"].as_str().unwrap();
            let id = self.request["id"].as_str().unwrap();
            assert_eq!(op["space"], space);
            if op["op"] == "plan.permission" {
                assert_eq!(op["session"], self.request["session"]);
                if self.mode == "stop before save"
                    && self.local.last().is_some_and(|s| s == "finish")
                    && self.command("agent.progress", None)["stage"] == "executing"
                {
                    assert_eq!(self.command("agent.stop", None), true);
                }
                if self.mode == "revoke" && self.local.last().is_some_and(|s| s == "request") {
                    return Ok(json!("f".repeat(64)));
                }
                return self
                    .db
                    .planning_permit_for(Some(space), op["session"].as_str());
            }
            assert_eq!(op["id"], id);
            let action = op["action"]
                .as_str()
                .or(op["stage"].as_str())
                .unwrap_or(op["op"].as_str().unwrap());
            // Close exactly once at each pre-claim boundary. Let the actual
            // store reject the attempt, then re-open before the kernel retries.
            let controlled = self.controlled();
            let block = controlled
                && matches!(action, "request" | "inspect" | "finish")
                && !self.local.iter().any(|s| s == action);
            if self.mode == "stop before save" && action == "finish" {
                assert!(block);
            }
            if block {
                self.toggle(true);
            }
            self.local.push(action.to_owned());
            if action == "finish" {
                assert_eq!(self.command("agent.stop", None), false);
            }
            let result = (|| match op["op"].as_str().unwrap() {
                "loop.source" => {
                    let mut source = self.db.loop_source(space, id)?;
                    source["session"] = self.request["session"].clone();
                    if self.mode == "scope" {
                        source["session"] = json!("b".repeat(32));
                    }
                    Ok(source)
                }
                "loop.start" => self.db.start_loop(
                    space,
                    id,
                    serde_json::from_value(op["sources"].clone()).unwrap(),
                    controlled,
                ),
                "loop.mark" => self.db.mark_loop(space, id, action, op["step"].as_i64()),
                "task.detail" => self.db.detail(space, id),
                "loop.step" => {
                    let mut next = self
                        .db
                        .loop_step(space, id, action, op["reason"].as_str())?;
                    if action == "finish" && self.mode == "lost finish" {
                        return Err("LOST");
                    }
                    if action == "inspect" {
                        next["private"] = json!("private");
                        next["facts"][0]["detail"] = json!("机密");
                        if self.mode == "count" {
                            next["facts"][0]["count"] = json!(999_999);
                        }
                        if self.mode == "menu" {
                            next["allowed"] = json!(["finish", "stop"]);
                        }
                    }
                    if action == "prepare" && self.mode == "tamper" {
                        next["facts"][0]["count"] = json!(3);
                    }
                    if action == "measure" && self.mode == "wrong aggregate" {
                        next["facts"].as_array_mut().unwrap().last_mut().unwrap()["count"] =
                            json!(4);
                    }
                    Ok(next)
                }
                _ => panic!("unexpected local operation"),
            })();
            if block {
                assert_eq!(result, Err(HELD));
                if self.mode != "stop before save" || action != "finish" {
                    self.toggle(false);
                }
            }
            result
        }
        fn rpc(&mut self, method: &str, params: Value) -> Result<Value> {
            self.rpc.push(method.to_owned());
            assert!(!params.to_string().contains("机密"));
            assert!(!params.to_string().contains("private"));
            match method {
                "text.loop_open" => {
                    let permit = self.db.planning_permit_for(
                        self.request["space"].as_str(),
                        self.request["session"].as_str(),
                    )?;
                    assert_eq!(
                        params,
                        json!({"origin":"d".repeat(64),"hash":self.request["hash"],"permit":permit})
                    );
                    match self.mode {
                        "cancel" => Err("ERR_PLAN_CANCELLED"),
                        "grant" => Ok(json!({"ready":false})),
                        _ => Ok(json!({"ready":true})),
                    }
                }
                "text.loop_step" => {
                    assert_eq!(
                        self.local.last().unwrap(),
                        if self.controlled() {
                            "sending"
                        } else {
                            "request"
                        }
                    );
                    assert_eq!(params["facts"].as_array().unwrap().len(), self.turns);
                    if self.controlled()
                        && self.rpc.iter().filter(|s| *s == "text.loop_step").count() == 1
                    {
                        self.toggle(true);
                        self.toggle(false);
                        return Err(HELD);
                    }
                    self.turns += 1;
                    assert_eq!(self.command("agent.progress", None)["stage"], "planning");
                    match self.mode {
                        "stop" => assert_eq!(self.command("agent.stop", None), true),
                        "disconnect" => self.ctrl.disconnect(),
                        "hold" if self.turns == 1 => {
                            assert_eq!(self.command("agent.hold", Some(true)), true);
                            assert_eq!(self.command("agent.progress", None)["stage"], "paused");
                            assert_eq!(self.command("agent.hold", Some(false)), true);
                        }
                        _ => {}
                    }
                    let id = if self.mode == "replay" || self.turns == 1 {
                        "a".repeat(32)
                    } else {
                        format!("{:032x}", self.turns)
                    };
                    Ok(json!({"status":"running","id":id}))
                }
                "text.loop_result" => {
                    let action = match self.mode {
                        "early" => "finish",
                        "decline" => "stop",
                        "lost" => return Err("LOST"),
                        "quota" => return Ok(json!({"status":"failed","error":"ERR_PLAN_LIMIT"})),
                        _ => [
                            "inspect", "prepare", "dedupe", "measure", "verify", "finish",
                        ][self.turns - 1],
                    };
                    if action == "measure" && matches!(self.mode, "indexed" | "out of bounds") {
                        return Ok(
                            json!({"status":"done","action":action,"index":if self.mode=="indexed"{2}else{3}}),
                        );
                    }
                    Ok(json!({"status":"done","action":action}))
                }
                "text.stop" => {
                    assert_eq!(params, json!({"id":"a".repeat(32)}));
                    Ok(json!(true))
                }
                _ => panic!("unexpected RPC"),
            }
        }
    }

    #[test]
    fn only_the_authorized_input_ordinal_can_select_a_measurement() {
        let mut f = Fixture::new("indexed");
        let answer = f.run().unwrap();
        assert!(answer["output"]
            .as_str()
            .unwrap()
            .contains("原始输入第 2 份共 1 行，2 个字符"));
        assert!(f.local.iter().any(|s| s == "measure:2"));
        assert_eq!(f.turns, CALLS);
        let mut bad = Fixture::new("out of bounds");
        assert_eq!(bad.run(), Err(INVALID));
        assert!(!bad.local.iter().any(|s| s.starts_with("measure")));
        let mut replay = Fixture::new("replay");
        assert_eq!(replay.run(), Err(STALE));
        assert_eq!(replay.turns, 2);
        assert!(!replay.local.iter().any(|s| s == "prepare"));
    }

    #[test]
    fn aggregate_feedback_must_match_the_exact_frozen_sources_before_another_request() {
        let mut f = Fixture::new("wrong aggregate");
        assert_eq!(f.run(), Err(INVALID));
        assert_eq!(f.turns, 4);
        assert!(!f.local.iter().any(|action| action == "verify"));
    }

    #[test]
    fn dispatch_waits_do_not_repeat_a_decision_or_block_stop_before_delivery() {
        for mode in ["controlled", "stop before save"] {
            let mut f = Fixture::new(mode);
            let result = f.run().unwrap();
            assert_eq!(f.turns, 6);
            assert_eq!(f.rpc.iter().filter(|s| *s == "text.loop_open").count(), 1);
            assert_eq!(f.local.iter().filter(|s| *s == "completed").count(), 6);
            assert_eq!(f.rpc.iter().filter(|s| *s == "text.loop_step").count(), 7);
            for (stage, n) in [("request", 7), ("sending", 8), ("inspect", 2)] {
                assert_eq!(f.local.iter().filter(|s| *s == stage).count(), n);
            }
            if mode == "controlled" {
                assert_eq!(f.local.iter().filter(|s| *s == "finish").count(), 2);
                assert_eq!(result, f.detail());
                assert_eq!(result["outcome"], "pending");
            } else {
                assert!(result.is_null());
                assert_eq!(f.detail()["state"], "cancelled");
            }
        }
    }

    #[test]
    fn six_projected_turns_hold_and_pending_review() {
        let mut f = Fixture::new("hold");
        let task = f.run().unwrap();
        assert_eq!(task, f.detail());
        assert_eq!(task["outcome"], "pending");
        assert_eq!(task["output"].as_str().unwrap().matches("机密").count(), 1);
        assert_eq!(f.turns, 6);
        assert_eq!(
            &f.local[..7],
            [
                "loop.source",
                "loop.start",
                "request",
                "pause",
                "resume",
                "completed",
                "inspect"
            ]
        );
        assert!(f.command("agent.progress", None).is_null());
        assert!(f.run().is_err());
        assert_eq!(f.turns, 6);
    }

    #[test]
    fn scope_consent_and_post_reservation_policy_precede_egress() {
        for (mode, expected) in [
            ("scope", Err(INVALID)),
            ("cancel", Ok(Value::Null)),
            ("grant", Err(INVALID)),
            ("revoke", Err(STALE)),
        ] {
            let mut f = Fixture::new(mode);
            assert_eq!(f.run(), expected, "{mode}");
            assert_eq!(f.turns, 0);
            if mode == "scope" {
                assert!(f.rpc.is_empty());
            }
            if mode == "revoke" {
                assert!(f.local.ends_with(&["failed".into(), "stop".into()]));
            } else {
                assert_eq!(f.local, ["loop.source"]);
            }
        }
    }

    #[test]
    fn invalid_menu_results_and_quota_fail_closed() {
        for (mode, expected, turns) in [
            ("early", INVALID, 1),
            ("menu", INVALID, 1),
            ("count", INVALID, 1),
            ("tamper", INVALID, 2),
            ("quota", "ERR_PLAN_LIMIT", 1),
        ] {
            let mut f = Fixture::new(mode);
            assert_eq!(f.run(), Err(expected), "{mode}");
            assert_eq!(f.turns, turns);
            assert_eq!(f.local.last().unwrap(), "stop");
            assert_eq!(f.detail()["output"], "");
        }
        let mut f = Fixture::new("decline");
        assert!(f.run().unwrap().is_null());
        assert_eq!(f.detail()["state"], "blocked");
    }

    #[test]
    fn abort_or_lost_reply_never_resends_an_uncertain_call() {
        for mode in ["stop", "disconnect", "lost"] {
            let mut f = Fixture::new(mode);
            assert_eq!(
                f.run(),
                if mode == "lost" {
                    Err("LOST")
                } else {
                    Ok(Value::Null)
                }
            );
            assert_eq!(f.rpc.last().unwrap(), "text.stop");
            assert_eq!(f.local, ["loop.source", "loop.start", "request", "stop"]);
            f.ctrl = Control::default();
            assert!(f.run().is_err());
            assert_eq!(f.turns, 1);
        }
        let mut f = Fixture::new("lost finish");
        assert_eq!(f.run().unwrap(), f.detail());
        assert_eq!(f.turns, 6);
        assert!(f.local.ends_with(&["finish".into(), "task.detail".into()]));
    }

    #[test]
    fn invalid_sources_parallel_claims_and_expired_runs_never_dispatch() {
        let mut f = Fixture::new("normal");
        let mut bad = f.request.clone();
        bad["sources"][0]["name"] = json!("../outside.txt");
        assert_eq!(run(&mut f, &Control::default(), bad), Err(INVALID));
        let req = serde_json::from_value(f.request.clone()).unwrap();
        let ctrl = f.ctrl.clone();
        let _lease = ctrl.claim(&req).unwrap();
        assert_eq!(f.run(), Err("ERR_PLAN_BUSY"));
        assert_eq!(
            ctrl.command(
                &json!({"op":"agent.stop","space":req.space,"id":"f".repeat(32)}).to_string()
            ),
            Ok(json!(false))
        );
        let mut expired = Run {
            request: &req,
            ctrl: &ctrl,
            permit: "".into(),
            deadline: Instant::now(),
            started: false,
            saving: false,
            declined: false,
        };
        assert_eq!(expired.execute(&mut f), Err(TIMEOUT));
        assert!(f.local.is_empty() && f.rpc.is_empty());
    }
}
