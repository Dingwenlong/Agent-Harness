//! An authenticated document selects exactly one task session. The vault holds
//! credentials and a physical binding only. It never creates a new CTPA file.
use super::*;
use crate::personal::{deadline, ledger, vault, Native};
use agent_storage::local_tasks::store::{cloud, gateway::ReaderBindings};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::{
    fs::File,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::personal) struct Project {
    pub space: Option<String>,
    pub session: Option<String>,
}

pub(super) struct Authority {
    methods: Option<ReaderBindings>,
    path: PathBuf,
    owner: String,
    file: String,
    _pin: File,
    selected: (String, String),
    default: (String, String),
}

impl Authority {
    fn binding<'a>(&'a self, index: &'a Index) -> cloud::Binding<'a> {
        cloud::Binding {
            owner: &self.owner,
            profile: &index.owner,
            init: &index.init,
            file: &self.file,
            old: index.core.as_deref(),
        }
    }
    pub(super) fn open(&self, index: &Index) -> Result<Connection> {
        if index.authority.as_deref() != Some(&self.file)
            || vault::project_file(&self.path)?.1 != self.file
        {
            return Err(UNBOUND);
        }
        let db = cloud::connection(&self.path, &self.owner)?;
        if !self.binding(index).bound(&db)? {
            return Err(UNBOUND);
        }
        if let Some(methods) = &self.methods {
            methods.bind(&db)?;
        }
        Ok(db)
    }
    pub(super) fn scope(&self, index: &Index) -> ledger::Scope {
        ledger::Scope {
            owner: self.owner.clone(),
            init: index.init.clone(),
            config: index.config,
            project: Some(self.selected.clone()),
        }
    }
}

impl Store {
    pub(in crate::personal) fn unified(vault: Vault, path: &Path, owner: &str) -> Result<Self> {
        Self::open_at(vault, Some((path, owner)))
    }
    pub(super) fn bind_authority(&mut self, path: &Path, owner: &str) -> Result<()> {
        if !path.ends_with("project-tasks/tasks.sqlite3")
            || !path.parent().is_some_and(|p| {
                p.symlink_metadata()
                    .is_ok_and(|m| m.is_dir() && !m.is_symlink())
            })
        {
            return Err(UNBOUND);
        }
        let (pin, file) = vault::project_file(path)?;
        if self
            .index
            .authority
            .as_ref()
            .is_some_and(|known| known != &file)
        {
            return Err(UNBOUND);
        }
        let mut db = cloud::connection(path, owner)?;
        let default = db
            .query_row(
                "SELECT space_id,session_id FROM personal_home WHERE owner_id=? AND singleton=1",
                [owner],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|_| UNBOUND)?;
        let a = Authority {
            methods: None,
            path: path.into(),
            owner: owner.into(),
            file,
            _pin: pin,
            selected: default.clone(),
            default,
        };
        let b = a.binding(&self.index);
        if !b.bound(&db)? {
            // A credential binding with a missing SQL receipt is data loss,
            // never a signal to reimport stale history or reissue a request.
            if self.index.authority.is_some() {
                return Err(UNBOUND);
            }
            if let Some(old) = b.old {
                self.vault
                    .snapshot(b.profile, b.init, old, |src| b.migrate(&mut db, Some(src)))?;
            } else {
                b.migrate(&mut db, None)?;
            }
        }
        // SQLite publishes first. If the process dies here, bound() recovers
        // exactly that receipt on the next open before writing the DPAPI index.
        if self.index.authority.is_none() {
            let mut next = self.index.clone();
            next.authority = Some(a.file.clone());
            self.commit(next, false)?;
        }
        a.open(&self.index)?;
        self.project = Some(a);
        Ok(())
    }
    pub(in crate::personal) fn bind_methods(&mut self, methods: ReaderBindings) -> Result<()> {
        let a = self.project.as_mut().ok_or(UNBOUND)?;
        a.methods = Some(methods);
        Ok(())
    }
    pub(in crate::personal) fn select_project(&mut self, p: Project) -> Result<()> {
        let a = self.project.as_mut().ok_or(UNBOUND)?;
        let db = a.open(&self.index)?;
        a.selected = if p.space.is_none() && p.session.is_none() {
            a.default.clone()
        } else {
            cloud::target(&db, &a.owner, p.space.as_deref(), p.session.as_deref())?
        };
        Ok(())
    }
    pub(in crate::personal) fn selected(&self) -> Result<(&str, &str)> {
        let a = self.project.as_ref().ok_or(UNBOUND)?;
        Ok((&a.selected.0, &a.selected.1))
    }
    pub(in crate::personal) fn snapshot<R>(
        &self,
        read: impl FnOnce(&Connection, &ledger::Scope) -> Result<R>,
    ) -> Result<R> {
        self.snapshot_for(false, read)
    }
    pub(in crate::personal) fn snapshot_for<R>(
        &self,
        methods: bool,
        read: impl FnOnce(&Connection, &ledger::Scope) -> Result<R>,
    ) -> Result<R> {
        let a = self.project.as_ref().ok_or(UNBOUND)?;
        if self.sealed
            || self.index.clearing
            || self.index.refreshing.is_some()
            || self.index.authority.as_deref() != Some(a.file.as_str())
            || vault::project_file(&a.path)?.1 != a.file
        {
            return Err(UNBOUND);
        }
        let hooks = if methods { a.methods.as_ref() } else { None };
        a.binding(&self.index)
            .method_snapshot(&a.path, &a.selected.0, hooks, |db| {
                read(db, &a.scope(&self.index))
            })
    }
    // The network worker gets just enough information to re-read its
    // reservation. Never move the vault or a writable connection to it.
    pub(in crate::personal) fn history_guard(
        &self,
        task: &str,
        digest: &str,
    ) -> Result<impl FnOnce() -> Result<bool> + Send + 'static> {
        let a = self.project.as_ref().ok_or(UNBOUND)?;
        let (owner, file, path, space) = (
            a.owner.clone(),
            a.file.clone(),
            a.path.clone(),
            a.selected.0.clone(),
        );
        let (profile, init, old) = (
            self.index.owner.clone(),
            self.index.init.clone(),
            self.index.core.clone(),
        );
        let (key, request) = (task.to_owned(), digest.to_owned());
        let methods = a.methods.clone();
        Ok(move || {
            let (_pin, current) = vault::project_file(&path)?;
            if current != file {
                return Err(UNBOUND);
            }
            let binding = cloud::Binding {
                owner: &owner,
                profile: &profile,
                init: &init,
                file: &file,
                old: old.as_deref(),
            };
            binding.method_snapshot(&path,&space,methods.as_ref(),|db|{
                let running:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM history_attempts
                    JOIN personal_inference USING(owner_id,space_id,task_id,request_digest)
                    WHERE owner_id=? AND space_id=? AND task_id=? AND request_digest=? AND status='running')",
                    params![owner,space,key,request],|r|r.get(0)).map_err(|_|UNBOUND)?;
                if !running{return Ok(false)}
                agent_storage::local_tasks::store::history::live(db,&owner,&space,&key)
            })
        })
    }
    fn legacy(&self) -> Option<ledger::Scope> {
        let a = self.project.as_ref()?;
        if a.selected != a.default || self.index.core.is_none() {
            return None;
        }
        Some(ledger::Scope {
            owner: self.index.owner.clone(),
            init: self.index.init.clone(),
            config: self.index.config,
            project: None,
        })
    }
    pub(in crate::personal) fn history(&self) -> Result<Vec<Value>> {
        self.history_for(false)
    }
    pub(in crate::personal) fn history_for(&self, api: bool) -> Result<Vec<Value>> {
        self.with_core(|db, scope| {
            let mut rows = if api {
                ledger::history_for(db, scope, true)?
            } else {
                ledger::history(db, scope)?
            };
            if let Some(old) = self.legacy() {
                rows.extend(ledger::history_for(db, &old, api)?);
                rows.sort_by_key(|r| std::cmp::Reverse(r["created_at_ms"].as_i64()));
                rows.truncate(8);
                let mut bytes = 2;
                rows = rows
                    .into_iter()
                    .take_while(|r| {
                        bytes += r.to_string().len() + 1;
                        bytes < 900 * 1024
                    })
                    .collect();
            }
            Ok(rows)
        })
    }
    pub(in crate::personal) fn review_text(&self, id: &str, accept: bool) -> Result<()> {
        self.review_for(id, accept, false)
    }
    pub(in crate::personal) fn review_for(&self, id: &str, accept: bool, api: bool) -> Result<()> {
        self.with_core(|db,c|{
            // Record validation checks session, provider/credential binding and
            // evidence again under the write transaction. Budget is immutable.
            let matches=|owner:&str|db.query_row("SELECT EXISTS(SELECT 1 FROM personal_text p JOIN tasks t USING(owner_id,space_id,task_id)
                    WHERE p.owner_id=? AND p.task_id=? AND (json_type(t.budget_json,'$.project_permit') IS NOT NULL)=?)",
                    params![owner,id,api],|r|r.get::<_,bool>(0)).map_err(|_|UNBOUND);
            if let Some(old)=self.legacy(){
                if matches(&old.owner)?{return ledger::review(db,&old,id,accept);}
            }
            if !matches(&c.owner)?{return Err(UNBOUND);}
            ledger::review(db,c,id,accept)
        })
    }
    pub(in crate::personal) fn unsettled(&self) -> Result<bool> {
        self.with_core(|db, c| ledger::unsettled(db, &c.owner))
    }
    pub(in crate::personal) fn recover(&self) -> Result<()> {
        // Only the exclusive writer calls this, never a reader connection.
        self.with_core(|db, c| {
            if let Some(old) = self.legacy() {
                ledger::recover(db, &old)?;
            }
            // A trial has no personal_text row or recoverable session. Resolve
            // the owner's original reservation before selecting a conversation.
            ledger::recover_trial(db, &c.owner)?;
            let running = db
                .query_row(
                    "SELECT p.space_id,p.session_id FROM personal_text p JOIN personal_inference i
                USING(owner_id,space_id,task_id) WHERE p.owner_id=? AND i.status='running'",
                    [&c.owner],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(|_| UNBOUND)?;
            if let Some(target) = running {
                ledger::recover(
                    db,
                    &ledger::Scope {
                        owner: c.owner.clone(),
                        init: c.init.clone(),
                        config: c.config,
                        project: Some(target),
                    },
                )?;
            }
            Ok(())
        })
    }
    pub(in crate::personal) fn ensure_send(
        &self,
        ui: &mut Native,
        expected: Option<&str>,
    ) -> Result<()> {
        let (space, sid) = self.selected()?;
        let (permit,granted,name)=self.with_core(|db,c|{
            let p=cloud::permit(db,&c.owner,space,sid)?;
            if expected.is_some_and(|e|e!=p){return Err(STALE);}
            let name:String=db.query_row("SELECT name FROM local_spaces WHERE owner_id=? AND space_id=? AND session_id=?",
                [&c.owner,space,sid],|r|r.get(0)).map_err(|_|UNBOUND)?;
            Ok((p.clone(),cloud::allowed(db,&c.owner,space,sid,&p)?,name))
        })?;
        if !granted {
            ui.ask(
                "project_access",
                json!({"name":name,"session":sid.get(..8).ok_or(STALE)?}),
                1,
                deadline(),
            )?;
            ui.peer.verify_send()?;
            self.with_core(|db, c| cloud::grant(db, &c.owner, space, sid, &permit))?;
        }
        Ok(())
    }
}
