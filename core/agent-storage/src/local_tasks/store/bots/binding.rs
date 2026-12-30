//! Only the accepting operation can move its pointer. Each phase reopens the
//! actual database, then checks the snapshot again under the writer lock.
use super::*;
use std::sync::{atomic::AtomicBool, Arc};

fn resolve(
    db: &Connection,
    owner: &str,
    space: &str,
    bot: &str,
    rev: i64,
) -> Result<trial::Verified> {
    let (trial_id, version, seal): (String, i64, String) = db
        .query_row(
            "SELECT trial_id,version,config_digest FROM bot_binding_revision
         WHERE owner_id=? AND space_id=? AND bot_id=? AND binding_rev=?",
            params![owner, space, bot, rev],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(db_error)?
        .ok_or(DENIED)?;
    let role = queries::revision(db, owner, bot, version)?;
    let t = trial::verified(db, owner, space, bot, &trial_id)?;
    if role["draft_id"] != t.draft || role["draft_rev"] != t.rev || digest(&t.config) != seal {
        return Err(STALE);
    }
    Ok(t)
}

pub(super) fn pointer_config(
    db: &Connection,
    owner: &str,
    space: &str,
    bot: &str,
) -> Result<Value> {
    let state = queries::binding(db, owner, space, bot)?;
    let rev = state["binding_rev"].as_i64().ok_or(DENIED)?;
    Ok(resolve(db, owner, space, bot, rev)?.config)
}

pub(in crate::local_tasks::store) fn live_config(
    db: &Connection,
    owner: &str,
    space: &str,
    bot: &str,
) -> Result<Value> {
    transition::enabled(db, owner, space)?;
    let p = queries::profile(db, owner, bot)?;
    let b = queries::binding(db, owner, space, bot)?;
    if b["status"] != "verified" || b["phase"] != "verified" || p["status"] != "active" {
        return Err(DENIED);
    }
    let config = pointer_config(db, owner, space, bot)?;
    learning::require_methods(db, &config)?;
    Ok(
        json!({"binding_rev":b["binding_rev"],"version":b["version"],"profile_epoch":p["control_epoch"],
        "binding_epoch":b["control_epoch"],"grant_epoch":b["grant_epoch"],
        "project_epoch":config["project_epoch"],"config":config}),
    )
}

#[derive(PartialEq)]
struct Step {
    stage: i64,
    previous: Option<i64>,
    seal: Option<String>,
    uses_methods: bool,
}

struct Activation<'a> {
    owner: &'a str,
    ctx: &'a Caller,
    bot: &'a str,
    change: i64,
    recall: Option<&'a Arc<AtomicBool>>,
}

impl Activation<'_> {
    fn step(&self, db: &Connection, now: i64) -> Result<Option<Step>> {
        let Self {
            owner,
            ctx,
            bot,
            change,
            ..
        } = *self;
        let space = ctx.project();
        ctx.scope(db, owner)?;
        let (previous,stage,phase,profile_epoch,key,op,checked):(Option<i64>,i64,String,i64,String,String,i64)=db.query_row(
            "SELECT a.previous_rev,a.stage,a.phase,t.profile_epoch,o.op_key,o.op_ref,a.checked_ms
             FROM bot_binding b JOIN bot_activation a USING(owner_id,space_id,bot_id,change_rev)
             JOIN bot_binding_revision v ON v.owner_id=b.owner_id AND v.space_id=b.space_id
               AND v.bot_id=b.bot_id AND v.binding_rev=b.change_rev
             JOIN bot_trial t ON t.owner_id=v.owner_id AND t.space_id=v.space_id AND t.trial_id=v.trial_id
             JOIN bot_operation o ON o.op_ref=v.op_ref
             WHERE b.owner_id=? AND b.space_id=? AND b.bot_id=? AND b.change_rev=? AND b.control_epoch=t.binding_epoch+1
               AND o.registration_id=? AND b.status=a.phase AND b.binding_rev IS a.pointer
               AND a.stage=(SELECT max(last.stage) FROM bot_activation last WHERE last.owner_id=b.owner_id
                   AND last.space_id=b.space_id AND last.bot_id=b.bot_id AND last.change_rev=b.change_rev)",
            params![owner,space,bot,change,ctx.registration],
            |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?)))
            .optional().map_err(db_error)?.ok_or(STALE)?;
        if checked > now || op != operation_ref(owner, ctx, &key, "bot.binding.enable") {
            return Err(DENIED);
        }
        let stage = match (stage, phase.as_str()) {
            (0, "pending") => 1,
            (1, "applied_unverified") => 2,
            (1 | 2, "failed") if previous.is_some() => 3,
            (3, "applied_unverified") => 4,
            (_, "failed" | "verified") => return Ok(None),
            _ => return Err(STALE),
        };
        let b = queries::binding(db, owner, space, bot)?;
        // Stages 2 and 4 read the effective pointer, not the proposed revision.
        let rev = match stage {
            1 => change,
            3 => previous.ok_or(STALE)?,
            _ => b["binding_rev"].as_i64().ok_or(STALE)?,
        };
        let p = queries::profile(db, owner, bot)?;
        let mut uses_methods = false;
        let seal = if ctx.enabled && p["status"] == "active" && p["control_epoch"] == profile_epoch
        {
            match resolve(db, owner, space, bot, rev) {
                Ok(t)
                    if t.expires > now
                        && t.profile_epoch == profile_epoch
                        && learning::require_methods(db, &t.config).is_ok() =>
                {
                    uses_methods = learning::uses_methods(&t.config);
                    Some(digest(&t.config))
                }
                Err(UNAVAILABLE) => return Err(UNAVAILABLE),
                _ => None,
            }
        } else {
            None
        };
        Ok(Some(Step {
            stage,
            previous,
            seal,
            uses_methods,
        }))
    }

    fn independent_read(
        &self,
        path: &Path,
        now: i64,
        hooks: Option<&gateway::Hooks>,
    ) -> Result<Option<Step>> {
        let reader = events::Reader::open(path)
            .map_err(|_| UNAVAILABLE)?
            .into_connection();
        gateway::bind(&reader, hooks)?;
        if let Some(live) = self.recall {
            Store::bind_recall(&reader, live.clone())?;
        }
        let tx = reader.unchecked_transaction().map_err(db_error)?;
        verify_member_schema(&tx).map_err(|_| UNAVAILABLE)?;
        self.step(&tx, now)
    }

    fn advance(
        &self,
        db: &mut Connection,
        a: &ExecutionAuthority,
        start: i64,
        recover: bool,
        hooks: Option<&gateway::Hooks>,
    ) -> Result<()> {
        let clock = Instant::now();
        let path = Path::new(db.path().ok_or(DENIED)?).to_owned();
        for _ in 0..4 {
            a.check()?;
            let now = || start.saturating_add(clock.elapsed().as_millis() as i64);
            let read_id = nonce()?[..32].to_owned();
            let _resources = gateway::prefetch(db, self.owner, self.ctx.project())?;
            let observed = self.independent_read(&path, now(), hooks);
            if recover && matches!(observed, Err(UNAVAILABLE)) {
                return Err(UNAVAILABLE);
            }
            let tx = db
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(db_error)?;
            let checked = now();
            let Some(step) = self.step(&tx, checked)? else {
                return Ok(());
            };
            let Step {
                stage,
                previous,
                ref seal,
                uses_methods,
            } = step;
            // A lost acknowledgement of either new-version read is a failure.
            // Recovery can only reapply and check a previously verified pointer.
            let ok = seal.is_some()
                && (!recover || stage >= 3)
                && observed.ok().flatten().as_ref() == Some(&step);
            let (phase, hash) = if ok {
                (
                    if stage % 2 == 1 {
                        "applied_unverified"
                    } else {
                        "verified"
                    },
                    seal.as_ref().ok_or(STALE)?.clone(),
                )
            } else {
                ("failed", digest(&("failed", self.change, stage, &read_id)))
            };
            tx.execute(
                "INSERT INTO bot_activation(owner_id,space_id,bot_id,change_rev,stage,previous_rev,
                checked_ms,read_id,actual_digest,phase) VALUES(?,?,?,?,?,?,?,?,?,?)",
                params![
                    self.owner,
                    self.ctx.project(),
                    self.bot,
                    self.change,
                    stage,
                    previous,
                    checked,
                    read_id,
                    hash,
                    phase
                ],
            )
            .map_err(|err| match &err {
                rusqlite::Error::SqliteFailure(code, Some(reason))
                    if code.code == rusqlite::ErrorCode::ConstraintViolation
                        && matches!(
                            reason.as_str(),
                            "stale readback" | "invalid binding transition"
                        ) =>
                {
                    STALE
                }
                _ => db_error(err),
            })?;
            a.commit_if_current(|| {
                // A Lite shutdown between either read and COMMIT may only
                // leave a fenced pointer or record a failed activation.
                if ok && uses_methods && !learning::enabled(&tx)? {
                    return Err(DENIED);
                }
                tx.commit().map_err(|_| "ERR_BOT_UNKNOWN")
            })?;
            if phase == "verified" || phase == "failed" && (previous.is_none() || stage >= 3) {
                return Ok(());
            }
        }
        Err(STALE)
    }
}

impl Store {
    /// Startup reconciliation is scoped to the original workspace registration.
    /// A pending switch is never completed as a new grant. Disabled hosts can
    /// only record failure and clear the pointer, including a partial restore.
    pub fn bot_recover_bindings(&mut self, enabled: bool, now: i64) -> Result<()> {
        let caller = self.bot_caller(None, enabled)?;
        let actor = self.bot_authority(&caller)?;
        let pending = {
            let mut stmt=self.db.prepare("SELECT b.space_id,b.bot_id,b.change_rev FROM bot_binding b
                JOIN bot_binding_revision v ON v.owner_id=b.owner_id AND v.space_id=b.space_id
                    AND v.bot_id=b.bot_id AND v.binding_rev=b.change_rev
                JOIN bot_operation o ON o.enabled=v.op_ref
                JOIN bot_activation a ON a.owner_id=b.owner_id AND a.space_id=b.space_id
                    AND a.bot_id=b.bot_id AND a.change_rev=b.change_rev
                WHERE b.owner_id=? AND o.registration_id=? AND b.status=a.phase
                    AND b.binding_rev IS a.pointer AND a.stage=(SELECT max(last.stage) FROM bot_activation last
                        WHERE last.owner_id=b.owner_id AND last.space_id=b.space_id AND last.bot_id=b.bot_id
                          AND last.change_rev=b.change_rev)
                    AND (a.phase IN ('pending','applied_unverified') OR
                        (a.phase='failed' AND a.stage<3 AND a.previous_rev IS NOT NULL))
                    AND EXISTS(SELECT 1 FROM visible_sessions s WHERE s.owner_id=b.owner_id
                        AND s.space_id=b.space_id AND s.first_session=1)").map_err(db_error)?;
            let rows = stmt
                .query_map([&self.owner, &caller.registration], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                })
                .map_err(db_error)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
                .map_err(db_error)?
        };
        let started = Instant::now();
        for (space, bot, change) in pending {
            let time = now.saturating_add(started.elapsed().as_millis() as i64);
            let result = self
                .bot_caller(Some(space.clone()), enabled)
                .and_then(|ctx| self.bot_recover_binding(&ctx, &bot, change, time));
            match result {
                Ok(_) => {}
                Err(code @ (STALE | DENIED | INVALID)) => {
                    // Skip only a rejected row that is still fenced after rollback.
                    // A writer failure or uncertain commit is not a local refusal.
                    actor.check()?;
                    if !self.db.is_autocommit() || !self.db.query_row(
                        "SELECT EXISTS(SELECT 1 FROM bot_binding
                         WHERE owner_id=? AND space_id=? AND bot_id=? AND change_rev=?
                           AND status IN ('pending','applied_unverified','failed','paused','revoked'))",
                        params![self.owner,space,bot,change], |row| row.get::<_,bool>(0)
                    ).map_err(db_error)? {
                        return Err(code);
                    }
                }
                Err(code) => return Err(code),
            }
        }
        actor.check()
    }

    pub(super) fn finish_binding(
        &mut self,
        ctx: &Caller,
        bot: &str,
        change: i64,
        now: i64,
    ) -> Result<Value> {
        self.activation(ctx, bot, change, now, false)
    }

    /// Explicitly reconcile the original enable, never as a side effect of GET.
    pub fn bot_recover_binding(
        &mut self,
        ctx: &Caller,
        bot: &str,
        change: i64,
        now: i64,
    ) -> Result<Value> {
        self.activation(ctx, bot, change, now, true)
    }

    fn activation(
        &mut self,
        ctx: &Caller,
        bot: &str,
        change: i64,
        now: i64,
        recover: bool,
    ) -> Result<Value> {
        let a = self.bot_authority(ctx)?;
        ctx.check(&self.db, &self.owner, "bot.binding.enable", false)?;
        if !valid_id(bot) || change <= 0 || now <= 0 {
            return Err(INVALID);
        }
        Activation {
            owner: &self.owner,
            ctx,
            bot,
            change,
            recall: self.workers.recall.as_ref(),
        }
        .advance(
            &mut self.db,
            &a,
            now,
            recover,
            self.workers.directory.as_ref(),
        )?;
        let result = queries::binding(&self.db, &self.owner, ctx.project(), bot)?;
        if result["change_rev"] != change {
            return Err(STALE);
        }
        a.check()?;
        Ok(result)
    }
}
