//! CTSK 11 local learning decisions. Same authenticated desktop peer and
//! native presentation lifecycle as member operations, separate receipts.
use super::*;
use rusqlite::Transaction;
// Only a typed local presentation preference is executable. Never inject
// a note, personal text, a member's memory or an unapproved candidate.
pub(in crate::local_tasks::store) fn detail_source(
    db: &Connection,
    o: &str,
    s: &str,
    sid: &str,
) -> Result<Option<(String, i64)>> {
    if !enabled(db)? {
        return Ok(None);
    }
    authorized_detail(db, o, s, sid)
}

pub(in crate::local_tasks::store) fn enabled(db: &Connection) -> Result<bool> {
    Ok(db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_function_list WHERE name='learning_recall')",
            [],
            |r| r.get::<_, bool>(0),
        )
        .map_err(db_error)?
        && db
            .query_row("SELECT learning_recall()", [], |r| r.get::<_, bool>(0))
            .map_err(db_error)?)
}

// New method use requires a live B3 desktop. A v10 trial has no methods
// field; the old execution key and maintenance paths remain available.
pub(super) fn uses_methods(config: &Value) -> bool {
    config["methods"].as_array().is_some_and(|m| !m.is_empty())
}
pub(super) fn require_methods(db: &Connection, config: &Value) -> Result<()> {
    if uses_methods(config) && !enabled(db)? {
        return Err(DENIED);
    }
    Ok(())
}

// This read-only snapshot cannot initiate task execution.
fn authorized_detail(
    db: &Connection,
    o: &str,
    s: &str,
    sid: &str,
) -> Result<Option<(String, i64)>> {
    // Bind one source, preferring the session to the project. A second
    // preference with the same rendered label cannot renew this approval.
    for domain in ["session", "project"] {
        let mut v = json!({"action":"memory.list","domain":domain});
        if domain == "session" {
            v["session"] = json!(sid)
        }
        let r = Request::parse(&v)?;
        let project = queries::project(db, o, s)?;
        let scope = digest(&(
            "learning.scope.v1",
            o,
            s,
            domain,
            &r.session,
            Value::Null,
            Value::Null,
            Value::Null,
        ));
        let d = Domain {
            db,
            owner: o,
            space: s.to_owned(),
            request: &r,
            binding: Value::Null,
            scope,
            project,
            policy: context::profile(db, o, s)?.0,
            session_generation: None,
        };
        let mut q = db
            .prepare(
                "SELECT d.target FROM learning_decision d WHERE d.owner_id=?
            AND d.space_id=? AND d.domain=? AND d.session_id IS ? AND d.bot_id IS NULL
            AND d.action='memory.correct' AND json_extract(d.draft_json,'$.conditions')='detail'
            AND NOT EXISTS(SELECT 1 FROM learning_decision n WHERE n.owner_id=d.owner_id
             AND n.space_id=d.space_id AND n.target=d.target AND n.revision>d.revision)
            ORDER BY d.rowid DESC LIMIT 64",
            )
            .map_err(db_error)?;
        let keys = q
            .query_map(params![o, s, domain, r.session], |r| r.get::<_, String>(0))
            .map_err(db_error)?;
        for key in keys {
            let key = key.map_err(db_error)?;
            let head = d.head(&key)?.ok_or(STALE)?;
            if d.live(&head)?.is_some() {
                return Ok(Some((key, head["revision"].as_i64().ok_or(STALE)?)));
            }
        }
    }
    Ok(None)
}
mod corrections;
mod evidence;
mod layers;
#[cfg(test)]
mod tests;
pub(in crate::local_tasks::store) mod workflow;
mod write;

pub const READ: &[&str] = &[
    "memory.explain",
    "history.list",
    "memory.list",
    "learning.preview",
    "learning.list",
    "learning.authorizations",
];
pub const WRITE: &[&str] = &["memory.correct", "learning.propose", "history.correct"];
pub const MAINTENANCE: &[&str] = &["memory.revoke", "learning.withdraw", "history.withdraw"];
pub const MAINTENANCE_READ: &[&str] = &["memory.list", "learning.authorizations", "history.list"];
pub fn action(name: &str) -> bool {
    WRITE.contains(&name) || MAINTENANCE.contains(&name)
}
pub fn method_tightening(v: &Value) -> bool {
    Request::parse(v).is_ok_and(|r| r.method_tightening())
}
pub(in crate::local_tasks::store) fn installed(db: &Connection) -> Result<bool> {
    Ok(version(db)? == 11)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    action: String,
    domain: String,
    session: Option<String>,
    bot_id: Option<String>,
    task: Option<String>,
    use_id: Option<String>,
    target: Option<String>,
    expected: Option<i64>,
    content: Option<String>,
    source: Option<String>,
    source_rev: Option<i64>,
    usage: Option<String>,
    kind: Option<String>,
    method: Option<method_scope::Key>,
    recipient: Option<String>,
    page: Option<u32>,
    query: Option<String>,
    budget: Option<layers::Budget>,
}
impl Request {
    // Recheck the same document gate at binding and immediately before commit.
    // A workflow withdrawal can reinstate a skill, unlike a maintenance revoke.
    fn requires_recall(&self) -> bool {
        self.kind.as_deref() == Some("workflow")
            || (self.method.is_some() && !self.method_tightening())
            || matches!(
                self.action.as_str(),
                "learning.list" | "memory.explain" | "history.list" | "history.correct"
            )
    }

    fn method_tightening(&self) -> bool {
        self.action == "learning.propose"
            && self.kind.as_deref() == Some("method")
            && matches!(self.usage.as_deref(), Some("remove" | "disable"))
    }

    fn parse(v: &Value) -> Result<Self> {
        if v.as_object().is_none_or(|o| o.values().any(Value::is_null)) {
            return Err(INVALID);
        }
        let r: Self = serde_json::from_value(v.clone()).map_err(|_| INVALID)?;
        if r.budget.is_some() != (r.action == "memory.explain") {
            return Err(INVALID);
        }
        if r.action.starts_with("history.") {
            corrections::validate(&r, v)?;
            return Ok(r);
        }
        if r.query.is_some() {
            return Err(INVALID);
        }
        if !matches!(
            r.domain.as_str(),
            "personal" | "project" | "session" | "bot"
        ) || (r.domain == "session") != r.session.is_some()
            || (r.domain == "bot") != r.bot_id.is_some()
            || [&r.session, &r.bot_id, &r.task]
                .into_iter()
                .flatten()
                .any(|s| !valid_id(s))
            || [&r.source, &r.target]
                .into_iter()
                .flatten()
                .any(|s| !hex(s, 64))
            || r.use_id.as_ref().is_some_and(|id| !hex(id, 32))
            || r.source.is_some() != r.source_rev.is_some()
            || r.source_rev.is_some_and(|n| n <= 0)
            || r.expected.is_some_and(|n| !(0..i64::MAX).contains(&n))
            || r.page.is_some_and(|n| {
                !matches!(
                    r.action.as_str(),
                    "learning.list" | "learning.authorizations"
                ) || n > i32::MAX as u32
            })
        {
            return Err(INVALID);
        }
        if r.kind.as_deref() == Some("workflow") {
            return workflow::validate(&r).then_some(r).ok_or(INVALID);
        }
        if r.kind.is_some()
            || r.recipient.is_some()
            || r.method.is_some()
            || matches!(
                r.action.as_str(),
                "learning.list" | "learning.authorizations"
            )
        {
            let valid = r.domain == "project"
                && r.task.is_none()
                && r.use_id.is_none()
                && r.recipient.as_deref().is_none_or(valid_id)
                && match (r.action.as_str(), r.kind.as_deref()) {
                    ("learning.list" | "learning.authorizations", None) => {
                        (r.recipient.is_some() == (r.action == "learning.list"))
                            && r.method.is_none()
                            && r.target.is_none()
                            && r.source.is_none()
                            && r.expected.is_none()
                            && r.content.is_none()
                            && r.usage.is_none()
                    }
                    ("learning.propose", Some("method")) => {
                        r.method.is_some()
                            && r.target.is_none()
                            && r.expected == Some(0)
                            && r.content.is_none()
                            && r.source.is_none()
                            && match r.usage.as_deref() {
                                Some("private" | "shared" | "remove") => r.recipient.is_some(),
                                Some("disable") => r.recipient.is_none(),
                                _ => false,
                            }
                    }
                    ("learning.propose", Some(k @ ("new_member" | "routine" | "role"))) => {
                        r.method.is_none()
                            && r.recipient.is_none()
                            && r.content.is_some()
                            && r.usage.is_none()
                            && r.expected.is_some()
                            && (r.expected == Some(0)) == r.target.is_none()
                            && (k == "role") == r.source.is_none()
                    }
                    _ => false,
                };
            return valid.then_some(r).ok_or(INVALID);
        }
        let fields = match r.action.as_str() {
            "memory.explain" => {
                r.task.is_none() && r.budget.as_ref().is_some_and(layers::Budget::valid)
            }
            "memory.list" => r.task.is_none(),
            "learning.preview" => r.task.is_some(),
            "learning.propose" => r.task.is_some() && r.expected.is_some(),
            "learning.withdraw" | "memory.revoke" => {
                r.task.is_none() && r.target.is_some() && r.expected.is_some_and(|n| n > 0)
            }
            "memory.correct" => {
                r.task.is_none()
                    && r.expected.is_some()
                    && r.content.is_some()
                    && (r.expected == Some(0)) == r.target.is_none()
            }
            _ => false,
        };
        if !fields
            || (r.action != "memory.correct"
                && (r.source.is_some() || r.content.is_some() || r.usage.is_some()))
            || (r.task.is_none() && r.use_id.is_some())
            || r.domain == "personal" && r.action.starts_with("learning.")
            || READ.contains(&r.action.as_str()) && (r.target.is_some() || r.expected.is_some())
            || r.action == "learning.propose" && r.target.is_some()
        {
            return Err(INVALID);
        }
        Ok(r)
    }
}

struct Domain<'a> {
    db: &'a Connection,
    owner: &'a str,
    space: String,
    request: &'a Request,
    binding: Value,
    policy: i64,
    scope: String,
    project: Value,
    session_generation: Option<i64>,
}
impl<'a> Domain<'a> {
    fn bind(db: &'a Connection, owner: &'a str, c: &Caller, r: &'a Request) -> Result<Self> {
        // Maintenance lists disclose only the revocation handles, even if a
        // session is archived or the project/member has since been paused.
        let workflow = r.kind.as_deref() == Some("workflow");
        // Undoing a veto can restore a method. Never treat it like a
        // maintenance revocation or let a stale document relax a ban.
        let maintenance = MAINTENANCE.contains(&r.action.as_str()) && !workflow
            || (!c.enabled && MAINTENANCE_READ.contains(&r.action.as_str()))
            || r.action == "learning.authorizations"
            || r.method_tightening();
        if !installed(db)?
            || !hex(&c.registration, 64)
            || !hex(&c.workspace, 64)
            || (!maintenance && !c.enabled)
            || (!maintenance && r.requires_recall() && !enabled(db)?)
            || (r.domain == "personal") != c.space.is_none()
        {
            return Err(DENIED);
        }
        let space = match &c.space {
            Some(s) => s.clone(),
            None => home(db, owner)?,
        };
        let project = queries::project(db, owner, &space)?;
        if !maintenance && !transition::gate(db, owner, &space)?.0 {
            return Err(DENIED);
        }
        let session_generation = if !maintenance {
            r.session
                .as_ref()
                .map(|id| sessions::head(db, owner, &space, id).map(|row| row.0))
                .transpose()?
        } else {
            None
        };
        let binding = match &r.bot_id {
            Some(bot) if !maintenance => live_config(db, owner, &space, bot)?,
            _ => Value::Null,
        };
        let scope = digest(&(
            "learning.scope.v1",
            owner,
            &space,
            &r.domain,
            &r.session,
            &r.bot_id,
            &binding["binding_rev"],
            &binding["version"],
        ));
        let policy = context::profile(db, owner, &space)?.0;
        Ok(Self {
            db,
            owner,
            space,
            request: r,
            binding,
            scope,
            project,
            policy,
            session_generation,
        })
    }
    fn seal(&self) -> String {
        digest(&(&self.scope, &self.binding, &self.project, self.policy))
    }
    fn head(&self, target: &str) -> Result<Option<Value>> {
        self.db.prepare_cached("SELECT target,revision,kind,action,request_digest,result_digest,draft_json,
              binding_rev,version,policy_revision FROM learning_decision WHERE owner_id=? AND space_id=?
              AND domain=? AND session_id IS ? AND bot_id IS ? AND target=? ORDER BY revision DESC LIMIT 1").map_err(db_error)?.query_row(
              params![self.owner,self.space,self.request.domain,self.request.session,self.request.bot_id,target],
              |r|Ok(json!({"target":r.get::<_,String>(0)?,"revision":r.get::<_,i64>(1)?,
                  "kind":r.get::<_,String>(2)?,"action":r.get::<_,String>(3)?,"request":r.get::<_,String>(4)?,
                  "result":r.get::<_,String>(5)?,"body":r.get::<_,String>(6)?,"binding_rev":r.get::<_,Option<i64>>(7)?,
                  "version":r.get::<_,Option<i64>>(8)?,"policy":r.get::<_,i64>(9)?}))).optional().map_err(db_error)
    }
    fn live(&self, d: &Value) -> Result<Option<Value>> {
        let rev = d["revision"].as_i64().ok_or(INVALID)?;
        let id = d["target"].as_str().ok_or(INVALID)?;
        let draft: Value =
            serde_json::from_str(d["body"].as_str().ok_or(DENIED)?).map_err(|_| DENIED)?;
        // Reuse the compiled recursive view, never its rows. Each item binds
        // its own scope and revision and still revalidates its evidence.
        if d["policy"] != self.policy
            || draft["scope"] != self.seal()
            || self.db.prepare_cached(
                "SELECT EXISTS(SELECT 1 FROM learning_blocked WHERE owner_id=? AND space_id=? AND target=? AND revision=?)",
            ).map_err(db_error)?
            .query_row(params![self.owner, self.space, id, rev], |r| r.get::<_, bool>(0))
            .map_err(db_error)?
        {
            return Ok(None);
        }
        if !evidence::still_readable(self, id, rev)? {
            return Ok(None);
        }
        Ok(Some(draft))
    }
    fn list(&self, redact: bool) -> Result<Value> {
        let mut q=self.db.prepare("SELECT d.target FROM learning_decision d WHERE d.owner_id=? AND d.space_id=?
          AND d.domain=? AND d.session_id IS ? AND d.bot_id IS ?
          AND d.action IN ('memory.correct','learning.propose')
          AND d.kind<>'method'
          AND NOT EXISTS(SELECT 1 FROM learning_decision n WHERE n.owner_id=d.owner_id AND n.space_id=d.space_id
            AND n.target=d.target AND n.revision>d.revision)
          ORDER BY d.accepted_ms DESC,d.target LIMIT 64").map_err(db_error)?;
        let keys = q
            .query_map(
                params![
                    self.owner,
                    self.space,
                    self.request.domain,
                    self.request.session,
                    self.request.bot_id
                ],
                |r| r.get::<_, String>(0),
            )
            .map_err(db_error)?;
        let mut items = vec![];
        for key in keys {
            let key = key.map_err(db_error)?;
            let d = self.head(&key)?.ok_or(STALE)?;
            if redact {
                items.push(json!({"target":key,"revision":d["revision"],"kind":d["kind"],"content":"","usage":"note"}));
            } else if let Some(body) = self.live(&d)? {
                let mut item = json!({"target":key,"revision":d["revision"],"kind":d["kind"],
                    "content":body["content"],"usage":body["conditions"]});
                if matches!(d["kind"].as_str(), Some("new_member" | "routine" | "role")) {
                    let source:Option<(String,i64)>=self.db.query_row(
                        "SELECT source,source_rev FROM learning_input WHERE owner_id=? AND space_id=?
                         AND target=? AND revision=? AND ordinal=1 AND purpose='evidence'",
                        params![self.owner,self.space,key,d["revision"].as_i64()],|r|Ok((r.get(0)?,r.get(1)?)))
                        .optional().map_err(db_error)?;
                    item["source"] = json!(source.as_ref().map(|p| &p.0));
                    item["source_rev"] = json!(source.as_ref().map(|p| p.1));
                }
                items.push(item);
            }
        }
        Ok(json!({"items":items}))
    }
}

fn lookup(
    db: &Connection,
    o: &str,
    c: &Caller,
    action_name: &str,
    key: &str,
    hash: &str,
) -> Result<Value> {
    if !action(action_name)
        || !valid_id(key)
        || !hex(hash, 64)
        || !installed(db)?
        || !hex(&c.registration, 64)
    {
        return Err(INVALID);
    }
    let space = match &c.space {
        Some(s) => {
            transition::authorize(db, o, s)?;
            s.clone()
        }
        None => home(db, o)?,
    };
    if action_name.starts_with("history.") {
        return corrections::lookup(db, o, c, action_name, key, hash);
    }
    // Personal and Home share a physical primary key. Detect a collision even
    // if the caller supplies the other scope's exact receipt digest.
    let row=db.prepare_cached("SELECT request_digest,target,revision,result_digest,accepted_ms,domain='personal' FROM learning_decision
      WHERE owner_id=? AND space_id=? AND registration=? AND action=? AND op_key=?").map_err(db_error)?.query_row(
      params![o,space,c.registration,action_name,key],|r|Ok((r.get::<_,bool>(5)?,json!({"status":"accepted",
        "request_digest":r.get::<_,String>(0)?,"target":r.get::<_,String>(1)?,"revision":r.get::<_,i64>(2)?,
        "result_digest":r.get::<_,String>(3)?,"accepted_ms":r.get::<_,i64>(4)?})))).optional().map_err(db_error)?;
    match row {
        None => Ok(Value::Null),
        Some((personal, v)) if personal == c.space.is_none() && v["request_digest"] == hash => {
            Ok(v)
        }
        _ => Err(CONFLICT),
    }
}

impl Store {
    pub fn learning_available(&self) -> Result<bool> {
        installed(&self.db)
    }
    fn learning_reader(
        &self,
        c: &Caller,
        read: impl FnOnce(&Transaction) -> Result<Value>,
    ) -> Result<Value> {
        let a = self.bot_authority(c)?;
        let reader =
            events::Reader::open(Path::new(self.db.path().ok_or(DENIED)?))?.into_connection();
        gateway::bind(&reader, self.workers.directory.as_ref())?;
        if let Some(live) = self.workers.recall.as_ref().filter(|_| c.enabled) {
            Self::bind_recall(&reader, live.clone())?;
        }
        let tx = reader.unchecked_transaction().map_err(db_error)?;
        c.scope(&tx, &self.owner)?;
        ctsk11::verify_schema11(&tx)?;
        let result = read(&tx)?;
        a.check()?;
        Ok(result)
    }
    pub fn learning_read(&self, c: &Caller, v: &Value) -> Result<Value> {
        if *v == json!({"action":"learning.status"}) {
            return self.learning_reader(c,|tx|{
                let s=match &c.space{Some(s)=>s.clone(),None=>home(tx,&self.owner)?};
                let (rev,last):(i64,String)=tx.query_row("SELECT count(*),coalesce(max(printf('%020d',rowid)||result_digest),'')
                    FROM learning_decision WHERE owner_id=? AND space_id=? AND (domain='personal')=?",
                    params![self.owner,s,c.space.is_none()], |r|Ok((r.get(0)?,r.get(1)?))).map_err(db_error)?;
                let (extra,head) = if c.space.is_some() {
                    tx.query_row("SELECT count(*),coalesce(max(printf('%020d',rowid)||decision_digest),'')
                        FROM history_corrections WHERE owner_id=? AND space_id=?",
                        params![self.owner,s], |r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?))).map_err(db_error)?
                } else { (0,String::new()) };
                Ok(json!({"revision":rev+extra,"digest":digest(&(&c.workspace,&c.registration,&s,rev,last,extra,head,transition::gate(tx,&self.owner,&s)?))}))
            });
        }
        let r = Request::parse(v)?;
        let _resources = c
            .space
            .as_deref()
            .filter(|_| {
                c.enabled
                    && !matches!(
                        r.action.as_str(),
                        "learning.authorizations" | "history.list"
                    )
            })
            .map(|space| gateway::prefetch(&self.db, &self.owner, space))
            .transpose()?;
        self.learning_reader(c, |tx| {
            let d = Domain::bind(tx, &self.owner, c, &r)?;
            match r.action.as_str() {
                "history.list" => corrections::list(&d, !c.enabled),
                "memory.list" => d.list(!c.enabled),
                "memory.explain" => layers::explain(&d, c),
                "learning.authorizations" => method_scope::authorizations(
                    tx,
                    &self.owner,
                    &d.space,
                    r.page.unwrap_or_default(),
                ),
                "learning.list" if r.kind.as_deref() == Some("workflow") => workflow::list(&d),
                "learning.list" => method_scope::catalog(
                    tx,
                    &self.owner,
                    &d.space,
                    r.recipient.as_deref().ok_or(INVALID)?,
                    r.page.unwrap_or_default(),
                ),
                "learning.preview" => evidence::preview(tx, &d),
                _ => Err(INVALID),
            }
        })
    }
    /// Local recall is negotiated per desktop document and expires with it.
    pub fn enable_learning_recall(
        &mut self,
        live: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<()> {
        if !installed(&self.db)? {
            return Err(DENIED);
        }
        Self::bind_recall(&self.db, live.clone())?;
        self.workers.reader_state.lock().map_err(|_| DENIED)?.recall = Some(live.clone());
        self.workers.recall = Some(live);
        Ok(())
    }
    pub(in crate::local_tasks::store) fn bind_recall(
        db: &Connection,
        live: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<()> {
        use rusqlite::functions::FunctionFlags as F;
        db.create_scalar_function(
            "learning_recall",
            0,
            F::SQLITE_UTF8 | F::SQLITE_DIRECTONLY,
            move |_| Ok(live.load(std::sync::atomic::Ordering::Acquire)),
        )
        .map_err(db_error)
    }
    pub fn learning_receipt(
        &self,
        c: &Caller,
        action: &str,
        key: &str,
        hash: &str,
    ) -> Result<Value> {
        self.learning_reader(c, |tx| lookup(tx, &self.owner, c, action, key, hash))
    }
    pub fn learning_prepare(&self, c: &Caller, key: &str, v: &Value, now: i64) -> Result<Intent> {
        if !valid_id(key) || now < 1 || v.to_string().len() > 8192 {
            return Err(INVALID);
        }
        let r = Request::parse(v)?;
        if !action(&r.action) {
            return Err(INVALID);
        }
        let authority = self.bot_authority(c)?;
        let _resources = c
            .space
            .as_deref()
            .filter(|_| {
                c.enabled
                    && !r.action.starts_with("history.")
                    && !r.method_tightening()
                    && !MAINTENANCE.contains(&r.action.as_str())
            })
            .map(|space| gateway::prefetch(&self.db, &self.owner, space))
            .transpose()?;
        let disclosure = self.learning_reader(c, |tx| {
            let d = Domain::bind(tx, &self.owner, c, &r)?;
            write::plan(tx, &d, key)
        })?;
        let hash = fingerprint(
            &self.owner,
            c,
            key,
            &r.action,
            "learning.intent.v1",
            &disclosure,
        );
        Ok(Intent {
            action: r.action,
            key: key.into(),
            request_digest: hash,
            disclosure,
            request: v.clone(),
            caller: c.clone(),
            connection: authority.connection_id().into(),
            until: Instant::now() + Duration::from_secs(120),
            issued: now,
            expires_ms: now.checked_add(120_000).ok_or(INVALID)?,
        })
    }
    #[cfg(test)]
    pub fn learning_commit(
        &mut self,
        c: &Caller,
        intent: Intent,
        proof: &str,
        now: i64,
    ) -> Result<Value> {
        self.commit_learning_if_current(c, intent, proof, now, || true)
    }
    pub(in crate::local_tasks::store) fn commit_learning_if_current(
        &mut self,
        c: &Caller,
        intent: Intent,
        proof: &str,
        now: i64,
        live: impl Fn() -> bool,
    ) -> Result<Value> {
        let auth = self.bot_authority(c)?;
        let owner = &self.owner;
        #[cfg(test)]
        crate::local_tasks::store::center::meter::mark("auth");
        let _resources = c
            .space
            .as_deref()
            .filter(|_| {
                c.enabled
                    && !intent.action.starts_with("history.")
                    && !method_tightening(&intent.request)
                    && !MAINTENANCE.contains(&intent.action.as_str())
            })
            .map(|space| gateway::prefetch(&self.db, owner, space))
            .transpose()?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        #[cfg(test)]
        crate::local_tasks::store::center::meter::mark("begin");
        // This writer may have opened while another request was committing.
        // Recheck the physical writer and the full scope inside BEGIN IMMEDIATE.
        c.scope(&tx, owner)?;
        #[cfg(test)]
        crate::local_tasks::store::center::meter::mark("scope");
        let prior = lookup(
            &tx,
            owner,
            c,
            &intent.action,
            &intent.key,
            &intent.request_digest,
        )?;
        #[cfg(test)]
        crate::local_tasks::store::center::meter::mark("lookup");
        if !prior.is_null() {
            auth.check()?;
            return Ok(prior);
        }
        if !hex(proof, 64)
            || intent.caller != *c
            || intent.connection != auth.connection_id()
            || now < intent.issued
            || now >= intent.expires_ms
            || Instant::now() >= intent.until
        {
            return Err(STALE);
        }
        let request = Request::parse(&intent.request)?;
        let domain = Domain::bind(&tx, owner, c, &request)?;
        let plan = write::plan(&tx, &domain, &intent.key)?;
        if plan != intent.disclosure
            || fingerprint(
                owner,
                c,
                &intent.key,
                &request.action,
                "learning.intent.v1",
                &plan,
            ) != intent.request_digest
        {
            return Err(STALE);
        }
        #[cfg(test)]
        crate::local_tasks::store::center::meter::mark("plan");
        write::record(&domain, c, &intent, proof, now)?;
        #[cfg(test)]
        crate::local_tasks::store::center::meter::mark("record");
        let row = lookup(
            &tx,
            owner,
            c,
            &intent.action,
            &intent.key,
            &intent.request_digest,
        )?;
        if row.is_null() {
            return Err(DENIED);
        }
        #[cfg(test)]
        crate::local_tasks::store::center::meter::mark("readback");
        auth.commit_if_current(|| {
            if !live() || Instant::now() >= intent.until {
                return Err(STALE);
            }
            if request.requires_recall() && !enabled(&tx)? {
                return Err(DENIED);
            }
            tx.commit().map_err(|_| "ERR_LEARNING_UNKNOWN")
        })?;
        #[cfg(test)]
        crate::local_tasks::store::center::meter::mark("commit");
        Ok(row)
    }
}
