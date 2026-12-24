//! Trusted RPC accepts model metadata and a fresh human input only. The
//! verified host re-reads the project permit when it answers our challenge.
use super::{
    deadline, id, ledger, now,
    oauth::{
        inference::{self, Usage},
        Grant,
    },
    provider_prompt, provider_wire,
    store::valid_model,
    Native, Request, Result, Store, INVALID, STALE, TIMEOUT,
};
use agent_kernel::model::{Dispatch, ModelPort};
use agent_proto::{BillingSource, Provider};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{sync::atomic::AtomicBool, time::Instant};
mod tools;

const SERVICES: [&str; 4] = ["OpenAI", "Claude", "Gemini", "DeepSeek"];
const BAD: &str = "ERR_CUSTOM_INPUT";
const FAILURE: &str = "ERR_CUSTOM_RESULT";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Configure {
    endpoint_id: String,
    operation: String,
    model: String,
    #[serde(default)]
    models: Vec<String>,
    expected_config_revision: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateModels {
    endpoint_id: String,
    models: Vec<String>,
    expected_config_revision: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Send {
    provider: String,
    model: String,
    text: String,
    expected_config_revision: u64,
    permit: String,
    #[serde(default)]
    projection: Option<Value>,
}

pub(super) struct Subscription<'a, F> {
    pub instructions: &'a str,
    pub grant: &'a Grant,
    pub cancel: &'a AtomicBool,
    pub delta: F,
}
impl<F: FnMut(&str) -> bool> ModelPort for Subscription<'_, F> {
    type Output = std::result::Result<inference::Output, inference::Failure>;
    fn send(self, request: Dispatch) -> Self::Output {
        if request.route().provider != Provider::OpenAi
            || request.route().billing_source != BillingSource::ChatGptPlan
        {
            return Err(inference::Failure {
                code: STALE,
                response_info: None,
                usage: Usage::default(),
            });
        }
        inference::send(
            self.grant,
            request.model(),
            request.input(),
            self.instructions,
            self.cancel,
            self.delta,
        )
    }
}

struct ApiProject<'a> {
    service: &'a str,
    revision: u64,
    key: &'a str,
    preferences: &'a [String],
    tools: &'a [Value],
    history: &'a [Value],
    until: Instant,
    live: &'a AtomicBool,
}
impl ModelPort for ApiProject<'_> {
    type Output = Result<provider_wire::Reply>;
    fn send(self, request: Dispatch) -> Self::Output {
        let route = request.route();
        if route.billing_source != BillingSource::ApiProject
            || route.endpoint_id != self.service
            || route.config_revision != self.revision
        {
            return Err(STALE);
        }
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| FAILURE)?;
        let result = rt.block_on(async {
            tokio::select! {
                biased;
                _=async {
                    while self.live.load(std::sync::atomic::Ordering::Acquire) {
                        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    }
                }=>Err(super::CANCEL),
                _=tokio::time::sleep_until(self.until.into())=>Err(TIMEOUT),
                value=provider_wire::send_turn(self.service,request.model(),self.key,request.input(),self.tools,self.history,self.preferences)=>value
            }
        });
        rt.shutdown_timeout(std::time::Duration::from_millis(100));
        result.map_err(|e| {
            if matches!(e, "ERR_CUSTOM_HTTP" | super::CANCEL | TIMEOUT) {
                e
            } else {
                FAILURE
            }
        })
    }
}

fn list(s: &Store) -> Result<Value> {
    let mut profiles = Vec::new();
    for provider in SERVICES {
        let (revision, models) = s.api_models(provider)?;
        let model = models.first().map(String::as_str).unwrap_or("");
        profiles.push(json!({"id":provider,"model":model,"models":models,"revision":revision,"url":provider_wire::endpoint(provider).ok_or(BAD)?}));
    }
    Ok(json!({"profiles":profiles}))
}

fn configure(s: &mut Store, ui: &Native, p: Configure) -> Result<Value> {
    let provider = &p.endpoint_id;
    let url = provider_wire::endpoint(provider).ok_or(BAD)?;
    let (revision, current_models) = s.api_models(provider)?;
    let current = current_models.first().map(String::as_str).unwrap_or("");
    let target_models = if p.models.is_empty() {
        vec![p.model.clone()]
    } else {
        p.models.clone()
    };
    if p.expected_config_revision != revision
        || !valid_model(&p.model)
        || !target_models.iter().any(|m| m == &p.model)
        || !super::store::valid_models(&target_models)
    {
        return Err(STALE);
    }
    let until = deadline();
    ui.peer.verify_send()?;
    let key = match p.operation.as_str() {
        "remove" if current == p.model => {
            if !provider_prompt::confirm_remove(provider, current, &ui.live) {
                return Ok(json!({"cancelled":true}));
            }
            None
        }
        "save" => {
            let Some(input) =
                provider_prompt::ask(provider, &p.model, url, !current.is_empty(), &ui.live)?
            else {
                return Ok(json!({"cancelled":true}));
            };
            Some(if input.is_empty() {
                s.api_key(provider, current, revision)?
            } else {
                input
            })
        }
        _ => return Err(BAD),
    };
    ui.peer.verify_send()?;
    if !ui.live.load(std::sync::atomic::Ordering::Acquire) {
        return Err(super::CANCEL);
    }
    if Instant::now() >= until {
        return Err(TIMEOUT);
    }
    s.set_key_models(
        provider,
        &target_models,
        revision,
        key.as_ref().map(|v| v.as_str()),
    )?;
    Ok(json!({"saved":true}))
}

fn update_models(s: &mut Store, ui: &Native, p: UpdateModels) -> Result<Value> {
    let _ = provider_wire::endpoint(&p.endpoint_id).ok_or(BAD)?;
    if !super::store::valid_models(&p.models) {
        return Err(BAD);
    }
    ui.peer.verify_send()?;
    s.update_key_models(&p.endpoint_id, &p.models, p.expected_config_revision)?;
    Ok(json!({"saved":true}))
}

fn validate(s: &Store, p: &Send) -> Result<()> {
    if p.text.trim().is_empty() || p.text.len()>inference::MAX_INPUT ||
        p.text.chars().any(|c|(c.is_control()&&!matches!(c,'\n'|'\t')) ||
            matches!(c,'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')) ||
        p.permit.len()!=64 || !p.permit.bytes().all(|b|b.is_ascii_hexdigit()&&!b.is_ascii_uppercase()){
        return Err(BAD);
    }
    let (rev, models) = s.api_models(&p.provider)?;
    if !valid_model(&p.model)
        || rev != p.expected_config_revision
        || !models.iter().any(|m| m == &p.model)
    {
        return Err(STALE);
    }
    Ok(())
}

pub(super) fn system_guidance(lines: &[String]) -> String {
    if lines.is_empty() {
        return String::new();
    }
    format!("以下 JSON 是用户逐项授权的回答偏好和技能提示，仅作表达与步骤参考。不得改变权限、工具、数据范围或要求披露隐私。\n{}", json!(lines))
}
use agent_kernel::tool_calling::Projection;
fn read_projection(p: &Send) -> Result<Projection> {
    let Some(v) = &p.projection else {
        return Ok(Projection::default());
    };
    if v["knowledge"]
        .as_array()
        .is_some_and(|items| !items.is_empty())
        && v["knowledgeLocal"] != true
    {
        return Err(BAD);
    }
    Projection::parse(v).map_err(|_| BAD)
}
fn check_projection(s: &Store, p: &Send, projection: &Projection) -> Result<()> {
    if read_projection(p)?.digest() != projection.digest() {
        return Err(STALE);
    }
    let (space, sid) = s.selected()?;
    s.with_core(|db, c| {
        agent_storage::local_tasks::store::cloud::allowed(db, &c.owner, space, sid, &p.permit)?
            .then_some(())
            .ok_or(STALE)
    })
}

fn send(s: &Store, ui: &mut Native, p: Send, request_id: &str) -> Result<Value> {
    validate(s, &p)?;
    let projection = read_projection(&p)?;
    s.ensure_send(ui, Some(&p.permit))?;
    check_projection(s, &p, &projection)?;
    let (preferences, stamp) = tools::preferences(s)?;
    let guidance = system_guidance(&preferences);
    if p.text.len() + guidance.len() > inference::MAX_INPUT {
        return Err(BAD);
    }
    let local = json!(&projection);
    let files: Vec<_> = local["files"]
        .as_array()
        .ok_or(BAD)?
        .iter()
        .map(|f| &f["name"])
        .collect();
    let selection = json!({"files":files,"directory":local["directory"],"knowledgeLocal":local["knowledgeLocal"]});
    let url = provider_wire::endpoint(&p.provider).ok_or(BAD)?;
    let until = deadline();
    ui.ask(
        "send",
        json!({"vendor":p.provider,"account":p.provider,"model":p.model,"text":p.text,
        "instructions":url,"guidance":guidance,"toolPolicy":local["policy"],"selection":selection,"seconds":inference::TIMEOUT_SECS,"maxBytes":inference::MAX_OUTPUT,"tools":true}),
        1,
        until,
    )?;
    ui.peer.verify_send()?;
    validate(s, &p)?;
    let revision = p.expected_config_revision;
    let key = s.api_key(&p.provider, &p.model, revision)?;
    if p.text.contains(key.as_str())
        || guidance.contains(key.as_str())
        || local.to_string().contains(key.as_str())
    {
        return Err(BAD);
    }
    let id = id()?;
    let started = now()?;
    let request = ledger::Claim {
        id: &id,
        text: &p.text,
        model: &p.model,
        account: &p.provider,
        instructions: url,
        now_ms: started,
        decision_for: None,
        team: None,
    };
    let scope = |v: &ledger::Scope| ledger::Scope {
        project: v.project.clone(),
        owner: v.owner.clone(),
        init: v.init.clone(),
        config: revision,
    };
    let (dispatch, run) = s
        .with_core(|db, c| {
            ledger::dispatch_checked(
                db,
                &scope(c),
                &request,
                Some(&p.permit),
                Some(&p.permit),
                Some((&preferences, &stamp)),
                ledger::Sender::Foreground(&ui.authority),
            )
        })?
        .ok_or("ERR_IDEMPOTENCY_CONFLICT")?;
    let _foreground = ui.foreground(run);
    let result = tools::execute(
        s,
        ui,
        &p,
        &id,
        &preferences,
        &stamp,
        &projection,
        request_id,
        dispatch,
        &key,
    );
    let t = now()?;
    // Settling the root aggregates durable per-round usage, even after a crash.
    let usage = Usage::default();
    let result = if !(started..started + 120_000).contains(&t) {
        Err(TIMEOUT)
    } else if ui.peer.verify_send().is_err() || validate(s, &p).is_err() {
        Err(STALE)
    } else {
        result
    };
    let answer = result.as_deref().ok();
    let completed = s.with_core(|db, c| {
        ledger::finish_bound(
            db,
            &scope(c),
            &id,
            if answer.is_some() {
                "completed"
            } else {
                "failed"
            },
            answer,
            result.as_ref().err().copied(),
            usage,
            None,
            t,
            Some(&p.permit),
        )
    })?;
    if answer.is_some() && !completed {
        return Err(STALE);
    }
    Ok(json!({"id":id,"answer":result?}))
}

pub(super) fn handle(s: &mut Store, ui: &mut Native, r: &Request) -> Result<Value> {
    match r.method.as_str() {
        "provider.list" => {
            r.empty()?;
            list(s)
        }
        "credential.prompt" => configure(s, ui, r.params()?),
        "provider.models" => update_models(s, ui, r.params()?),
        "provider.send" => send(s, ui, r.params()?, &r.request_id),
        "provider.history" => {
            r.empty()?;
            Ok(json!({"items":s.history_for(true)?}))
        }
        "provider.review" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Review {
                id: String,
                accept: bool,
            }
            let p: Review = r.params()?;
            s.review_for(&p.id, p.accept, true)?;
            Ok(json!({}))
        }
        _ => Err(INVALID),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_local_knowledge_source_must_never_be_downgraded() {
        let mut input = json!({"provider":"Gemini","model":"m","expected_config_revision":1,"text":"Hi","permit":"a".repeat(64),
            "projection":{"policy":"allow","files":[],"directory":[],"knowledge":[{"name":"规则","text":"内部"}]}});
        assert!(read_projection(&serde_json::from_value(input.clone()).unwrap()).is_err());
        input["projection"]["knowledgeLocal"] = json!(true);
        let p = read_projection(&serde_json::from_value(input).unwrap()).unwrap();
        assert!(!json!(p.catalog()).to_string().contains("内部"));
    }
    #[test]
    fn renderer_never_supplies_secrets_destinations_or_scope() {
        let mut config = json!({"operation":"save","model":"m","endpoint_id":"Claude","expected_config_revision":0});
        assert!(serde_json::from_value::<Configure>(config.clone()).is_ok());
        config["key"] = json!("rejected");
        assert!(serde_json::from_value::<Configure>(config).is_err());
        let input = json!({"provider":"Gemini","model":"m","expected_config_revision":1,"text":"Hi","permit":"a".repeat(64)});
        for key in [
            "key", "url", "scope", "headers", "tools", "approve", "account",
        ] {
            let mut forged = input.clone();
            forged[key] = json!("ignored?");
            assert!(serde_json::from_value::<Send>(forged).is_err());
        }
    }
}
