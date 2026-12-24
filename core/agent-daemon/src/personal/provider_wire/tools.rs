//! Native tool envelopes. A model may propose exactly one declared function.
//! The caller must still apply its typed argument checks, policy, one-shot
//! approval and journal before invoking a host capability.
use super::{strict_json, Checked, INVALID, MAX_ANSWER, MAX_TEXT};
use agent_proto::digest;
use serde_json::{json, Value};
use std::collections::HashSet;

const MAX_REQUESTS: usize = 6;
const MAX_CONTEXT: usize = 128 * 1024;

#[derive(Clone, Copy)]
pub(super) struct Turn<'a> {
    pub(super) provider: &'a str,
    pub(super) model: &'a str,
    pub(super) text: &'a str,
    pub(super) tools: &'a [Value],
    pub(super) history: &'a [Value],
}

fn token(v: &str, limit: usize) -> bool {
    (1..=limit).contains(&v.len())
        && v.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
}

fn object(v: &Value, length: usize) -> bool {
    v.as_object().is_some_and(|m| m.len() == length)
}

fn sensitive(v: &Value, key: &str) -> bool {
    let secret = |s: &str| {
        s.chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .contains(key)
    };
    match v {
        Value::Object(o) => o.iter().any(|(k, v)| secret(k) || sensitive(v, key)),
        Value::Array(a) => a.iter().any(|v| sensitive(v, key)),
        Value::String(s) => secret(s),
        _ => false,
    }
}

impl Turn<'_> {
    pub(super) fn enabled(self) -> bool {
        !self.tools.is_empty() && self.history.len() < MAX_REQUESTS - 1
    }

    // An internal consistency check, not a credential. Never accept history
    // from IPC. Bind to the original disclosure and all prior tool results.
    fn binding(self, n: usize, call: &Value) -> String {
        digest(&(
            "native_tool_v1",
            self.provider,
            self.model,
            self.text,
            &self.history[..n],
            &call["id"],
            &call["name"],
            &call["arguments"],
            &call["_wire"]["context"],
        ))
    }

    pub(super) fn configure(self, body: &mut Value, key: &str) -> Checked<()> {
        if self.tools.is_empty() && self.history.is_empty() {
            return Ok(());
        }
        if self.tools.len() > 32 || self.history.len() >= MAX_REQUESTS {
            return Err(INVALID);
        }
        let mut names = HashSet::new();
        let mut functions = Vec::new();
        for tool in self.tools {
            let name = tool["name"].as_str().ok_or(INVALID)?;
            let description = tool["description"].as_str().ok_or(INVALID)?;
            let schema = &tool["parameters"];
            if !object(tool, 3)
                || !token(name, 64)
                || !names.insert(name)
                || description.trim().is_empty()
                || description.len() > 4096
                || schema["type"] != "object"
                || !schema["properties"].is_object()
                || schema.to_string().len() > MAX_TEXT
                || sensitive(tool, key)
            {
                return Err(INVALID);
            }
            functions.push(if self.provider == "Claude" {
                json!({"name":name,"description":description,"input_schema":schema})
            } else {
                json!({"type":"function","function":tool})
            });
        }
        if !functions.is_empty() {
            body["tools"] = Value::Array(functions);
        }
        body["tool_choice"] = match (self.provider, self.enabled()) {
            ("Claude", true) => json!({"type":"auto","disable_parallel_tool_use":true}),
            ("Claude", false) => json!({"type":"none"}),
            (_, true) => json!("auto"),
            (_, false) => json!("none"),
        };
        let messages = body["messages"].as_array_mut().ok_or(INVALID)?;
        let mut ids = HashSet::new();
        for (n, item) in self.history.iter().enumerate() {
            let call = &item["call"];
            let result = &item["result"];
            let id = call["id"].as_str().ok_or(INVALID)?;
            if !object(item, 2)
                || !object(call, 4)
                || !object(&call["_wire"], 2)
                || !token(id, 128)
                || !ids.insert(id)
                || !call["name"].as_str().is_some_and(|s| token(s, 64))
                || !call["arguments"].is_object()
                || !result.is_object()
                || result.to_string().len() > MAX_ANSWER
                || call.to_string().len() > MAX_CONTEXT
                || sensitive(item, key)
                || call["_wire"]["binding"] != self.binding(n, call)
            {
                return Err(INVALID);
            }
            let ctx = &call["_wire"]["context"];
            let name = &call["name"];
            let args = &call["arguments"];
            if self.provider == "Claude" {
                let mut blocks = ctx["blocks"].as_array().ok_or(INVALID)?.clone();
                blocks.push(json!({"type":"tool_use","id":id,"name":name,"input":args}));
                messages.push(json!({"role":"assistant","content":blocks}));
                messages.push(json!({"role":"user","content":[
                    {"type":"tool_result","tool_use_id":id,"content":result.to_string()}]}));
            } else {
                let mut tool = json!({"id":id,"type":"function","function":{"name":name,"arguments":args.to_string()}});
                if self.provider == "Gemini" && !ctx["signature"].is_null() {
                    tool["extra_content"] =
                        json!({"google":{"thought_signature":ctx["signature"]}});
                }
                let mut answer =
                    json!({"role":"assistant","content":ctx["content"],"tool_calls":[tool]});
                if self.provider == "DeepSeek" && !ctx["reasoning"].is_null() {
                    answer["reasoning_content"] = ctx["reasoning"].clone();
                }
                messages.push(answer);
                messages
                    .push(json!({"role":"tool","tool_call_id":id,"content":result.to_string()}));
            }
        }
        Ok(())
    }
}

// Partial argument bytes never leave this module. Each stream is used for
// a single response and is discarded at the first invalid frame.
struct Pending {
    id: String,
    name: String,
    fragments: String,
}

pub(super) struct Calls<'a> {
    turn: Turn<'a>,
    pending: Option<Pending>,
    blocks: Vec<Value>,
    reasoning: Option<String>,
    signature: Option<String>,
}

impl<'a> Calls<'a> {
    pub(super) fn new(turn: Turn<'a>) -> Self {
        Self {
            turn,
            pending: None,
            blocks: Vec::new(),
            reasoning: None,
            signature: None,
        }
    }
    pub(super) fn pending(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn start(&mut self, id: &Value, name: &Value) -> Checked<()> {
        let id = id.as_str().ok_or(INVALID)?;
        let name = name.as_str().ok_or(INVALID)?;
        if self.pending()
            || !token(id, 128)
            || !token(name, 64)
            || !self.turn.tools.iter().any(|t| t["name"] == name)
            || self
                .turn
                .history
                .iter()
                .any(|item| item["call"]["id"] == id)
        {
            return Err(INVALID);
        }
        self.pending = Some(Pending {
            id: id.into(),
            name: name.into(),
            fragments: String::new(),
        });
        Ok(())
    }
    pub(super) fn append(&mut self, part: &Value) -> Checked<()> {
        let buf = &mut self.pending.as_mut().ok_or(INVALID)?.fragments;
        let s = part.as_str().ok_or(INVALID)?;
        if buf.len() + s.len() > MAX_TEXT {
            return Err(INVALID);
        }
        buf.push_str(s);
        Ok(())
    }
    pub(super) fn block(&mut self, block: Value) -> Checked<()> {
        if self.blocks.len() >= 24 || block.to_string().len() > MAX_CONTEXT {
            return Err(INVALID);
        }
        self.blocks.push(block);
        Ok(())
    }

    pub(super) fn chat(&mut self, d: &Value) -> Checked<()> {
        if self.turn.provider == "DeepSeek" && !d["reasoning_content"].is_null() {
            let s = d["reasoning_content"].as_str().ok_or(INVALID)?;
            let r = self.reasoning.get_or_insert_with(String::new);
            if r.len() + s.len() > MAX_ANSWER {
                return Err(INVALID);
            }
            r.push_str(s);
        }
        if d["tool_calls"].is_null() {
            return Ok(());
        }
        let [delta] = d["tool_calls"].as_array().ok_or(INVALID)?.as_slice() else {
            return Err(INVALID);
        };
        // Gemini can deliver one complete unindexed call. Fragmented
        // continuations always require an explicit zero index.
        let gemini = self.turn.provider == "Gemini";
        let f = &delta["function"];
        if delta["index"].as_u64() != Some(0)
            && !(gemini
                && delta.get("index").is_none()
                && !self.pending()
                && f["arguments"].is_string())
        {
            return Err(INVALID);
        }
        if !self.pending() {
            if delta["type"] != "function" {
                return Err(INVALID);
            }
            self.start(&delta["id"], &f["name"])?;
        } else if !delta["id"].is_null() || !delta["type"].is_null() || !f["name"].is_null() {
            return Err(INVALID);
        }
        if !delta["extra_content"].is_null() {
            let sig = delta["extra_content"]["google"]["thought_signature"]
                .as_str()
                .ok_or(INVALID)?;
            if !gemini
                || self.signature.is_some()
                || sig.is_empty()
                || sig.len() > MAX_ANSWER
                || !sig.bytes().all(|c| c.is_ascii_graphic())
            {
                return Err(INVALID);
            }
            self.signature = Some(sig.into());
        }
        if !f["arguments"].is_null() {
            self.append(&f["arguments"])?;
        }
        Ok(())
    }

    pub(super) fn finish(self, content: &str, key: &str) -> Checked<Value> {
        let pending = self.pending.ok_or(INVALID)?;
        let name = pending.name;
        let args = strict_json(pending.fragments.as_bytes()).map_err(|_| INVALID)?;
        let input = args.as_object().ok_or(INVALID)?;
        let tool = self
            .turn
            .tools
            .iter()
            .find(|t| t["name"] == name)
            .ok_or(INVALID)?;
        let schema = &tool["parameters"];
        if input.keys().any(|k| schema["properties"].get(k).is_none()) {
            return Err(INVALID);
        }
        if let Some(required) = schema.get("required") {
            for field in required.as_array().ok_or(INVALID)? {
                if !input.contains_key(field.as_str().ok_or(INVALID)?) {
                    return Err(INVALID);
                }
            }
        }
        let context = if self.turn.provider == "Claude" {
            json!({"blocks":self.blocks})
        } else {
            if self.turn.provider == "Gemini"
                && self.turn.model.starts_with("gemini-3")
                && self.signature.is_none()
            {
                return Err(INVALID);
            }
            json!({"content":(!content.is_empty()).then_some(content),"signature":self.signature,"reasoning":self.reasoning})
        };
        let mut call =
            json!({"id":pending.id,"name":name,"arguments":args,"_wire":{"context":context}});
        call["_wire"]["binding"] = json!(self.turn.binding(self.turn.history.len(), &call));
        if call.to_string().len() > MAX_CONTEXT || sensitive(&call, key) {
            return Err(INVALID);
        }
        Ok(call)
    }
}
