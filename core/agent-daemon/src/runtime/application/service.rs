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
impl Request {
    // Bind a definitive write refusal to this exact signed request, including
    // its operation key and the one-use pipe challenge.
    pub fn write_digest(&self) -> Option<String> {
        matches!(self.action, Action::Set { .. })
            .then(|| agent_proto::digest(&("application-write-v1", self)))
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RestoreProof {
    signature: String,
}
impl RestoreProof {
    pub fn sign(challenge: &str, key: &Ed25519KeyPair) -> Result<Self> {
        if !hex(challenge, 64) {
            return Err(DENIED);
        }
        Ok(Self {
            signature: B64.encode(key.sign(challenge.as_bytes()).as_ref()),
        })
    }
}
fn verify(key: &str, challenge: &str, signature: &str) -> Result<()> {
    let public = B64.decode(key).map_err(|_| DENIED)?;
    if public.len() != 32 || B64.encode(&public) != key {
        return Err(DENIED);
    }
    UnparsedPublicKey::new(&ED25519, public)
        .verify(
            challenge.as_bytes(),
            &B64.decode(signature).map_err(|_| DENIED)?,
        )
        .map_err(|_| DENIED)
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
    pub followers: Mutex<watch::Followers>,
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
        // Cancel any readback from the departed writer before taking over.
        app.observer.lock().map_err(|_| FAILED)?.take();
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
            followers: Default::default(),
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
        proof: String,
        pid: u32,
        request: &Request,
        alive: &impl Fn() -> bool,
        respond: impl FnOnce(&str) -> Result<RestoreProof>,
    ) -> Result<Grant> {
        let key = request.key.as_str();
        let restore = matches!(request.action, Action::Restore);
        if request.registration.is_some() {
            return Err(DENIED);
        }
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
        // The initial request proves the key, endpoints and writer epoch but
        // does not identify the frozen grant. Bind Lite to its second proof.
        let proof = if let Some(g) = &old {
            if prior.as_ref() != Some(g) {
                return Err(DENIED);
            }
            let challenge = agent_proto::digest(&(
                "application-restore-v1",
                &proof,
                random(32)?,
                &self.scope.id,
                &g.id,
                g.epoch,
                g.until,
                db::CAPABILITIES,
            ));
            let response = respond(&challenge)?;
            verify(key, &challenge, &response.signature)?;
            if !self.open() || !alive() || self.db()?.current(Some(key))?.as_ref() != Some(g) {
                return Err(DENIED);
            }
            challenge
        } else {
            proof
        };
        let live = Lifetime(Arc::new(AtomicBool::new(true)));
        let remaining = until.saturating_sub(now()?).clamp(0, 120_000);
        if remaining == 0 {
            return Err("cancelled");
        }
        let end = Instant::now() + Duration::from_millis(remaining as u64);
        let approval = self.lite.application_pairing(
            lite::Pairing {
                project: None,
                instance_epoch: &c.epoch,
                connection_id: &c.nonce,
                proof: &proof,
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
        self.followers.lock().map_err(|_| FAILED)?.clear();
        self.lite.set_locale(&db.language()?);
        Ok(grant)
    }

    pub fn handle(
        &self,
        c: Challenge,
        r: Request,
        client: Identity,
        live: &AtomicBool,
        respond: impl FnOnce(&str) -> Result<RestoreProof>,
    ) -> Result<Reply> {
        let alive = || live.load(Ordering::Acquire);
        if !self.open() || !alive() || c.epoch != self.epoch {
            return Err(DENIED);
        }
        let key = &r.key;
        let proof = c.digest(&self.scope, client, transport::own()?, &r);
        verify(key, &proof, &r.signature)?;
        let command = match r.action {
            Action::Pair | Action::Restore => {
                self.pair(&c, proof, client.0, &r, &alive, respond)?;
                Action::Get
            }
            command => command,
        };
        // Only this authenticated, pre-transaction check can translate every
        // Set failure to a definitive refusal. Never translate lost replies.
        let writing = matches!(command, Action::Set { .. });
        let authorize = || {
            let db = self.db()?;
            let grant = db.current(Some(key))?.ok_or(REQUIRED)?;
            if !self.open()
                || !alive()
                || r.registration.as_ref().is_some_and(|id| id != &grant.id)
                || ((writing || matches!(command, Action::Subscribe { .. }))
                    && r.registration.is_none())
            {
                return Err(DENIED);
            }
            if grant.state == "revoked" {
                return Err(REQUIRED);
            }
            if !matches!(command, Action::Revoke) {
                if grant.until <= now()? {
                    return Err(REQUIRED);
                }
                if grant.state == "frozen" {
                    return Err(RESTORE);
                }
            }
            Ok((db, grant))
        };
        let (mut db, grant) = authorize().map_err(|e| if writing { NOT_COMMITTED } else { e })?;
        let value = if let Action::Subscribe { suffix } = &command {
            // Authenticate both ends with no database guard held. Recheck
            // the exact grant before atomically arming and taking a snapshot.
            drop(db);
            let sink = watch::Sink::connect(suffix, client, &grant)?;
            let (mut db, current) = authorize()?;
            if current != grant {
                return Err(DENIED);
            }
            self.followers.lock().map_err(|_| FAILED)?.insert(sink)?;
            let (value, _) = db.perform(key, &grant, &Action::Get, || self.open() && alive())?;
            return Ok(Reply {
                id: grant.id,
                until: grant.until,
                value,
            });
        } else if matches!(command, Action::Revoke) {
            self.updates.lock().map_err(|_| FAILED)?.grant = None;
            self.lite.set_locale("zh-CN");
            db.revoke(key, &grant)?;
            self.followers.lock().map_err(|_| FAILED)?.clear();
            json!({"revoked":true})
        } else {
            let (value, changed) = db.perform(key, &grant, &command, || self.open() && alive())?;
            if changed {
                let revision = value["result_revision"].as_u64().ok_or(FAILED)?;
                let mut updates = self.updates.lock().map_err(|_| FAILED)?;
                updates.apply(
                    &self.lite,
                    value["result_locale"].as_str().ok_or(FAILED)?,
                    revision,
                );
                updates.emit(&grant.id, revision);
                drop(updates);
                // Notification delivery cannot turn a committed save into
                // a failed write. Every callback uses PIPE_NOWAIT.
                if let Ok(mut followers) = self.followers.lock() {
                    followers.emit(&grant, revision);
                }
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
