//! Native function calling. A validated call may request only a pure
//! computation over its own arguments. There are no filesystem or network
//! handles in this executor. Protocol-only continuation fields stay in RAM.
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
type Result<T> = std::result::Result<T, &'static str>;
const DENIED: &str = "ERR_POLICY_CHANGED";
const INVALID: &str = "ERR_CUSTOM_RESULT";
pub const LIMIT: u32 = 6;

pub fn catalog() -> Vec<Value> {
    vec![
        json!({"name":"calculate","description":"Integer sum, difference or product of 1 to 32 signed integers with absolute values up to 1000000.",
            "parameters":{"type":"object","properties":{"operation":{"type":"string","enum":["sum","difference","product"]},"values":{"type":"array","items":{"type":"integer"}}},"required":["operation","values"],"additionalProperties":false}}),
        json!({"name":"text_stats","description":"Count characters, lines and whitespace-separated words in supplied text, up to 4096 UTF-8 bytes.",
            "parameters":{"type":"object","properties":{"text":{"type":"string"}},"required":["text"],"additionalProperties":false}}),
        json!({"name":"group_items","description":"Group 1 to 64 strings by exact equality. Return each group's one-based input positions.",
            "parameters":{"type":"object","properties":{"items":{"type":"array","items":{"type":"string"}}},"required":["items"],"additionalProperties":false}}),
    ]
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Policy {
    Deny,
    Ask,
    Allow,
}
pub struct PolicyGuard;
impl PolicyGuard {
    /// Built-in rule, parent, project, task and live session. An unknown
    /// restriction is a denial; a provider can never grant itself approval.
    pub fn decide(rules: [Option<Policy>; 5]) -> Policy {
        if rules.iter().any(|v| matches!(v, None | Some(Policy::Deny))) {
            Policy::Deny
        } else if rules.contains(&Some(Policy::Ask)) {
            Policy::Ask
        } else {
            Policy::Allow
        }
    }
}
pub struct Invocation(Value);
impl Invocation {
    pub fn request(&self) -> &Value {
        &self.0
    }
    fn parse(raw: &Value) -> Result<Self> {
        let id = raw["id"].as_str().ok_or(INVALID)?;
        let name = raw["name"].as_str().ok_or(INVALID)?;
        let args = raw["arguments"].as_object().ok_or(INVALID)?;
        let visible = |s: &str| {
            !s.is_empty()
                && !s
                    .chars()
                    .any(|c| matches!(c,'\0'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        };
        if id.is_empty()
            || id.len() > 256
            || !id.is_ascii()
            || id.chars().any(char::is_control)
            || raw["arguments"].to_string().len() > 5000
        {
            return Err(INVALID);
        }
        let valid = match name {
            "calculate" => {
                args.len() == 2
                    && matches!(
                        raw["arguments"]["operation"].as_str(),
                        Some("sum" | "difference" | "product")
                    )
                    && raw["arguments"]["values"].as_array().is_some_and(|v| {
                        (1..=32).contains(&v.len())
                            && v.iter().all(|n| {
                                n.as_i64()
                                    .is_some_and(|i| (-1_000_000..=1_000_000).contains(&i))
                            })
                    })
            }
            "text_stats" => {
                args.len() == 1
                    && raw["arguments"]["text"]
                        .as_str()
                        .is_some_and(|t| visible(t) && t.len() <= 4096)
            }
            "group_items" => {
                args.len() == 1
                    && raw["arguments"]["items"].as_array().is_some_and(|v| {
                        (1..=64).contains(&v.len())
                            && v.iter()
                                .all(|n| n.as_str().is_some_and(|t| visible(t) && t.len() <= 128))
                    })
            }
            _ => false,
        };
        if !valid {
            return Err(INVALID);
        }
        Ok(Self(json!({"id":id,"name":name,"arguments":args})))
    }
    pub fn compute(self) -> Result<Value> {
        let a = &self.0["arguments"];
        match self.0["name"].as_str() {
            Some("calculate") => {
                let mut values = a["values"]
                    .as_array()
                    .ok_or(INVALID)?
                    .iter()
                    .map(|n| n.as_i64().ok_or(INVALID));
                let first = values.next().ok_or(INVALID)??;
                let result = values.try_fold(first, |n, x| {
                    match a["operation"].as_str() {
                        Some("sum") => n.checked_add(x?),
                        Some("product") => n.checked_mul(x?),
                        Some("difference") => n.checked_sub(x?),
                        _ => None,
                    }
                    .ok_or(INVALID)
                })?;
                // Decimal text preserves all signed 64-bit results in JS hosts.
                Ok(json!({"value":result.to_string()}))
            }
            Some("text_stats") => {
                let t = a["text"].as_str().ok_or(INVALID)?;
                Ok(
                    json!({"characters":t.chars().count(),"lines":t.lines().count(),"words":t.split_whitespace().count()}),
                )
            }
            Some("group_items") => {
                let mut groups = BTreeMap::<&str, Vec<usize>>::new();
                for (i, x) in a["items"].as_array().ok_or(INVALID)?.iter().enumerate() {
                    groups
                        .entry(x.as_str().ok_or(INVALID)?)
                        .or_default()
                        .push(i + 1);
                }
                Ok(json!({"positions":groups.into_values().collect::<Vec<_>>()}))
            }
            _ => Err(DENIED),
        }
    }
}
pub enum Turn {
    Answer(String),
    Call(Value),
}
pub trait Host {
    fn exchange(&mut self, round: u32, tools: &[Value], history: &[Value]) -> Result<Turn>;
    fn rules(&self) -> [Option<Policy>; 4];
    fn approve_and_execute(&mut self, round: u32, call: Invocation) -> Result<Value>;
}
pub fn run(host: &mut impl Host) -> Result<String> {
    let tools = catalog();
    let mut history = Vec::new();
    let mut seen = HashSet::new();
    for step in 1..=LIMIT {
        let [parent, project, task, session] = host.rules();
        if PolicyGuard::decide([Some(Policy::Ask), parent, project, task, session]) != Policy::Ask {
            return Err(DENIED);
        }
        match host.exchange(step, if step == LIMIT { &[] } else { &tools }, &history)? {
            Turn::Answer(text) if !text.trim().is_empty() && text.len() <= 65536 => {
                return Ok(text)
            }
            Turn::Call(call) if step < LIMIT => {
                let input = Invocation::parse(&call)?;
                if !seen.insert(call["id"].as_str().ok_or(INVALID)?.to_owned()) {
                    return Err(INVALID);
                }
                let [parent, project, task, session] = host.rules();
                if PolicyGuard::decide([Some(Policy::Ask), parent, project, task, session])
                    != Policy::Ask
                {
                    return Err(DENIED);
                }
                let result = host.approve_and_execute(step, input)?;
                if !result.is_object() || result.to_string().len() > 8192 {
                    return Err(INVALID);
                }
                history.push(json!({"call":call,"result":result}));
            }
            _ => return Err(INVALID),
        }
    }
    Err(INVALID)
}
#[cfg(test)]
mod tests {
    use super::*;
    struct Script {
        executions: u32,
        repeat: bool,
        forever: bool,
    }
    impl Host for Script {
        fn rules(&self) -> [Option<Policy>; 4] {
            [Some(Policy::Allow); 4]
        }
        fn exchange(&mut self, step: u32, tools: &[Value], history: &[Value]) -> Result<Turn> {
            assert_eq!(history.len(), (step - 1) as usize);
            assert_eq!(tools.is_empty(), step == LIMIT);
            let n = if step == 1 {
                3
            } else {
                history.last().unwrap()["result"]["value"]
                    .as_str()
                    .unwrap()
                    .parse::<i64>()
                    .unwrap()
            };
            if n >= 12 && !self.forever {
                return Ok(Turn::Answer(n.to_string()));
            }
            Ok(Turn::Call(
                json!({"id":if self.repeat{"a".into()}else{step.to_string()},"name":"calculate","arguments":{"operation":"product","values":[n,2]},"_wire":"private"}),
            ))
        }
        fn approve_and_execute(&mut self, _step: u32, call: Invocation) -> Result<Value> {
            assert!(call.request().get("_wire").is_none());
            self.executions += 1;
            call.compute()
        }
    }
    #[test]
    fn model_chooses_arguments_from_the_previous_result() {
        let mut h = Script {
            executions: 0,
            repeat: false,
            forever: false,
        };
        assert_eq!(run(&mut h).unwrap(), "12");
        assert_eq!(h.executions, 2);
        h.repeat = true;
        assert!(run(&mut h).is_err());
        assert_eq!(h.executions, 3);
        h.repeat = false;
        h.forever = true;
        assert!(run(&mut h).is_err());
        assert_eq!(h.executions, 8);
    }
    #[test]
    fn deny_and_unknown_override_every_layer() {
        for i in 0..5 {
            for v in [Some(Policy::Deny), None] {
                let mut p = [Some(Policy::Ask); 5];
                p[i] = v;
                assert_eq!(PolicyGuard::decide(p), Policy::Deny);
            }
        }
        for (name, args) in [
            ("run_code", json!({})),
            ("calculate", json!({"operation":"eval","values":[1]})),
            ("text_stats", json!({"text":"ok","path":"x"})),
            ("group_items", json!({"items":[false]})),
        ] {
            assert!(Invocation::parse(&json!({"id":"x","name":name,"arguments":args})).is_err());
        }
    }
}
