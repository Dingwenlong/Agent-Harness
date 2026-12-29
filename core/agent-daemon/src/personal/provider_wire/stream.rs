//! Incremental SSE framing. A truncated last event, mixed protocol,
//! unauthorized function, or non-success stop invalidates the entire turn.
use super::{
    strict_json,
    tools::{Calls, Turn},
    Checked, Reply, INVALID, MAX_ANSWER, MAX_FRAME, MAX_WIRE,
};
use serde_json::{json, Value};
use zeroize::{Zeroize, Zeroizing};

const MAX_COUNT: u64 = (1 << 53) - 1;

#[derive(Default)]
pub(super) struct Stream<'a> {
    pub(super) meter: Option<super::member::Meter>,
    received: usize,
    first: bool,
    cr: bool,
    line: Vec<u8>,
    event: Option<String>,
    data: String,
    claude: Option<Claude>,
    calls: Option<Calls<'a>>,
    stream_id: Option<String>,
    stopped: bool,
    done: bool,
    reply: Reply,
}

#[derive(Default)]
struct Claude {
    started: bool,
    in_delta: bool,
    unsigned: bool,
    block: Option<Block>,
    index: u64,
    cache_reads: Option<u64>,
    cache_writes: Option<u64>,
}

enum Block {
    Text(usize),
    Thinking(String, String),
    Redacted(Value),
    Tool,
}

fn cumulative(prior: &mut Option<u64>, value: &Value) -> Checked<()> {
    if value.is_null() {
        return Ok(());
    }
    let n = value.as_u64().filter(|n| *n <= MAX_COUNT).ok_or(INVALID)?;
    if prior.is_some_and(|old| n < old) {
        return Err(INVALID);
    }
    *prior = Some(n);
    Ok(())
}

impl Reply {
    fn push(&mut self, text: &Value) -> Checked<()> {
        let text = text.as_str().ok_or(INVALID)?;
        if text.len() > MAX_ANSWER - self.answer.len() || text.contains('\0') {
            return Err(INVALID);
        }
        self.answer.push_str(text);
        Ok(())
    }

    fn totals(&mut self, claude: Option<Claude>) -> Checked<()> {
        // Each component is at most 2^53 - 1. The sum of all four fits in
        // u64, but must still be exactly representable in desktop JSON.
        if let (Some(s), Some(input)) = (claude, self.input_tokens.as_mut()) {
            *input += s.cache_reads.unwrap_or(0) + s.cache_writes.unwrap_or(0);
        }
        let sum = self.input_tokens.unwrap_or(0) + self.output_tokens.unwrap_or(0);
        if sum > MAX_COUNT || self.total_tokens.is_some_and(|n| n < sum) {
            return Err(INVALID);
        }
        if self.input_tokens.is_some() && self.output_tokens.is_some() {
            self.total_tokens.get_or_insert(sum);
        }
        Ok(())
    }
}

impl<'a> Stream<'a> {
    pub(super) fn new(provider: &str) -> Self {
        Self {
            first: true,
            claude: (provider == "Claude").then(Claude::default),
            ..Self::default()
        }
    }

    pub(super) fn turn(turn: Turn<'a>) -> Self {
        let mut stream = Self::new(turn.provider);
        if turn.enabled() {
            stream.calls = Some(Calls::new(turn));
        }
        stream
    }

    pub(super) fn feed(&mut self, bytes: &[u8]) -> Checked<()> {
        if bytes.len() > MAX_WIRE - self.received {
            return Err(INVALID);
        }
        self.received += bytes.len();
        for &byte in bytes {
            let paired = self.cr && byte == b'\n';
            self.cr = byte == b'\r';
            if paired {
                continue;
            }
            if matches!(byte, b'\r' | b'\n') {
                let raw = std::mem::take(&mut self.line);
                let line = std::str::from_utf8(&raw).map_err(|_| INVALID)?;
                let line = if std::mem::take(&mut self.first) {
                    line.strip_prefix('\u{feff}').unwrap_or(line)
                } else {
                    line
                };
                self.field(line)?;
            } else if self.line.len() < MAX_FRAME {
                self.line.push(byte);
            } else {
                return Err(INVALID);
            }
        }
        Ok(())
    }

    fn field(&mut self, line: &str) -> Checked<()> {
        if line.is_empty() {
            let event = self.event.take();
            let mut data = std::mem::take(&mut self.data);
            if data.is_empty() && event.is_none() {
                return Ok(());
            }
            if self.done {
                return Err(INVALID);
            }
            data.pop(); // remove only the final SSE newline
            return self.dispatch(event.as_deref(), &data);
        }
        if line.starts_with(':') {
            return Ok(());
        }
        let (name, raw) = line.split_once(':').ok_or(INVALID)?;
        let value = raw.strip_prefix(' ').unwrap_or(raw);
        match name {
            "event" if self.event.is_none() && value.len() <= 64 => {
                self.event = Some(value.to_owned())
            }
            "data" if self.data.len() + value.len() < MAX_FRAME => {
                self.data.push_str(value);
                self.data.push('\n');
            }
            _ => return Err(INVALID),
        }
        Ok(())
    }

    fn dispatch(&mut self, event: Option<&str>, data: &str) -> Checked<()> {
        if self.claude.is_none() && event.is_none() && data == "[DONE]" && self.stopped {
            self.done = true;
            return Ok(());
        }
        let v = strict_json(data.as_bytes()).map_err(|_| INVALID)?;
        if !v.is_object()
            || !v["error"].is_null()
            || !(v["usage"].is_null() || v["usage"].is_object())
        {
            return Err(INVALID);
        }
        if let Some(meter) = &mut self.meter {
            meter.observe(&v)?;
        }
        if let Some(state) = self.claude.as_mut() {
            let kind = v["type"].as_str().ok_or(INVALID)?;
            if event != Some(kind) {
                return Err(INVALID);
            }
            match kind {
                "ping" => {}
                "message_start" if !state.started => {
                    let m = &v["message"];
                    if m["role"] != "assistant"
                        || !m["content"].as_array().is_some_and(Vec::is_empty)
                        || !m["stop_reason"].is_null()
                        || !(m["usage"].is_null() || m["usage"].is_object())
                    {
                        return Err(INVALID);
                    }
                    state.started = true;
                    // message_start.output_tokens is preliminary, not the total.
                    state.input(&m["usage"], &mut self.reply)?;
                }
                "message_delta" if state.started && state.block.is_none() && !self.stopped => {
                    state.in_delta = true;
                    match &v["delta"]["stop_reason"] {
                        Value::Null => {}
                        reason
                            if reason == "end_turn"
                                && !self.calls.as_ref().is_some_and(Calls::pending) =>
                        {
                            self.stopped = true
                        }
                        reason
                            if reason == "tool_use"
                                && self.calls.as_ref().is_some_and(Calls::pending) =>
                        {
                            self.stopped = true
                        }
                        _ => return Err(INVALID),
                    }
                    // Anthropic sends cumulative values, not token deltas.
                    state.input(&v["usage"], &mut self.reply)?;
                    cumulative(&mut self.reply.output_tokens, &v["usage"]["output_tokens"])?;
                }
                "message_stop" if self.stopped => self.done = true,
                _ if state.started && !state.in_delta => {
                    state.content(kind, &v, &mut self.reply, self.calls.as_mut())?
                }
                _ => return Err(INVALID),
            }
        } else {
            if event.is_some() {
                return Err(INVALID);
            }
            self.chat(&v)?;
        }
        Ok(())
    }

    fn chat(&mut self, v: &Value) -> Checked<()> {
        if let Some(id) = v.get("id") {
            let id = id
                .as_str()
                .filter(|id| !id.is_empty() && id.len() <= 256)
                .ok_or(INVALID)?;
            if self.stream_id.get_or_insert_with(|| id.into()) != id {
                return Err(INVALID);
            }
        }
        let choices = v["choices"].as_array().ok_or(INVALID)?;
        let usage = &v["usage"];
        match choices.as_slice() {
            // Gemini may append a usage-only chunk. DeepSeek reports usage
            // alongside the terminal choice.
            [] if self.stopped && usage.is_object() => {}
            [choice] if !self.stopped && choice["index"].as_u64() == Some(0) => {
                let d = &choice["delta"];
                if !d.is_object()
                    || !(d["role"].is_null() || d["role"] == "assistant")
                    || (self.calls.is_none() && !d["tool_calls"].is_null())
                    || !d["server_tool_calls"].is_null()
                    || !d["function_call"].is_null()
                    || !d["refusal"].is_null()
                {
                    return Err(INVALID);
                }
                // Never project private reasoning into visible assistant text.
                if !d["content"].is_null() {
                    self.reply.push(&d["content"])?;
                }
                if let Some(calls) = &mut self.calls {
                    calls.chat(d)?;
                }
                let proposed = self.calls.as_ref().is_some_and(Calls::pending);
                match &choice["finish_reason"] {
                    Value::Null => {}
                    reason if reason == "stop" && !proposed => self.stopped = true,
                    reason if reason == "tool_calls" && proposed => self.stopped = true,
                    _ => return Err(INVALID),
                }
            }
            _ => return Err(INVALID),
        }
        cumulative(&mut self.reply.input_tokens, &usage["prompt_tokens"])?;
        cumulative(&mut self.reply.output_tokens, &usage["completion_tokens"])?;
        cumulative(&mut self.reply.total_tokens, &usage["total_tokens"])
    }

    pub(super) fn finish(self, key: &str) -> Checked<Reply> {
        let (reply, rejected) = self.finish_checked(key)?;
        if rejected {
            return Err(INVALID);
        }
        Ok(reply)
    }

    // An absent terminal frame or an invalid meter is not a chargeable
    // receipt. After complete framing, validate the payload separately so
    // a member can settle a paid but unusable answer without releasing it.
    pub(super) fn finish_checked(mut self, key: &str) -> Checked<(Reply, bool)> {
        if !self.done || !self.line.is_empty() || !self.data.is_empty() || self.event.is_some() {
            self.reply.answer.zeroize();
            return Err(INVALID);
        }
        self.reply.totals(self.claude)?;
        let compact = Zeroizing::new(
            self.reply
                .answer
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>(),
        );
        // Check the assembled response so a key split over multiple events
        // cannot cross the transport boundary.
        let pending = self.calls.filter(Calls::pending);
        let mut rejected = (compact.is_empty() && pending.is_none()) || compact.contains(key);
        if rejected {
            self.reply.answer.zeroize();
        } else if let Some(calls) = pending {
            self.reply.call = calls.finish(&self.reply.answer, key).ok();
            rejected = self.reply.call.is_none();
            self.reply.answer.zeroize();
        }
        Ok((self.reply, rejected))
    }
}

impl Claude {
    fn input(&mut self, usage: &Value, reply: &mut Reply) -> Checked<()> {
        cumulative(&mut self.cache_reads, &usage["cache_read_input_tokens"])?;
        cumulative(
            &mut self.cache_writes,
            &usage["cache_creation_input_tokens"],
        )?;
        cumulative(&mut reply.input_tokens, &usage["input_tokens"])
    }

    fn content(
        &mut self,
        kind: &str,
        v: &Value,
        reply: &mut Reply,
        calls: Option<&mut Calls<'_>>,
    ) -> Checked<()> {
        if v["index"].as_u64() != Some(self.index) {
            return Err(INVALID);
        }
        match kind {
            "content_block_start" if self.block.is_none() => {
                if calls.as_deref().is_some_and(Calls::pending) {
                    return Err(INVALID);
                }
                let b = &v["content_block"];
                self.block = Some(match b["type"].as_str() {
                    Some("text") => {
                        if !reply.answer.is_empty() {
                            reply.push(&Value::String("\n".into()))?;
                        }
                        let offset = reply.answer.len();
                        reply.push(&b["text"])?;
                        Block::Text(offset)
                    }
                    Some("thinking") => Block::Thinking(
                        b["thinking"].as_str().unwrap_or_default().into(),
                        b["signature"].as_str().unwrap_or_default().into(),
                    ),
                    Some("redacted_thinking") => Block::Redacted(b["data"].clone()),
                    Some("tool_use")
                        if !self.unsigned
                            && b["input"] == json!({})
                            && (b["caller"].is_null() || b["caller"]["type"] == "direct") =>
                    {
                        calls.ok_or(INVALID)?.start(&b["id"], &b["name"])?;
                        Block::Tool
                    }
                    _ => return Err(INVALID),
                });
            }
            "content_block_delta" => {
                let d = &v["delta"];
                match (&mut self.block, d["type"].as_str()) {
                    (Some(Block::Text(_)), Some("text_delta")) => reply.push(&d["text"])?,
                    (Some(Block::Thinking(text, sig)), Some("thinking_delta"))
                        if sig.is_empty() =>
                    {
                        let part = d["thinking"].as_str().ok_or(INVALID)?;
                        if calls.is_some() {
                            if text.len() + part.len() > MAX_ANSWER {
                                return Err(INVALID);
                            }
                            text.push_str(part);
                        }
                    }
                    (Some(Block::Thinking(_, sig)), Some("signature_delta")) if sig.is_empty() => {
                        *sig = d["signature"]
                            .as_str()
                            .filter(|v| !v.is_empty() && v.len() <= MAX_FRAME)
                            .ok_or(INVALID)?
                            .into();
                    }
                    (Some(Block::Tool), Some("input_json_delta")) => {
                        calls.ok_or(INVALID)?.append(&d["partial_json"])?
                    }
                    _ => return Err(INVALID),
                }
            }
            "content_block_stop" => {
                let block = self.block.take().ok_or(INVALID)?;
                if let Some(calls) = calls {
                    match block {
                        Block::Text(start) => {
                            calls.block(json!({"type":"text","text":&reply.answer[start..]}))?
                        }
                        Block::Thinking(text, sig) if !sig.is_empty() => calls
                            .block(json!({"type":"thinking","thinking":text,"signature":sig}))?,
                        // An end_turn response needs no continuation. Never
                        // replay or approve a tool after an unsigned block.
                        Block::Thinking(..) => self.unsigned = true,
                        Block::Redacted(data) if data.as_str().is_some_and(|s| !s.is_empty()) => {
                            calls.block(json!({"type":"redacted_thinking","data":data}))?
                        }
                        Block::Tool => {}
                        _ => return Err(INVALID),
                    }
                }
                self.index += 1;
            }
            _ => return Err(INVALID),
        }
        Ok(())
    }
}
