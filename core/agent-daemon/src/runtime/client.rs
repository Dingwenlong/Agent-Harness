//! Paired native checklist caller. stdin = profile line, then one JSON command.
//! Examples: {"action":"open"}, {"action":"submit","text":"分列准备材料和检查设备"},
//! {"action":"recover"}. No background reconnect or automatic write retry.
use super::*;
use agent_proto::local_tasks::hex;
mod command;
pub(super) mod pending;
#[cfg(test)]
mod tests;
use command::Action;
pub(super) use command::{parse, Command};
use pending::{Journal, PendingOperation};

type Exchange<'a> = dyn FnMut(Value) -> Result<Value> + 'a;

#[cfg(test)]
pub(super) fn exercise(
    config: &Config,
    session: &Value,
    input: Value,
    exchange: &mut Exchange,
) -> Result<Value> {
    execute(config, session, parse(&input.to_string())?, exchange)
}
// Local-only signal. A remote error frame never sets it, even if it
// contains this code. A send error may already have delivered bytes.
const NOT_SENT: &str = "checklist_not_sent";

fn id<'a>(value: &'a Value, key: &str, len: usize) -> Result<&'a str> {
    value[key].as_str().filter(|s| hex(s, len)).ok_or(INVALID)
}
fn number(value: &Value, key: &str) -> Result<u64> {
    value[key].as_u64().ok_or(INVALID)
}
fn select(value: &Value, keys: &[&str]) -> Value {
    let mut out = json!({});
    for key in keys {
        if let Some(field) = value.get(*key) {
            out[*key] = field.clone();
        }
    }
    out
}
pub(super) fn run(
    f: &mut File,
    peer: &transport::Peer,
    config: &Config,
    session: &Value,
    cmd: Command,
) -> Result<Value> {
    let mut failure = None;
    let result = execute(config, session, cmd, &mut |msg| {
        let confirmation = matches!(
            msg["op"].as_str(),
            Some("task.submit" | "task.takeover" | "dispatch.release")
        );
        if !peer.alive() {
            return Err(if confirmation { NOT_SENT } else { DENIED });
        }
        transport::send(f, &msg)?;
        let timeout = Duration::from_secs(if confirmation { 125 } else { 5 });
        let response: Value = if msg["op"] == "conversation.find" {
            transport::read_history_reply(f, timeout, || peer.alive())?
        } else {
            transport::recv(f, timeout, || peer.alive())?
        };
        if response["type"] == "error" {
            failure = Some(select(&response, &["type", "code"]));
            return Err(DENIED);
        }
        Ok(response)
    });
    failure.map_or(result, Ok)
}

const MAX_PAGES: u16 = 256;
fn open(cmd: &Command, exchange: &mut Exchange) -> Result<Value> {
    let mut req = json!({"op":"project.open"});
    if let Some(space) = &cmd.space {
        req["space"] = json!(space)
    }
    let mut project = exchange(req)?;
    let space = id(&project, "space", 32)?;
    if cmd.space.as_deref().is_some_and(|s| s != space) {
        return Err(DENIED);
    }
    let mut seen = std::collections::HashSet::new();
    let pages = if matches!(cmd.action, Action::Open) {
        cmd.page.unwrap_or(1)
    } else {
        1
    };
    for _ in 1..pages {
        let mut req = json!({"op":"project.open","space":project["space"]});
        let mut more = [false; 2];
        for (i, key) in ["after_task", "after_session"].iter().enumerate() {
            if !project[*key].is_null() {
                let cursor = id(&project, key, 32)?;
                if !seen.insert(cursor.to_owned()) {
                    return Err(INVALID);
                }
                req[*key] = json!(cursor);
                more[i] = true;
            }
        }
        if !more[0] && !more[1] {
            return Err(INVALID);
        }
        let mut next = exchange(req)?;
        if next["space"] != project["space"] || next["scope_id"] != project["scope_id"] {
            return Err(DENIED);
        }
        if !more[0] {
            next["tasks"] = json!([]);
            next["after_task"] = Value::Null
        }
        if !more[1] {
            next["sessions"] = json!([]);
            next["after_session"] = Value::Null
        }
        project = next
    }
    Ok(project)
}

fn list(project: &Value) -> Result<Value> {
    let mut out = json!({"space":project["space"],"more_sessions":project["after_session"].is_string(),"more_tasks":project["after_task"].is_string()});
    for key in ["sessions", "tasks"] {
        let items = project[key].as_array().ok_or(INVALID)?;
        let ids = items
            .iter()
            .map(|item| id(item, "id", 32))
            .collect::<Result<Vec<_>>>()?;
        out[key] = json!(ids);
    }
    Ok(out)
}

fn locate(project: &Value, target: &str, is_task: bool, exchange: &mut Exchange) -> Result<String> {
    let (key, field, after) = if is_task {
        ("tasks", "task_ref", "after_task")
    } else {
        ("sessions", "session_ref", "after_session")
    };
    let mut page = project.clone();
    let mut seen = std::collections::HashSet::new();
    loop {
        let rows = page[key].as_array().ok_or(INVALID)?;
        if let Some(row) = rows.iter().find(|r| r["id"] == target) {
            return Ok(id(row, field, 32)?.to_owned());
        }
        let cursor = id(&page, after, 32).map_err(|_| DENIED)?;
        if !seen.insert(cursor.to_owned()) || seen.len() >= usize::from(MAX_PAGES) {
            return Err(INVALID);
        }
        let mut msg = json!({"op":"project.open","space":project["space"]});
        msg[after] = json!(cursor);
        page = exchange(msg)?;
        if page["space"] != project["space"] || page["scope_id"] != project["scope_id"] {
            return Err(DENIED);
        }
    }
}

fn find(cmd: &Command, project: &Value, exchange: &mut Exchange) -> Result<Value> {
    let mode = match cmd.action {
        Action::Previous => "previous",
        Action::Find => "search",
        Action::OnlyThis => "only_this",
        _ => return Err(INVALID),
    };
    let session = cmd
        .session_id
        .as_deref()
        .map(|key| locate(project, key, false, exchange))
        .transpose()?;
    let mut query = json!({"mode":mode,"project_ref":project["space"],"source_session_ref":session,
        "query":cmd.text,"limit":20});
    let page = cmd.page.unwrap_or(1);
    for i in 1..=page {
        let mut response = exchange(json!({"op":"conversation.find","query":query}))?;
        if response["local_only"] != true {
            return Err(INVALID);
        }
        let cursor = response["cursor"].take();
        if i < page {
            if !cursor.as_str().is_some_and(|s| hex(s, 64)) {
                return Err(INVALID);
            }
            query["cursor"] = cursor;
            continue;
        }
        // One command per connection: no handle survives into a later CLI call.
        let list = response["items"].as_array_mut().ok_or(INVALID)?;
        if list.len() > 20 {
            return Err(INVALID);
        }
        for item in list {
            if item["local_only"] != true {
                return Err(INVALID);
            }
            *item = select(
                item,
                &[
                    "role",
                    "position",
                    "version",
                    "range",
                    "text",
                    "local_only",
                    "provenance",
                    "availability",
                    "reason_code",
                ],
            );
        }
        response["more"] = json!(!cursor.is_null());
        return Ok(select(
            &response,
            &[
                "items",
                "more",
                "local_only",
                "provenance",
                "availability",
                "reason_code",
            ],
        ));
    }
    Err(INVALID)
}

fn execute(
    config: &Config,
    session: &Value,
    cmd: Command,
    exchange: &mut Exchange,
) -> Result<Value> {
    let supports = |feature: &str| {
        session["capabilities"]
            .as_array()
            .is_some_and(|a| a.iter().any(|c| c == feature))
    };
    let dispatch = supports("agent_dispatch_gate_v1");
    let history = matches!(
        cmd.action,
        Action::Find | Action::Previous | Action::OnlyThis
    );
    if session["type"] != "session.describe"
        || !supports("checklist.local.v1")
        || history && !supports("conversation.find")
        || (matches!(cmd.action, Action::Release) && !dispatch)
    {
        return Err("capability_unavailable");
    }
    let project = open(&cmd, exchange)?;
    let space = id(&project, "space", 32)?;
    if history {
        return find(&cmd, &project, exchange);
    }
    let journal = Journal::new(config, session, &project)?;
    if matches!(cmd.action, Action::Open) {
        return list(&project);
    }
    if matches!(cmd.action, Action::Recover | Action::ResolveUnknown) {
        let mut receipts = vec![];
        let pending = journal.read_all()?;
        if let Some(slot) = &cmd.slot {
            // An explicit acknowledgement applies to one reviewed operation
            // and project revision. Never treat "unknown" as a failed write.
            let op = pending
                .iter()
                .find(|op| recovery_slot(&project, op).as_ref() == Some(slot))
                .ok_or("pending_changed")?;
            if !dispatch && op.action == "dispatch.release" {
                return Err("capability_unavailable");
            }
            let mut result = lookup(&project, &journal, op, exchange)?;
            if result["status"] == "unknown" {
                if result["slot"] != *slot
                    || recovery_slot(&open(&cmd, exchange)?, op).as_ref() != Some(slot)
                {
                    return Err("pending_changed");
                }
                journal.clear(op)?;
                result = json!({"status":"unknown","action":op.action,"cleared":true});
            }
            return Ok(result);
        }
        if !dispatch && pending.iter().any(|op| op.action == "dispatch.release") {
            return Err("capability_unavailable");
        }
        for op in pending {
            receipts.push(lookup(&project, &journal, &op, exchange)?);
        }
        let mut result = json!({"space":space,"receipts":receipts});
        if receipts.iter().any(|r| r["status"] == "unknown") {
            result["project"] = list(&project)?;
            if let Ok(revision) = id(&project, "recovery_revision", 64) {
                result["project_revision"] = json!(revision);
            }
        }
        return Ok(result);
    }
    let task_ref = cmd
        .task_id
        .as_deref()
        .map(|task| locate(&project, task, true, exchange))
        .transpose()?;
    if matches!(cmd.action, Action::Get) {
        let task = exchange(json!({"op":"task.get","space":space,"task_ref":task_ref}))?;
        if task["task_id"] != cmd.task_id.as_deref().ok_or(INVALID)? {
            return Err(DENIED);
        }
        return Ok(view(&task));
    }
    if matches!(cmd.action, Action::Artifact) {
        let result = exchange(
            json!({"op":"artifact.get","space":space,"task_ref":task_ref,
            "version":cmd.version,"hash":cmd.hash}),
        )?;
        if Some(number(&result, "version")?) != cmd.version
            || Some(id(&result, "hash", 64)?) != cmd.hash.as_deref()
        {
            return Err(DENIED);
        }
        return Ok(select(
            &result,
            &[
                "version", "hash", "output", "filename", "evidence", "outcome",
            ],
        ));
    }
    if !journal.read_all()?.is_empty() {
        return Err("pending_operation");
    }
    let key = random(16)?;
    let msg = match cmd.action {
        Action::Submit => {
            let mut stage = json!({"op":"input.stage","space":space,"text":cmd.text,"mode":"new"});
            if let Some(session_id) = &cmd.session_id {
                stage["mode"] = json!("existing");
                stage["session_ref"] = json!(locate(&project, session_id, false, exchange)?);
            }
            let input = exchange(stage)?;
            let intent = exchange(
                json!({"op":"task.prepare","space":space,"op_key":key,"input_ref":id(&input,"input_ref",32)?}),
            )?;
            if !intent["intent_summary"].is_object() {
                return Err(INVALID);
            }
            json!({"op":"task.submit","space":space,"op_key":key,"request_digest":id(&intent,"request_digest",64)?,
                "intent_ref":id(&intent,"intent_ref",32)?,"intent_summary":intent["intent_summary"]})
        }
        Action::Release => {
            let inspect = exchange(
                json!({"op":"dispatch.inspect","space":space,"task_ref":task_ref,"op_key":key}),
            )?;
            if inspect.get("task_id").is_some()
                && inspect["task_id"] != cmd.task_id.as_deref().ok_or(INVALID)?
            {
                return Err(DENIED);
            }
            json!({"op":"dispatch.release","space":space,"task_ref":task_ref,"op_key":key,
                "request_digest":id(&inspect,"request_digest",64)?,"control_epoch":number(&inspect,"control_epoch")?})
        }
        Action::Takeover => {
            let task = exchange(
                json!({"op":"task.get","space":space,"task_ref":task_ref,"takeover_op_key":key}),
            )?;
            if task["task_id"] != cmd.task_id.as_deref().ok_or(INVALID)? {
                return Err(DENIED);
            }
            json!({"op":"task.takeover","space":space,"task_ref":task_ref,"op_key":key,
            "request_digest":id(&task,"request_digest",64)?,"run_ref":id(&task,"run_ref",64)?,
            "expected_task_revision":number(&task,"task_revision")?,"expected_gate_revision":number(&task,"gate_revision")?,
            "expected_control_epoch":number(&task,"control_epoch")?})
        }
        _ => return Err(INVALID),
    };
    if serde_json::to_vec(&msg).map_err(|_| INVALID)?.len() > 4095 {
        return Err(INVALID);
    }
    let (op, fresh) = journal.save(
        msg["op"].as_str().ok_or(INVALID)?,
        &key,
        id(&msg, "request_digest", 64)?,
    )?;
    if !fresh {
        return lookup(&project, &journal, &op, exchange);
    }
    let pin = match journal.pin(&op) {
        Ok(pin) => pin,
        Err(e) => {
            journal.clear(&op)?;
            return Err(e);
        }
    };
    let response = exchange(msg);
    drop(pin);
    if matches!(response, Err(NOT_SENT)) {
        journal.clear(&op)?;
        return Err(DENIED);
    }
    let response = response?;
    if let Some(task) = cmd.task_id.as_deref() {
        if response["status"] == "accepted" && response["task_id"] != task {
            return Err(DENIED);
        }
    }
    let mut out = receipt(&op, &response)?;
    if response["status"] == "accepted" && response["foreground"].is_object() {
        out["task"] = follow(space, &response, exchange)?;
    }
    if resolved(&out) {
        journal.clear(&op)?
    }
    Ok(out)
}
fn recovery_slot(project: &Value, op: &PendingOperation) -> Option<String> {
    let revision = id(project, "recovery_revision", 64).ok()?;
    let scope = id(project, "scope_id", 64).ok()?;
    Some(agent_proto::digest(&(
        "checklist-resolve-v1",
        op.slot(),
        scope,
        revision,
    )))
}
fn lookup(
    project: &Value,
    journal: &Journal,
    op: &PendingOperation,
    exchange: &mut Exchange,
) -> Result<Value> {
    let space = id(project, "space", 32)?;
    let request = if op.action == "dispatch.release" {
        json!({"op":"dispatch.receipt","space":space,"op_key":op.op_key,"request_digest":op.request_digest})
    } else {
        json!({"op":"operation.get","space":space,"action":op.action,"op_key":op.op_key,"request_digest":op.request_digest})
    };
    let response = exchange(request)?;
    // Only the original write response can prove an admission refusal.
    // A rejected status query says nothing about the original write.
    if response["status"] == "rejected" {
        return Err(INVALID);
    }
    let mut result = receipt(op, &response)?;
    if resolved(&result) {
        journal.clear(op)?
    } else if result["status"] == "unknown" && response["request_digest"] == op.request_digest {
        if let Some(slot) = recovery_slot(project, op) {
            result["slot"] = json!(slot);
        }
    }
    Ok(result)
}
fn resolved(out: &Value) -> bool {
    matches!(out["status"].as_str(), Some("accepted" | "rejected"))
}
fn receipt(op: &PendingOperation, response: &Value) -> Result<Value> {
    // Releasing a held gate never acquires or renews the execution lease.
    if op.action == "dispatch.release" && response.get("foreground").is_some() {
        return Err(INVALID);
    }
    match response["status"].as_str() {
        Some("accepted" | "rejected") if response["request_digest"] == op.request_digest => {
            if response["status"] == "accepted" {
                id(response, "task_id", 32)?;
                id(response, "task_ref", 32)?;
            } else if response.as_object().is_none_or(|r| r.len() != 3)
                || !matches!(
                    response["code"].as_str(),
                    Some("cancelled" | "not_committed" | "busy" | "idempotency_conflict")
                )
            {
                return Err(INVALID);
            }
            let mut out = select(
                response,
                &[
                    "status",
                    "task_id",
                    "revision",
                    "code",
                    "session_id",
                    "gate_revision",
                    "held",
                ],
            );
            out["action"] = json!(op.action);
            Ok(out)
        }
        Some("unknown" | "pending") => Ok(json!({"action":op.action,"status":response["status"]})),
        _ => Err(INVALID),
    }
}
fn view(task: &Value) -> Value {
    select(
        task,
        &[
            "task_id",
            "session_id",
            "task_revision",
            "gate_revision",
            "control_epoch",
            "recovery_state",
            "reason_code",
            "allowed_actions",
            "title",
            "goal",
            "criterion",
            "attempt",
            "state",
            "outcome",
            "steps",
            "version",
            "hash",
        ],
    )
}
fn follow(space: &str, response: &Value, exchange: &mut Exchange) -> Result<Value> {
    let lease = &response["foreground"];
    let run = id(lease, "run_ref", 64)?;
    let epoch = number(lease, "control_epoch")?;
    let proof = id(lease, "renewal_proof", 64)?;
    let end = Instant::now() + Duration::from_secs(30);
    let mut renewal = Instant::now() + Duration::from_secs(10);
    loop {
        let task =
            exchange(json!({"op":"task.get","space":space,"task_ref":response["task_ref"]}))?;
        if task["task_id"] != response["task_id"] {
            return Err(DENIED);
        }
        // A dispatched unit may have finished while the worker still has to
        // settle its evidence. The recovery view owns that transition.
        let active = task["recovery_state"] == "in_flight"
            || (task["recovery_state"].is_null()
                && matches!(
                    task["state"].as_str(),
                    Some("queued" | "running" | "dispatched")
                ));
        if Instant::now() >= end || response["execution"] == "check_status" || !active {
            let reply = exchange(json!({"op":"run.release","run_ref":run,"control_epoch":epoch}))?;
            if reply["status"] != "ok" {
                return Err(DENIED);
            }
            return Ok(view(&task));
        }
        if Instant::now() >= renewal {
            let reply = exchange(
                json!({"op":"run.renew","run_ref":run,"control_epoch":epoch,"proof":proof}),
            )?;
            if reply["status"] != "ok" {
                return Err(DENIED);
            }
            renewal = Instant::now() + Duration::from_secs(10)
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}
