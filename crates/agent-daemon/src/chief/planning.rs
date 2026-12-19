//! One constrained, cancellable local decision. The host retains authority
//! over every tool and every argument. No workspace mutation in this worker.
use super::*;
use agent_proto::workspace::WorkAction;

fn name(action: WorkAction) -> &'static str {
    match action {
        WorkAction::Dedupe => "去重",
        WorkAction::Measure => "统计",
        WorkAction::Outline => "清单",
        WorkAction::Preview => "预览",
        WorkAction::Repair => "修复",
        WorkAction::Save => "保存",
        WorkAction::Stop => "结束",
    }
}

fn choices(goal: &str, facts: &[String], allowed: &[WorkAction]) -> Result<String> {
    if goal.trim().is_empty()
        || goal.chars().count() > 200
        || goal.chars().any(char::is_control)
        || !(1..=8).contains(&facts.len())
        || facts
            .iter()
            .any(|s| s.is_empty() || s.len() > 640 || s.chars().any(char::is_control))
        || !(1..=7).contains(&allowed.len())
        || !allowed.contains(&WorkAction::Stop)
        || allowed
            .iter()
            .enumerate()
            .any(|(i, a)| allowed[..i].contains(a))
    {
        return Err(Error::Invalid);
    }
    let words: Vec<_> = allowed
        .iter()
        .map(|a| format!("\"{}\"", name(*a)))
        .collect();
    Ok(format!("root ::= {}", words.join(" | ")))
}

const GUIDE: &str = "你是本机工具规划员。只选择现在最需要的一个动作。根据用户目标和已完成步骤的真实反馈判断。去重=按内容去掉重复副本；统计=统计文本字数；预览=生成报告预览；保存=申请保存已预览的报告；结束=目标已完成、无法继续或用户要求停止。只做目标要求的操作，按要求的顺序执行，不重复已经完成的步骤。只输出一个可选动作的名称。";

pub(super) struct Selector {
    key: String,
    stop: Arc<AtomicBool>,
    join: Option<thread::JoinHandle<Result<WorkAction>>>,
}

impl Drop for Selector {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Chief {
    pub(super) fn choosing(&self) -> bool {
        self.selector
            .as_ref()
            .and_then(|w| w.join.as_ref())
            .is_some_and(|j| !j.is_finished())
    }

    pub fn choose(
        &mut self,
        key: String,
        goal: String,
        facts: Vec<String>,
        allowed: Vec<WorkAction>,
    ) -> Result<Value> {
        if key.len() != 32 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::Invalid);
        }
        let grammar = choices(&goal, &facts, &allowed)?;
        if self.worker.is_some()
            || self.choosing()
            || self.extracting()
            || self.selector.as_ref().is_some_and(|s| s.key == key)
        {
            return Err(Error::Stale);
        }
        let base = self.packs.active().ok_or(Error::Denied)?;
        let pin = self.packs.guard();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let payload = json!({
            "用户目标": goal,
            "工具反馈（按时间顺序）": facts,
            "当前可选动作": allowed.iter().copied().map(name).collect::<Vec<_>>()
        });
        // Only trusted instructions for the currently offered actions. Neither
        // the plugin's localized description nor its guide enters the prompt.
        let mut guide = GUIDE.to_owned();
        if allowed.contains(&WorkAction::Outline) {
            guide.push_str("清单=统计 Markdown 标题、待办和已完成项。用户要统计清单时优先选清单。");
        }
        if allowed.contains(&WorkAction::Repair) {
            guide.push_str("修复=仅排除空白和非文本后重新预览一次。用户要求修复缺口才选修复。");
        }
        let join = thread::Builder::new()
            .spawn(move || {
                let _verified = pin(&base, &flag)?;
                let word = generate_local(&base, &flag, HIGH, &guide, payload, 24, Some(grammar))?;
                allowed
                    .into_iter()
                    .find(|a| name(*a) == word)
                    .ok_or(Error::Invalid)
            })
            .map_err(|_| Error::Storage("selector".into()))?;
        self.selector = Some(Selector {
            key,
            stop,
            join: Some(join),
        });
        Ok(json!({"pending":true}))
    }

    pub fn poll_choice(&mut self, key: &str, cancel: bool) -> Result<Value> {
        let task = self
            .selector
            .as_ref()
            .filter(|s| s.key == key)
            .ok_or(Error::Stale)?;
        if cancel {
            task.stop.store(true, Ordering::Release);
        }
        if self.choosing() {
            return Ok(json!({"pending":true}));
        }
        let mut task = self.selector.take().ok_or(Error::Stale)?;
        if task.stop.load(Ordering::Acquire) {
            return Ok(json!({"cancelled":true}));
        }
        let action = task
            .join
            .take()
            .ok_or(Error::Stale)?
            .join()
            .map_err(|_| Error::Invalid)??;
        Ok(json!({"action":action}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use WorkAction::*;

    #[test]
    fn only_offered_words_enter_grammar() {
        let facts = vec!["已确认检查统计".to_string()];
        assert_eq!(
            choices("保存", &facts, &[Dedupe, Stop]).unwrap(),
            "root ::= \"去重\" | \"结束\""
        );
        assert!(choices("去重", &facts, &[Dedupe]).is_err());
        assert!(choices("go", &facts, &[Save, Save, Stop]).is_err());
        assert!(choices("go\nsave", &facts, &[Stop]).is_err());
        assert!(choices("go", &[], &[Stop]).is_err());
        assert_eq!(
            choices("清单", &facts, &[Outline, Repair, Stop]).unwrap(),
            "root ::= \"清单\" | \"修复\" | \"结束\""
        );
        assert!(choices("go", &vec![String::from("1"); 9], &[Stop]).is_err());
        assert!(choices("go", &[String::from("x").repeat(641)], &[Stop]).is_err());
        assert!(serde_json::from_value::<WorkAction>(json!("run_code")).is_err());
        assert!(serde_json::from_value::<workspace::Command>(json!({
            "op":"work_step_poll", "key":"k", "cancel":false, "action":"save"
        }))
        .is_err());
    }
}
