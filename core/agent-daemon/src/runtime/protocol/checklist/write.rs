use super::*;

pub(super) enum Request {
    New {
        intent_ref: String,
        intent_summary: Value,
    },
    Resume(Takeover),
    Unhold {
        id: String,
        control_epoch: u64,
    },
}

// Reserve a single key, never a writer or a control lock, across the UI wait.
struct Reservation<'a>(&'a Work, String);
impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        if let Ok(mut table) = self.0.pending.lock() {
            table.remove(&self.1);
        }
    }
}
struct Window(Arc<AtomicBool>);
impl Drop for Window {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release)
    }
}
fn public_preview(intent: &local::Prepared, token: &str) -> Value {
    // The paired caller receives the stable digests. Only Lite may disclose
    // resolved local preferences, skill names and the project policy text.
    json!({"intent_ref":token,"intent_summary":intent.summary(),"request_digest":intent.request_digest()})
}
pub(super) fn rejected(digest: &str, reason: &str) -> Value {
    let code = match reason {
        "cancelled" => "cancelled",
        "idempotency_conflict" | "ERR_IDEMPOTENCY_CONFLICT" => "idempotency_conflict",
        BUSY | "busy" | "ERR_WORKERS_BUSY" => "busy",
        _ => "not_committed",
    };
    json!({"status":"rejected","request_digest":digest,"code":code})
}
impl Session<'_> {
    fn reservation_key(&self, space: &str, action: &str, key: &str) -> Result<String> {
        let domain = match action {
            "task.submit" => "r1-submit-v1",
            "dispatch.release" => "r1-dispatch-key-v1",
            "task.takeover" => "r1-takeover-key-v1",
            _ => return Err(INVALID),
        };
        Ok(local::operation_key(
            &self.actor,
            &self.state.work.owner,
            space,
            key,
            action,
            domain,
        ))
    }
    // A reader must not offer an unknown slot for manual resolution while
    // the original writer owns the key (in particular while Lite is open).
    pub(super) fn recover(
        &mut self,
        space: &str,
        action: &str,
        key: &str,
        digest: &str,
    ) -> Result<Value> {
        let reservation = self.reservation_key(space, action, key)?;
        let reserved = || {
            let table = self.state.work.pending.lock().map_err(|_| DENIED)?;
            match table.get(&reservation) {
                Some(d) if d != digest => Err("idempotency_conflict"),
                row => Ok(row.is_some()),
            }
        };
        let previous = self.lookup(space, action, key, digest)?;
        if !previous.is_null() {
            return self.view.receipt(previous);
        }
        if reserved()? {
            return Ok(json!({"status":"pending"}));
        }
        // The reservation may have been released after the WAL snapshot.
        // Read again to catch an acceptance published during that interval.
        let latest = self.lookup(space, action, key, digest)?;
        if !latest.is_null() {
            return self.view.receipt(latest);
        }
        if reserved()? {
            return Ok(json!({"status":"pending"}));
        }
        Ok(json!({"status":"unknown","request_digest":digest}))
    }
    pub(super) fn prepare(
        &mut self,
        space: String,
        input_ref: String,
        op: String,
    ) -> Result<Value> {
        self.view.inside(&space)?;
        let input = self
            .view
            .input
            .as_ref()
            .filter(|i| i.key == input_ref && i.until > Instant::now())
            .ok_or(DENIED)?;
        if let Some(i) = &self.view.intent {
            if i.input != input_ref || i.op != op || i.until <= Instant::now() {
                return Err("idempotency_conflict");
            }
            return Ok(public_preview(&i.prepared, &i.key));
        }
        let until = Instant::now() + Duration::from_secs(120);
        let intent = random(16)?;
        let p = self
            .state
            .work
            .write_with_methods(&self.actor, &space, |db| {
                db.prepare_checklist(
                    &self.actor,
                    &space,
                    input.session.as_deref(),
                    &input.text,
                    &op,
                    &intent,
                )
            })?;
        let key = random(16)?;
        let preview = public_preview(&p, &key);
        self.view.intent = Some(Intent {
            key,
            input: input_ref,
            op,
            prepared: p,
            until,
        });
        Ok(preview)
    }
    pub(super) fn lookup(
        &self,
        space: &str,
        action: &str,
        key: &str,
        digest: &str,
    ) -> Result<Value> {
        let (s, a, k, d) = (
            space.to_owned(),
            action.to_owned(),
            key.to_owned(),
            digest.to_owned(),
        );
        self.read(move |r| {
            if a == "dispatch.release" {
                r.release_receipt(&s, &k, &d)
            } else {
                r.operation_get(&s, &a, &k, &d)
            }
        })
    }
    pub(super) fn commit(
        &mut self,
        space: &str,
        key: &str,
        digest: &str,
        action: &'static str,
        request: Result<Request>,
    ) -> Result<Value> {
        self.view.inside(space)?;
        let work = &self.state.work;
        // A missing ephemeral reference can reject a new operation, never
        // negate a prior acceptance or a concurrent attempt with the same key.
        let prior = |session: &mut Self| -> Result<Option<Value>> {
            let previous = match session.lookup(space, action, key, digest) {
                Ok(v) if v.is_null() => return Ok(None),
                Ok(v) => v,
                // Only a direct write attempt gets these admission errors.
                // A failed recovery read remains inconclusive.
                Err(e @ (BUSY | "busy" | "ERR_WORKERS_BUSY")) => {
                    return Ok(Some(rejected(digest, e)))
                }
                Err(e @ "ERR_IDEMPOTENCY_CONFLICT") if action != "dispatch.release" => {
                    return Ok(Some(rejected(digest, e)))
                }
                Err(e) => return Err(e),
            };
            if let Request::Unhold { id, .. } = request.as_ref().map_err(|e| *e)? {
                if previous["task_id"] != *id {
                    return Err("idempotency_conflict");
                }
            }
            session.view.receipt(previous).map(Some)
        };
        if let Some(reply) = prior(self)? {
            return Ok(reply);
        }
        let reservation = self.reservation_key(space, action, key)?;
        {
            let mut table = work.pending.lock().map_err(|_| DENIED)?;
            if let Some(d) = table.get(&reservation) {
                if d != digest {
                    return Ok(rejected(digest, "idempotency_conflict"));
                }
                return Ok(json!({"status":"pending"}));
            }
            table.insert(reservation.clone(), digest.into());
        }
        let _reservation = Reservation(work, reservation);
        if let Some(reply) = prior(self)? {
            return Ok(reply);
        }
        // Only this owner can certify rejection. Both lookups have ruled
        // out replay and all three writers must call consume before COMMIT.
        // Once COMMIT is possible, even a familiar error is inconclusive.
        let mut commit_possible = false;
        let outcome = request
            .and_then(|r| self.write_reserved(space, key, action, digest, r, &mut commit_possible));
        match outcome {
            Err(e) if !commit_possible => Ok(rejected(digest, e)),
            other => other,
        }
    }
    fn write_reserved(
        &mut self,
        space: &str,
        key: &str,
        action: &'static str,
        digest: &str,
        request: Request,
        commit_possible: &mut bool,
    ) -> Result<Value> {
        let a = &self.actor;
        let work = &self.state.work;
        let mut deadline = Instant::now() + Duration::from_secs(120);
        let mut intent = None;
        let data = match &request {
            Request::New {
                intent_ref,
                intent_summary,
            } => {
                let i = self
                    .view
                    .intent
                    .take()
                    .filter(|i| {
                        i.until > Instant::now()
                            && i.key == *intent_ref
                            && i.op == key
                            && i.prepared.request_digest() == digest
                            && i.prepared.summary() == intent_summary
                    })
                    .ok_or(DENIED)?;
                deadline = deadline.min(i.until);
                let data = i.prepared.preview();
                intent = Some(i.prepared);
                data
            }
            Request::Unhold { id, control_epoch } => {
                let (s, id, k) = (space.to_owned(), id.clone(), key.to_owned());
                let v = self.read(move |r| r.inspect_release(&s, &id, &k))?;
                if v["control_epoch"] != *control_epoch || v["request_digest"] != digest {
                    return Err("idempotency_conflict");
                }
                v
            }
            Request::Resume(t) => {
                let input = t.clone();
                self.read(move |r| r.takeover_preview(&input))?
            }
        };
        if self.view.leases.len() >= 16 {
            return Err(BUSY);
        }
        let _budget = self.state.limits.queued(32768)?;
        let waiting = Window(Arc::new(AtomicBool::new(true)));
        let ask = lite::LocalDecision {
            caller: a,
            grant: &self.grant,
            pid: self.pid,
            space,
            op_key: key,
            digest,
            data: &data,
            action,
        };
        let response = self.state.lite.local(ask, waiting.0.clone(), deadline)?;
        let seal = loop {
            a.check()?;
            if !self.state.open() || Instant::now() >= deadline {
                return Err("cancelled");
            }
            match response.recv_timeout(Duration::from_millis(40)) {
                Ok(v) => break v,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return Err("cancelled"),
            }
        };
        self.state.pins.verify()?;
        let consume = || {
            if !self.state.open() {
                return Err("cancelled");
            }
            seal.consume_task(a, action, digest)?;
            *commit_possible = true;
            Ok(())
        };
        let (receipt, lease) =
            work.write_with_methods(a, space, |db| match (&request, &intent) {
                (Request::New { .. }, Some(p)) => db.submit_checklist(a, p, consume),
                (Request::Unhold { id, control_epoch }, None) => db
                    .release_checklist(space, id, key, digest, *control_epoch, consume)
                    .map(|v| (v, None)),
                (Request::Resume(t), None) => db.checklist_takeover(t, consume),
                _ => Err(DENIED),
            })?;
        // A transaction-level replay can return an existing receipt without
        // consuming the seal. Later projection failures must not reject it.
        *commit_possible = true;
        drop(waiting);
        #[cfg(test)]
        if lease.is_some() {
            work.accepted.lock().unwrap().push((
                space.into(),
                action.into(),
                key.into(),
                digest.into(),
            ));
        }
        #[cfg(test)]
        if work.lose_reply.swap(false, Ordering::AcqRel) {
            a.disconnect();
            return Err(DENIED);
        }
        let mut reply = self.view.receipt(receipt)?;
        if let Some(lease) = lease {
            let id = reply["task_id"].as_str().ok_or(DENIED)?;
            // Execution failure must never undo or obscure durable acceptance.
            // This second transaction has its own claim and checks the lease.
            let advanced =
                work.write_with_methods(a, space, |db| db.checklist_advance(space, id, &lease));
            self.view
                .leases
                .insert(lease.run_ref.clone(), lease.control_epoch);
            reply["foreground"] = json!(lease);
            if advanced.is_err() {
                reply["execution"] = json!("check_status");
            }
        }
        Ok(reply)
    }
}
