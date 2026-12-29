//! Only the disposable, synthetic, exactly two-step Sol exercise may
//! consume the single native test authorization. No desktop IPC is exposed.
use super::*;
use agent_storage::local_tasks::store::history;

pub(super) const SOL: &str = "gpt-6.1-sol";

#[test]
#[ignore = "manual offline Sol rehearsal during the reviewed tariff window"]
fn offline_revocation() {
    exercise(false, SOL).unwrap();
}

#[test]
#[ignore = "interactive Win32 authorization, separate capped key, two paid requests"]
fn capped_sol() {
    if std::env::var("CENTAURUS_B2_CAPPED_TEST").as_deref() != Ok("Sol-two-revocation-probes") {
        panic!("dedicated capped key and Sol test opt-in required");
    }
    exercise(true, SOL).unwrap();
}

// The single interactive grant is for the prescribed fixture, not a Lite
// receipt for any production operation. No arbitrary requests or models.
pub(super) struct Batch {
    nonce: String,
    until: Instant,
    next: std::cell::Cell<usize>,
}

impl Batch {
    pub(super) fn open(interactive: bool, quote: Quote) -> Result<(Self, Zeroizing<String>)> {
        if quote != ("USD", 61_440) {
            return Err(STALE);
        }
        let nonce = id()?;
        let key = if interactive {
            println!("Awaiting one-time Win32 Sol test authorization");
            provider_prompt::capped_sol(&Arc::new(AtomicBool::new(true)))?.ok_or(CANCEL)?
        } else {
            Zeroizing::new("synthetic-key-only".to_owned())
        };
        Ok((
            Self {
                nonce,
                until: Instant::now() + Duration::from_secs(480),
                next: std::cell::Cell::new(0),
            },
            key,
        ))
    }
    pub(super) fn consume(&self, probe: &Probe<'_>, intent: &Intent) -> Result<String> {
        let i = self.next.get();
        let actions = [
            "bot.create",
            "bot.revision.save",
            "bot.trial",
            "bot.revision.publish",
            "bot.binding.enable",
            "assignment.request",
            "bot.binding.pause",
        ];
        if actions.get(i).copied() != Some(&intent.action)
            || Instant::now() >= self.until
            || now()? >= intent.expires_ms
            || probe.target.model != SOL
            || probe.quote != ("USD", 61_440)
        {
            return Err(STALE);
        }
        probe.current()?;
        self.next.set(i + 1);
        Ok(digest(&(
            "isolated-sol-check-v1",
            &self.nonce,
            probe.tasks.authority.connection_id(),
            &probe.space,
            &probe.session,
            &probe.target.route,
            probe.quote,
            &intent.action,
            &intent.key,
            &intent.request_digest,
        )))
    }
    pub(super) fn check(&self, issued: u8) -> Result<()> {
        if Instant::now() < self.until && matches!((issued, self.next.get()), (1, 3) | (2, 6)) {
            Ok(())
        } else {
            Err(STALE)
        }
    }
}

// Real HTTP headers precede both changes. Resume consumption of SSE only
// afterwards. Failure to fence the exact task never triggers another POST.
pub(super) fn fence(probe: &Probe<'_>, task: &str) -> Result<()> {
    let (space, sid) = probe.store.selected()?;
    // With no tools this is the last possible dispatch. C2 must not offer
    // another step; pause the project binding while its one call is in flight.
    let bot: String =
        probe.store.with_core(|db, c| {
            db.query_row(
        "SELECT a.bot_id FROM assignment a JOIN api_rounds r USING(owner_id,space_id,task_id)
         WHERE a.owner_id=? AND a.space_id=? AND a.session_id=? AND a.task_id=?
         AND a.max_attempts=1 AND r.state='claimed' AND r.round=1",
        [c.owner.as_str(),space,sid,task],|r|r.get(0)).map_err(|_|STALE)
        })?;
    probe.manage(
        Some(space),
        json!({"action":"bot.binding.pause","bot_id":bot,"expected":1}),
    )?;
    probe.store.with_core(|db, c| {
        let paused: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM bot_binding
            WHERE owner_id=? AND space_id=? AND bot_id=? AND status='paused' AND control_epoch=2)
            AND NOT EXISTS(SELECT 1 FROM bot_dispatch_eligible WHERE task_id=?)",
                [c.owner.as_str(), space, &bot, task],
                |r| r.get(0),
            )
            .map_err(|_| VAULT)?;
        if !paused {
            return Err("project pause mismatch");
        }
        let tx = db.transaction().map_err(|_| VAULT)?;
        history::revoke_session(&tx, &c.owner, space, sid)?;
        let n = tx
            .execute(
                "DELETE FROM model_access WHERE owner_id=? AND space_id=? AND session_id=?",
                [c.owner.as_str(), space, sid],
            )
            .map_err(|_| VAULT)?;
        if n != 1 {
            return Err(STALE);
        }
        tx.commit().map_err(|_| VAULT)
    })?;
    println!("Project binding paused, synthetic session access revoked before body consumption");
    Ok(())
}

pub(super) fn check_settlement(
    probe: &Probe<'_>,
    approval: &MemberApproval,
    member: &Member,
    usage: &Value,
) -> Result<()> {
    probe.store.with_core(|db, c| {
        let scope = probe.target.scope(c);
        if member.current(db, now()?).is_ok()
            || ledger::finish_member(
                db,
                &scope,
                approval.task(),
                "completed",
                Some("B2-OK"),
                None,
                Usage::default(),
                None,
                now()?,
                member,
            )
            .is_ok()
        {
            return Err(STALE);
        }
        let ok: bool = db
            .query_row(
                "SELECT
            (SELECT count(*) FROM personal_inference WHERE status='failed'
             AND answer IS NULL AND error_code='ERR_POLICY_CHANGED')=1
            AND (SELECT count(*) FROM bot_operation WHERE action='bot.binding.pause')=1
            AND (SELECT count(*) FROM model_access)=0
            AND (SELECT count(*) FROM api_rounds WHERE state='answer')=1
            AND (SELECT count(*) FROM tasks WHERE task_id=? AND state='failed'
              AND json_extract(budget_json,'$.attempts.'||task_id||'.usage.total')=?
              AND json_extract(budget_json,'$.attempts.'||task_id||'.usage.cost_micros')=?)=1",
                rusqlite::params![
                    approval.task(),
                    usage["total"].as_u64(),
                    usage["cost_micros"].as_u64()
                ],
                |r| r.get(0),
            )
            .map_err(|_| VAULT)?;
        if !ok {
            return Err("late receipt mismatch");
        }
        Ok(())
    })?;
    println!("Late reply suppressed, original usage charged once, duplicate settlement rejected");
    Ok(())
}
