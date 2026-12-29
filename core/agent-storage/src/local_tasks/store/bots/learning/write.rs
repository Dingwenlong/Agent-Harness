use super::*;

pub(super) fn plan(tx: &Transaction, d: &Domain, key: &str) -> Result<Value> {
    let r = d.request;
    let closing = MAINTENANCE.contains(&r.action.as_str());
    let memory = r.action.starts_with("memory.");
    let kind = if memory { "memory" } else { "attribution" };
    let expected = r.expected.ok_or(INVALID)?;
    let proof = if r.action == "learning.propose" {
        evidence::preview(tx, d)?
    } else {
        json!({})
    };
    let target = if memory && expected == 0 {
        digest(&("memory.v1", &d.scope, key))
    } else if let Some(id) = &r.target {
        id.clone()
    } else {
        proof["target"].as_str().ok_or(INVALID)?.to_owned()
    };
    let old = d.head(&target)?.unwrap_or(Value::Null);
    if expected != old["revision"].as_i64().unwrap_or(0) || expected > 0 && old["kind"] != kind {
        return Err(STALE);
    }
    let previous = if expected > 0 {
        if MAINTENANCE.contains(&old["action"].as_str().ok_or(STALE)?) {
            return Err(STALE);
        }
        if closing {
            Value::Null
        } else {
            let body = d.live(&old)?.ok_or(STALE)?;
            if r.source.as_deref() != body["restrictions"].as_str().filter(|s| !s.is_empty()) {
                return Err(DENIED);
            }
            body["content"].clone()
        }
    } else {
        Value::Null
    };
    let source = if let Some(src) = &r.source {
        let parent = d.head(src)?.ok_or(STALE)?;
        if parent["kind"] != "attribution"
            || parent["revision"].as_i64() != r.source_rev
            || d.live(&parent)?.is_none()
        {
            return Err(STALE);
        }
        parent["result"].clone()
    } else {
        Value::Null
    };
    let usage = r.usage.as_deref().unwrap_or("note");
    if usage != "note"
        && !(usage == "detail"
            && r.source.is_some()
            && matches!(r.domain.as_str(), "session" | "project"))
    {
        return Err(INVALID);
    }
    let content = if closing {
        "withdrawn"
    } else if memory {
        r.content.as_deref().ok_or(INVALID)?
    } else {
        proof["title"].as_str().ok_or(STALE)?
    };
    if content.trim().is_empty()
        || content.chars().count() > 512
        || content
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
    {
        return Err(INVALID);
    }
    let binding = if closing { &old } else { &d.binding };
    let bot_label = if !closing {
        r.bot_id
            .as_ref()
            .map(|b| queries::profile(tx, d.owner, b).map(|v| v["label"].clone()))
            .transpose()?
    } else {
        None
    };
    Ok(
        json!({"action":r.action,"domain":r.domain,"space":d.space,"project":d.project,"bot_id":r.bot_id,
      "bot_label":bot_label,"session":r.session,"session_generation":d.session_generation,
      "binding_rev":binding["binding_rev"],"version":binding["version"],"expected":expected,"revision":expected+1,
      "target":target,"kind":kind,"previous":previous,"content":content,"usage":usage,
      "sources":i64::from(r.source.is_some()||r.task.is_some()),"proof":proof,"policy":d.policy,
      "source":r.source,"source_rev":r.source_rev,"source_digest":source,"seal":d.seal(),"network":false,"fee":0}),
    )
}

pub(super) fn record(d: &Domain, c: &Caller, i: &Intent, decision: &str, now: i64) -> Result<()> {
    let (db, o, s, r) = (d.db, d.owner, d.space.as_str(), d.request);
    let p = &i.disclosure;
    let id = p["target"].as_str().ok_or(INVALID)?;
    let rev = p["revision"].as_i64().ok_or(INVALID)?;
    let kind = p["kind"].as_str().ok_or(INVALID)?;
    let closing = MAINTENANCE.contains(&i.action.as_str());
    let raw = json!({"content":p["content"],"scope":p["seal"],"conditions":p["usage"],"restrictions":r.source.as_deref().unwrap_or("")});
    let result = digest(&(
        &r.domain,
        kind,
        id,
        rev,
        &i.action,
        &i.request_digest,
        decision,
        raw.to_string(),
    ));
    let payload = json!({"target":id,"revision":rev,"domain":r.domain,"result":result});
    let local = scope(o, s, json!([])).to_string();
    db.execute("INSERT INTO feedback_events(owner_id,space_id,event_id,event_type,payload_json,privacy_mode,scope_json)
        VALUES(?,?,?,?,?,'local_only',?)",params![o,s,result,i.action,payload.to_string(),local]).map_err(db_error)?;
    if let Some(source) = &r.source {
        db.execute("INSERT INTO learning_input(owner_id,space_id,target,revision,ordinal,source,source_rev,purpose,source_digest,permission_epoch)
           VALUES(?,?,?,?,1,?,?,'evidence',?,?)",params![o,s,id,rev,source,r.source_rev,p["source_digest"].as_str(),d.policy]).map_err(db_error)?;
    } else if let Some(source) = p["proof"].get("dependency") {
        db.execute("INSERT INTO learning_input(owner_id,space_id,target,revision,ordinal,source,source_rev,purpose,source_digest,permission_epoch)
           VALUES(?,?,?,?,1,?,?,'restrict',?,?)",params![o,s,id,rev,source["target"].as_str(),source["revision"].as_i64(),source["digest"].as_str(),d.policy]).map_err(db_error)?;
    }
    let memory = (kind == "memory").then_some(id);
    if memory.is_some() {
        let n=db.execute("UPDATE memories SET is_head=0 WHERE owner_id=? AND space_id=? AND memory_id=? AND revision=? AND is_head=1",
          params![o,s,id,rev-1]).map_err(db_error)?;
        if n != usize::from(rev > 1) {
            return Err(STALE);
        }
        db.execute("INSERT INTO memories(owner_id,space_id,memory_id,scope_id,slot_key,value_json,value_hash,
            origin,source_event_id,profile_revision,is_head,state,evidence_json,privacy_mode,scope_json,
            revision,base_revision,operation_id,origin_device_id)
          VALUES(?,?,?,?,'learning.note.v1',?,?,'explicit_default',?,?,1,?,?,'local_only',?,?,?,?,?)",
          params![o,s,id,d.scope,raw.to_string(),digest(&raw),result,rev,if closing{"revoked"}else{"current"},
            json!(r.source.iter().collect::<Vec<_>>()).to_string(),local,rev,(rev>1).then_some(rev-1),result,
            digest(&(o,"device"))]).map_err(db_error)?;
    }
    db.execute("INSERT INTO learning_decision(owner_id,space_id,domain,session_id,bot_id,binding_rev,version,
       registration,op_key,action,kind,target,revision,expected,request_digest,decision_digest,result_digest,
       accepted_ms,memory_id,memory_rev,draft_json,policy_revision) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
       params![o,s,r.domain,r.session,r.bot_id,p["binding_rev"].as_i64(),p["version"].as_i64(),c.registration,i.key,
         i.action,kind,id,rev,rev-1,i.request_digest,decision,result,now,memory,memory.map(|_|rev),raw.to_string(),d.policy]).map_err(db_error)?;
    if kind == "attribution" && !closing {
        evidence::credit(d, p, rev)?;
    }
    event(db, o, s, None, &format!("{}.{}", i.action, result), payload)
}
