//! One root reservation, one durable row per HTTP request and one consumed
//! approval per computation. No renderer-supplied arguments or continuation.
use super::*;
use agent_kernel::tool_calling::{self, Host, Invocation, Policy, Projection, Turn};
use agent_proto::{digest, DataScope, RouteBinding};
use agent_storage::local_tasks::store::{
    calls::{Approval, Run},
    memory,
};
use rusqlite::params;
use std::sync::atomic::Ordering;

pub(super) fn preferences(s: &Store) -> Result<(Vec<String>, String)> {
    let (space, sid) = s.selected()?;
    s.with_core(|db, c| memory::remote_projection(db, &c.owner, space, sid))
}
struct Session<'a, 'b> {
    store: &'a Store,
    ui: &'a mut Native<'b>,
    p: &'a Send,
    task: &'a str,
    preferences: &'a [String],
    preference_digest: &'a str,
    projection: &'a Projection,
    request_id: &'a str,
    first: Option<Dispatch>,
    route: RouteBinding,
    key: &'a str,
    until: Instant,
}
impl Session<'_, '_> {
    fn run(&self) -> Result<Run<'_>> {
        let (space, session) = self.store.selected()?;
        Ok(Run {
            authority: &self.ui.authority,
            owner: &self.route.owner_id,
            space,
            session,
            task: self.task,
            permit: &self.p.permit,
            preferences: self.preferences,
            preference_digest: self.preference_digest,
        })
    }
    fn live(&self) -> bool {
        self.ui.live.load(Ordering::Acquire) && Instant::now() < self.until
    }
    fn preflight(&self) -> Result<()> {
        if !self.live() {
            return Err(STALE);
        }
        self.ui.peer.verify_send()?;
        validate(self.store, self.p)?;
        check_projection(self.store, self.p, self.projection)?;
        let run = self.run()?;
        self.store.with_core(|db, _| run.check(db, now()?))
    }
    fn ticket(&self) -> Result<Dispatch> {
        let r = self.run()?;
        self.store.with_core(|db,c|{
            let (scope,input,model):(String,String,String)=db.query_row("SELECT t.scope_json,t.goal,i.model FROM tasks t
                JOIN personal_text p USING(owner_id,space_id,session_id,task_id)
                JOIN personal_inference i USING(owner_id,space_id,task_id)
                JOIN messages m USING(owner_id,space_id,session_id,message_id)
                WHERE t.owner_id=? AND t.space_id=? AND t.session_id=? AND t.task_id=? AND i.config_revision=?
                AND m.deleted_at_ms IS NULL AND m.revision=1 AND t.scope_json=m.scope_json AND t.goal=json_extract(m.body_json,'$.text')
                AND m.privacy_mode=t.privacy_mode AND p.grant_revision=1 AND i.status='running' AND t.state='running'",
                params![c.owner,r.space,r.session,r.task,self.route.config_revision],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?))).map_err(|_|STALE)?;
            if input!=self.p.text || model!=self.p.model{return Err(STALE);}
            let scope:DataScope=serde_json::from_str(&scope).map_err(|_|STALE)?;
            Dispatch::authorize(self.route.clone(),&scope,r.space,&digest(&json!([c.owner,r.task,"input"])),&model,&input).map_err(|_|STALE)
        })
    }
}
impl Host for Session<'_, '_> {
    fn rules(&self) -> [Option<Policy>; 4] {
        let allow = |v: bool| Some(if v { Policy::Allow } else { Policy::Deny });
        let project = self
            .run()
            .and_then(|r| self.store.with_core(|db, _| r.check(db, now()?)))
            .is_ok();
        [
            allow(super::super::channel::text_enabled().is_ok()),
            allow(project),
            allow(
                validate(self.store, self.p).is_ok()
                    && check_projection(self.store, self.p, self.projection).is_ok(),
            ),
            allow(self.live()),
        ]
    }
    fn exchange(&mut self, round: u32, tools: &[Value], history: &[Value]) -> Result<Turn> {
        self.preflight()?;
        let ticket = match self.first.take() {
            Some(d) if round == 1 => d,
            None if round > 1 => self.ticket()?,
            _ => return Err(STALE),
        };
        let hash = digest(&(
            &self.route,
            self.task,
            round,
            ticket.model(),
            ticket.input(),
            self.projection.digest(),
            self.preference_digest,
            tools,
            history,
        ));
        // History may still contain an approved excerpt after a purely local
        // calculation. Re-read the frozen selection on the original lease at
        // every egress, including automatic followups. This grants no tool.
        if self.projection.has_sources() {
            self.ui.ask(
                "api_recheck",
                json!({"request_id":self.request_id,"round":round}),
                1,
                self.until,
            )?;
            self.preflight()?;
        }
        let run = self.run()?;
        // Never wait for approval after reserving the metered exchange.
        self.store
            .with_core(|db, _| run.claim(db, round, &hash, now()?))?;
        let reply = ApiProject {
            service: &self.p.provider,
            revision: self.p.expected_config_revision,
            key: self.key,
            live: &self.ui.live,
            until: self.until,
            tools,
            history,
            preferences: self.preferences,
        }
        .send(ticket);
        let (state, usage) = match &reply {
            Ok(v) => (
                if v.call.is_some() { "tool" } else { "answer" },
                json!({"input":v.input_tokens,"output":v.output_tokens,"total":v.total_tokens}),
            ),
            Err(_) => ("failed", json!({})),
        };
        self.store
            .with_core(|db, _| run.returned(db, round, state, &usage))?;
        let r = reply?;
        if !self.live() {
            return Err(STALE);
        }
        self.store.with_core(|db, _| run.check(db, now()?))?;
        Ok(match r.call {
            Some(v) => Turn::Call(v),
            None => Turn::Answer(r.answer),
        })
    }
    fn approve_and_execute(
        &mut self,
        round: u32,
        tool: Invocation,
        policy: Policy,
    ) -> Result<Value> {
        self.preflight()?;
        let call = tool.request();
        let projected = matches!(
            call["name"].as_str(),
            Some("file_excerpt" | "list_directory" | "knowledge_search")
        );
        let projection = self.projection.digest();
        let preview = if projected {
            Some(self.projection.preview(&tool)?)
        } else {
            None
        };
        let approval = match policy {
            Policy::Allow if !projected && self.projection.policy(&tool) == Policy::Allow => {
                Approval::Batch {
                    projection: &projection,
                }
            }
            Policy::Ask => Approval::Ask {
                projection: &projection,
                result: preview.as_ref().map(|p| &p.output),
            },
            _ => return Err(STALE),
        };
        let mut body = json!({"arguments":call["arguments"]});
        if let Some(v) = &preview {
            body["result"] = v.output.clone();
            if let Some(local) = &v.local_only {
                body["localOnly"] = local.clone();
            }
        }
        let text = body.to_string();
        if text.len() > 16384
            || text
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
                .contains(self.key)
        {
            return Err(STALE);
        }
        let ch = self.store.with_core(|db, _| {
            self.run()?
                .authorize(db, round, call, &id()?, now()?, approval)
        })?;
        let permission = if policy == Policy::Ask {
            self.ui.ask("api_tool",json!({"vendor":self.p.provider,"account":self.p.provider,"model":self.p.model,
                "seconds":120,"maxBytes":65536,"step":round,"text":text,"instructions":call["name"]}),1,self.until).map(|_|())
        } else {
            Ok(())
        };
        let run = self.run()?;
        let approved = permission.is_ok() && self.preflight().is_ok();
        self.store
            .with_core(|db, _| run.decide(db, &ch, approved, now()?))?;
        permission?;
        if !approved {
            return Err(STALE);
        }
        self.preflight()?;
        let result = match preview {
            Some(v) => v.output,
            None => self.projection.preview(&tool)?.output,
        };
        self.store
            .with_core(|db, _| run.complete(db, ch, &result, now()?))?;
        Ok(result)
    }
}
#[allow(clippy::too_many_arguments)]
pub(super) fn execute(
    store: &Store,
    ui: &mut Native,
    p: &Send,
    task: &str,
    preferences: &[String],
    preference_digest: &str,
    projection: &Projection,
    request_id: &str,
    dispatch: Dispatch,
    key: &str,
) -> Result<String> {
    let route = dispatch.route().clone();
    let until = deadline();
    tool_calling::run_projected(
        &mut Session {
            store,
            ui,
            p,
            task,
            preferences,
            preference_digest,
            projection,
            request_id,
            first: Some(dispatch),
            route,
            key,
            until,
        },
        projection,
        until,
    )
    .map_err(|e| match e {
        agent_storage::local_tasks::authority::RELEASED => STALE,
        super::super::CANCEL | STALE | TIMEOUT | "ERR_CUSTOM_HTTP" => e,
        _ => FAILURE,
    })
}
