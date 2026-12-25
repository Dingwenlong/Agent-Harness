use super::*;
use agent_storage::local_tasks::authority::ExecutionAuthority;

const FIELDS: &[(&str, &str)] = &[
    ("caller", "pid"),
    ("beneficiary", "subject"),
    ("project", "scope"),
    ("action", "mode"),
    ("input", "text"),
    ("source", "session"),
    ("context", "requirements"),
    ("acceptance", "criterion"),
    ("destination", "project"),
    ("outbound", "none"),
    ("billing", "none"),
    ("cost_limit", "zero"),
    ("call_limit", "zero"),
    ("consequence", "local_write"),
    ("background", "none"),
    ("execution", "foreground"),
    ("steps", "checklist"),
    ("confirmation_until", "utc_ms"),
];
pub(super) fn layout() -> &'static [(&'static str, &'static str)] {
    FIELDS
}
pub struct LocalDecision<'a> {
    pub caller: &'a ExecutionAuthority,
    pub grant: &'a Grant,
    pub pid: u32,
    pub space: &'a str,
    pub op_key: &'a str,
    pub digest: &'a str,
    pub data: &'a Value,
    pub action: &'static str,
}
fn text(v: &Value) -> Result<&str> {
    v.as_str()
        .filter(|s| {
            !s.is_empty() && !s.contains(['\0', '\u{2028}', '\u{2029}', '\u{202e}', '\u{202d}'])
        })
        .ok_or(DENIED)
}
fn quoted(v: &Value) -> Result<String> {
    // Preserve line breaks as escaped text so an input cannot add a risk row.
    serde_json::to_string(text(v)?).map_err(|_| DENIED)
}
impl LocalDecision<'_> {
    fn freeze(&self) -> Result<Disclosure> {
        let a = self.caller;
        let data = self.data;
        let summary = &data["intent_summary"];
        let expires_at = (now()? + MAX_AGE).min(a.expires_at());
        if self.grant.id != a.registration()
            || self
                .grant
                .project
                .as_deref()
                .is_some_and(|id| id != self.space)
            || !self.grant.checklist
            || self.grant.state != "active"
            || data["request_digest"] != self.digest
        {
            return Err(DENIED);
        }
        let release = self.action == "dispatch.release";
        let required = data["required"].as_str().ok_or(DENIED)?;
        let condition = if required.is_empty() {
            "—".into()
        } else {
            quoted(&data["required"])?
        };
        let turn = &data["turn"];
        let preferences = turn["preferences"]
            .as_array()
            .map(|items| items.iter().map(quoted).collect::<Result<Vec<_>>>())
            .transpose()?
            .unwrap_or_default();
        let skill = if turn["skill"].is_null() {
            "—".into()
        } else {
            format!(
                "{} v{}",
                quoted(&turn["skill"]["name"])?,
                turn["skill"]["version"]
            )
        };
        let detail = words(
            "requirements",
            &[
                &condition,
                &if preferences.is_empty() {
                    "—".to_owned()
                } else {
                    preferences.join("、")
                },
                &skill,
            ],
        )?;
        let (action, target, source, context, execution, steps, policy, control) =
            if self.action != "task.submit" {
                if !matches!(self.action, "task.takeover" | "dispatch.release") {
                    return Err(DENIED);
                }
                let control = data["control_epoch"].as_u64().ok_or(DENIED)?;
                let rows = data["steps"]
                    .as_array()
                    .filter(|s| !s.is_empty())
                    .ok_or(DENIED)?;
                (
                    self.action,
                    "TaskRun",
                    Text::from(text(&data["session_id"])?),
                    detail.join(words(
                        "revisions",
                        &[
                            &data["task_revision"].as_u64().ok_or(DENIED)?.to_string(),
                            &data["gate_revision"].as_u64().ok_or(DENIED)?.to_string(),
                            &control.to_string(),
                            text(&data["context_digest"])?,
                        ],
                    )?),
                    words(
                        "run.ref",
                        &[text(&data["task_id"])?, text(&data["run_ref"])?],
                    )?
                    .join(word(if release {
                        "run.release"
                    } else {
                        "run.takeover"
                    })?),
                    words("run.steps", &[&json!(rows).to_string()])?,
                    data["policy_revision"].as_u64().ok_or(DENIED)?,
                    Some(control),
                )
            } else {
                let binding = &summary["session_binding"];
                (
                    "task.submit",
                    "TaskIntent",
                    words(
                        if binding["mode"] == "new" {
                            "new.session"
                        } else {
                            "current.session"
                        },
                        &[text(&binding["session_id"])?],
                    )?,
                    detail.join(words(
                        "context.digest",
                        &[text(&summary["context_digest"])?],
                    )?),
                    word("local.foreground")?,
                    word("local.steps")?,
                    summary["expected_policy_revision"].as_u64().ok_or(DENIED)?,
                    None,
                )
            };
        let request = Request {
            instance_epoch: a.instance_epoch().into(),
            connection_id: a.connection_id().into(),
            registration_or_application: a.registration().into(),
            subject_ref: a.client_id(),
            workspace_ref: a.workspace().into(),
            action,
            target,
            project: Some(self.space.into()),
            policy,
            control,
            operation_digest: self.digest.into(),
            auth_epoch: self.grant.epoch as u64,
            target_digest: agent_proto::digest(&(
                target,
                self.space,
                self.op_key,
                self.digest,
                data,
            )),
            input_digest: agent_proto::sha256(text(&data["goal"])?.as_bytes()),
        };
        let values = [
            words("local.client", &[&self.pid.to_string(), &self.grant.id])?,
            word("user")?,
            self.space.into(),
            word(if release {
                "local.release"
            } else if action == "task.takeover" {
                "local.takeover"
            } else {
                "local.submit"
            })?,
            quoted(&data["goal"])?.into(),
            source,
            context,
            quoted(&data["criterion"])?.into(),
            word("local.write")?,
            word("local.outbound")?,
            word("free")?,
            "0".into(),
            word("calls")?,
            word(if release {
                "local.resume"
            } else {
                "local.save"
            })?,
            word("local.background")?,
            execution,
            steps,
            utc(expires_at)?.into(),
        ];
        let rows = FIELDS
            .iter()
            .zip(values)
            .map(|(&(id, kind), value)| {
                let mut h = Hash::new("value-v1");
                h.text(id).text(&value.0[0]);
                Row {
                    risk: Risk {
                        id,
                        kind,
                        value_digest: h.finish(),
                    },
                    value,
                }
            })
            .collect();
        Ok(Disclosure {
            language: 0,
            request,
            rows,
            expires_at,
        })
    }
}
impl Lite {
    pub fn local(
        &self,
        local: LocalDecision<'_>,
        live: Arc<AtomicBool>,
        deadline: Instant,
    ) -> Result<Receiver<Receipt>> {
        self.request(local.freeze()?, live, deadline)
    }
}
impl Receipt {
    pub fn consume_task(self, a: &ExecutionAuthority, action: &str, digest: &str) -> Result<()> {
        let r = &self.intent.request;
        if matches!(action, "task.submit" | "task.takeover" | "dispatch.release")
            && r.action == action
            && r.connection_id == a.connection_id()
            && r.operation_digest == digest
            && self.valid()
        {
            Ok(())
        } else {
            Err("cancelled")
        }
    }
}
