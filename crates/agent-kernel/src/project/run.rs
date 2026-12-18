//! Serialized G0 runner. The only capability passed out is a borrowed, opaque
//! ticket created after committed T3/T4 checks. A lost result never mints a
//! replacement. Recovery happens against the original storage record.
use super::*;
use agent_proto::project::*;
use agent_storage::project::{Claim, Ledger, Step};

/// Resolve on the trusted side. No clock, principal or policy in a Submit.
pub trait Live {
    fn now_ms(&self) -> i64;
    fn authority(&self) -> Authority;
}

pub enum Decision {
    Approve,
    Reject,
}

/// Private challenge, no Debug/Clone/serde. Keep the nonce in the trusted
/// window only. Showing the details again destroys the previous challenge.
pub struct Inspection {
    nonce: String,
    pub expires_at_ms: i64,
    pub execution_id: String,
    pub request_hash: Digest,
    pub plan_digest: Digest,
    pub stage: &'static str,
}
struct Challenge {
    connection: String,
    token_hash: String,
    expires: i64,
}
struct Request {
    step: Step,
    prerequisites: Vec<Digest>,
    challenge: Option<Challenge>,
}

pub struct Resource {
    pub identity: String,
    pub engine_ref: String,
    pub engine_epoch: u64,
    pub effective_spec_digest: Digest,
}

/// G0's trusted adapter supplies the separately observed artifact, case and
/// authenticated frame in addition to the untrusted receipt.
pub struct Observation {
    pub receipt: Receipt,
    pub issuer: String,
    pub generation: u64,
    pub sequence: u64,
    pub authenticated_digest: Digest,
    pub artifact_readback: Option<Digest>,
    pub case: Option<CaseReceiptV1>,
    pub started: bool,
}

#[non_exhaustive]
pub struct Reservation<'a> {
    pub action: &'a Action,
    pub execution_id: &'a str,
    pub intent_digest: &'a str,
    pub expected_spec: &'a str,
    pub(super) authority_digest: &'a str,
    pub(super) frozen_tree: &'a str,
}
#[non_exhaustive]
pub struct Ticket<'a> {
    pub reservation: Reservation<'a>,
    pub action_key: &'a str,
    pub dispatch_digest: &'a str,
    pub request_hash: &'a str,
    pub tree_digest: &'a str,
    pub input_digest: &'a str,
    pub prerequisites: &'a [Digest],
    pub generation: u64,
    pub sequence: u64,
    pub issuer: &'a str,
}
/// Inject a counted double in G0. No write, installation or shell operation
/// exists. No caller can start with just a Submit, inspection or read grant.
pub trait ProjectPort {
    fn prepare(&mut self, permit: &Reservation<'_>) -> Result<Resource>;
    fn execute(&mut self, ticket: Ticket<'_>) -> Result<Observation>;
}

pub struct Run {
    plan: FrozenPlan,
    current: Option<Request>,
    receipts: Vec<Digest>,
    collected: [Option<CollectedRun>; 2],
    cases: [Vec<CaseReceiptV1>; 2],
    last_time: i64,
    closed: bool,
}

fn check(auth: &Authority, plan: &FrozenPlan) -> Result<()> {
    if auth.context()?.binding_digest != plan.context.binding_digest {
        return Err(Error::Stale);
    }
    Ok(())
}

impl FrozenPlan {
    fn request(&self, i: usize, receipts: &[Digest]) -> Result<Request> {
        let action = &self.actions[i];
        let action_key = self.key(i).digest()?;
        let prerequisites: Vec<_> = action
            .dependencies
            .iter()
            .map(|&n| receipts.get(n).cloned().ok_or(Error::Stale))
            .collect::<Result<_>>()?;
        let input = if action.stage == "project.case" {
            self.cases()
                .find(|c| c.case_id == action.unit_id)
                .ok_or(Error::Invalid)?
                .input_digest
                .clone()
        } else {
            versioned_digest(
                "input",
                &json!({"plan":self.binding.plan_digest,"action":action_key,
                "tree":self.tree(i),"prerequisites":prerequisites}),
            )?
        };
        let plugin = versioned_digest(
            "plugin-binding",
            &json!({"install":self.profile.plugin_install_ref,
            "input":input,"profile":self.binding.profile_digest,"action":action_key,"receipts":prerequisites}),
        )?;
        let mut step = Step {
            execution_id: opaque_id()?,
            action_key,
            stage: action.stage.to_owned(),
            request_hash: String::new(),
            input_digest: input,
            plugin_binding_digest: plugin,
            executor_version: self.profile.revision,
            ask: action.policy == Policy::Ask,
            reserve_ms: action.reserve_ms,
        };
        step.request_hash = canonical_digest(&step.request(&self.id, &self.binding.plan_digest))?;
        Ok(Request {
            step,
            prerequisites,
            challenge: None,
        })
    }
}

impl Run {
    pub fn submit(
        plan: FrozenPlan,
        request: &Submit,
        db: &mut Ledger,
        live: &impl Live,
    ) -> Result<Self> {
        let now = live.now_ms();
        check(&live.authority(), &plan)?;
        if now < 0 || now >= plan.expires || plan.expires - now < plan.required_ms as i64 {
            return Err(Error::Budget);
        }
        let mut current = plan.request(0, &[])?;
        current.step.execution_id =
            db.submit(&plan.context, &plan.record(request)?, &current.step, now)?;
        Ok(Self {
            plan,
            current: Some(current),
            receipts: Vec::new(),
            collected: [None, None],
            cases: [vec![], vec![]],
            last_time: now,
            closed: false,
        })
    }

    pub fn plan(&self) -> &FrozenPlan {
        &self.plan
    }
    pub fn current_id(&self) -> Option<&str> {
        self.current.as_ref().map(|r| r.step.execution_id.as_str())
    }
    pub fn completed_steps(&self) -> usize {
        self.receipts.len()
    }

    fn recheck(&mut self, db: &mut Ledger, live: &impl Live) -> Result<(Authority, i64)> {
        if self.closed {
            return Err(Error::Stale);
        }
        let now = live.now_ms();
        let auth = live.authority();
        let valid = check(&auth, &self.plan);
        let remaining: u64 = self.plan.actions[self.receipts.len()..]
            .iter()
            .map(|a| a.reserve_ms)
            .sum();
        if valid.is_err()
            || now < self.last_time
            || now >= self.plan.expires
            || self.plan.expires - now < remaining as i64
        {
            self.closed = true;
            db.invalidate(&self.plan.context, &self.plan.id, now.max(self.last_time))?;
            valid?;
            return Err(Error::Budget);
        }
        self.last_time = now;
        Ok((auth, now))
    }

    /// Serial graph. No downstream immutable request exists until all earlier
    /// actions have a committed receipt. A retry returns the same execution.
    pub fn prepare(&mut self, db: &mut Ledger, live: &impl Live) -> Result<String> {
        let (_, now) = self.recheck(db, live)?;
        if let Some(r) = &self.current {
            return Ok(r.step.execution_id.clone());
        }
        if self.receipts.len() == self.plan.actions.len() {
            return Err(Error::Stale);
        }
        let mut r = self.plan.request(self.receipts.len(), &self.receipts)?;
        let id = db.prepare(&self.plan.context, &self.plan.id, &r.step, now)?;
        r.step.execution_id = id.clone();
        self.current = Some(r);
        Ok(id)
    }

    pub fn inspect(&mut self, db: &mut Ledger, live: &impl Live) -> Result<Inspection> {
        let (auth, now) = self.recheck(db, live)?;
        let r = self.current.as_mut().ok_or(Error::Invalid)?;
        let stored = db.snapshot(&self.plan.context, &r.step.execution_id)?;
        if !r.step.ask
            || stored.approval.as_deref() != Some("pending")
            || stored.request_hash != r.step.request_hash
            || stored.action_key != r.step.action_key
            || stored.plan_id != self.plan.id
            || stored.slot != self.receipts.len()
        {
            return Err(Error::Denied);
        }
        let nonce = opaque_id()?;
        let expires = (now + 120_000).min(self.plan.expires);
        r.challenge = Some(Challenge {
            connection: auth.connection,
            token_hash: agent_proto::sha256(nonce.as_bytes()),
            expires,
        });
        Ok(Inspection {
            nonce,
            expires_at_ms: expires,
            execution_id: r.step.execution_id.clone(),
            request_hash: r.step.request_hash.clone(),
            plan_digest: self.plan.binding.plan_digest.clone(),
            stage: self.plan.actions[self.receipts.len()].stage,
        })
    }

    pub fn decide(
        &mut self,
        db: &mut Ledger,
        live: &impl Live,
        view: Inspection,
        decision: Decision,
    ) -> Result<()> {
        let (auth, now) = self.recheck(db, live)?;
        let r = self.current.as_mut().ok_or(Error::Stale)?;
        let c = r.challenge.as_ref().ok_or(Error::Stale)?;
        if c.token_hash != agent_proto::sha256(view.nonce.as_bytes()) {
            return Err(Error::Denied);
        }
        let c = r.challenge.take().ok_or(Error::Stale)?;
        if c.expires <= now
            || c.connection != auth.connection
            || view.expires_at_ms != c.expires
            || view.execution_id != r.step.execution_id
            || view.request_hash != r.step.request_hash
            || view.plan_digest != self.plan.binding.plan_digest
            || view.stage != self.plan.actions[self.receipts.len()].stage
        {
            return Err(Error::Stale);
        }
        let approve = matches!(decision, Decision::Approve);
        db.decide(&self.plan.context, &r.step.execution_id, approve, now)?;
        if !approve {
            self.closed = true;
        }
        Ok(())
    }

    pub fn cancel(&mut self, db: &mut Ledger, live: &impl Live) -> Result<()> {
        // Cancellation never starts work. It must still fence an outstanding
        // approval even when no new execution can fit before the deadline.
        if self.closed {
            return Err(Error::Stale);
        }
        check(&live.authority(), &self.plan)?;
        let now = live.now_ms().max(self.last_time);
        db.cancel(&self.plan.context, &self.plan.id, now)?;
        self.closed = true;
        Ok(())
    }

    pub fn advance(
        &mut self,
        db: &mut Ledger,
        live: &impl Live,
        port: &mut impl ProjectPort,
    ) -> Result<()> {
        let (_, now) = self.recheck(db, live)?;
        let i = self.receipts.len();
        let r = self.current.as_ref().ok_or(Error::Invalid)?;
        let nonce = opaque_id()?;
        let intent = Intent {
            action_key: &r.step.action_key,
            execution_id: &r.step.execution_id,
            request_hash: &r.step.request_hash,
            execution_epoch: self.plan.context.execution_epoch,
            // The sealed G0 lease is unique per execution. Epoch changes fence old leases.
            lease_generation: self.plan.context.execution_epoch,
            input_digest: &r.step.input_digest,
            prerequisite_receipts: &r.prerequisites,
            challenge_nonce: &nonce,
        };
        let claim = db.claim(
            &self.plan.context,
            &r.step.execution_id,
            &intent.digest()?,
            now,
        )?;
        let outcome = if i == 0 {
            // Local authorization has no adapter call. T3 and T5 are atomic.
            db.snapshot(&self.plan.context, &claim.execution_id)?
                .receipt_digest
                .ok_or(Error::NeedsReview)
        } else {
            let mut flight = Flight {
                plan: &self.plan,
                claim: &claim,
                request: r,
                index: i,
                intent,
                now,
            };
            match flight.dispatch(db, live, port, &mut self.collected, &mut self.cases) {
                Ok(digest) => Ok(digest),
                Err(e) => {
                    self.closed = true;
                    // A settled failure stays a failure. Everything else
                    // after T3 is uncertain and retains its reservation.
                    if db.snapshot(&self.plan.context, &claim.execution_id)?.state == "dispatched" {
                        db.uncertain(&self.plan.context, &claim, live.now_ms().max(now))?;
                    }
                    Err(e)
                }
            }
        }?;
        self.receipts.push(outcome);
        self.current = None;
        self.last_time = live.now_ms().max(now);
        Ok(())
    }

    pub(super) fn completed_cases(&self, live: &impl Live) -> Result<&[Vec<CaseReceiptV1>; 2]> {
        if self.closed || self.receipts.len() != self.plan.actions.len() {
            return Err(Error::NeedsReview);
        }
        check(&live.authority(), &self.plan)?;
        let now = live.now_ms();
        if now < self.last_time || now >= self.plan.expires {
            return Err(Error::Stale);
        }
        Ok(&self.cases)
    }

    /// G0 can compare the two complete sets. It cannot accept, publish,
    /// authorize a subsequent round or infer a file write.
    pub fn coverage(mut self, live: &impl Live) -> Result<RoundCoverage> {
        self.completed_cases(live)?;
        let cases = self
            .plan
            .cases()
            .enumerate()
            .map(|(n, c)| FrozenCase {
                case_id: c.case_id.clone(),
                required: n < self.plan.suite.required_cases.len(),
                input_digest: c.input_digest.clone(),
                comparison_revision: c.comparison_revision,
                expected_baseline: c.expected_baseline.clone(),
                expected_candidate: c.expected_candidate.clone(),
            })
            .collect();
        let [old, new] = self.collected;
        let facts = RoundFacts::from_collected_runs(
            cases,
            old.ok_or(Error::Invalid)?,
            new.ok_or(Error::Invalid)?,
        )?;
        let [baseline, candidate] = std::mem::take(&mut self.cases);
        verify_round(
            &facts,
            &RoundCasesV1 {
                binding: self.plan.binding,
                baseline,
                candidate,
            },
        )
    }
}

// All fields originate in the frozen DAG or a committed claim. Never accept
// replacement execution IDs, roots, profiles or budgets on resume.
struct Flight<'a> {
    plan: &'a FrozenPlan,
    claim: &'a Claim,
    request: &'a Request,
    index: usize,
    intent: Intent<'a>,
    now: i64,
}

impl Flight<'_> {
    fn before_io(&mut self, db: &mut Ledger, live: &impl Live) -> Result<()> {
        let now = live.now_ms();
        if now < self.now
            || now >= self.plan.expires
            || self.plan.expires.min(self.plan.deadline) - now < self.request.step.reserve_ms as i64
        {
            return Err(Error::Budget);
        }
        check(&live.authority(), self.plan)?;
        self.now = now;
        db.check_dispatch(&self.plan.context, self.claim, now)
    }

    fn dispatch(
        &mut self,
        db: &mut Ledger,
        live: &impl Live,
        port: &mut impl ProjectPort,
        collected: &mut [Option<CollectedRun>; 2],
        cases: &mut [Vec<CaseReceiptV1>; 2],
    ) -> Result<Digest> {
        let plan = self.plan;
        let step = &self.request.step;
        let action = &plan.actions[self.index];
        let spec = versioned_digest(
            "effective-spec",
            &json!({"profile":plan.binding.profile_digest,
            "action_key":step.action_key,"engine_epoch":plan.profile.engine_epoch,"tree":plan.tree(self.index)}),
        )?;
        self.before_io(db, live)?;
        let reservation = Reservation {
            action,
            execution_id: &step.execution_id,
            intent_digest: &self.claim.intent_digest,
            expected_spec: &spec,
            authority_digest: &plan.context.binding_digest,
            frozen_tree: plan.tree(self.index),
        };
        let resource = port.prepare(&reservation)?;
        if !valid_id(&resource.identity)
            || resource.engine_ref != plan.profile.engine_ref
            || resource.engine_epoch != plan.profile.engine_epoch
            || resource.effective_spec_digest != spec
        {
            return Err(Error::Stale);
        }
        let dispatch = Dispatch {
            intent_digest: &self.claim.intent_digest,
            effective_spec_digest: &spec,
            resource_identity: &resource.identity,
        };
        let dispatch_digest = dispatch.digest()?;
        self.before_io(db, live)?;
        db.observe(&plan.context, self.claim, &dispatch_digest, self.now)?;
        self.before_io(db, live)?;
        let generation = plan.profile.collector_generation;
        let slot = db.snapshot(&plan.context, &step.execution_id)?.slot;
        if slot != self.index {
            return Err(Error::Stale);
        }
        let sequence = slot as u64;
        let issuer = &plan.profile.issuer_ref;
        let result = port.execute(Ticket {
            reservation,
            action_key: &step.action_key,
            dispatch_digest: &dispatch_digest,
            request_hash: &step.request_hash,
            tree_digest: plan.tree(self.index),
            input_digest: &step.input_digest,
            prerequisites: &self.request.prerequisites,
            generation,
            sequence,
            issuer,
        })?;
        let end = live.now_ms();
        let receipt = &result.receipt;
        if end < self.now
            || receipt.started_at_ms < self.now as u64
            || receipt.ended_at_ms > end as u64
            || receipt.cleanup_state != CleanupState::Complete
            || receipt.exit_kind == ExitKind::Unknown
        {
            return Err(Error::NeedsReview);
        }
        let proof = CollectorProof {
            issuer_ref: &result.issuer,
            collector_generation: result.generation,
            sequence: result.sequence,
            receipt_digest: &result.authenticated_digest,
        };
        let observed = result.case.as_ref().map(|c| c.receipt_digest.clone());
        let facts = ReceiptFacts {
            action: plan.key(self.index),
            intent: Intent { ..self.intent },
            dispatch,
            actual_tree_digest: plan.tree(self.index),
            artifact_digest: result.artifact_readback.as_deref(),
            observations_ref: observed.as_deref(),
            issuer_ref: issuer,
            collector_generation: generation,
            sequence,
        };
        verify_receipt(&facts, &proof, receipt)?;
        let used = receipt
            .resource_usage
            .elapsed_ms
            .max(receipt.ended_at_ms - receipt.started_at_ms);
        if used > action.execution_limit_ms
            || receipt.resource_usage.peak_memory_bytes > plan.profile.limits.memory_bytes
            || receipt.resource_usage.cpu_ms
                > action.execution_limit_ms * u64::from(plan.profile.limits.vcpus)
            || receipt.resource_usage.io_bytes > 32 * 1024 * 1024 * 1024
            || end >= plan.expires
        {
            return Err(Error::Budget);
        }
        check(&live.authority(), plan)?;
        if receipt.exit_kind != ExitKind::Success {
            db.fail(
                &plan.context,
                self.claim,
                &receipt.receipt_digest,
                used,
                end,
            )?;
            return Err(Error::Invalid);
        }
        if !result.started || (action.stage == "project.case") != result.case.is_some() {
            return Err(Error::Invalid);
        }
        let side = usize::from(action.side == Side::Candidate);
        match action.stage {
            "dependency.prepare" => {
                if result.artifact_readback.as_ref() != Some(&plan.profile.dependency_digest) {
                    return Err(Error::Invalid);
                }
            }
            "project.build" => {
                collected[side] = Some(CollectedRun::from_build_receipt(
                    &plan.binding,
                    &facts,
                    &proof,
                    receipt,
                )?);
            }
            "project.case" => {
                let case = result.case.ok_or(Error::Invalid)?;
                let expected = plan
                    .cases()
                    .find(|c| c.case_id == action.unit_id)
                    .ok_or(Error::Invalid)?;
                if case.comparison_revision != expected.comparison_revision
                    || case.input_digest != expected.input_digest
                    || !case.finished
                    || !case.output_complete
                    || !case.observed_ref.as_deref().is_some_and(valid_id)
                    || !case.observed_digest.as_deref().is_some_and(hash)
                {
                    return Err(Error::Invalid);
                }
                collected[side].as_mut().ok_or(Error::Stale)?.record_case(
                    &facts,
                    &proof,
                    receipt,
                    &case,
                    result.started,
                )?;
                cases[side].push(case);
            }
            "project.diff"
                if result.artifact_readback.as_ref() == Some(&plan.binding.patch_digest) => {}
            _ => return Err(Error::Invalid),
        }
        db.finish(
            &plan.context,
            self.claim,
            &receipt.receipt_digest,
            used,
            end,
        )?;
        Ok(receipt.receipt_digest.clone())
    }
}
