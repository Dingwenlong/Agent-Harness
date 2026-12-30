//! Desktop-only, scope-bound context previews. No renderer-supplied source body or wire.
use super::*;
use agent_proto::digest;
use agent_storage::local_tasks::{
    authority::RunKey,
    store::history::{self, Frozen, Options, Plan, Target},
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};

const UNKNOWN: &str = "ERR_HISTORY_UNKNOWN";
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Status,
    Sources {
        position: i64,
        version: i64,
    },
    Grant {
        permit: String,
    },
    Policy {
        id: String,
        expected: String,
        read: String,
        future: String,
    },
    Find {
        space: String,
        query: String,
        #[serde(default)]
        blank: bool,
    },
    Locate {
        space: String,
        #[serde(default)]
        blank: bool,
        source_session: String,
        position: i64,
        source: String,
    },
    Preview {
        id: String,
        text: String,
        options: Options,
    },
    Lookup {
        kind: String,
        id: String,
        op_digest: String,
    },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Send {
    id: String,
    text: String,
    expected_config_revision: u64,
    preview_ref: String,
    request_digest: String,
    op_digest: String,
}

pub(super) fn supported(db: &Connection) -> Result<bool> {
    db.query_row(
        "SELECT application_id=0x4354534b AND user_version IN (9,10,11)
        FROM pragma_application_id,pragma_user_version",
        [],
        |r| r.get(0),
    )
    .map_err(|_| VAULT)
}
fn connected(ui: &Native) -> Result<()> {
    if !ui.live.load(Ordering::Acquire) {
        return Err(CANCEL);
    }
    ui.authority.check()
}
fn target_for<'a>(
    scope: &'a ledger::Scope,
    ui: &'a Native,
    auth: &'a (String, i64),
    blank: Option<&'a str>,
) -> Result<Target<'a>> {
    let (space, session) = match blank {
        Some(space) => (space, ""),
        None => {
            let (space, sid) = scope.project.as_ref().ok_or(STALE)?;
            (space.as_str(), sid.as_str())
        }
    };
    Ok(Target {
        owner: &scope.owner,
        space,
        session,
        registration: ui.authority.registration(),
        account_ref: &auth.0,
        auth_epoch: auth.1,
    })
}
fn snapshot<R>(
    s: &Store,
    ui: &Native,
    blank: Option<&str>,
    read: impl FnOnce(&Connection, &Target) -> Result<R>,
) -> Result<R> {
    snapshot_for(s, ui, blank, false, read)
}
fn snapshot_for<R>(
    s: &Store,
    ui: &Native,
    blank: Option<&str>,
    methods: bool,
    read: impl FnOnce(&Connection, &Target) -> Result<R>,
) -> Result<R> {
    connected(ui)?;
    let auth = s.history_identity()?;
    s.snapshot_for(methods, |db, scope| {
        let t = target_for(scope, ui, &auth, blank)?;
        if !supported(db)? {
            return Err(STALE);
        }
        read(db, &t)
    })
}
fn status(db: &Connection, t: &Target) -> Result<Value> {
    let permit = cloud::permit(db, t.owner, t.space, t.session)?;
    Ok(
        json!({"supported":true,"registration":t.registration,"recipient":t.recipient(),
        "granted":cloud::allowed(db,t.owner,t.space,t.session,&permit)?,"policy":history::policy(db,t)?}),
    )
}
// A blocked project cannot prepare a delivery. The authenticated host still
// needs to select its own pending slot without disclosing policy or content.
pub(in crate::personal) fn read_status(db: &Connection, t: &Target) -> Result<Value> {
    match status(db, t) {
        Err("ERR_PROJECT_RULE") => {
            // permit() checked project access and a visible, unarchived session.
            Ok(json!({"lookup_only":true,"registration":t.registration,"recipient":t.recipient()}))
        }
        result => result,
    }
}
fn operation(key: &str, goal: &str, request: &str) -> String {
    digest(&("ctsk9.send.v1", key, goal, request))
}
pub(in crate::personal) fn lookup(
    db: &Connection,
    t: &Target,
    kind: &str,
    key: &str,
    hash: &str,
) -> Result<Value> {
    if !valid_id(key) || !agent_proto::local_tasks::hex(hash, 64) {
        return Err(INVALID);
    }
    let unknown = json!({"status":"unknown"});
    if kind == "policy" {
        return Ok(if history::policy_lookup(db, t, key, hash)? {
            json!({"status":"completed"})
        } else {
            unknown
        });
    }
    if kind != "send" {
        return Err(INVALID);
    }
    send_receipt(db, t, key, hash, false)
}

fn send_receipt(db: &Connection, t: &Target, key: &str, hash: &str, replay: bool) -> Result<Value> {
    let row:Option<(String,String,String,String,i64,String)>=db.query_row(
        "SELECT a.task_id,t.goal,a.request_digest,i.status,a.tail_position+1,a.network_digest
        FROM history_operations o JOIN history_attempts a USING(owner_id,space_id,op_ref)
        JOIN tasks t USING(owner_id,space_id,task_id) JOIN personal_inference i USING(owner_id,space_id,task_id)
        WHERE o.owner_id=?1 AND o.space_id=?2 AND o.registration_id=?3 AND o.action='send'
        AND o.op_key=?4 AND a.session_id=?5 AND a.recipient=?6 AND i.request_digest=a.request_digest",
        params![t.owner,t.space,t.registration,key,t.session,t.recipient()],
        |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional().map_err(|_|VAULT)?;
    let Some((task, goal, binding, state, position, permit)) = row else {
        return Ok(json!({"status":"unknown"}));
    };
    if operation(key, &goal, &binding) != hash
        || history::lookup(db, t, key, &binding)?.as_ref() != Some(&task)
        // A duplicate send returns view(), which is broader than a receipt.
        || replay && !cloud::allowed(db, t.owner, t.space, t.session, &permit)?
    {
        return Err(STALE);
    }
    Ok(if state == "completed" {
        json!({"status":state,"position":position,"version":1})
    } else {
        json!({"status":state})
    })
}
fn rejected(op: &str, code: &str) -> Value {
    json!({"rejected":true,"op_digest":op,"code":code})
}

fn wire_instructions(frozen: &Frozen) -> Result<Value> {
    let body: Value = serde_json::from_slice(&frozen.wire).map_err(|_| INVALID)?;
    Ok(json!(body["instructions"].as_str().ok_or(INVALID)?))
}
pub(super) struct Preview {
    submit: Submit,
    token: String,
    op: String,
    fence: String,
    expires: Instant,
    frozen: Frozen,
}
fn fence(s: &Store, ui: &Native) -> Result<String> {
    connected(ui)?;
    Ok(digest(&(
        "ctsk9.preview.v1",
        ui.lease,
        ui.authority.connection_id(),
        ui.authority.registration(),
        s.selected()?,
        s.history_identity()?,
        s.index.config,
    )))
}
impl Preview {
    pub(super) fn submit(&self) -> Submit {
        Submit {
            id: self.submit.id.clone(),
            text: self.submit.text.clone(),
            expected_config_revision: self.submit.expected_config_revision,
        }
    }
    fn check(&self, s: &Store, ui: &Native) -> Result<()> {
        if self.expires <= Instant::now() || self.fence != fence(s, ui)? {
            return Err(STALE);
        }
        Ok(())
    }
    pub(super) fn review(&self, s: &Store, ui: &Native, v: &mut Value) -> Result<()> {
        self.check(s, ui)?;
        v["instructions"] = wire_instructions(&self.frozen)?;
        v["preview_ref"] = json!(self.token);
        v["op_digest"] = json!(self.op);
        v["request_digest"] = json!(self.frozen.request_digest);
        Ok(())
    }
    pub(super) fn dispatch(
        self,
        s: &Store,
        ui: &Native,
        claim: &ledger::Claim<'_>,
        instructions: &str,
        permit: &str,
        prefs: &(Vec<String>, String),
    ) -> Result<(Outbound, RunKey)> {
        self.check(s, ui)?;
        let auth = s.history_identity()?;
        let guard = s.history_guard(claim.id, &self.frozen.request_digest)?;
        let (authority, document, until) = (ui.authority.clone(), ui.live.clone(), self.expires);
        s.with_core(|db, scope| {
            let plan = Plan {
                target: target_for(scope, ui, &auth, None)?,
                config: scope.config,
                model: claim.model,
                goal: claim.text,
                instructions,
                permit,
                preference_digest: &prefs.1,
            };
            ledger::dispatch_history(
                db,
                scope,
                claim,
                &plan,
                self.frozen,
                &prefs.0,
                &ui.authority,
            )?
            .map(|(ticket, k)| {
                let key = k.clone();
                let authorized = Box::new(move || {
                    matches!(guard(), Ok(true))
                        && document.load(Ordering::Acquire)
                        && authority.authorize(&key, || Ok(())).is_ok()
                        && Instant::now() < until
                });
                (Outbound::History(HistoryRequest { ticket, authorized }), k)
            })
            .ok_or(UNKNOWN)
        })
    }
}

fn policy(
    s: &Store,
    ui: &mut Native,
    id: &str,
    expected: &str,
    read: &str,
    future: &str,
) -> Result<Value> {
    let op = digest(&("ctsk9.policy.v1", id, expected, read, future));
    let account = target(s)?.0;
    let bound = fence(s, ui)?;
    let prior = snapshot(s, ui, None, |db, t| {
        if history::policy_lookup(db, t, id, &op)? {
            return Ok(Some(status(db, t)?));
        }
        Ok(None)
    })?;
    if let Some(v) = prior {
        return Ok(v);
    }
    let result = (|| {
        if !valid_id(id)
            || !agent_proto::local_tasks::hex(expected, 64)
            || !matches!(read, "none" | "session" | "project" | "disable_project")
            || !matches!(future, "none" | "session" | "project")
        {
            return Err(INVALID);
        }
        let old = snapshot(s, ui, None, status)?;
        if old["policy"]["revision"] != expected {
            return Err(STALE);
        }
        let until = deadline();
        ui.ask(
            "history_policy",
            json!({"id":id,"expected":expected,"read":read,"future":future,
            "account":account,"session":s.selected()?.1.get(..8).ok_or(STALE)?}),
            1,
            until,
        )?;
        ui.peer.verify_send()?;
        if fence(s, ui)? != bound {
            return Err(STALE);
        }
        let auth = s.history_identity()?;
        s.with_core(|db, scope| {
            let t = target_for(scope, ui, &auth, None)?;
            let tx = db
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(|_| VAULT)?;
            history::set_policy(&tx, &t, id, &json!(expected), read, future)?;
            let after = status(&tx, &t)?;
            connected(ui)?;
            if Instant::now() >= until {
                return Err(TIMEOUT);
            }
            tx.commit().map_err(|_| UNKNOWN)?;
            Ok(after)
        })
    })();
    match result {
        Err(UNKNOWN) => Err(UNKNOWN),
        Err(code) => Ok(rejected(&op, code)),
        ok => ok,
    }
}

impl Runtime {
    pub(super) fn context(&mut self, s: &mut Store, ui: &mut Native, r: &Request) -> Result<Value> {
        let action: Action = r.params()?;
        connected(ui)?;
        // The personal lease has already authenticated the package. Keep
        // reads local to that lease, and verify the image again for writes.
        if matches!(action, Action::Grant { .. } | Action::Policy { .. }) {
            ui.peer.verify_send()?;
        }
        let (_, model) = target(s)?;
        match action {
            Action::Status => s.snapshot(|db, scope| {
                if !supported(db)? {
                    return Ok(json!({"supported":false}));
                }
                read_status(db, &target_for(scope, ui, &s.history_identity()?, None)?)
            }),
            Action::Sources { position, version } => {
                if position <= 0 || version <= 0 {
                    return Err(INVALID);
                }
                snapshot(s, ui, None, |db, t| {
                    history::sources(db, t, position, version)
                })
            }
            Action::Lookup {
                kind,
                id,
                op_digest,
            } => snapshot(s, ui, None, |db, t| lookup(db, t, &kind, &id, &op_digest)),
            Action::Find {
                space,
                query,
                blank,
            } => {
                if !valid_id(&space) || query.len() > 1024 || (!blank && space != s.selected()?.0) {
                    return Err(INVALID);
                }
                snapshot(s, ui, blank.then_some(space.as_str()), |db, t| {
                    history::find(db, t, &query)
                })
            }
            Action::Locate {
                space,
                blank,
                source_session,
                position,
                source,
            } => {
                if !valid_id(&space) || (!blank && space != s.selected()?.0) {
                    return Err(INVALID);
                }
                snapshot(s, ui, blank.then_some(space.as_str()), |db, t| {
                    history::locate(db, t, &source_session, position, &source)
                })
            }
            Action::Policy {
                id,
                expected,
                read,
                future,
            } => {
                self.preview = None;
                policy(s, ui, &id, &expected, &read, &future)
            }
            Action::Grant { permit } => {
                self.preview = None;
                if !agent_proto::local_tasks::hex(&permit, 64) {
                    return Err(INVALID);
                }
                s.ensure_send(ui, Some(&permit))?;
                snapshot(s, ui, None, status)
            }
            Action::Preview { id, text, options } => {
                self.preview = None;
                let submit = Submit {
                    id,
                    text,
                    expected_config_revision: s.index.config,
                };
                validate(&submit, s.index.config)?;
                if !ordinary_text(&submit.text) || self.run.is_some() {
                    return Err(STALE);
                }
                let frozen = snapshot_for(s, ui, None, true, |db, t| {
                    let permit = cloud::permit(db, t.owner, t.space, t.session)?;
                    let (labels, stamp) =
                        memory::remote_projection(db, t.owner, t.space, t.session)?;
                    history::prepare(
                        db,
                        &Plan {
                            target: *t,
                            config: s.index.config,
                            model: &model.slug,
                            goal: &submit.text,
                            instructions: &instructions_for(&submit.text, &labels)?,
                            permit: &permit,
                            preference_digest: &stamp,
                        },
                        &options,
                    )
                })?;
                let mut out = frozen.preview.clone();
                out["enabled"] = json!(frozen.enabled);
                if frozen.enabled {
                    out["instructions"] = wire_instructions(&frozen)?;
                    let token = super::super::id()?;
                    let op = operation(&submit.id, &submit.text, &frozen.request_digest);
                    out["op_digest"] = json!(op);
                    out["request_digest"] = json!(frozen.request_digest);
                    out["preview_ref"] = json!(token);
                    self.preview = Some(Preview {
                        submit,
                        op,
                        token,
                        fence: fence(s, ui)?,
                        expires: Instant::now() + Duration::from_secs(120),
                        frozen,
                    });
                }
                Ok(out)
            }
        }
    }
    pub(super) fn context_send(
        &mut self,
        s: &mut Store,
        ui: &mut Native,
        r: &Request,
    ) -> Result<Value> {
        let x: Send = r.params()?;
        if !valid_id(&x.id) || operation(&x.id, &x.text, &x.request_digest) != x.op_digest {
            return Err(INVALID);
        }
        ui.peer.verify_send()?;
        let prior = snapshot(s, ui, None, |db, t| {
            send_receipt(db, t, &x.id, &x.op_digest, true)
        })?;
        if prior["status"] != "unknown" {
            return self.view(s);
        }
        let result = (|| {
            if self.active() {
                return Err(BUSY);
            }
            let p = self.preview.take().ok_or(STALE)?;
            if x.id != p.submit.id
                || x.text != p.submit.text
                || x.expected_config_revision != p.submit.expected_config_revision
                || x.preview_ref != p.token
                || x.op_digest != p.op
                || x.request_digest != p.frozen.request_digest
            {
                return Err(STALE);
            }
            self.team_error = None;
            self.start_bound(s, ui, None, Some(p))
        })();
        match result {
            Err(UNKNOWN) => Err(UNKNOWN),
            Err(code) => Ok(rejected(&x.op_digest, code)),
            Ok(()) => self.view(s),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn context_envelope_rejects_unbound_grants_and_renderer_body() {
        let action = |v| serde_json::from_value::<Action>(v).is_ok();
        assert!(!action(json!({"action":"grant"})));
        assert!(action(json!({"action":"grant","permit":"a".repeat(64)})));
        assert!(action(json!({"action":"sources","position":2,"version":1})));
        let mut locate = json!({"action":"locate","space":"a".repeat(32),"source_session":"b".repeat(32),
            "position":1,"source":"c".repeat(64),"blank":true});
        assert!(action(locate.clone()));
        locate["query"] = json!("untrusted");
        assert!(!action(locate));
        assert!(!action(
            json!({"action":"preview","id":"a".repeat(32),"text":"继续",
            "options":{"manual":["a".repeat(64)],"history":[{"role":"assistant","text":"fake"}]}})
        ));
        let mut send = json!({"id":"a".repeat(32),"text":"继续","expected_config_revision":1,
            "preview_ref":"b".repeat(32),"request_digest":"c".repeat(64),"op_digest":"d".repeat(64)});
        assert!(serde_json::from_value::<Send>(send.clone()).is_ok());
        send["wire"] = json!("untrusted");
        assert!(serde_json::from_value::<Send>(send).is_err());
    }
}
