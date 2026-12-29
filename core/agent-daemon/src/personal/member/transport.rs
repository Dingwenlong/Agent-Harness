use super::*;
use agent_kernel::{
    model::Dispatch,
    tool_calling::{self, Host, Invocation, Policy, Projection, Turn},
};
use agent_storage::local_tasks::store::calls::Run;

// The HTTP cancellation token has opposite polarity to the document lease.
// Always join the only request and preserve any terminal usage it returned.
fn subscription(
    ui: &Native,
    grant: oauth::Grant,
    until: Instant,
    model: &str,
    text: &str,
    instructions: &str,
) -> Outcome {
    let cancel = AtomicBool::new(false);
    if !ui.live.load(Ordering::Acquire) || ui.authority.check().is_err() {
        return Outcome::failed(CANCEL);
    }
    if Instant::now() >= until {
        return Outcome::failed(TIMEOUT);
    }
    let answer = thread::scope(|scope| {
        let worker = scope.spawn(|| {
            inference::send(&grant, model, text, instructions, &cancel, |_| {
                !cancel.load(Ordering::Acquire)
            })
        });
        while !worker.is_finished() {
            if Instant::now() >= until
                || !ui.live.load(Ordering::Acquire)
                || ui.authority.check().is_err()
            {
                cancel.store(true, Ordering::Release);
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        worker.join()
    });
    match answer {
        Ok(Ok(v)) => Outcome {
            result: Ok(v.text),
            usage: v.usage,
            cost: None,
            info: v.response_info,
        },
        Ok(Err(e)) => Outcome {
            result: Err(e.code),
            usage: e.usage,
            cost: None,
            info: e.response_info,
        },
        Err(_) => Outcome::failed("ERR_PLAN_TEMPORARY"),
    }
}

#[allow(clippy::too_many_arguments)]
fn exchange(
    ui: &Native,
    target: &Target,
    key: &str,
    end: Instant,
    text: &str,
    instructions: &str,
    tools: &[Value],
    history: &[Value],
) -> Result<provider_wire::MemberReply> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| VAULT)?;
    rt.block_on(async {
        if Instant::now() >= end {
            return Err(TIMEOUT);
        }
        if !ui.live.load(Ordering::Acquire) {
            return Err(CANCEL);
        }
        ui.authority.check()?;
        let stopped = async {
            loop {
                if !ui.live.load(Ordering::Acquire) || ui.authority.check().is_err() {
                    return CANCEL;
                }
                if Instant::now() >= end {
                    return TIMEOUT;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        tokio::select! {
            biased;
            reply = provider_wire::send_member(&target.label, &target.model, key, text,
                instructions, tools, history, target.quote.ok_or(STALE)?) => reply,
            e = stopped => Err(e),
        }
    })
}

// Only measured counters backed by the reviewed rate can spend the ceiling.
// No cache breakdown or provider-private fields enter the five-field receipt.
fn meter(v: &provider_wire::MemberReply) -> Value {
    let mut usage = v.usage.clone();
    if v.cost_basis == "unknown"
        || v.cache_read
            .unwrap_or(0)
            .saturating_add(v.cache_write.unwrap_or(0))
            > v.reply.input_tokens.unwrap_or(0)
    {
        usage["cost_micros"] = Value::Null;
    }
    usage
}
pub(super) fn probe(
    ui: &Native,
    target: &Target,
    credential: Credential,
    until: Instant,
    text: &str,
    instructions: &str,
) -> Outcome {
    match credential {
        Credential::Subscription(grant) => {
            subscription(ui, grant, until, &target.model, text, instructions)
        }
        Credential::Api(key) => {
            match exchange(ui, target, &key, until, text, instructions, &[], &[]) {
                Ok(v) => Outcome {
                    cost: meter(&v)["cost_micros"].as_u64(),
                    usage: Usage {
                        input: v.reply.input_tokens,
                        output: v.reply.output_tokens,
                        total: v.reply.total_tokens,
                    },
                    result: if v.rejected {
                        Err("ERR_CUSTOM_RESULT")
                    } else if v.reply.call.is_none() {
                        Ok(v.reply.answer)
                    } else {
                        Err("ERR_PLAN_ACTION")
                    },
                    info: None,
                },
                Err(e) => Outcome::failed(e),
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn execute(
    s: &Store,
    ui: &mut Native,
    target: &Target,
    credential: Credential,
    approval: &MemberApproval,
    member: &Member,
    dispatch: Dispatch,
    until: Instant,
) -> Outcome {
    if dispatch.input() != approval.goal()
        || dispatch.model() != target.model
        || target.verify(s, ui).is_err()
        || s.with_core(|db, _| member.current(db, now()?)).is_err()
    {
        return Outcome::failed(STALE);
    }
    match credential {
        Credential::Subscription(grant) => subscription(
            ui,
            grant,
            until,
            dispatch.model(),
            dispatch.input(),
            approval.instructions(),
        ),
        Credential::Api(key) => {
            let mut api = Api {
                s,
                ui,
                target,
                key: &key,
                proof: member,
                approval,
                dispatch,
                until,
            };
            let result = tool_calling::run_projected(&mut api, &Projection::default(), until);
            // The ledger derives API totals from the original round receipts.
            Outcome {
                result,
                usage: Usage::default(),
                cost: None,
                info: None,
            }
        }
    }
}

struct Api<'a, 'b> {
    s: &'a Store,
    ui: &'a mut Native<'b>,
    target: &'a Target,
    key: &'a str,
    proof: &'a Member,
    approval: &'a MemberApproval,
    dispatch: Dispatch,
    until: Instant,
}
impl Api<'_, '_> {
    fn run(&self) -> Result<Run<'_>> {
        let (space, session) = self.s.selected()?;
        Ok(Run {
            authority: &self.ui.authority,
            owner: &self.dispatch.route().owner_id,
            space,
            session,
            task: self.approval.task(),
            permit: self.proof.permit(),
            preferences: &[],
            preference_digest: "",
        })
    }
    fn live(&self) -> Result<()> {
        self.target.verify(self.s, self.ui)?;
        self.s
            .with_core(|db, _| self.run()?.member(self.proof).check(db, now()?))
    }
}
fn catalog(allowed: &Value, tools: &[Value], round: u32) -> Result<Vec<Value>> {
    if round > 3 {
        return Err(STALE);
    }
    if round == 3 {
        return Ok(vec![]);
    }
    allowed
        .as_array()
        .ok_or(STALE)?
        .iter()
        .map(|name| {
            if !matches!(
                name.as_str(),
                Some("calculate" | "group_items" | "tool_search" | "text_stats")
            ) {
                return Err(STALE);
            }
            tools
                .iter()
                .find(|t| t["name"] == *name)
                .cloned()
                .ok_or(STALE)
        })
        .collect()
}
impl Host for Api<'_, '_> {
    fn rules(&self) -> [Option<Policy>; 4] {
        [Some(
            if self.ui.live.load(Ordering::Acquire) && self.ui.authority.check().is_ok() {
                Policy::Ask
            } else {
                Policy::Deny
            },
        ); 4]
    }
    fn exchange(&mut self, round: u32, tools: &[Value], history: &[Value]) -> Result<Turn> {
        self.live()?;
        let tools = catalog(self.proof.tools(), tools, round)?;
        let hash = digest(&(
            self.dispatch.route(),
            self.approval.task(),
            round,
            self.dispatch.input(),
            self.approval.instructions(),
            &tools,
            history,
        ));
        let quote = self.target.quote.ok_or(STALE)?;
        let run = self.run()?;
        self.s.with_core(|db, _| {
            run.member(self.proof)
                .claim(db, round, &hash, &self.target.route, quote, now()?)
        })?;
        let reply = exchange(
            self.ui,
            self.target,
            self.key,
            self.until,
            self.dispatch.input(),
            self.approval.instructions(),
            &tools,
            history,
        );
        let (state, usage) = match &reply {
            Ok(v) if v.rejected => ("failed", meter(v)),
            Ok(v) => (
                if v.reply.call.is_some() {
                    "tool"
                } else {
                    "answer"
                },
                meter(v),
            ),
            Err(_) => ("failed", json!({})),
        };
        self.s
            .with_core(|db, _| run.member(self.proof).returned(db, round, state, &usage))?;
        events::notify();
        let received = reply?;
        if received.rejected {
            return Err("ERR_CUSTOM_RESULT");
        }
        let res = received.reply;
        self.live()?;
        match res.call {
            None => Ok(Turn::Answer(res.answer)),
            Some(call) if tools.iter().any(|t| t["name"] == call["name"]) => Ok(Turn::Call(call)),
            _ => Err(STALE),
        }
    }
    fn approve_and_execute(
        &mut self,
        round: u32,
        tool: Invocation,
        policy: Policy,
    ) -> Result<Value> {
        self.live()?;
        let call = tool.request();
        let allowed = self.proof.tools().as_array().ok_or(STALE)?;
        if policy != Policy::Ask || !allowed.contains(&call["name"]) {
            return Err(STALE);
        }
        let text = json!({"arguments":call["arguments"]}).to_string();
        if text.len() > 16384
            || text
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
                .contains(self.key)
        {
            return Err(STALE);
        }
        let ch = self.s.with_core(|db, _| {
            self.run()?
                .member(self.proof)
                .ask(db, round, call, &id()?, now()?)
        })?;
        let permission=self.ui.ask("api_tool",json!({"vendor":self.target.label,"account":self.target.label,
            "model":self.target.model,"seconds":120,"maxBytes":65536,"step":round,"text":text,"instructions":call["name"]}),1,self.until);
        let ok = permission.is_ok() && self.live().is_ok();
        let run = self.run()?;
        self.s
            .with_core(|db, _| run.member(self.proof).decide(db, &ch, ok, now()?))?;
        permission?;
        if !ok {
            return Err(STALE);
        }
        let result = Projection::default().preview(&tool).map(|mut v| {
            if let Some(rows) = v.output["tools"].as_array_mut() {
                rows.retain(|t| allowed.contains(&t["name"]))
            }
            v.output
        });
        let failed = json!({"error":"ERR_CUSTOM_RESULT"});
        self.s.with_core(|db, _| {
            run.member(self.proof)
                .complete(db, ch, result.as_ref().unwrap_or(&failed), now()?)
        })?;
        self.live()?;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approved_pure_tools_only_and_last_exchange_is_answer_only() {
        let all = Projection::default().catalog();
        let selected = json!(["tool_search", "calculate"]);
        let offered = catalog(&selected, &all, 1).unwrap();
        assert_eq!(offered.len(), 2);
        assert_eq!(offered[0]["name"], "tool_search");
        assert_eq!(offered[1]["name"], "calculate");
        assert!(catalog(&json!(["file_excerpt"]), &all, 1).is_err());
        assert!(catalog(&json!([]), &all, 1).unwrap().is_empty());
        assert!(catalog(&selected, &all, 3).unwrap().is_empty());
        assert!(catalog(&selected, &all, 4).is_err());
    }
}
