use super::*;

// Handoffs can be edited after a template was inspected. Reject personal
// references again before Lite, including in a pasted/edited JSON field.
pub(super) fn safe_handoff(text: &str) -> bool {
    let mut plain = String::new();
    for c in text.chars() {
        match c {
            '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => {
                return false
            }
            '\u{ff01}'..='\u{ff5e}' => plain.push((c as u32 - 0xfee0) as u8 as char),
            _ => plain.push(c),
        }
    }
    plain.make_ascii_lowercase();
    if plain.contains(['\\', '@', '<', '>'])
        || plain
            .as_bytes()
            .windows(3)
            .any(|w| w[0] == b'%' && w[1..].iter().all(u8::is_ascii_hexdigit))
        || plain
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|s| s.len() >= 32)
        || [
            "-----begin ",
            "bearer ",
            "aiza",
            "github_pat_",
            "ghp_",
            "gho_",
            "ghs_",
            "ghu_",
            "ghr_",
            "file:",
        ]
        .iter()
        .any(|p| plain.contains(p))
        || plain
            .match_indices("sk-")
            .any(|(i, _)| !plain[..i].ends_with(|c: char| c.is_ascii_alphanumeric()))
        || plain.match_indices("akia").any(|(i, _)| {
            plain[i + 4..]
                .bytes()
                .take_while(u8::is_ascii_alphanumeric)
                .count()
                >= 16
        })
    {
        return false;
    }
    for (i, _) in plain.match_indices('/') {
        let (left, right) = plain.split_at(i);
        if !left.ends_with(char::is_alphanumeric)
            || right[1..].starts_with('/')
            || right[1..]
                .split_whitespace()
                .next()
                .is_some_and(|word| word.contains('/'))
        {
            return false;
        }
    }
    let folded: String = plain
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '"' | '\'' | '_' | '-'))
        .collect();
    !folded.match_indices([':', '=']).any(|(idx, _)| {
        [
            "secret",
            "token",
            "apikey",
            "cookie",
            "password",
            "privatekey",
            "authorization",
            "credential",
            "projectid",
            "projectgrant",
            "spaceid",
            "sessionid",
            "binding",
            "receipt",
            "grant",
            "凭据",
            "憑證",
            "密码",
            "密碼",
            "私钥",
            "私鑰",
            "密钥",
            "金鑰",
            "项目授权",
            "專案授權",
            "项目许可",
            "專案許可",
        ]
        .iter()
        .any(|pat| folded[..idx].ends_with(pat))
    })
}

pub(super) fn plan(tx: &Transaction, d: &Domain, key: &str) -> Result<Value> {
    let r = d.request;
    if r.action.starts_with("history.") {
        return corrections::plan(d);
    }
    if r.kind.as_deref() == Some("workflow") {
        return workflow::plan(d);
    }
    let closing = MAINTENANCE.contains(&r.action.as_str());
    let memory = r.action.starts_with("memory.");
    let expected = r.expected.ok_or(INVALID)?;
    let proof = if let Some(method) = &r.method {
        method.plan(
            tx,
            d.owner,
            &d.space,
            r.recipient.as_deref(),
            r.usage.as_deref().ok_or(INVALID)?,
        )?
    } else if r.action == "learning.propose" && r.kind.is_none() {
        evidence::preview(tx, d)?
    } else {
        json!({})
    };
    let target = if memory && expected == 0 {
        digest(&("memory.v1", &d.scope, key))
    } else if expected == 0 && matches!(r.kind.as_deref(), Some("new_member" | "routine" | "role"))
    {
        digest(&("handoff.v1", &d.scope, &r.kind, key))
    } else if let Some(id) = &r.target {
        id.clone()
    } else {
        proof["target"].as_str().ok_or(INVALID)?.to_owned()
    };
    let old = d.head(&target)?.unwrap_or(Value::Null);
    let kind = if memory {
        "memory"
    } else if closing {
        old["kind"]
            .as_str()
            .filter(|k| matches!(*k, "new_member" | "routine" | "role" | "attribution"))
            .ok_or(STALE)?
    } else {
        r.kind.as_deref().unwrap_or("attribution")
    };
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
        && kind != "method"
        && !(usage == "detail"
            && r.source.is_some()
            && matches!(r.domain.as_str(), "session" | "project"))
    {
        return Err(INVALID);
    }
    let content = if closing {
        "withdrawn"
    } else if memory || matches!(kind, "new_member" | "routine" | "role") {
        r.content.as_deref().ok_or(INVALID)?
    } else {
        proof["title"].as_str().ok_or(STALE)?
    };
    let valid = if memory {
        agent_proto::local_tasks::memory_body(content)
    } else {
        !content.trim().is_empty()
            && content.chars().count() <= 512
            && !content
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
    };
    if !valid || (matches!(kind, "new_member" | "routine" | "role") && !safe_handoff(content)) {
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
    if i.action.starts_with("history.") {
        return corrections::record(d, c, i, decision, now);
    }
    let (db, o, s, r) = (d.db, d.owner, d.space.as_str(), d.request);
    let p = &i.disclosure;
    let id = p["target"].as_str().ok_or(INVALID)?;
    let rev = p["revision"].as_i64().ok_or(INVALID)?;
    let kind = p["kind"].as_str().ok_or(INVALID)?;
    let closing = MAINTENANCE.contains(&i.action.as_str());
    let restriction = p["proof"]["promotion"]
        .as_str()
        .or(r.source.as_deref())
        .unwrap_or("");
    let raw = json!({"content":p["content"],"scope":p["seal"],"conditions":p["usage"],"restrictions":restriction});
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
    if r.kind.as_deref() == Some("workflow") {
        workflow::apply(d, p, &result)?;
    }
    if let Some(method) = &r.method {
        method.apply(
            db,
            o,
            s,
            r.recipient.as_deref(),
            r.usage.as_deref().ok_or(INVALID)?,
            decision,
        )?;
    }
    if kind == "attribution" && !closing {
        evidence::credit(d, p, rev)?;
    }
    event(db, o, s, None, &format!("{}.{}", i.action, result), payload)
}
