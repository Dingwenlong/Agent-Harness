//! Read-only, stop-and-wait bridge for the in-repo consumer. The signing
//! key and the authenticated pipe stay inside the native process.
use super::*;
use std::sync::mpsc::{sync_channel, RecvTimeoutError};

pub(super) const CAPABILITIES: [&str; 5] = [
    "session.describe",
    "project.open",
    "project.snapshot",
    "events.next",
    "events.cancel",
];

fn output(value: &Value) -> Result<()> {
    #[cfg(test)]
    print!("OBSERVE=");
    emit(value)
}

// Never expose the native recovery revision, durable task/session IDs or
// paging references to an observer. Only the first snapshot page is live.
pub(super) fn page(value: Value) -> Result<Value> {
    let tasks = value["tasks"]
        .as_array()
        .ok_or(DENIED)?
        .iter()
        .map(|row| {
            let token = row["task_ref"].as_str().ok_or(DENIED)?;
            Ok(json!({"task_ref":token}))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut result = json!({"space":value["space"],"scope_id":value["scope_id"],"tasks":tasks});
    if let Some(subscription) = value.get("subscription") {
        result["subscription"] = subscription.clone();
    }
    Ok(result)
}

pub(super) fn run(f: &mut File, peer: &Peer, project: &str, description: Value) -> Result<Value> {
    if description["project"] != project
        || description["capabilities"] != json!(CAPABILITIES)
        || description["protocol"] != "centaurus.runtime"
        || description["version"] != 1
    {
        return Err("capability_unavailable");
    }
    output(&description)?;
    // One dedicated observer process. Never tie revocation detection to an
    // SDK request: the parent may be idle on stdin when the grant is revoked.
    let (tx, rx) = sync_channel(0);
    thread::Builder::new()
        .name("observer-stdin".into())
        .spawn(move || {
            let mut input = io::stdin().lock();
            while !input.fill_buf().is_ok_and(|b| b.is_empty()) {
                let item = line(&mut input, 4095);
                let end = item.is_err();
                if tx.send(item).is_err() || end {
                    break;
                }
            }
        })
        .map_err(|_| BUSY)?;
    loop {
        // The writer can close with a final error frame still buffered.
        // PeekNamedPipe then succeeds. No data is allowed while idle on
        // this pull-only channel, so either case must invalidate the view.
        if !peer.alive() || !matches!(pipe::available(f), Ok(0)) {
            return Err(DENIED);
        }
        let raw = match rx.recv_timeout(Duration::from_millis(40)) {
            Ok(item) => item?,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let frame: Value = serde_json::from_str(&raw).map_err(|_| INVALID)?;
        send(f, &frame)?;
        let reply: Value = recv(f, SHORT, || peer.alive())?;
        output(&reply)?;
        if reply["type"] == "error" {
            break;
        }
    }
    Ok(json!({"type":"closed"}))
}
