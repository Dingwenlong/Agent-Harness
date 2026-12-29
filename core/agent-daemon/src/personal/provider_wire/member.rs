//! Only for the delegated API lane. A quote is a ceiling on standard USD
//! token charges at a reviewed public tariff. It is not an invoice, an
//! exchange rate, or an estimate of the prompt's token count.
use super::{client, post_for, Checked, MemberReply, Stream, Turn, INVALID};
use serde_json::{json, Value};
mod meter;
pub(super) use meter::Meter;
#[cfg(all(test, debug_assertions, feature = "runtime-isolation"))]
mod sol;
#[cfg(all(test, debug_assertions, feature = "runtime-isolation"))]
pub(in crate::personal) use sol::send_sol_probe;
#[cfg(test)]
mod tests;

// Local review window, not a claim that vendors guarantee price stability.
// UTC [2026-12-29, 2027-01-05). Leave the entire HTTP deadline inside it.
const REVIEWED: i64 = 1_798_502_400_000;
const EXPIRES: i64 = 1_799_107_200_000;
const REFUSED: &str = "ERR_POLICY_CHANGED";
const GENERATE: u64 = 2048;

// Rates are integer thousandths of USD per million tokens, equivalently
// nano-USD per token. Round UP only once, after adding all components.
#[derive(Clone, Copy)]
pub(super) struct Rate {
    provider: &'static str,
    model: &'static str,
    max_input: u64,
    max_output: u64,
    input: u64,
    read: u64,
    output: u64,
    // Claude only. Other APIs do not expose a separate cache write price
    // on the selected versions. We send no explicit cache instructions.
    writes: Option<(u64, u64)>,
}

// Do not add rolling aliases. In particular, the DeepSeek API maps legacy
// IDs to newer serving models (https://api-docs.deepseek.com/quick_start/pricing/).
const RATES: [Rate; 3] = [
    // https://developers.openai.com/api/docs/models/gpt-5.4-nano
    // Dated snapshot, standard global endpoint, no regional processing.
    // https://developers.openai.com/api/docs/deprecations (retirement 2027-04-01).
    Rate {
        provider: "OpenAI",
        model: "gpt-5.4-nano-2026-03-17",
        max_input: 400_000,
        max_output: GENERATE,
        input: 200,
        read: 20,
        output: 1250,
        writes: None,
    },
    // https://platform.claude.com/docs/en/models/haiku-4-5/overview
    // https://platform.claude.com/docs/en/about-claude/pricing
    Rate {
        provider: "Claude",
        model: "claude-haiku-4-5-20251001",
        max_input: 200_000,
        max_output: GENERATE,
        input: 1000,
        read: 100,
        output: 5000,
        writes: Some((1250, 2000)),
    },
    // https://aistudio.google.com/docs/models/gemini-3.1-flash-lite
    // Stable version (not "latest"). Reserve the *model* output limit,
    // including thinking. Do not rely on max_tokens compatibility.
    Rate {
        provider: "Gemini",
        model: "gemini-3.1-flash-lite",
        max_input: 1_048_576,
        max_output: 65_536,
        input: 250,
        read: 25,
        output: 1500,
        writes: None,
    },
];

fn rate(provider: &str, model: &str, now_ms: i64) -> Checked<Rate> {
    if !(REVIEWED..EXPIRES - 120_000).contains(&now_ms) {
        return Err(REFUSED);
    }
    #[cfg(all(test, debug_assertions, feature = "runtime-isolation"))]
    if (provider, model) == (sol::RATE.provider, sol::RATE.model) {
        return Ok(sol::RATE);
    }
    RATES
        .iter()
        .copied()
        .find(|r| r.provider == provider && r.model == model)
        .ok_or(REFUSED)
}

impl Rate {
    fn ceiling(self) -> u64 {
        let mut max = self.input.max(self.read);
        if let Some((short, long)) = self.writes {
            max = max.max(short).max(long);
        }
        (self.max_input * max + self.max_output * self.output).div_ceil(1000)
    }

    pub(super) fn configure(
        self,
        turn: Turn<'_>,
        instructions: &str,
        body: &mut Value,
    ) -> Checked<()> {
        let pure = |name: &Value| {
            matches!(
                name.as_str(),
                Some("calculate" | "text_stats" | "group_items" | "tool_search")
            )
        };
        if (turn.provider, turn.model) != (self.provider, self.model)
            || instructions.trim().is_empty()
            || turn.text.chars().count() > 500
            || turn.tools.iter().any(|t| !pure(&t["name"]))
            || turn.history.iter().any(|h| !pure(&h["call"]["name"]))
        {
            return Err(INVALID);
        }
        // Only client-side function schemas. Claude's max_tokens is per
        // inference, not per request with hosted tools. Never enable those.
        body["max_tokens"] = json!(GENERATE);
        match self.provider {
            "Claude" => body["service_tier"] = json!("standard_only"),
            "OpenAI" => {
                body.as_object_mut().ok_or(INVALID)?.remove("max_tokens");
                body["max_completion_tokens"] = json!(GENERATE);
                body["reasoning_effort"] = json!("none");
                body["service_tier"] = json!("default");
                body["n"] = json!(1);
                if !turn.tools.is_empty() {
                    body["parallel_tool_calls"] = json!(false);
                }
                #[cfg(all(test, debug_assertions, feature = "runtime-isolation"))]
                if self.model == sol::RATE.model {
                    sol::configure(turn, instructions, body)?;
                }
            }
            "Gemini" => {
                body["reasoning_effort"] = json!("minimal");
                body["service_tier"] = json!("default");
                body["n"] = json!(1);
            }
            _ => return Err(REFUSED),
        }
        Ok(())
    }
}

pub(in crate::personal) fn member_quote(
    provider: &str,
    model: &str,
    now_ms: i64,
) -> Checked<(&'static str, u64)> {
    Ok(("USD", rate(provider, model, now_ms)?.ceiling()))
}

fn check(provider: &str, model: &str, quote: (&str, u64), now_ms: i64) -> Checked<Rate> {
    let rate = rate(provider, model, now_ms)?;
    if quote != ("USD", rate.ceiling()) {
        return Err(REFUSED);
    }
    Ok(rate)
}

// Caller owns the approved lease and has charged exactly one request slot.
// Never accept a URL, request body, service tier or rate from the renderer.
#[allow(clippy::too_many_arguments)]
pub(in crate::personal) async fn send_member(
    provider: &str,
    model: &str,
    key: &str,
    text: &str,
    instructions: &str,
    tools: &[Value],
    history: &[Value],
    quote: (&str, u64),
) -> Checked<MemberReply> {
    #[cfg(all(test, debug_assertions, feature = "runtime-isolation"))]
    if model == sol::RATE.model {
        // The isolated probe must always pass its response-header checkpoint.
        return Err(REFUSED);
    }
    let turn = Turn {
        provider,
        model,
        text,
        tools,
        history,
    };
    let now = crate::personal::now;
    let rate = check(provider, model, quote, now()?)?;
    let client = client()?;
    let post = post_for(&client, key, turn, instructions, Some(rate))?;
    let mut stream = Stream::turn(turn);
    stream.meter = Some(Meter::new(rate));
    check(provider, model, quote, now()?)?;
    let stream = super::receive(client, post, stream).await?;
    finish(stream, key)
}

fn finish(mut stream: Stream<'_>, key: &str) -> Checked<MemberReply> {
    let meter = stream.meter.take().ok_or(INVALID)?;
    let (reply, rejected) = stream.finish_checked(key)?;
    meter.settle(reply, rejected)
}
