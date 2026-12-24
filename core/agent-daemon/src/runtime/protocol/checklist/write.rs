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
impl Session<'_> {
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
        let p = self.state.work.write(&self.actor, |db| {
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
        request: Request,
    ) -> Result<Value> {
        self.view.inside(space)?;
        let (action, domain) = match &request {
            Request::New { .. } => ("task.submit", "r1-submit-v1"),
            Request::Unhold { .. } => ("dispatch.release", "r1-dispatch-key-v1"),
            Request::Resume(_) => ("task.takeover", "r1-takeover-key-v1"),
        };
        let a = &self.actor;
        let work = &self.state.work;
        if let Request::Resume(t) = &request {
            t.verify(a, &work.owner)?;
        }
        // Neither a lookup hit nor a failed read may recreate an intent.
        let previous = self.lookup(space, action, key, digest)?;
        if !previous.is_null() {
            if let Request::Unhold { id, .. } = &request {
                if previous["task_id"] != *id {
                    return Err("idempotency_conflict");
                }
            }
            return self.view.receipt(previous);
        }
        let reservation = local::operation_key(a, &work.owner, space, key, action, domain);
        {
            let mut table = work.pending.lock().map_err(|_| DENIED)?;
            if let Some(d) = table.get(&reservation) {
                if d != digest {
                    return Err("idempotency_conflict");
                }
                return Ok(json!({"status":"pending"}));
            }
            table.insert(reservation.clone(), digest.into());
        }
        let _reservation = Reservation(work, reservation);
        let previous = self.lookup(space, action, key, digest)?;
        if !previous.is_null() {
            if let Request::Unhold { id, .. } = &request {
                if previous["task_id"] != *id {
                    return Err("idempotency_conflict");
                }
            }
            return self.view.receipt(previous);
        }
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
                Err(_) => {
                    return Ok(
                        json!({"status":"rejected","request_digest":digest,"code":"cancelled"}),
                    )
                }
            }
        };
        self.state.pins.verify()?;
        let consume = || {
            if !self.state.open() {
                return Err("cancelled");
            }
            seal.consume_task(a, action, digest)
        };
        let (receipt, lease) = work.write(a, |db| match (&request, &intent) {
            (Request::New { .. }, Some(p)) => db.submit_checklist(a, p, consume),
            (Request::Unhold { id, control_epoch }, None) => db
                .release_checklist(space, id, key, digest, *control_epoch, consume)
                .map(|v| (v, None)),
            (Request::Resume(t), None) => db.checklist_takeover(t, consume),
            _ => Err(DENIED),
        })?;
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
            let advanced = work.write(a, |db| db.checklist_advance(space, id, &lease));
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
