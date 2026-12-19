use crate::chief::{Chief, TaskKind};
use agent_kernel::studio::{
    modes::produce_mode,
    plugins::{catalog, dispatch},
    samples,
};
use agent_proto::workspace::Command;
use agent_proto::{Error, Result};
use agent_storage::studio::Studio;
use serde_json::json;
use std::io::{self, BufRead, Write};
use std::path::Path;

// This is a protocol boundary, independent of the Electron UI and its IPC
// checks. Keep the list exhaustive so a new Studio command needs a decision.
// Already submitted work can still be inspected, stopped and reviewed.
fn legacy_submission(cmd: &Command) -> bool {
    use Command::*;
    match cmd {
        Run { .. }
        | ModePreview { .. }
        | ModeSubmit { .. }
        | InspectSelection { .. }
        | PosterSelection { .. }
        | ChiefStart { .. }
        | CodeStart { .. }
        | ProjectStart { .. }
        | WorkStepStart { .. }
        | WorkInspectGroups { .. } => true,
        State
        | ProjectCapabilities
        | WorkStepPoll { .. }
        | KnowledgeExtract { .. }
        | KnowledgePoll { .. }
        | ChiefProgress { .. }
        | ChiefHold { .. }
        | ChiefCancel { .. }
        | ModeDecide { .. }
        | Decide { .. }
        | ModeDefault { .. }
        | PortableList { .. }
        | PortableRead { .. }
        | PortableSave { .. }
        | PortableUse { .. }
        | PortableSwitch { .. }
        | App { .. }
        | PluginConfigure { .. }
        | ToolSearch { .. }
        | ToolDescribe { .. }
        | ModelSelect { .. }
        | Search { .. }
        | Read { .. }
        | ReadOriginal { .. }
        | ImportDocument { .. }
        | Board { .. }
        | Save { .. }
        | Rename { .. }
        | Note { .. }
        | Propose { .. }
        | LibraryList { .. }
        | LibraryPropose { .. }
        | LibraryReview { .. }
        | ReviewAtom { .. }
        | IndexImport { .. }
        | Import { .. }
        | Favorite { .. } => false,
    }
}

/// Only the launching main process owns the pipes. No ports, browser tokens or shell.
pub fn serve(path: &Path) -> Result<()> {
    let mut db = Studio::open(path, samples())?;
    db.recover_chief()?;
    let mut chief = Chief::new(path, db.model_source()?)?;
    // Missing or unsupported optional resources must not lock the user out of local history.
    let registry = catalog().ok();
    let mut stdout = io::stdout().lock();
    let mut input = io::stdin().lock();
    loop {
        let mut line = Vec::new();
        use std::io::Read;
        if input
            .by_ref()
            .take(12 * 1024 * 1024)
            .read_until(b'\n', &mut line)
            .map_err(|_| Error::Invalid)?
            == 0
        {
            break;
        }
        if line.last() != Some(&b'\n') {
            return Err(Error::Invalid);
        }
        let mut mode_request = false;
        let mut code_request = false;
        let mut project_request = false;
        let mut index_request = false;
        let mut knowledge_request = false;
        let reply = match serde_json::from_slice(&line)
            .map_err(|_| Error::Invalid)
            .and_then(|cmd| {
                if legacy_submission(&cmd) {
                    return Err(Error::Storage("task-entry-closed".into()));
                }
                // Studio has no authoritative core task binding. Do not infer
                // one from a canvas, reap work, or probe providers for this query.
                if matches!(cmd, Command::ProjectCapabilities) {
                    return Ok(json!({"capabilities": [], "blocker": "ERR_SANDBOX_UNAVAILABLE"}));
                }
                chief.reap(&mut db)?;
                if matches!(
                    cmd,
                    Command::LibraryList { .. }
                        | Command::LibraryPropose { .. }
                        | Command::LibraryReview { .. }
                ) {
                    return db.library(cmd);
                }
                index_request = matches!(&cmd, Command::IndexImport { .. });
                if matches!(
                    cmd,
                    Command::PortableList { .. }
                        | Command::PortableRead { .. }
                        | Command::PortableUse { .. }
                        | Command::PortableSave { .. }
                        | Command::PortableSwitch { .. }
                ) {
                    return db.portable(cmd);
                }
                let request = match cmd {
                    Command::WorkStepStart {
                        key,
                        goal,
                        facts,
                        allowed,
                    } => {
                        return chief.choose(key, goal, facts, allowed);
                    }
                    Command::WorkStepPoll { key, cancel } => {
                        return chief.poll_choice(&key, cancel);
                    }
                    Command::KnowledgeExtract { key, text } => {
                        knowledge_request = true;
                        return chief.extract_knowledge(key, text);
                    }
                    Command::KnowledgePoll { key, cancel } => {
                        knowledge_request = true;
                        return chief.poll_knowledge(&key, cancel);
                    }
                    Command::ChiefProgress { key, known } => {
                        let mut delta = db.chief_delta(&key, known.as_deref())?;
                        if delta["run"]["state"] == "failed" {
                            delta["modelsReady"] = json!(chief.available());
                            delta["modelPack"] = chief.model_status();
                        }
                        return Ok(delta);
                    }
                    Command::ToolSearch {
                        board,
                        task_mode,
                        query,
                    } => {
                        return match registry {
                            Some(r) => r.search(&db, board, task_mode, &query),
                            None => Ok(json!([])),
                        }
                    }
                    Command::ToolDescribe { binding } => {
                        return registry.ok_or(Error::Denied)?.describe(&db, &binding)
                    }
                    Command::WorkInspectGroups { binding, inputs } => {
                        return registry
                            .ok_or(Error::Denied)?
                            .inspect_groups(&mut db, &binding, &inputs);
                    }
                    Command::ModelSelect { source } => {
                        chief.model_select(&mut db, source)?;
                        Command::State
                    }
                    Command::ChiefStart { task } => {
                        chief.start(&mut db, task, TaskKind::Writing)?;
                        Command::State
                    }
                    Command::CodeStart { task } => {
                        code_request = true;
                        chief.start(&mut db, task, TaskKind::Line)?;
                        Command::State
                    }
                    Command::ProjectStart { task, targets } => {
                        code_request = true;
                        project_request = true;
                        chief.start(&mut db, task, TaskKind::Project(targets))?;
                        Command::State
                    }
                    Command::ChiefHold { key, paused } => {
                        chief.hold(&key, paused)?;
                        Command::State
                    }
                    Command::ChiefCancel { key } => {
                        chief.cancel(&mut db, &key)?;
                        Command::State
                    }
                    other => other,
                };
                let mut value = match request {
                    Command::ModeDefault { .. }
                    | Command::ModePreview { .. }
                    | Command::ModeSubmit { .. }
                    | Command::ModeDecide { .. } => {
                        mode_request = true;
                        db.apply_mode(request, produce_mode)?
                    }
                    _ => dispatch(&mut db, request, registry)?,
                };
                if value.get("runs").is_some() {
                    value["modelsReady"] = json!(chief.available());
                    value["modelPack"] = chief.model_status();
                    value["plugins"] = if let Some(r) = registry {
                        r.registry(&db)?
                    } else {
                        value["inspect"] = json!(false);
                        json!({"items":[], "revision":"empty"})
                    };
                }
                Ok(value)
            }) {
            Ok(data) => json!({"ok":data}),
            Err(error) => json!({"error":match error {
                Error::Storage(ref code) if code=="task-entry-closed"=>"请从「新建任务」提交。旧画布保留历史记录和验收。",
                Error::Storage(ref code) if code=="model-pack"=>"模型包不完整、包含额外组件或摘要不符。原配置保持不变。",
                Error::Storage(ref code) if code=="knowledge-model"=>"本机模型未启用或不可用。请在设置中导入并启用本机模型包。",
                Error::Storage(ref code) if code=="knowledge-timeout"=>"本机提炼超时，请缩小文档范围后重试。",
                Error::Budget if knowledge_request=>"资料超出本次提炼上限，请拆分后重试。此文件未保存任何候选。",
                Error::Stale if knowledge_request=>"本机模型正在处理其他任务，或提炼请求已失效。",
                Error::Invalid if knowledge_request=>"请检查资料是否含可解析的文字，或缩小范围后重新提炼。",
                _ if knowledge_request=>"本机模型未能完成提炼，请检查模型包并重试。",
                Error::Storage(ref code) if code=="library-conflict"=>"该名称已有候选，先核对已有版本或修改名称。",
                Error::Storage(ref code) if code=="portable-conflict"=>"同名同版本的内容已不同。请核对来源并使用新版本号。",
                Error::Storage(ref code) if code=="portable-capacity"=>"个人技能库已达 64 个版本上限。",
                Error::Invalid if index_request => "未导入任何文件。请核对相对路径、源码格式和画布容量，单份上限 128 KiB、5000 行。",
                Error::Invalid if project_request => "请选择 1–4 份路径不同的源码，每份最多 128 KiB、5000 行。修改范围合计最多 12 行，每个范围至少有一行非空。",
                Error::Budget if project_request => "选定行、参考片段和知识合计超过 6,000 字节，请缩小范围或减少参考资料。",
                Error::Invalid if code_request => "请选择一个文件名安全、无冲突标记的非空源码快照，最多 2048 字节、80 行。",
                Error::Denied if code_request => "请核对选中的源码、知识版本和本机模型，任务产物不能用作源码。",
                Error::Stale if code_request => "已有模型任务在运行，或选区版本发生变化，请刷新后重试。",
                Error::Budget if mode_request => "文件超过 10 万行，请缩小比较范围。",
                Error::Denied if mode_request => "请核对画布选区、知识与前置验收。已有成果请从「引用前置成果」选择。",
                Error::Invalid if mode_request => "请检查选区、标题和文件名。补丁需要两个内容不同的文本版本。",
                Error::Stale if mode_request => "任务、输入或画布已变化，请重新预览。",
                Error::Stale=>"版本已变化或前置任务尚未通过，请刷新后重试。",
                Error::Denied=>"请检查知识版本、关联约束或小应用权限。",
                Error::NeedsReview=>"同一画布已有同名知识或候选。请先审阅候选，或从已有知识新建修订。",
                Error::Budget=>"参考资料超过 6000 字节，请精简选区或改用知识原子。",
                Error::Storage(_)=>"无法保存或读取资料，请检查可用空间及版本。",
                _=>"请检查文件格式、大小、选区或标题。"
            }}),
        };
        writeln!(stdout, "{reply}").map_err(|_| Error::Invalid)?;
        stdout.flush().map_err(|_| Error::Invalid)?;
    }
    Ok(())
}
