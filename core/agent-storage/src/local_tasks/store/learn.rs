//! Session-bound review and retrieval of local, script-free workflow snapshots.
use super::*;
pub(super) const DDL: &str = "
CREATE TABLE learned_selection (
 owner_id TEXT NOT NULL, space_id TEXT NOT NULL, session_id TEXT NOT NULL,
 slug TEXT NOT NULL, version INTEGER NOT NULL, package_hash TEXT NOT NULL,
 PRIMARY KEY(owner_id,space_id,session_id),
 FOREIGN KEY(owner_id,space_id,session_id) REFERENCES sessions(owner_id,space_id,session_id),
 FOREIGN KEY(owner_id,space_id,slug,version) REFERENCES skills(owner_id,space_id,slug,version)
) STRICT;";

use agent_proto::local_tasks::hex;
use serde::Deserialize;
mod ancestry;
mod package;
mod publish;
#[cfg(test)]
pub(super) mod tests;
mod trace;

#[derive(Clone, Copy)]
struct Context<'a> {
    owner: &'a str,
    space: &'a str,
    sid: &'a str,
}
impl Context<'_> {
    fn authorize(self, db: &Connection) -> Result<()> {
        cloud::target(db, self.owner, Some(self.space), Some(self.sid))?;
        transition::enabled(db, self.owner, self.space)
    }
    fn policy(self, db: &Connection) -> Result<String> {
        Ok(digest(&(
            context::profile(db, self.owner, self.space)?.0,
            transition::gate(db, self.owner, self.space)?.1,
        )))
    }
}

// Only typed, non-executable quality checks can extend a frozen procedure.
#[derive(Clone, Copy, Eq, PartialEq, serde::Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Check {
    Scope,
    Units,
    Order,
    Duplicates,
    Coverage,
    Evidence,
    Version,
}
impl Check {
    fn instruction(self) -> &'static str {
        match self {
            Self::Scope => "列出适用范围和例外，缺少条件时先澄清。",
            Self::Units => "统一单位和统计口径，核对分母、正负号与舍入规则。",
            Self::Order => "核对执行顺序，先验证依赖再进入下一步。",
            Self::Duplicates => "标记重复项并保留每个出处，防止重复计入。",
            Self::Coverage => "按要求逐项检查覆盖情况，单列遗漏和待补项。",
            Self::Evidence => "为关键结论标注依据，区分事实和推测。",
            Self::Version => "核对来源版本和更新时间，指出不一致的版本。",
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
enum Action {
    Draft {
        task: String,
        name: Option<String>,
        #[serde(default)]
        checks: Vec<Check>,
    },
    Approve {
        slug: String,
        version: i64,
        digest: String,
    },
    Cancel {
        slug: String,
        version: i64,
        digest: String,
    },
    Search {
        query: String,
    },
    Method {
        slug: String,
        version: i64,
        digest: String,
    },
    Load {
        slug: String,
        version: i64,
        digest: String,
    },
    Unload {},
}

#[derive(serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    slug: String,
    version: i64,
    name: String,
    body: String,
    package_hash: String,
    previous_active_version: Option<i64>,
    task: String,
    session: String,
    policy: String,
    // Omit empty checks so existing snapshot hashes and approvals remain valid.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    checks: Vec<Check>,
}
fn portable_method(trace: &trace::Trace, checks: &[Check]) -> String {
    let mut body = String::new();
    for (i, step) in trace.steps.iter().enumerate() {
        body.push_str(&format!("{}. {step}\n", i + 1));
    }
    if !checks.is_empty() {
        body.push_str("\n额外核对项\n");
        for check in checks {
            body.push_str(&format!("- {}\n", check.instruction()));
        }
        body.push('\n');
    }
    body.push_str("交付前核对原始要求、证据与缺口，提交用户验收。\n");
    body
}

impl Snapshot {
    fn preview(&self, full: bool) -> Value {
        let mut result = json!({"slug":self.slug,"version":self.version,"name":self.name,"digest":self.package_hash,"scripts":false});
        if full {
            result["body"] = json!(self.body)
        }
        result
    }
    fn operation(&self) -> String {
        digest(&("skill.publish.v1", self))
    }
    fn new(
        db: &Connection,
        ctx: Context<'_>,
        task: &str,
        trace: trace::Trace,
        name: String,
        version: i64,
        previous: Option<i64>,
        checks: Vec<Check>,
    ) -> Result<Self> {
        let slug = slug(ctx, &name)?;
        let policy = ctx.policy(db)?;
        let mut body=format!("---\nname: {slug}\ndescription: {name}\n---\n# {name} · v{version}\n\n仅供当前项目在本机参考。每次重新确认输入和权限，禁止脚本和自动外发。\n\n");
        body.push_str(&portable_method(&trace, &checks));
        let seal = digest(&(&trace.seal, &policy, previous));
        body.push_str(&format!("\n来源验收与策略摘要 {seal}\n"));
        let package_hash = sha256(body.as_bytes());
        Ok(Self {
            slug,
            version,
            name,
            body,
            package_hash,
            task: task.into(),
            session: ctx.sid.into(),
            policy,
            checks,
            previous_active_version: previous,
        })
    }
    fn verify(&self, db: &Connection, ctx: Context<'_>) -> Result<()> {
        let source = Context {
            sid: &self.session,
            ..ctx
        };
        let trace = trace::extract(db, source, &self.task)?;
        self.verify_trace(db, source, trace)
    }
    fn verify_trace(
        &self,
        db: &Connection,
        source: Context<'_>,
        trace: trace::Trace,
    ) -> Result<()> {
        if self.policy != source.policy(db)? {
            return Err(STALE);
        }
        let expected = Self::new(
            db,
            source,
            &self.task,
            trace,
            self.name.clone(),
            self.version,
            self.previous_active_version,
            self.checks.clone(),
        )?;
        if self.operation() != expected.operation() {
            return Err(STALE);
        }
        Ok(())
    }
}

fn slug(ctx: Context<'_>, name: &str) -> Result<String> {
    if name.is_empty()
        || name.trim() != name
        || name.chars().count() > 48
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || " -_·（）()".contains(c))
    {
        return Err(INVALID);
    }
    Ok(digest(&("skill", ctx.owner, ctx.space, name))[..32].into())
}

// The lookup key always includes the exact approved version and digest. No
// automatic switch of an existing session to a newly published version.
fn get(
    db: &Connection,
    ctx: Context<'_>,
    slug: &str,
    version: i64,
    hash: &str,
    state: &str,
) -> Result<Snapshot> {
    Ok(qualified(db, ctx, slug, version, hash, state)?.0)
}

fn qualified(
    db: &Connection,
    ctx: Context<'_>,
    slug: &str,
    version: i64,
    hash: &str,
    state: &str,
) -> Result<(Snapshot, bool)> {
    if !valid_id(slug) || version < 1 || !hex(hash, 64) {
        return Err(INVALID);
    }
    let (raw,execution,archive,quality,rev):(String,String,Option<String>,String,i64)=db.query_row(
        "SELECT j.request_json,j.execution_id,s.archive_ref,s.quality_state,s.quality_revision FROM skills s
         JOIN approvals a USING(owner_id,space_id,approval_id)
         JOIN tool_journal j USING(owner_id,space_id,execution_id)
         WHERE s.owner_id=? AND s.space_id=? AND s.slug=? AND s.version=? AND s.package_hash=? AND s.state=?
           AND j.tool_name='skill.publish' AND j.tool_version='1' AND j.privacy_mode='local_only'
           AND s.privacy_mode='local_only' AND j.scope_json=s.scope_json AND j.session_id=json_extract(j.request_json,'$.session')
           AND s.previous_active_version IS json_extract(j.request_json,'$.previous_active_version')
           AND j.execution_id=a.approval_id AND a.actor_id=s.owner_id
           AND ((s.state='frozen' AND a.state='pending' AND j.state='pending_approval')
             OR (s.state='publishing' AND a.state='consumed' AND j.state='dispatched' AND s.publish_id=j.execution_id)
             OR (s.state IN ('active','archived') AND s.quality_state!='quarantined' AND a.state='consumed'
                   AND j.state='completed' AND j.result_hash=s.package_hash AND s.publish_id=j.execution_id))",
        params![ctx.owner,ctx.space,slug,version,hash,state],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))
    ).optional().map_err(db_error)?.ok_or(STALE)?;
    let snapshot: Snapshot = serde_json::from_str(&raw).map_err(|_| DENIED)?;
    if snapshot.slug != slug
        || snapshot.version != version
        || snapshot.package_hash != hash
        || snapshot.operation() != execution
        || sha256(snapshot.body.as_bytes()) != hash
        || state == "frozen" && snapshot.session != ctx.sid
        || state != "frozen" && archive.as_deref() != Some(snapshot.archive().as_str())
    {
        return Err(DENIED);
    }
    let quality = bots::learning::workflow::effective(
        db,
        ctx.owner,
        ctx.space,
        slug,
        version,
        hash,
        (&quality, rev),
    )?;
    if quality == "quarantined" {
        return Err(STALE);
    }
    Ok((snapshot, quality == "downranked"))
}

// Verify the exact workflow versions used upstream. An archived version is
// evidence of past use only, never a fallback for a new load or export.
// Only explicit, deterministic checks may run on a local checklist. Never
// interpret the prose, substitute another version, or silently omit a check.
pub(super) fn bot_checks(
    db: &Connection,
    owner: &str,
    space: &str,
    sid: &str,
    pinned: &Value,
) -> Result<Value> {
    let skill = get(
        db,
        Context { owner, space, sid },
        pinned["slug"].as_str().ok_or(DENIED)?,
        pinned["version"].as_i64().ok_or(DENIED)?,
        pinned["digest"].as_str().ok_or(DENIED)?,
        "active",
    )?;
    if skill.name != pinned["name"]
        || skill.checks.is_empty()
        || !skill
            .checks
            .iter()
            .all(|c| matches!(c, Check::Order | Check::Coverage | Check::Duplicates))
    {
        return Err(DENIED);
    }
    Ok(json!(skill.checks))
}

pub(super) fn verified_source(
    db: &Connection,
    owner: &str,
    space: &str,
    sid: &str,
    pinned: &Value,
) -> Result<(Value, bool)> {
    ancestry::verify(db, Context { owner, space, sid }, pinned, false)
}

// A restriction only needs database evidence. It cannot issue a load,
// authorization, portable copy, positive example or prompt.
pub(super) fn can_restrict(
    db: &Connection,
    owner: &str,
    space: &str,
    sid: &str,
    pin: &Value,
) -> Result<bool> {
    ancestry::can_restrict(db, Context { owner, space, sid }, pin)
}

pub(super) fn bot_source(
    db: &Connection,
    owner: &str,
    space: &str,
    sid: &str,
    pinned: &Value,
) -> Result<(Value, bool)> {
    ancestry::verify(db, Context { owner, space, sid }, pinned, true)
}

pub(super) fn reviewed_team(
    db: &Connection,
    owner: &str,
    space: &str,
    sid: &str,
    id: &str,
) -> bool {
    trace::one(db, Context { owner, space, sid }, id).is_ok()
}

fn active(
    db: &Connection,
    ctx: Context<'_>,
    slug: &str,
    version: i64,
    hash: &str,
) -> Result<Snapshot> {
    Ok(ranked(db, ctx, slug, version, hash)?.0)
}

fn ranked(
    db: &Connection,
    ctx: Context<'_>,
    slug: &str,
    version: i64,
    hash: &str,
) -> Result<(Snapshot, bool)> {
    let (skill, downranked) = qualified(db, ctx, slug, version, hash, "active")?;
    ancestry::ordinary(db, ctx, slug, version, hash)?;
    skill.verify(db, ctx)?;
    skill.package(db, true, false)?;
    Ok((skill, downranked))
}

fn search(db: &Connection, ctx: Context<'_>, query: &str) -> Result<Value> {
    if query.len() > 256 || query.chars().any(char::is_control) {
        return Err(INVALID);
    }
    // Literal matching covers partial CJK names and keeps FTS operators inert.
    let mut stmt = db
        .prepare(
            "SELECT s.slug,s.version,s.package_hash FROM skills s
        JOIN skill_fts f ON f.rowid=s.row_id WHERE s.owner_id=? AND s.space_id=?
        AND s.state='active' AND s.quality_state!='quarantined'
        AND instr(lower(f.search_tokens),lower(?))>0
        ORDER BY s.quality_state='downranked',s.row_id DESC LIMIT 50",
        )
        .map_err(db_error)?;
    let mut rows = stmt
        .query([ctx.owner, ctx.space, query.trim()])
        .map_err(db_error)?;
    let mut items = Vec::new();
    let mut downranked = Vec::new();
    while let Some(row) = rows.next().map_err(db_error)? {
        if let Ok((skill, demote)) = ranked(
            db,
            ctx,
            &row.get::<_, String>(0).map_err(db_error)?,
            row.get(1).map_err(db_error)?,
            &row.get::<_, String>(2).map_err(db_error)?,
        ) {
            (if demote { &mut downranked } else { &mut items }).push(skill.preview(false));
        }
    }
    items.append(&mut downranked);
    Ok(json!({"items":items}))
}

pub fn handle(
    db: &mut Connection,
    owner: &str,
    space: &str,
    sid: &str,
    request: Value,
) -> Result<Value> {
    let ctx = Context { owner, space, sid };
    let action: Action = serde_json::from_value(request).map_err(|_| INVALID)?;
    let behavior = if matches!(action, Action::Search { .. } | Action::Method { .. }) {
        TransactionBehavior::Deferred
    } else {
        TransactionBehavior::Immediate
    };
    let _resources = gateway::prefetch(db, owner, space)?;
    let tx = db.transaction_with_behavior(behavior).map_err(db_error)?;
    ctx.authorize(&tx)?;
    let result = match action {
        Action::Draft { task, name, checks } => {
            if checks.len() > 4
                || checks
                    .iter()
                    .enumerate()
                    .any(|(i, c)| checks[..i].contains(c))
            {
                return Err(DENIED);
            }
            let mut result = publish::draft(&tx, ctx, &task, name, checks)?;
            if bots::learning::installed(&tx)? {
                let slug = result["slug"].as_str().ok_or(DENIED)?;
                let prior:Option<(i64,String)>=tx.query_row(
                    "SELECT version,package_hash FROM skills WHERE owner_id=? AND space_id=? AND slug=? AND state='active'",
                    [owner,space,slug],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(db_error)?;
                if let Some((version, digest)) = prior {
                    if let Ok(original) = active(&tx, ctx, slug, version, &digest) {
                        result["previous"] =
                            json!({"version":version,"digest":digest,"body":original.body});
                    } else {
                        result["previous_unavailable"] = json!(true);
                    }
                }
            }
            let selected:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM learned_selection WHERE owner_id=? AND space_id=? AND session_id=? AND slug=?)",
                params![owner,space,sid,result["slug"].as_str().ok_or(INVALID)?],|r|r.get(0)).map_err(db_error)?;
            if selected {
                memory::clear_skill_prompt(&tx, owner, space, sid)?;
            }
            result
        }
        Action::Cancel {
            slug,
            version,
            digest,
        } => {
            let skill = get(&tx, ctx, &slug, version, &digest, "frozen")?;
            publish::cancel(&tx, ctx, &skill, false)?;
            json!({})
        }
        Action::Approve {
            slug,
            version,
            digest,
        } => {
            let skill = get(&tx, ctx, &slug, version, &digest, "frozen")?;
            publish::claim(&tx, ctx, &skill)?;
            tx.commit().map_err(db_error)?;
            return publish::complete(db, ctx, &slug, version, &digest);
        }
        Action::Search { query } => search(&tx, ctx, &query)?,
        Action::Method {
            slug,
            version,
            digest,
        } => {
            let skill = active(&tx, ctx, &slug, version, &digest)?;
            // Only the generated checklist is portable. Keep the task title,
            // origin, local instructions and approval seal in the archive.
            let source = Context {
                sid: &skill.session,
                ..ctx
            };
            let trace = trace::extract(&tx, source, &skill.task)?;
            json!({"method":portable_method(&trace, &skill.checks)})
        }
        Action::Load {
            slug,
            version,
            digest,
        } => {
            let skill = active(&tx, ctx, &slug, version, &digest)?;
            memory::clear_skill_prompt(&tx, owner, space, sid)?;
            tx.execute(
                "INSERT INTO learned_selection VALUES(?,?,?,?,?,?)
                ON CONFLICT(owner_id,space_id,session_id) DO UPDATE SET slug=excluded.slug,
                version=excluded.version,package_hash=excluded.package_hash",
                params![owner, space, sid, slug, version, digest],
            )
            .map_err(db_error)?;
            skill.preview(true)
        }
        Action::Unload {} => {
            memory::clear_skill_prompt(&tx, owner, space, sid)?;
            tx.execute(
                "DELETE FROM learned_selection WHERE owner_id=? AND space_id=? AND session_id=?",
                [owner, space, sid],
            )
            .map_err(db_error)?;
            json!({})
        }
    };
    tx.commit().map_err(db_error)?;
    Ok(result)
}

/// Return only a still-authorized, content-verified local projection. Do not
/// interpret selection as evidence of successful use, or a model send grant.
pub fn loaded(db: &Connection, owner: &str, space: &str, sid: &str) -> Result<Option<Value>> {
    let _resources = db
        .is_autocommit()
        .then(|| gateway::prefetch(db, owner, space))
        .transpose()?;
    let ctx = Context { owner, space, sid };
    // During task resolution the caller's transaction is the snapshot.
    // Standalone turn reads still need a consistent selection + source view.
    let _snapshot = if db.is_autocommit() {
        Some(db.unchecked_transaction().map_err(db_error)?)
    } else {
        None
    };
    let row:Option<(String,i64,String)>=db.query_row(
        "SELECT slug,version,package_hash FROM learned_selection WHERE owner_id=? AND space_id=? AND session_id=?",
        [owner,space,sid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))
    ).optional().map_err(db_error)?;
    let Some((slug, version, hash)) = row else {
        return Ok(None);
    };
    ctx.authorize(db)?;
    match active(db, ctx, &slug, version, &hash) {
        Ok(skill) => Ok(Some(skill.preview(true))),
        Err(UNAVAILABLE) => Err(UNAVAILABLE),
        Err(_) => Ok(None),
    }
}

pub(super) fn sources(db: &Connection, owner: &str, space: &str, sid: &str) -> Result<Value> {
    let _resources = gateway::prefetch(db, owner, space)?;
    let snapshot = db.unchecked_transaction().map_err(db_error)?;
    let ctx = Context { owner, space, sid };
    ctx.authorize(&snapshot)?;
    let mut q=snapshot.prepare("SELECT task_id,CASE WHEN json_type(budget_json,'$.team')='object'
        THEN 'Astra / Sol 已验收成果' ELSE substr(goal,1,72) END FROM tasks WHERE owner_id=? AND space_id=? AND session_id=?
        AND parent_task_id IS NULL AND state='completed' AND outcome='accepted'
        ORDER BY json_extract(evaluation_json,'$.evaluated_at_ms') DESC,task_id LIMIT 64").map_err(db_error)?;
    let mut rows = q.query([owner, space, sid]).map_err(db_error)?;
    let mut items = Vec::new();
    while let Some(row) = rows.next().map_err(db_error)? {
        let id = row.get::<_, String>(0).map_err(db_error)?;
        if trace::extract(&snapshot, ctx, &id).is_ok() {
            let title = row.get::<_, String>(1).map_err(db_error)?;
            items.push(json!({"id":id,"title":title}));
            if items.len() == 8 {
                break;
            }
        }
    }
    Ok(json!({"items":items}))
}
pub fn recover(db: &mut Connection, owner: &str) -> Result<()> {
    if bots::learning::installed(db)? {
        // Repair pre-fix drift before admitting desktop work, not when a
        // read-only view or an auxiliary method connection opens.
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        bots::learning::workflow::reconcile(&tx, owner, None)?;
        tx.commit().map_err(db_error)?;
    }
    publish::recover(db, owner)
}
