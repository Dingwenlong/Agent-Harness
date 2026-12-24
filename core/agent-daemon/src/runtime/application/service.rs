use super::*;

type Identity = (u32, u64);
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    key: String,
    registration: Option<String>,
    action: Action,
    signature: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Reply {
    pub id: String,
    pub until: i64,
    pub value: Value,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Challenge {
    pub epoch: String,
    pub nonce: String,
}
impl Challenge {
    pub fn new(epoch: &str) -> Result<Self> {
        Ok(Self {
            epoch: epoch.into(),
            nonce: random(32)?,
        })
    }
    fn digest(&self, scope: &Scope, client: Identity, server: Identity, r: &Request) -> String {
        agent_proto::digest(&(
            "application-proof-v1",
            &scope.id,
            ROLE,
            &self.epoch,
            &self.nonce,
            client,
            server,
            &r.key,
            &r.registration,
            &r.action,
        ))
    }
    pub fn sign(
        &self,
        scope: &Scope,
        key: &Ed25519KeyPair,
        action: Action,
        registration: Option<&str>,
        server: Identity,
    ) -> Result<Request> {
        let mut r = Request {
            key: B64.encode(key.public_key().as_ref()),
            registration: registration.map(String::from),
            action,
            signature: String::new(),
        };
        let msg = self.digest(scope, transport::own()?, server, &r);
        r.signature = B64.encode(key.sign(msg.as_bytes()).as_ref());
        Ok(r)
    }
}
pub(super) struct Writer {
    pub scope: Arc<Scope>,
    pub db: Mutex<db::Database>,
    pub epoch: String,
    pub lite: Arc<lite::Lite>,
    pub stop: AtomicBool,
    pub updates: Arc<Mutex<Updates>>,
    pairing: AtomicBool,
}
struct Busy<'a>(&'a AtomicBool);
impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release)
    }
}
struct Lifetime(Arc<AtomicBool>);
impl Drop for Lifetime {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release)
    }
}
impl Writer {
    pub fn start(app: &Inner, epoch: &str) -> Result<Self> {
        let db = db::Database::open(app.scope.clone(), epoch)?;
        if db
            .current(None)?
            .is_some_and(|g| g.state == "active" && g.until > now().unwrap_or(i64::MAX))
        {
            app.lite.set_locale(&db.language()?);
        } else {
            app.lite.set_locale("zh-CN");
        }
        Ok(Self {
            scope: app.scope.clone(),
            db: Mutex::new(db),
            epoch: epoch.into(),
            lite: app.lite.clone(),
            updates: app.updates.clone(),
            stop: false.into(),
            pairing: false.into(),
        })
    }
    pub fn open(&self) -> bool {
        !self.stop.load(Ordering::Acquire)
    }
    fn db(&self) -> Result<std::sync::MutexGuard<'_, db::Database>> {
        self.db.lock().map_err(|_| FAILED)
    }
    // A successful pairing never transfers workspace rights. Serialize only
    // challenges, not the writer or configuration lock, across user input.
    fn pair(
        &self,
        c: &Challenge,
        proof: &str,
        pid: u32,
        key: &str,
        restore: bool,
        alive: &impl Fn() -> bool,
    ) -> Result<Grant> {
        if self.pairing.swap(true, Ordering::AcqRel) {
            return Err(BUSY);
        }
        let _busy = Busy(&self.pairing);
        let db = self.db()?;
        let prior = db.current(None)?;
        let old = db.current(Some(key))?;
        drop(db);
        let until = match old.as_ref() {
            Some(g) if g.state == "frozen" && restore && g.until > now()? => g.until,
            Some(g) if g.state == "active" && g.until > now()? && !restore => return Ok(g.clone()),
            Some(g) if g.state == "frozen" && g.until > now()? => return Err(RESTORE),
            _ if restore => return Err(REQUIRED),
            Some(_) => return Err(REKEY),
            None => now()? + registry::TTL,
        };
        if !self.open() || !alive() {
            return Err(DENIED);
        }
        let live = Lifetime(Arc::new(AtomicBool::new(true)));
        let end = Instant::now() + Duration::from_secs(120);
        let approval = self.lite.application_pairing(
            lite::Pairing {
                instance_epoch: &c.epoch,
                connection_id: &c.nonce,
                proof,
                workspace: &self.scope.id,
                pid,
                public_key: key,
                restore: old.as_ref(),
                current: prior.as_ref(),
                valid_until: until,
            },
            live.0.clone(),
            end,
        )?;
        let receipt = loop {
            if !self.open() || !alive() || Instant::now() >= end {
                return Err("cancelled");
            }
            match approval.recv_timeout(Duration::from_millis(30)) {
                Ok(r) => break r,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return Err("cancelled"),
            }
        };
        if !self.open() || !alive() {
            return Err("cancelled");
        }
        let mut db = self.db()?;
        // Only atomic state and the one-shot receipt are checked in the transaction.
        let grant = db.pair(key, prior.as_ref(), restore, until, || {
            self.open() && alive() && receipt.approved()
        })?;
        self.lite.set_locale(&db.language()?);
        Ok(grant)
    }

    pub fn handle(
        &self,
        c: Challenge,
        r: Request,
        client: Identity,
        live: &AtomicBool,
    ) -> Result<Reply> {
        let alive = || live.load(Ordering::Acquire);
        if !self.open() || !alive() || c.epoch != self.epoch {
            return Err(DENIED);
        }
        let key = &r.key;
        let public = B64.decode(key).map_err(|_| DENIED)?;
        if public.len() != 32 || B64.encode(&public) != *key {
            return Err(DENIED);
        }
        let proof = c.digest(&self.scope, client, transport::own()?, &r);
        UnparsedPublicKey::new(&ED25519, public)
            .verify(
                proof.as_bytes(),
                &B64.decode(&r.signature).map_err(|_| DENIED)?,
            )
            .map_err(|_| DENIED)?;
        let (grant, command) = match r.action {
            Action::Pair | Action::Restore => {
                let grant = self.pair(
                    &c,
                    &proof,
                    client.0,
                    key,
                    matches!(r.action, Action::Restore),
                    &alive,
                )?;
                (grant, Action::Get)
            }
            command => (self.db()?.current(Some(key))?.ok_or(REQUIRED)?, command),
        };
        if !self.open() || !alive() || r.registration.as_ref().is_some_and(|id| id != &grant.id) {
            return Err(DENIED);
        }
        let mut db = self.db()?;
        let value = if matches!(command, Action::Revoke) {
            if grant.state == "revoked" {
                return Err(REQUIRED);
            }
            self.updates.lock().map_err(|_| FAILED)?.grant = None;
            self.lite.set_locale("zh-CN");
            db.revoke(key, &grant)?;
            json!({"revoked":true})
        } else {
            if grant.until <= now()? || grant.state == "revoked" {
                return Err(REQUIRED);
            }
            if grant.state == "frozen" {
                return Err(RESTORE);
            }
            if matches!(command, Action::Set { .. }) && r.registration.is_none() {
                return Err(DENIED);
            }
            let (value, changed) = db.perform(key, &grant, &command, || self.open() && alive())?;
            if changed {
                self.lite
                    .set_locale(value["result_locale"].as_str().ok_or(FAILED)?);
                self.updates
                    .lock()
                    .map_err(|_| FAILED)?
                    .emit(&grant.id, value["result_revision"].as_u64().ok_or(FAILED)?);
            }
            value
        };
        drop(db);
        if !self.open() || !alive() {
            return Err(DENIED);
        }
        Ok(Reply {
            id: grant.id,
            until: grant.until,
            value,
        })
    }
}
