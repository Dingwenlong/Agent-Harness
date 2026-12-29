//! Read only the metering portion of already framed and decoded SSE.
//! The common Stream still owns protocol completion and tool validation.
use super::{Checked, MemberReply, Rate, INVALID};
use crate::personal::provider_wire::Reply;
use serde_json::{json, Value};

pub(in crate::personal::provider_wire) struct Meter {
    rate: Rate,
    standard: bool,
    uncertain: bool,
    read: Option<u64>,
    write: Option<u64>,
    short: Option<u64>,
    long: Option<u64>,
    terminal: bool,
}

fn zero_or_absent(v: &Value, field: &str) -> bool {
    v.get(field).is_none_or(|n| n.as_u64() == Some(0))
}

// A new billable modality or fee category must be reviewed before it can
// silently become part of a balance available for the next exchange.
fn supported(v: &Value, keys: &[&str]) -> bool {
    v.is_null()
        || v.as_object()
            .is_some_and(|o| o.keys().all(|k| keys.contains(&k.as_str())))
}

impl Meter {
    pub(in crate::personal::provider_wire) fn new(rate: Rate) -> Self {
        Self {
            rate,
            standard: false,
            uncertain: false,
            read: None,
            write: None,
            short: None,
            long: None,
            terminal: false,
        }
    }

    pub(in crate::personal::provider_wire) fn observe(&mut self, frame: &Value) -> Checked<()> {
        if self.rate.provider == "Claude" {
            match frame["type"].as_str() {
                Some("message_start") => {
                    let m = &frame["message"];
                    if m["model"] != self.rate.model {
                        return Err(INVALID);
                    }
                    self.claude(&m["usage"]);
                }
                Some("message_delta") => {
                    self.claude(&frame["usage"]);
                    if !frame["delta"]["stop_reason"].is_null() {
                        self.terminal = frame["usage"]["output_tokens"].is_u64();
                    }
                }
                // The common stream supports thinking for ordinary users.
                // A member request has no thinking or server tool capability.
                Some("content_block_start")
                    if !matches!(
                        frame["content_block"]["type"].as_str(),
                        Some("text" | "tool_use")
                    ) =>
                {
                    return Err(INVALID)
                }
                _ => {}
            }
        } else {
            if frame["model"] != self.rate.model {
                return Err(INVALID);
            }
            self.tier(&frame["service_tier"], "default");
            let usage = &frame["usage"];
            if usage.is_object() {
                let prompt = &usage["prompt_tokens_details"];
                let completion = &usage["completion_tokens_details"];
                let unknown_write = !zero_or_absent(prompt, "cache_write_tokens");
                #[cfg(all(test, debug_assertions, feature = "runtime-isolation"))]
                let unknown_write = if self.rate.model == super::sol::RATE.model {
                    self.write = super::sol::cache_write(usage);
                    // The isolated probe uses the one default cache lifetime.
                    self.short = self.write;
                    self.long = Some(0);
                    self.write.is_none()
                } else {
                    unknown_write
                };
                self.uncertain |= self.terminal
                    || !supported(
                        usage,
                        &[
                            "prompt_tokens",
                            "completion_tokens",
                            "total_tokens",
                            "prompt_tokens_details",
                            "completion_tokens_details",
                        ],
                    )
                    || !supported(
                        prompt,
                        &["cached_tokens", "cache_write_tokens", "audio_tokens"],
                    )
                    || !supported(
                        completion,
                        &[
                            "reasoning_tokens",
                            "audio_tokens",
                            "accepted_prediction_tokens",
                            "rejected_prediction_tokens",
                        ],
                    )
                    || !frame["choices"].as_array().is_some_and(Vec::is_empty)
                    || !usage["prompt_tokens"].is_u64()
                    || !usage["completion_tokens"].is_u64()
                    || !usage["total_tokens"].is_u64()
                    || !zero_or_absent(prompt, "audio_tokens")
                    || unknown_write
                    || !zero_or_absent(completion, "audio_tokens")
                    || !zero_or_absent(completion, "accepted_prediction_tokens")
                    || !zero_or_absent(completion, "rejected_prediction_tokens")
                    || completion.get("reasoning_tokens").is_some_and(|n| {
                        n.as_u64()
                            .is_none_or(|n| n > usage["completion_tokens"].as_u64().unwrap_or(0))
                    });
                self.terminal = true;
                self.read = prompt["cached_tokens"].as_u64();
            }
        }
        Ok(())
    }

    fn tier(&mut self, tier: &Value, expected: &str) {
        if !tier.is_null() {
            self.standard |= tier == expected;
            self.uncertain |= tier != expected;
        }
    }

    // Claude input_tokens excludes both cache fields. message_delta carries
    // cumulative values and may omit unchanged fields from message_start.
    fn claude(&mut self, usage: &Value) {
        self.tier(&usage["service_tier"], "standard");
        self.uncertain |= !supported(
            usage,
            &[
                "input_tokens",
                "output_tokens",
                "cache_creation",
                "cache_creation_input_tokens",
                "cache_read_input_tokens",
                "inference_geo",
                "service_tier",
                "speed",
                "server_tool_use",
                "output_tokens_details",
            ],
        ) || !supported(&usage["output_tokens_details"], &["thinking_tokens"])
            || !zero_or_absent(&usage["output_tokens_details"], "thinking_tokens")
            || (!usage["inference_geo"].is_null() && usage["inference_geo"] != "global")
            || (!usage["speed"].is_null() && usage["speed"] != "standard")
            || (!usage["server_tool_use"].is_null()
                && !usage["server_tool_use"]
                    .as_object()
                    .is_some_and(|o| o.values().all(|n| n.as_u64() == Some(0))));
        if let Some(n) = usage.get("cache_read_input_tokens") {
            self.read = n.as_u64();
        }
        if let Some(n) = usage.get("cache_creation_input_tokens") {
            self.write = n.as_u64();
        }
        if let Some(detail) = usage.get("cache_creation").filter(|v| !v.is_null()) {
            self.short = detail["ephemeral_5m_input_tokens"].as_u64();
            self.long = detail["ephemeral_1h_input_tokens"].as_u64();
            self.uncertain |= !supported(
                detail,
                &["ephemeral_5m_input_tokens", "ephemeral_1h_input_tokens"],
            ) || self.short.is_none()
                || self.long.is_none();
        }
    }

    fn cost(&self, reply: &Reply) -> Option<u64> {
        let (input, output) = (reply.input_tokens?, reply.output_tokens?);
        let r = self.rate;
        if self.uncertain
            || !self.standard
            || !self.terminal
            || input == 0
            || output == 0
            || input > r.max_input
            || output > r.max_output
            || input + output != reply.total_tokens?
        {
            return None;
        }
        let mut fresh = input.checked_sub(self.read?)?;
        let mut amount = self.read? * r.read + output * r.output;
        if let Some((short_rate, long_rate)) = r.writes {
            let write = self.write?;
            fresh = fresh.checked_sub(write)?;
            // Never guess the TTL of a charged write. Either both buckets
            // reconcile, or there were explicitly zero writes.
            if write > 0 || self.short.is_some() || self.long.is_some() {
                if self.short?.checked_add(self.long?)? != write {
                    return None;
                }
                amount += self.short? * short_rate + self.long? * long_rate;
            }
        }
        let micros = (amount + fresh * r.input).div_ceil(1000);
        (micros <= r.ceiling()).then_some(micros)
    }

    pub(in crate::personal::provider_wire) fn settle(
        self,
        reply: Reply,
        rejected: bool,
    ) -> Checked<MemberReply> {
        let cost = self.cost(&reply);
        if rejected && cost.is_none() {
            return Err(INVALID);
        }
        Ok(MemberReply {
            usage: json!({"input":reply.input_tokens,"output":reply.output_tokens,
                "total":reply.total_tokens,"cost_micros":cost,"currency":"USD"}),
            reply,
            rejected,
            cache_read: self.read,
            cache_write: self.write,
            cost_basis: if cost.is_some() {
                "published_usd_rate_20261229"
            } else {
                "unknown"
            },
        })
    }
}
