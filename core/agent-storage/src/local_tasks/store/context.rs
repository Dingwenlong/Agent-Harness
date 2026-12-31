//! Resolution is local and read-only. No caller supplies knowledge, grants or
//! execution facts in a preview. A task pins the resolved revision for every step.
use super::*;
use agent_proto::local_tasks::{INSPECT, POSTER, SKILL};
use serde::{Deserialize, Serialize};
pub(super) mod knowledge;
mod run;
pub(super) use run::execute;

const MISSING: &str = "ERR_EXECUTOR_UNAVAILABLE";
const RULE: &str = "ERR_PROJECT_RULE";
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Profile {
    pub(super) skill: bool,
    pub(super) inspector: bool,
    #[serde(default)]
    pub(super) poster: bool,
    pub(super) model: String,
    pub(super) required: String,
    pub(super) no_model: bool,
    #[serde(default)]
    pub(super) cases: Vec<Value>,
}

pub fn valid_cases(cases: &[Value]) -> bool {
    let scalar = |v: &Value| {
        v.is_boolean()
            || v.is_null()
            || v.as_i64().is_some_and(|n| i32::try_from(n).is_ok())
            || v.as_str()
                .is_some_and(|s| s.len() <= 64 && !s.chars().any(char::is_control))
    };
    cases.len() <= 4
        && cases.iter().all(|c| {
            c.as_object()
                .is_some_and(|o| o.len() == 4 && o.contains_key("expected"))
                && c["symbol"].as_str().is_some_and(|s| {
                    !s.is_empty()
                        && s.len() <= 64
                        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                })
                && c["args"]
                    .as_array()
                    .is_some_and(|a| a.len() <= 6 && a.iter().all(&scalar))
                && scalar(&c["expected"])
                && c["keep"].is_boolean()
        })
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    action: String,
    space: String,
    revision: Option<i64>,
    settings: Option<Profile>,
    bytes: Option<i64>,
}
pub(super) fn profile(db: &Connection, owner: &str, space: &str) -> Result<(i64, Profile)> {
    let (revision, raw): (i64, Option<String>) = db
        .query_row(
            "SELECT coalesce(p.revision,1),p.policy FROM local_spaces s LEFT JOIN task_profiles p
         ON p.owner_id=s.owner_id AND p.space_id=s.space_id WHERE s.owner_id=? AND s.space_id=?
         ORDER BY p.revision DESC LIMIT 1",
            params![owner, space],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(db_error)?
        .ok_or(DENIED)?;
    let settings = match raw {
        Some(s) => serde_json::from_str(&s).map_err(|_| DENIED)?,
        None => Profile {
            model: "off".into(),
            ..Default::default()
        },
    };
    Ok((revision, settings))
}
impl Store {
    /// Bind the directory to an existing, visible project without loading
    /// task goals, messages, board selections or the user's model policy.
    pub fn directory_scope(&self, space: &str) -> Result<Value> {
        let db = self.db.unchecked_transaction().map_err(db_error)?;
        transition::authorize(&db, &self.owner, space)?;
        let (enabled, generation) = transition::gate(&db, &self.owner, space)?;
        let (revision, _) = profile(&db, &self.owner, space)?;
        let (name, sid): (String, String) = db
            .query_row(
                "SELECT name,session_id FROM local_spaces WHERE owner_id=? AND space_id=?",
                [&self.owner, space],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(db_error)?;
        Ok(
            json!({"space":space,"home":home(&db,&self.owner)?==space,"name":name,"session":sid,"enabled":enabled,
            "generation":generation,"revision":revision}),
        )
    }

    pub fn context(&mut self, input: Value) -> Result<Value> {
        let Request {
            action,
            space,
            revision,
            settings,
            bytes,
        } = serde_json::from_value(input).map_err(|_| INVALID)?;
        let owner = &self.owner;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let (current, policy) = profile(&tx, owner, &space)?;
        if (action == "capacity") != bytes.is_some() {
            return Err(INVALID);
        }
        let (version, settings) = match (action.as_str(), revision, settings) {
            ("capacity", Some(r), None) => {
                knowledge::resize(&tx, owner, &space, r, bytes.ok_or(INVALID)?)?;
                (current, policy)
            }
            ("get", None, None) => (current, policy),
            ("set", Some(r), Some(next)) => {
                if r != current {
                    return Err(STALE);
                }
                if !valid_cases(&next.cases)
                    || next.required.chars().count() > 120
                    || next.required.chars().any(char::is_control)
                    || next.required.trim() != next.required
                    || next.model != "off"
                {
                    return Err(INVALID);
                }
                let version = r.checked_add(1).ok_or(INVALID)?;
                if next.no_model || !next.required.is_empty() {
                    history::revoke_project(&tx, owner, &space)?;
                }
                tx.execute(
                    "INSERT INTO task_profiles VALUES(?,?,?,?)",
                    params![owner, space, version, json!(&next).to_string()],
                )
                .map_err(db_error)?;
                event(
                    &tx,
                    owner,
                    &space,
                    None,
                    &format!("context.changed.{version}"),
                    json!({"revision":version, "previous":current,
                        "grants":{"inspector":next.inspector,"skill":next.skill,"poster":next.poster},
                        "no_model":next.no_model}),
                )?;
                (version, next)
            }
            _ => return Err(INVALID),
        };
        let mut result = json!({"space":space,"revision":version,"settings":settings,"skill":SKILL,"inspector":INSPECT});
        if bots::learning::enabled(&tx)? {
            let (revision, bytes) = knowledge::capacity(&tx, owner, &space)?;
            result["knowledgeCapacity"] = json!({"revision":revision,"bytes":bytes});
        }
        let commit = || {
            if action == "capacity" && !bots::learning::enabled(&tx)? {
                return Err(DENIED);
            }
            tx.commit().map_err(db_error)
        };
        match (&self.authority, action.as_str()) {
            (Some(caller), "capacity") => caller.commit_if_current(commit)?,
            _ => commit()?,
        }
        Ok(result)
    }
}
pub(super) fn plan_revision(db: &Connection, owner: &str, space: &str) -> Result<i64> {
    Ok(profile(db, owner, space)?.0)
}
pub(super) fn check_plan(db: &Connection, owner: &str, d: &Draft) -> Result<()> {
    let (_, p) = profile(db, owner, &d.space)?;
    // An older personal plan cannot silently adopt new obligations.
    if p.no_model || !p.required.is_empty() {
        return Err(RULE);
    }
    Ok(())
}

fn unit(mode: &str, step: &str, depends: Option<usize>, calls: i64, rule: &str) -> Value {
    json!({"mode":mode,"unit":step,"dependency":depends,"maxCalls":calls,"criterion":rule,
        "returns":["candidateHash","evidence","verified"]})
}
fn package(executors: Executors, d: &Draft) -> Result<Option<&'static str>> {
    match d.executor.as_deref() {
        Some(id @ ("poster" | "inspect")) => (executors.package)(id).map(Some),
        _ => Ok(None),
    }
}
pub(super) fn challenge(
    executors: Executors,
    d: &Draft,
    base: String,
    turn: Option<Value>,
) -> Result<String> {
    let base = match turn {
        Some(context) => digest(&("local_turn_v1", base, context)),
        None => base,
    };
    match package(executors, d)? {
        Some(hash) => Ok(digest(&("project_plugin_v1", base, hash))),
        None => Ok(base),
    }
}
fn requires_checks(goal: &str) -> bool {
    [
        "验证",
        "补测",
        "兼容",
        "用例",
        "复验",
        "修复",
        "留空",
        "可选",
        "非必填",
        "不必填",
        "允许为空",
        "可为空",
        "可省略",
        "不传",
        "未传",
        "缺省",
        "省略参数",
        "无需传",
    ]
    .iter()
    .any(|term| goal.contains(term))
}

// Resolve the executor before computing either side of the preview digest.
// This cannot change the authorized picker purpose or expand file access.
pub fn route(mut draft: Draft) -> Draft {
    if draft.action == "patch"
        && draft.executor.as_deref().unwrap_or("tool") == "tool"
        && requires_checks(&draft.goal)
    {
        draft.executor = Some("checked_patch".into());
    }
    draft
}

fn build(executors: Executors, d: &Draft, p: &Profile, revision: i64) -> Result<Value> {
    if d.policy.unwrap_or(1) != revision {
        return Err(STALE);
    }
    if d.delivery.as_deref().is_some_and(|t| t != "message") {
        return Err(INVALID);
    }
    let code = matches!(d.action.as_str(), "review" | "patch");
    let mode = if code { "coding" } else { "work" };
    if d.mode != mode {
        return Err(INVALID);
    }
    let executor = d.executor.as_deref().unwrap_or("tool");
    // A goal revision can add obligations without changing the action.
    // Require a new preview rather than silently running the less capable route.
    let wants = |terms: &[&str]| terms.iter().any(|term| d.goal.contains(term));
    if (d.action == "patch" && requires_checks(&d.goal) && executor != "checked_patch")
        || (d.action == "review" && wants(&["修复", "重构", "补充测试"]) && executor != "repair")
    {
        return Err("ERR_VERIFICATION_REQUIRED");
    }
    if d.action == "report"
        && ((wants(&["查重", "重复分组", "资料检查", "检查重复"]) && executor != "inspect")
            || (wants(&["摘要技能", "逐份摘要"]) && executor != "skill"))
    {
        return Err(MISSING);
    }
    let units = match (executor, d.action.as_str()) {
        ("tool", "report" | "checklist" | "patch" | "review") => {
            vec![unit(mode, &d.action, None, 0, &criterion(d)?)]
        }
        ("inspect", "report") if p.inspector => vec![unit(
            "work",
            INSPECT,
            None,
            0,
            "仅核对所选版本的元数据、大小和重复分组",
        )],
        ("poster", "report" | "checklist") if p.poster => {
            vec![unit("work", POSTER, None, 0, &criterion(d)?)]
        }
        ("skill", "report") if p.skill => vec![unit(
            "work",
            SKILL,
            None,
            0,
            "逐条列示来源、证据及缺口，保留原始序号",
        )],
        ("checked_patch", "patch") => {
            verify_scope(d, p)?;
            vec![
                unit("coding", "diff", None, 0, "生成两版的实际差异"),
                unit(
                    "coding",
                    "verify",
                    Some(1),
                    0,
                    "隔离编译并运行兼容与新行为用例",
                ),
                unit("work", "explain", Some(2), 0, "仅引用核验成功的版本及差异"),
            ]
        }
        _ => return Err(MISSING),
    };
    Ok(
        json!({"mode":mode,"revision":revision,"executor":executor,"packageHash":package(executors, d)?,
        "model":"off","required":p.required,
        "cases":if executor=="checked_patch"{p.cases.clone()}else{vec![]},
        "privacy":"local_only","billing":"device","network":false,"units":units,
        "maxModelCalls":0,"delivery":d.delivery.as_deref().unwrap_or("file"),
        "skill":p.skill.then_some(SKILL),"inspector":p.inspector.then_some(INSPECT),"poster":p.poster.then_some(POSTER)}),
    )
}
fn verify_scope(d: &Draft, p: &Profile) -> Result<()> {
    let file = d.sources.first().ok_or(INVALID)?;
    if let Some(second) = d.sources.get(1) {
        if Path::new(&file.name).extension() != Path::new(&second.name).extension() {
            return Err("ERR_VERIFICATION_REQUIRED");
        }
    }
    if !(file.name.ends_with(".js") || file.name.ends_with(".ts"))
        || p.cases.is_empty()
        || !valid_cases(&p.cases)
    {
        return Err("ERR_VERIFICATION_REQUIRED");
    }
    let optional = ["留空", "可选", "省略", "非必填", "不传"]
        .iter()
        .any(|s| d.goal.contains(s));
    if optional
        || ["兼容", "保留", "旧版", "旧接口"]
            .iter()
            .any(|s| d.goal.contains(s))
    {
        if !p.cases.iter().any(|c| {
            c["keep"] == false
                && p.cases.iter().any(|base| {
                    base["keep"] == true
                        && base["symbol"] == c["symbol"]
                        && base["args"] != c["args"]
                        && (!optional
                            || base["args"].as_array().is_some_and(|a| {
                                a.is_empty() || a.iter().any(|v| v.is_null() || v == "")
                            }))
                })
        }) {
            return Err("ERR_VERIFICATION_REQUIRED");
        }
    }
    Ok(())
}
// Freeze the authorized projection, never the full conversation or an executable skill.
// A revoked or superseded choice changes the confirmation and execution hashes.
pub(super) fn turn(db: &Connection, owner: &str, d: &Draft) -> Result<Option<Value>> {
    if d.generation.is_none() {
        return Ok(None);
    }
    // Standalone previews and submit prechecks have already prefetched the
    // directory. Verify both inferred evidence and selection in one snapshot.
    let _snapshot = db
        .is_autocommit()
        .then(|| db.unchecked_transaction().map_err(db_error))
        .transpose()?;
    let (local, learning) = memory::local_turn(
        db,
        owner,
        &d.space,
        &d.session,
        d.action == "checklist" && d.executor.as_deref().unwrap_or("tool") == "tool",
    )?;
    let skill = learn::loaded(db, owner, &d.space, &d.session)?.map(
        |v| json!({"name":v["name"],"version":v["version"],"digest":v["digest"],"slug":v["slug"]}),
    );
    if local.is_empty() && skill.is_none() {
        Ok(None)
    } else {
        let mut turn = json!({"preferences":local,"skill":skill});
        if let Some(key) = learning {
            turn["learning"] = json!(key);
        }
        Ok(Some(turn))
    }
}
pub(super) fn resolve(
    executors: Executors,
    db: &Connection,
    owner: &str,
    d: &Draft,
) -> Result<Value> {
    let mut route = base_route(executors, db, owner, d)?;
    if let Some(context) = turn(db, owner, d)? {
        route["turn"] = context;
    }
    Ok(route)
}

// Member assignments receive only their explicitly approved methods.
// Never collect the ordinary session's notes, preferences or loaded skill.
pub(super) fn base_route(
    executors: Executors,
    db: &Connection,
    owner: &str,
    d: &Draft,
) -> Result<Value> {
    let (revision, policy) = profile(db, owner, &d.space)?;
    // The preview.8 compatibility path has no step journal. It can run
    // only the original deterministic tools with the initial profile.
    if d.generation.is_none()
        && (revision != 1 || d.executor.is_some() || d.delivery.is_some() || !d.bindings.is_empty())
    {
        return Err(DENIED);
    }
    let mut route = build(executors, d, &policy, revision)?;
    if !d.knowledge.is_empty() {
        if d.generation.is_none()
            || d.mode != "work"
            || !matches!(
                d.executor.as_deref().unwrap_or("tool"),
                "tool" | "skill" | "write"
            )
        {
            return Err(DENIED);
        }
        if knowledge::tagged(d) {
            knowledge::select(db, owner, d, &mut route, None)?;
            return Ok(route);
        }
        if d.knowledge.iter().any(|s| !crate::local_tasks::hex(s, 64)) {
            return Err(DENIED);
        }
        let (source, _) = transition::studio(db)?;
        let citations = crate::studio::library::citations(&source, &d.space, &d.knowledge)
            .map_err(|_| STALE)?;
        if bots::learning::installed(db)? {
            let (rev, bytes) = knowledge::capacity(db, owner, &d.space)?;
            if rev > 1 && citations.to_string().len() as i64 > bytes {
                return Err("ERR_REQUIRED_CONTEXT_UNAVAILABLE");
            }
        }
        route["knowledge"] = citations;
    }
    Ok(route)
}

fn execution_route(executors: Executors, db: &Connection, owner: &str, d: &Draft) -> Result<Value> {
    if bots::assignment::reserved(db, owner, &d.space, &d.id)? {
        base_route(executors, db, owner, d)
    } else {
        resolve(executors, db, owner, d)
    }
}

pub(super) fn freeze(
    executors: Executors,
    db: &Connection,
    owner: &str,
    d: &Draft,
    execution: &str,
) -> Result<()> {
    let (_, settings) = profile(db, owner, &d.space)?;
    let mut route = execution_route(executors, db, owner, d)?;
    knowledge::constrain_revision(db, owner, d, &mut route)?;
    let mut rules = json!(settings);
    if checklist::original(db, owner, d, execution)? {
        rules["r1_context_digest"] = json!(checklist::dependencies(executors, db, owner, d)?);
    }
    db.execute(
        "INSERT INTO execution_routes VALUES(?,?,?,?)",
        params![
            execution,
            rules.to_string(),
            route.to_string(),
            digest(&(d, &route))
        ],
    )
    .map_err(db_error)?;
    for (i, u) in route["units"].as_array().ok_or(INVALID)?.iter().enumerate() {
        db.execute(
            "INSERT INTO task_units(execution_id,ordinal,mode,unit,dependency,max_calls,state)
            VALUES(?,?,?,?,?,?,'queued')",
            params![
                execution,
                i + 1,
                u["mode"].as_str(),
                u["unit"].as_str(),
                u["dependency"].as_i64(),
                u["maxCalls"].as_i64()
            ],
        )
        .map_err(db_error)?;
    }
    Ok(())
}

pub(super) fn pinned(
    executors: Executors,
    db: &Connection,
    owner: &str,
    d: &Draft,
    execution: &str,
) -> Result<Value> {
    // Check the independent origin first. A filtered turn or invalid source
    // must not be reduced to a generic mismatched desktop route.
    if checklist::original(db, owner, d, execution)? {
        checklist::revalidate(executors, db, owner, d, execution)?;
    }
    if knowledge::tagged(d) {
        return knowledge::pinned(executors, db, owner, d, execution);
    }
    let route = execution_route(executors, db, owner, d)?;
    let stored = db
        .query_row(
            "SELECT fingerprint FROM execution_routes WHERE execution_id=?",
            [execution],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(db_error)?;
    if stored.as_deref() != Some(&digest(&(d, &route))) {
        return Err(STALE);
    }
    Ok(route)
}

pub(super) fn show(db: &Connection, row: &mut Value, execution: &str) -> Result<()> {
    let mut q=db.prepare("SELECT route, json_object('step',ordinal,'state',state,'used',used,'inputHash',input_hash,'outputHash',output_hash,'evidence',evidence)
        FROM execution_routes JOIN task_units USING(execution_id) WHERE execution_id=? ORDER BY ordinal").map_err(db_error)?;
    let mut items = q.query([execution]).map_err(db_error)?;
    let mut states = vec![];
    while let Some(item) = items.next().map_err(db_error)? {
        row["routing"] = record::parse(&item.get::<_, String>(0).map_err(db_error)?)?;
        states.push(record::parse(&item.get::<_, String>(1).map_err(db_error)?)?);
    }
    if !states.is_empty() {
        row["units"] = json!(states)
    }
    Ok(())
}

// A returned candidate alone cannot complete an execution. Reconcile all
// frozen units, their input chain and charges in the delivery transaction.
pub(super) fn verify_units(
    db: &Connection,
    d: &Draft,
    key: &str,
    route: &Value,
    out: &crate::local_tasks::Output,
) -> Result<()> {
    let units = route["units"].as_array().ok_or(DENIED)?;
    let mut previous = digest(d);
    let mut q = db
        .prepare(
            "SELECT mode,unit,dependency,used,input_hash,output_hash,evidence FROM task_units
        WHERE execution_id=? AND state='completed' AND used=max_calls AND evidence IS NOT NULL
        ORDER BY ordinal",
        )
        .map_err(db_error)?;
    let mut rows = q.query([key]).map_err(db_error)?;
    for (index, u) in units.iter().enumerate() {
        let row = rows.next().map_err(db_error)?.ok_or(DENIED)?;
        if row.get::<_, String>(0).map_err(db_error)? != u["mode"]
            || row.get::<_, String>(1).map_err(db_error)? != u["unit"]
            || row.get::<_, Option<i64>>(2).map_err(db_error)? != u["dependency"].as_i64()
            || Some(row.get::<_, i64>(3).map_err(db_error)?) != u["maxCalls"].as_i64()
            || row.get::<_, String>(4).map_err(db_error)? != previous
        {
            return Err(DENIED);
        }
        previous = row.get(5).map_err(db_error)?;
        if previous.len() != 64 {
            return Err(DENIED);
        }
        if index + 1 == units.len() {
            let mut hash = sha256(out.output.as_bytes());
            if d.action == "checklist" {
                if let Some(receipt) = bots::method_receipts::completion(db, key, &hash)? {
                    hash = receipt.hash();
                }
            }
            if previous != hash || row.get::<_, String>(6).map_err(db_error)? != out.evidence {
                return Err(DENIED);
            }
        }
    }
    if units.is_empty() || rows.next().map_err(db_error)?.is_some() {
        return Err(DENIED);
    }
    Ok(())
}
