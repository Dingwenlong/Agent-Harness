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
const LABELS: &[&str] = &[
    "调用方",
    "受益方",
    "项目与范围",
    "操作",
    "完整目标",
    "来源会话",
    "必要条件与上下文",
    "验收条件",
    "写入位置",
    "外发内容",
    "计费路径",
    "费用上限",
    "模型调用上限",
    "写入与后果",
    "后台权限",
    "运行范围",
    "步骤与剩余预算",
    "本次确认截止",
];
pub(super) fn layout() -> (
    &'static [(&'static str, &'static str)],
    &'static [&'static str],
) {
    (FIELDS, LABELS)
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
            || !self.grant.checklist
            || self.grant.state != "active"
            || data["request_digest"] != self.digest
        {
            return Err(DENIED);
        }
        let release = self.action == "dispatch.release";
        let required = data["required"].as_str().ok_or(DENIED)?;
        let condition = if required.is_empty() {
            "无".into()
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
            "无".into()
        } else {
            format!(
                "{} v{}",
                quoted(&turn["skill"]["name"])?,
                turn["skill"]["version"]
            )
        };
        let detail = format!(
            "项目必含文字 {condition}。本机偏好 {}，技能 {skill}。无外部资料。",
            if preferences.is_empty() {
                "无".into()
            } else {
                preferences.join("、")
            }
        );
        let (action, target, source, context, execution, steps, policy, control) =
            if self.action != "task.submit" {
                let control = data["control_epoch"].as_u64().ok_or(DENIED)?;
                let rows = data["steps"]
                    .as_array()
                    .filter(|s| !s.is_empty())
                    .ok_or(DENIED)?;
                (
                    self.action,
                    "TaskRun",
                    text(&data["session_id"])?.to_owned(),
                    format!(
                        "{detail} 任务修订 {}，开关修订 {}，控制代次 {control}，上下文摘要 {}",
                        data["task_revision"],
                        data["gate_revision"],
                        text(&data["context_digest"])?
                    ),
                    format!(
                        "仅本机，原任务 {} 的原运行 {}。{}",
                        text(&data["task_id"])?,
                        text(&data["run_ref"])?,
                        if release {
                            "解除后仍须单独接管。"
                        } else {
                            "仅接管本次运行，断线不续权。"
                        }
                    ),
                    format!(
                    "已完成部分不重做。仅执行尚未认领的整理清单步骤，当前状态 {}。模型预算剩余 0。",
                    json!(rows)
                ),
                    data["policy_revision"].as_u64().ok_or(DENIED)?,
                    Some(control),
                )
            } else {
                let binding = &summary["session_binding"];
                (
                    "task.submit",
                    "TaskIntent",
                    format!(
                        "{} {}",
                        if binding["mode"] == "new" {
                            "新建会话"
                        } else {
                            "本次继续会话"
                        },
                        text(&binding["session_id"])?
                    ),
                    format!("{detail} 上下文摘要 {}", text(&summary["context_digest"])?),
                    "仅本机，前台执行本次清单，断线不续权".into(),
                    "整理清单 1 步。模型预算 0。".into(),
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
            format!(
                "Centaurus 本机客户端 · PID {} · 登记 {}",
                self.pid, self.grant.id
            ),
            "当前 Windows 用户".into(),
            self.space.into(),
            if release {
                "解除原运行的派发暂停"
            } else if action == "task.takeover" {
                "接管原运行"
            } else {
                "新建本机清单"
            }
            .into(),
            quoted(&data["goal"])?,
            source,
            context,
            quoted(&data["criterion"])?,
            "写入本项目".into(),
            "无外发".into(),
            "不计费".into(),
            "0".into(),
            "0 次".into(),
            if release {
                "只解除开关，不启动、不续权、不追加费用。"
            } else {
                "保存本机任务和结果，不自动验收。"
            }
            .into(),
            "无，不允许离线继续。".into(),
            execution,
            steps,
            utc(expires_at)?,
        ];
        let rows = FIELDS
            .iter()
            .zip(values)
            .map(|(&(id, kind), value)| {
                let mut h = Hash::new("value-v1");
                h.text(id).text(&value);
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
