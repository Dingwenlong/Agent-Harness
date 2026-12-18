//! Only visible assistant output_text deltas cross the callback. The answer
//! remains provisional until item, response and transport all close cleanly.
use super::*;
use std::collections::HashSet;

const MAX_FRAME: usize = 1024 * 1024;
const MAX_ITEMS: usize = 256;
const MAX_PARTS: usize = 256;

#[derive(Default)]
pub(super) struct Stream {
    pub(super) text: String,
    pub(super) usage: Usage,
    received: usize,
    cr: bool,
    line: Vec<u8>,
    data: String,
    event: Option<String>,
    next: Option<u64>,
    id: Option<String>,
    in_progress: bool,
    queued: bool,
    ids: HashSet<String>,
    items: Vec<Item>,
    complete: bool,
    done: bool,
}

struct Item {
    id: String,
    reasoning: bool,
    closed: bool,
    parts: Vec<std::ops::Range<usize>>,
    start: Option<usize>,
    text_done: bool,
}

fn identifier(v: &Value) -> Checked<&str> {
    v.as_str()
        .filter(|s| super::super::atom(s, 512))
        .ok_or(INVALID)
}

fn usage(value: &Value) -> Checked<Usage> {
    if value.is_null() {
        return Ok(Usage::default());
    }
    if !value.is_object() {
        return Err(INVALID);
    }
    let count = |v: &Value| {
        if v.is_null() {
            Ok(None)
        } else {
            v.as_u64()
                .filter(|n| *n <= 9_007_199_254_740_991)
                .map(Some)
                .ok_or(INVALID)
        }
    };
    let u = Usage {
        input: count(&value["input_tokens"])?,
        output: count(&value["output_tokens"])?,
        total: count(&value["total_tokens"])?,
    };
    if let Some(total) = u.total {
        if u.input.unwrap_or(0) + u.output.unwrap_or(0) > total
            || matches!((u.input,u.output),(Some(i),Some(o)) if i+o!=total)
        {
            return Err(INVALID);
        }
    }
    Ok(u)
}

fn empty_output(response: &Value) -> bool {
    response
        .get("output")
        .is_none_or(|v| v.as_array().is_some_and(Vec::is_empty))
}

fn reasoning(item: &Value) -> Checked<bool> {
    match item["type"].as_str() {
        Some("reasoning") => Ok(true),
        Some("message") if item["role"] == "assistant" => Ok(false),
        _ => Err(UNSUPPORTED),
    }
}

impl Item {
    fn validate(&self, item: &Value, text: &str) -> Checked<()> {
        if self.start.is_some()
            || identifier(&item["id"])? != self.id
            || reasoning(item)? != self.reasoning
        {
            return Err(INVALID);
        }
        if self.reasoning {
            return Ok(());
        }
        let parts = item["content"].as_array().ok_or(INVALID)?;
        if item["status"] != "completed" || self.parts.is_empty() || parts.len() != self.parts.len()
        {
            return Err(INVALID);
        }
        for (part, range) in parts.iter().zip(&self.parts) {
            if part["type"] != "output_text" || part["text"].as_str() != Some(&text[range.clone()])
            {
                return Err(INVALID);
            }
        }
        Ok(())
    }
}

impl Stream {
    pub(super) fn feed(
        &mut self,
        bytes: &[u8],
        delta: &mut impl FnMut(&str) -> bool,
    ) -> Checked<()> {
        if bytes.len() > MAX_WIRE - self.received {
            return Err(LIMIT);
        }
        self.received += bytes.len();
        for &b in bytes {
            let paired = self.cr && b == b'\n';
            self.cr = b == b'\r';
            if paired {
                continue;
            }
            if matches!(b, b'\r' | b'\n') {
                let line = std::mem::take(&mut self.line);
                self.line(std::str::from_utf8(&line).map_err(|_| INVALID)?, delta)?;
                self.line = line;
                self.line.clear();
            } else {
                if self.line.len() >= MAX_FRAME {
                    return Err(LIMIT);
                }
                self.line.push(b)
            }
        }
        Ok(())
    }

    fn line(&mut self, s: &str, delta: &mut impl FnMut(&str) -> bool) -> Checked<()> {
        if s.starts_with(':') {
            return Ok(());
        }
        if s.is_empty() {
            let event = self.event.take();
            if self.data.is_empty() {
                return if event.is_none() {
                    Ok(())
                } else {
                    Err(INVALID)
                };
            }
            self.data.pop(); // final SSE newline
            if self.done {
                return Err(INVALID);
            }
            if self.data == "[DONE]" {
                if !self.complete || event.is_some() {
                    return Err(INVALID);
                }
                self.done = true;
            } else {
                if self.complete {
                    return Err(INVALID);
                }
                let frame = http::strict::<Value>(self.data.as_bytes()).map_err(|_| INVALID)?;
                let kind = frame["type"].as_str().ok_or(INVALID)?;
                if event.as_deref().is_some_and(|name| name != kind) {
                    return Err(INVALID);
                }
                self.frame(kind, &frame, delta)?;
            }
            self.data.clear();
            return Ok(());
        }
        let (field, value) = s.split_once(':').ok_or(INVALID)?;
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "event" if self.event.is_none() && value.len() <= 128 => {
                self.event = Some(value.to_owned())
            }
            "data" => {
                if self.data.len() + value.len() + 1 > MAX_FRAME {
                    return Err(LIMIT);
                }
                self.data.push_str(value);
                self.data.push('\n')
            }
            "id" | "retry" => (), // no reconnection or replay
            _ => return Err(INVALID),
        }
        Ok(())
    }

    fn frame(
        &mut self,
        kind: &str,
        f: &Value,
        delta: &mut impl FnMut(&str) -> bool,
    ) -> Checked<()> {
        let r = &f["response"];
        // A failure may be the very first event. Do not let a conflicting id
        // or an out-of-order event fence the current account.
        if matches!(kind, "error" | "response.failed" | "response.incomplete") {
            if self.next.is_some() && f["sequence_number"].as_u64() != self.next {
                return Err(INVALID);
            }
            if kind == "error" {
                return Err(provider_error(None, f["code"].as_str()));
            }
            if self.id.is_some() && r["id"].as_str() != self.id.as_deref() {
                return Err(INVALID);
            }
            self.usage = usage(&r["usage"]).unwrap_or_default();
            if kind == "response.failed" && r["status"] == "failed" {
                return Err(provider_error(None, r["error"]["code"].as_str()));
            }
            return Err(INVALID);
        }
        let seq = f["sequence_number"].as_u64().ok_or(INVALID)?;
        if self.next.map_or(seq > 1, |n| n != seq) {
            return Err(INVALID);
        }
        self.next = Some(seq.checked_add(1).ok_or(INVALID)?);
        if kind == "response.created" {
            if self.id.is_some()
                || !matches!(r["status"].as_str(), Some("queued" | "in_progress"))
                || !r["error"].is_null()
                || !r["incomplete_details"].is_null()
                || !empty_output(r)
            {
                return Err(INVALID);
            }
            self.id = Some(identifier(&r["id"])?.to_owned());
            return Ok(());
        }
        let id = self.id.as_deref().ok_or(INVALID)?;
        if matches!(
            kind,
            "response.in_progress" | "response.queued" | "response.completed"
        ) {
            if identifier(&r["id"])? != id
                || !r["error"].is_null()
                || !r["incomplete_details"].is_null()
            {
                return Err(INVALID);
            }
            if kind != "response.completed" {
                if !self.items.is_empty()
                    || self.in_progress
                    || !empty_output(r)
                    || r["status"] != kind["response.".len()..]
                {
                    return Err(INVALID);
                }
                if kind == "response.queued" {
                    if self.queued {
                        return Err(INVALID);
                    }
                    self.queued = true;
                } else {
                    self.in_progress = true;
                }
                return Ok(());
            }
            self.usage = usage(&r["usage"])?;
            if r["status"] != "completed"
                || self.text.trim().is_empty()
                || self.items.iter().any(|i| !i.closed)
            {
                return Err(INVALID);
            }
            let output = r["output"].as_array().ok_or(INVALID)?;
            // store:false streams can deliver the items exclusively via item.done.
            if !output.is_empty() {
                if output.len() != self.items.len() {
                    return Err(INVALID);
                }
                for (item, raw) in self.items.iter().zip(output) {
                    item.validate(raw, &self.text)?
                }
            }
            self.complete = true;
            return Ok(());
        }

        let index = f["output_index"].as_u64().ok_or(INVALID)?;
        if kind == "response.output_item.added" {
            if self.items.len() >= MAX_ITEMS {
                return Err(LIMIT);
            }
            if index != self.items.len() as u64 || self.items.last().is_some_and(|i| !i.closed) {
                return Err(INVALID);
            }
            let raw = &f["item"];
            let reasoning = reasoning(raw)?;
            let id = identifier(&raw["id"])?;
            if !self.ids.insert(id.to_owned())
                || (!reasoning
                    && (raw["status"] != "in_progress"
                        || !raw["content"].as_array().is_some_and(Vec::is_empty)))
            {
                return Err(INVALID);
            }
            self.items.push(Item {
                id: id.to_owned(),
                reasoning,
                closed: false,
                parts: vec![],
                start: None,
                text_done: false,
            });
            return Ok(());
        }
        if index >= self.items.len() as u64 {
            return Err(INVALID);
        }
        let item = &mut self.items[index as usize];
        if item.closed {
            return Err(INVALID);
        }
        if kind == "response.output_item.done" {
            item.validate(&f["item"], &self.text)?;
            item.closed = true;
            return Ok(());
        }
        if identifier(&f["item_id"])? != item.id {
            return Err(INVALID);
        }
        if item.reasoning {
            return match kind {
                "response.reasoning_summary_part.added"
                | "response.reasoning_summary_part.done"
                | "response.reasoning_summary_text.delta"
                | "response.reasoning_summary_text.done"
                | "response.reasoning_text.delta"
                | "response.reasoning_text.done" => Ok(()),
                _ => Err(UNSUPPORTED),
            };
        }
        if f["content_index"].as_u64() != Some(item.parts.len() as u64) {
            return Err(INVALID);
        }
        if kind == "response.content_part.added" {
            if item.parts.len() >= MAX_PARTS {
                return Err(LIMIT);
            }
            if item.start.is_some() || f["part"]["type"] != "output_text" || f["part"]["text"] != ""
            {
                return Err(INVALID);
            }
            item.start = Some(self.text.len());
            return Ok(());
        }
        let start = item.start.ok_or(INVALID)?;
        match kind {
            "response.output_text.delta" if !item.text_done => {
                let s = f["delta"].as_str().ok_or(INVALID)?;
                if s.len() > MAX_OUTPUT - self.text.len() {
                    return Err(LIMIT);
                }
                if s.contains('\0') {
                    return Err(INVALID);
                }
                if !s.is_empty() && !delta(s) {
                    return Err(CANCELLED);
                }
                self.text.push_str(s)
            }
            "response.output_text.done"
                if !item.text_done && f["text"].as_str() == Some(&self.text[start..]) =>
            {
                item.text_done = true
            }
            "response.content_part.done"
                if item.text_done
                    && f["part"]["type"] == "output_text"
                    && f["part"]["text"].as_str() == Some(&self.text[start..]) =>
            {
                item.parts.push(start..self.text.len());
                item.start = None;
                item.text_done = false;
            }
            _ => return Err(INVALID),
        }
        Ok(())
    }

    pub(super) fn finish(&self) -> Checked<()> {
        if self.complete && self.line.is_empty() && self.data.is_empty() && self.event.is_none() {
            Ok(())
        } else {
            Err(INVALID)
        }
    }
}
