//! Main process only. A queued frame carries the connection that admitted it.
//! Native presentation is outside the writer queue. Take the challenge out of
//! the table before re-entering the task service, including on rejection.
use super::*;
use agent_proto::local_tasks::hex;
use agent_storage::local_tasks::{
    authority::nonce,
    store::{
        dispatch::{Command, DispatchFailure, Prepared},
        events,
    },
};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
const BAD: &str = "ERR_INVALID_REQUEST";
const STALE: &str = "ERR_APPROVAL_STALE";

#[derive(Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
enum Run {
    #[serde(rename = "run.renew")]
    Renew {
        run_ref: String,
        control_epoch: u64,
        proof: String,
    },
    #[serde(rename = "run.release")]
    Release { run_ref: String, control_epoch: u64 },
    #[serde(rename = "run.release_all")]
    All {},
}
pub(super) fn is_control(raw: &str) -> bool {
    #[derive(Deserialize)]
    struct Head<'a> {
        op: &'a str,
    }
    serde_json::from_str::<Head>(raw).is_ok_and(|h| h.op.starts_with("run."))
}
#[derive(Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
enum Dispatch {
    #[serde(rename = "dispatch.prepare")]
    Prepare {
        space: String,
        id: String,
        action: String,
        op_key: String,
        run_id: String,
        expected_revision: i64,
        expected_gate_revision: i64,
        guard: String,
        explanation_version: u32,
    },
    #[serde(rename = "dispatch.hold")]
    Hold(Answer),
    #[serde(rename = "dispatch.release")]
    Release(Answer),
    #[serde(rename = "dispatch.cancel")]
    Cancel { challenge_id: String },
    #[serde(rename = "dispatch.receipt")]
    Receipt {
        op_key: String,
        space: String,
        action: String,
        request_digest: String,
    },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    challenge_id: String,
    request_digest: String,
    presentation_digest: String,
}
pub(super) struct Pending {
    caller: String,
    prepared: Prepared,
    proof: String,
    until: Instant,
}
pub(super) type Challenges = HashMap<String, Pending>;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_fences_queued_frames_and_old_or_malformed_dispatch_decisions() {
        let a = ExecutionAuthority::desktop("workspace", "owner").unwrap();
        let mut tasks = Tasks::new(Path::new("."), a.clone());
        let queued = tasks.clone();
        let key = a.key("owner", "space", "root", "task", "run");
        let lease = a.acquire(&key, 1, 1, None, || Ok(())).unwrap();
        let renew=json!({"op":"run.renew","run_ref":lease.run_ref,"control_epoch":lease.control_epoch,"proof":lease.renewal_proof}).to_string();
        assert_eq!(tasks.run_command(&renew), Ok(false));
        let service = tasks.inner.lock().unwrap();
        let mut next = tasks.clone();
        assert_eq!(next.run_command(r#"{"op":"run.release_all"}"#), Ok(true));
        assert!(next.run_command(&renew).is_err());
        assert!(queued.authority.authorize(&key, || panic!()).is_err());
        let future = a.key("owner", "space", "root", "task", "future");
        assert!(queued
            .authority
            .acquire(&future, 1, 1, None, || panic!())
            .is_err());
        assert!(next.authority.check().is_ok());
        assert_eq!(next.authority.inspect(&key), Ok((2, false)));
        drop(service);
        for old in [
            json!({"op":"dispatch.hold","input":{},"approved":true}),
            json!({"op":"dispatch.release","challenge_id":"x","request_digest":"x","presentation_digest":"x","approved":true}),
            json!({"op":"dispatch.prepare","space":"x","id":"y","action":"hold","op_key":"o","run_id":"x","expected_revision":1,"expected_gate_revision":1,"guard":"g","explanation_version":0}),
        ] {
            assert_eq!(next.handle(&old.to_string(), true), Err(BAD));
        }
    }
}
fn hold(action: &str) -> Result<bool> {
    match action {
        "hold" => Ok(true),
        "release" => Ok(false),
        _ => Err(BAD),
    }
}
pub(super) fn presentation(data: &Value, action: &str) -> String {
    let mut bytes = Vec::new();
    for field in [
        "desktop-dispatch-presentation-v1",
        data["challenge_id"].as_str().unwrap(),
        data["request_digest"].as_str().unwrap(),
        data["operation_id"].as_str().unwrap(),
        action,
        data["scope_id"].as_str().unwrap(),
        "zh-CN",
        "1",
        data["title"].as_str().unwrap(),
        data["detail"].as_str().unwrap(),
        if action == "hold" {
            "暂停执行"
        } else {
            "继续执行"
        },
        "approve",
    ] {
        bytes.extend_from_slice(&(field.len() as u32).to_be_bytes());
        bytes.extend_from_slice(field.as_bytes());
    }
    agent_proto::sha256(&bytes)
}
impl Tasks {
    #[cfg(windows)]
    pub(super) fn prepare_console_methods(
        &self,
        space: &str,
        anchored: Option<&str>,
    ) -> Result<agent_storage::local_tasks::store::gateway::Prepared> {
        self.authority.check()?;
        let plan = self
            .inner
            .lock()
            .map_err(|_| CLOSED)?
            .store()?
            .console_methods(space, anchored)?;
        let resources = plan.prepare()?;
        self.authority.check()?;
        Ok(resources)
    }

    #[cfg(windows)]
    pub(super) fn prepare_dispatch_methods(
        &self,
        space: &str,
        id: &str,
    ) -> Result<Option<agent_storage::local_tasks::store::dispatch::ReleaseResources>> {
        self.authority.check()?;
        let access = self
            .inner
            .lock()
            .map_err(|_| CLOSED)?
            .store()?
            .release_method_access(space, id)?;
        let Some(access) = access else {
            return Ok(None);
        };
        let prepared = access.prepare(space)?;
        self.authority.check()?;
        self.inner
            .lock()
            .map_err(|_| CLOSED)?
            .store()?
            .release_resources(space, prepared)
            .map(Some)
    }

    pub(super) fn disconnect(&self) {
        self.authority.disconnect();
        if let Ok(mut map) = self.challenges.lock() {
            map.clear();
        }
        events::notify();
    }
    pub(super) fn run_command(&mut self, raw: &str) -> Result<bool> {
        if raw.len() > 512 {
            return Err(BAD);
        }
        match serde_json::from_str(raw).map_err(|_| BAD)? {
            Run::Renew {
                run_ref,
                control_epoch,
                proof,
            } if hex(&run_ref, 64) && hex(&proof, 64) && control_epoch > 0 => {
                self.authority.renew(&run_ref, control_epoch, &proof)?;
            }
            Run::Release {
                run_ref,
                control_epoch,
            } if hex(&run_ref, 64) && control_epoch > 0 => {
                self.authority.release(&run_ref, control_epoch)?;
                events::notify();
            }
            Run::All {} => {
                self.disconnect();
                self.authority = self.authority.reconnect()?;
                return Ok(true);
            }
            _ => return Err(BAD),
        }
        Ok(false)
    }
    fn pending(&self, id: &str) -> Result<Pending> {
        let p = self
            .challenges
            .lock()
            .map_err(|_| CLOSED)?
            .remove(id)
            .ok_or(STALE)?;
        if p.caller != self.authority.connection_id() {
            return Err(STALE);
        }
        Ok(p)
    }
    fn decide(&self, hold: bool, answer: Answer) -> Result<Value> {
        let p = self.pending(&answer.challenge_id)?;
        if hold != p.prepared.hold()
            || p.proof != answer.presentation_digest
            || answer.request_digest != p.prepared.fingerprint()
        {
            return Err(STALE);
        }
        // A bare error (including a missing/consumed challenge) never proves
        // non-submission. Only attest rejection for this authenticated answer.
        let rejected = || {
            Ok(
                json!({"status":"rejected","challenge_id":answer.challenge_id,
                "request_digest":answer.request_digest}),
            )
        };
        if p.until <= Instant::now() {
            return rejected();
        }
        let cmd = p.prepared.command();
        #[cfg(windows)]
        let _resources = if hold {
            None
        } else {
            match self.prepare_dispatch_methods(&cmd.space_id, &cmd.task_id) {
                Ok(scope) => scope,
                Err(_) => return rejected(),
            }
        };
        let mut service = self.inner.lock().map_err(|_| CLOSED)?;
        let db = service.store_mut()?;
        db.bind_authority(self.authority.clone());
        if db.controlled_plan() {
            let progress = self.control.command(
                &json!({"op":"agent.progress","space":cmd.space_id,"id":cmd.task_id}).to_string(),
            )?;
            if progress["stage"] == "stopping" {
                return rejected();
            }
        }
        match db.commit_dispatch(p.prepared) {
            Ok(decision) => Ok(decision),
            Err(DispatchFailure::Rejected(_)) => rejected(),
            Err(DispatchFailure::Unknown(code)) => Err(code),
        }
    }
    pub(super) fn dispatch(&self, raw: &str) -> Result<Value> {
        if raw.len() > 2048 {
            return Err(BAD);
        }
        let a = &self.authority;
        a.check()?;
        match serde_json::from_str(raw).map_err(|_| BAD)? {
            Dispatch::Prepare {
                space,
                id,
                action,
                op_key,
                run_id,
                expected_revision,
                expected_gate_revision,
                guard,
                explanation_version: 1,
            } => {
                let is_hold = hold(&action)?;
                #[cfg(windows)]
                let _resources = if is_hold {
                    None
                } else {
                    self.prepare_dispatch_methods(&space, &id)?
                };
                let cmd = Command {
                    space_id: space,
                    task_id: id,
                    operation_id: op_key,
                    run_id,
                    expected_revision,
                    expected_gate_revision,
                    guard,
                };
                let p = {
                    let mut service = self.inner.lock().map_err(|_| CLOSED)?;
                    let db = service.store_mut()?;
                    db.bind_authority(a.clone());
                    db.prepare_dispatch(a.workspace(), a.registration(), is_hold, cmd)?
                };
                if let Some(prior) = p.prior() {
                    return Ok(json!({"prior":prior}));
                }
                let detail = if is_hold {
                    "暂停后不再开始新步骤。已发出的请求仍可返回结果并计入用量，原授权时限继续计算。"
                } else if p.restricted() {
                    "仅解除本次暂停。原执行端已断开，任务仍需本人另行接管。不会启动步骤、续期或增加预算。"
                } else {
                    "仅解除本次执行的暂停。排队任务仍需按原流程启动，已完成的步骤不会重跑。不会恢复已失效的授权或追加预算。"
                };
                let c = p.command();
                let id = nonce()?[..32].to_owned();
                let data = json!({"title":p.title(),"dispatch":{"action":action,"run_id":c.run_id,"expected_revision":c.expected_revision,"expected_gate_revision":c.expected_gate_revision,"guard":c.guard},
                    "challenge_id":id,"request_digest":p.fingerprint(),"operation_id":c.operation_id,"scope_id":p.scope_id(),"expires_at":p.expires_at(),
                    "explanation_version":1,"detail":detail});
                let challenge = Pending {
                    caller: a.connection_id().into(),
                    proof: presentation(&data, &action),
                    prepared: p,
                    until: Instant::now() + Duration::from_secs(120),
                };
                let mut map = self.challenges.lock().map_err(|_| CLOSED)?;
                a.check()?;
                map.retain(|_, v| v.until > Instant::now());
                if map.len() >= 8 {
                    return Err("ERR_SERVICE_BUSY");
                }
                map.insert(id, challenge);
                Ok(data)
            }
            Dispatch::Hold(result) => self.decide(true, result),
            Dispatch::Release(result) => self.decide(false, result),
            Dispatch::Cancel { challenge_id } => {
                if self.pending(&challenge_id)?.until <= Instant::now() {
                    return Err(STALE);
                }
                Ok(json!(true))
            }
            Dispatch::Receipt {
                op_key,
                space,
                action,
                request_digest,
            } => {
                let mut service = self.inner.lock().map_err(|_| CLOSED)?;
                let db = service.store_mut()?;
                db.bind_authority(a.clone());
                db.dispatch_receipt(
                    a.workspace(),
                    a.registration(),
                    &space,
                    hold(&action)?,
                    &op_key,
                    &request_digest,
                )
            }
            _ => Err(BAD),
        }
    }
}
