//! Closed, schema-checked tools over arguments and an explicit, immutable
//! disclosure projection. No filesystem or network handles are available.
//! Both model lanes use the same limits, cancellation and deny-wins rules.
mod analysis;
mod projection;
pub use analysis::{ProjectAnalysis, ProjectTools};
pub use projection::{catalog, Preview, Projection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::time::Instant;
type Result<T> = std::result::Result<T, &'static str>;
const DENIED: &str = "ERR_POLICY_CHANGED";
const INVALID: &str = "ERR_CUSTOM_RESULT";
pub const LIMIT: u32 = 6;

fn computations() -> Vec<Value> {
    let mut tools = vec![
        json!({"name":"calculate","description":"Integer sum, difference or product of 1 to 32 signed integers with absolute values up to 1000000.",
            "parameters":{"type":"object","properties":{"operation":{"type":"string","enum":["sum","difference","product"]},"values":{"type":"array","items":{"type":"integer"}}},"required":["operation","values"],"additionalProperties":false}}),
    ];
    tools.extend(analysis::literal_tools());
    tools
}

#[derive(Debug, PartialEq, Eq, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Policy {
    Deny,
    Ask,
    Allow,
}
/// One owner for the lifetime of a root's model loop. Reservations never
/// rewind on errors, rejected actions, cancellation, or ambiguous replies.
pub(crate) struct StepGuard {
    deadline: Instant,
    next: u32,
    latest: Option<u32>,
    ids: HashSet<String>,
}
impl StepGuard {
    pub(crate) fn new(deadline: Instant) -> Self {
        Self {
            deadline,
            next: 1,
            latest: None,
            ids: HashSet::new(),
        }
    }
    pub(crate) fn check(
        deadline: Instant,
        live: bool,
        cancelled: &'static str,
        timeout: &'static str,
    ) -> Result<()> {
        if !live {
            return Err(cancelled);
        }
        if Instant::now() >= deadline {
            return Err(timeout);
        }
        Ok(())
    }
    pub(crate) fn begin(&mut self, rules: [Option<Policy>; 4]) -> Result<u32> {
        Self::check(self.deadline, true, DENIED, "ERR_LOOP_TIMEOUT")?;
        if self.next > LIMIT
            || self.latest.is_some()
            || policy(Policy::Allow, rules) == Policy::Deny
        {
            return Err(DENIED);
        }
        self.latest = Some(self.next);
        self.next += 1;
        Ok(self.next - 1)
    }
    pub(crate) fn finish(
        &mut self,
        step: u32,
        id: &str,
        base: Policy,
        rules: [Option<Policy>; 4],
    ) -> Result<Policy> {
        Self::check(self.deadline, true, DENIED, "ERR_LOOP_TIMEOUT")?;
        let decision = policy(base, rules);
        if self.latest.take() != Some(step)
            || id.is_empty()
            || !self.ids.insert(id.to_owned())
            || decision == Policy::Deny
        {
            return Err(DENIED);
        }
        Ok(decision)
    }
}

pub fn policy(base: Policy, [parent, project, task, session]: [Option<Policy>; 4]) -> Policy {
    PolicyGuard::decide([Some(base), parent, project, task, session])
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
fn visible(s: &str) -> bool {
    !s.is_empty()
        && !s
            .chars()
            .any(|c| matches!(c,'\0'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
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
            "file_excerpt" => {
                args.len() == 3
                    && bounded(args.get("index"), 1, 8)
                    && bounded(args.get("start"), 0, 4095)
                    && bounded(args.get("length"), 1, 512)
            }
            "list_directory" => {
                args.len() == 2
                    && bounded(args.get("offset"), 0, 31)
                    && bounded(args.get("limit"), 1, 16)
            }
            "knowledge_search" | "tool_search" => {
                args.len() == 2
                    && bounded(args.get("limit"), 1, 8)
                    && args.get("query").and_then(Value::as_str).is_some_and(|s| {
                        !s.is_empty()
                            && s.len() <= 128
                            && visible(s)
                            && !s.chars().any(char::is_control)
                            && !s.trim().is_empty()
                    })
            }
            _ => analysis::literal(name, &raw["arguments"]).is_ok(),
        };
        if !valid {
            return Err(INVALID);
        }
        Ok(Self(json!({"id":id,"name":name,"arguments":args})))
    }
    pub fn compute(&self) -> Result<Value> {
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
            Some(name) => analysis::literal(name, a)
                .map(|v| v.compute())
                .map_err(|_| DENIED),
            _ => Err(DENIED),
        }
    }
}
fn bounded(value: Option<&Value>, lo: u64, hi: u64) -> bool {
    value
        .and_then(Value::as_u64)
        .is_some_and(|n| (lo..=hi).contains(&n))
}
pub enum Turn {
    Answer(String),
    Call(Value),
}
pub trait Host {
    fn exchange(&mut self, round: u32, tools: &[Value], history: &[Value]) -> Result<Turn>;
    fn rules(&self) -> [Option<Policy>; 4];
    fn approve_and_execute(
        &mut self,
        round: u32,
        call: Invocation,
        policy: Policy,
    ) -> Result<Value>;
}
pub fn run(host: &mut impl Host) -> Result<String> {
    run_projected(
        host,
        &Projection::default(),
        Instant::now() + std::time::Duration::from_secs(600),
    )
}
pub fn run_projected(
    host: &mut impl Host,
    projection: &Projection,
    deadline: Instant,
) -> Result<String> {
    let tools = projection.catalog();
    let mut history = Vec::new();
    let mut guard = StepGuard::new(deadline);
    for _ in 1..=LIMIT {
        let step = guard.begin(host.rules())?;
        match host.exchange(step, if step == LIMIT { &[] } else { &tools }, &history)? {
            Turn::Answer(text) if !text.trim().is_empty() && text.len() <= 65536 => {
                guard.finish(step, "#answer", Policy::Allow, host.rules())?;
                return Ok(text);
            }
            Turn::Call(call) if step < LIMIT => {
                let input = Invocation::parse(&call)?;
                let decision = guard.finish(
                    step,
                    call["id"].as_str().ok_or(INVALID)?,
                    projection.policy(&input),
                    host.rules(),
                )?;
                let result = host.approve_and_execute(step, input, decision)?;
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
        fn approve_and_execute(
            &mut self,
            _step: u32,
            call: Invocation,
            policy: Policy,
        ) -> Result<Value> {
            assert_eq!(policy, Policy::Ask);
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
    fn guard_rechecks_cancellation_budget_and_policy_before_a_tool_step() {
        let active = [Some(Policy::Allow); 4];
        let mut guard = StepGuard::new(Instant::now() + std::time::Duration::from_secs(60));
        for n in 1..=LIMIT {
            assert_eq!(guard.begin(active), Ok(n));
            assert!(guard.begin(active).is_err());
            let mut rules = active;
            rules[1] = Some(Policy::Ask);
            assert_eq!(
                guard.finish(n, &n.to_string(), Policy::Allow, rules),
                Ok(Policy::Ask)
            );
        }
        assert!(guard.begin(active).is_err());
        let mut guard = StepGuard::new(Instant::now() + std::time::Duration::from_secs(60));
        let n = guard.begin(active).unwrap();
        let mut cancelled = active;
        cancelled[3] = Some(Policy::Deny);
        assert_eq!(
            guard.finish(n, "first", Policy::Allow, cancelled),
            Err(DENIED)
        );
        assert!(guard.finish(n, "first", Policy::Allow, active).is_err());
        assert!(StepGuard::new(Instant::now()).begin(active).is_err());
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
