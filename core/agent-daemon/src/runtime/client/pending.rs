//! Per-caller recovery slots. No user text, proofs, ephemeral references or task copies.
use super::*;
use crate::personal::vault::secure;
use serde::{Deserialize, Serialize};
use std::fs;
use zeroize::Zeroizing;

const DIR: &str = "pending-native-v1";
const FAILURE: &str = "pending_unavailable";
const CONFLICT: &str = "idempotency_conflict";

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::runtime) struct PendingOperation {
    client_id: String,
    scope_id: String,
    pub op_key: String,
    registration_ref: String,
    scope_ref: String,
    pub action: String,
    pub request_digest: String,
    created_at: i64,
}

impl PendingOperation {
    // A confirmation identifies this exact saved request, including its registration
    // and creation time. Never use a file name or a bare operation key as consent.
    pub(in crate::runtime) fn slot(&self) -> String {
        agent_proto::digest(&("r1-pending-ref-v1", self))
    }
}

pub(in crate::runtime) struct Journal<'a> {
    application: bool,
    client: &'a str,
    scope: &'a str,
    registration: &'a str,
    space: &'a str,
    config: &'a Config,
}
impl<'a> Journal<'a> {
    pub fn new(config: &'a Config, session: &'a Value, project: &'a Value) -> Result<Self> {
        Ok(Self {
            application: false,
            client: id(session, "client_id", 64)?,
            scope: id(project, "scope_id", 64)?,
            registration: id(session, "registration_id", 32)?,
            space: id(project, "space", 32)?,
            config,
        })
    }
    pub(in crate::runtime) fn application(
        config: &'a Config,
        client: &'a str,
        scope: &'a str,
        registration: &'a str,
        config_ref: &'a str,
    ) -> Result<Self> {
        if client != crate::runtime::application::ROLE
            || !hex(scope, 64)
            || !hex(registration, 32)
            || !hex(config_ref, 64)
        {
            return Err(INVALID);
        }
        Ok(Self {
            application: true,
            client,
            scope,
            registration,
            space: config_ref,
            config,
        })
    }
    fn check(&self, op: &PendingOperation) -> Result<()> {
        if op.client_id != self.client
            || op.scope_id != self.scope
            || op.registration_ref != self.registration
            || op.scope_ref != self.space
            || !matches!(
                (self.application, op.action.as_str()),
                (true, "settings.locale.set")
                    | (false, "task.submit" | "task.takeover" | "dispatch.release")
            )
            || !hex(&op.request_digest, 64)
            || !hex(&op.op_key, 32)
            || op.created_at <= 0
        {
            return Err(CONFLICT);
        }
        Ok(())
    }
    // Reuse the NTFS private-root lock on the journal namespace, never the project
    // root. No guard or SQLite handle survives a call to save, read_all or clear.
    fn locked<T>(&self, f: impl FnOnce(&Path, root::RootKey) -> Result<T>) -> Result<T> {
        let app = root::key(&root::directory(&self.config.path)?)?;
        let p = self.config.path.join(if self.application {
            "pending-application-v1"
        } else {
            DIR
        });
        let _parent = root::private(&p)?;
        let p = p.join(agent_proto::digest(&(
            "r1-pending-scope-v1",
            self.client,
            self.scope,
        )));
        let _dir = root::private(&p)?;
        let namespace = Root::resolve(&p)?;
        let until = Instant::now() + Duration::from_secs(1);
        let _guard = loop {
            match namespace.lock() {
                Err(BUSY) if Instant::now() < until => std::thread::sleep(Duration::from_millis(5)),
                other => break other?,
            }
        };
        f(&p, app)
    }
    fn slot(key: &str) -> String {
        agent_proto::digest(&("r1-pending-key-v1", key))
    }
    fn crypt(&self, app: root::RootKey, slot: &str, buf: &[u8], seal: bool) -> Result<Vec<u8>> {
        let purpose = agent_proto::digest(&(
            "r1-pending-native-v1",
            app.0,
            app.1,
            self.client,
            self.scope,
            self.registration,
            self.space,
            slot,
        ));
        secure::dpapi(buf, purpose.as_bytes(), seal).map_err(|_| FAILURE)
    }
    fn read(&self, dir: &Path, app: root::RootKey, slot: &str) -> Result<PendingOperation> {
        if !hex(slot, 64) {
            return Err(FAILURE);
        }
        let bytes = root::read(&dir.join(slot), 4096)?;
        let data = Zeroizing::new(self.crypt(app, slot, &bytes, false)?);
        let op: PendingOperation = serde_json::from_slice(&data).map_err(|_| FAILURE)?;
        self.check(&op)?;
        if Self::slot(&op.op_key) != slot {
            return Err(CONFLICT);
        }
        Ok(op)
    }
    pub fn read_all(&self) -> Result<Vec<PendingOperation>> {
        self.locked(|dir, app| {
            let mut records = vec![];
            for entry in dir.read_dir().map_err(|_| FAILURE)? {
                let name = entry
                    .map_err(|_| FAILURE)?
                    .file_name()
                    .into_string()
                    .map_err(|_| FAILURE)?;
                if name == "centaurus.lock" || name.strip_suffix(".tmp").is_some_and(|s| hex(s, 32))
                {
                    continue;
                }
                records.push(self.read(dir, app, &name)?);
            }
            records.sort_by_key(|op| op.created_at);
            Ok(records)
        })
    }
    // A matching existing record is only a reason to query the original ledger.
    pub fn save(&self, action: &str, key: &str, digest: &str) -> Result<(PendingOperation, bool)> {
        let mut op = PendingOperation {
            client_id: self.client.into(),
            scope_id: self.scope.into(),
            op_key: key.into(),
            registration_ref: self.registration.into(),
            scope_ref: self.space.into(),
            action: action.into(),
            request_digest: digest.into(),
            created_at: registry::now()?,
        };
        self.check(&op)?;
        self.locked(|dir, app| {
            let slot = Self::slot(key);
            let dst = dir.join(&slot);
            if root::exists(&dst)? {
                let old = self.read(dir, app, &slot)?;
                op.created_at = old.created_at;
                return if old == op {
                    Ok((old, false))
                } else {
                    Err(CONFLICT)
                };
            }
            let data = Zeroizing::new(serde_json::to_vec(&op).map_err(|_| FAILURE)?);
            let cipher = self.crypt(app, &slot, &data, true)?;
            let tmp = dir.join(format!("{}.tmp", random(16)?));
            root::fresh(&tmp, &cipher)?;
            if secure::publish(&tmp, &dst, false).is_err() {
                let _ = fs::remove_file(&tmp);
                return Err(FAILURE);
            }
            let saved = self.read(dir, app, &slot)?;
            if saved != op {
                return Err(CONFLICT);
            }
            Ok((saved, true))
        })
    }
    // Keep this ciphertext readable but not deletable during the first send.
    // No directory mutex is retained. Windows releases the pin on process exit.
    pub fn pin(&self, op: &PendingOperation) -> Result<fs::File> {
        self.check(op)?;
        self.locked(|dir, app| {
            let slot = Self::slot(&op.op_key);
            let file = root::checked(&dir.join(&slot))?;
            if self.read(dir, app, &slot)? != *op {
                return Err(CONFLICT);
            }
            Ok(file)
        })
    }
    pub fn clear(&self, op: &PendingOperation) -> Result<()> {
        self.check(op)?;
        self.locked(|dir, app| {
            let slot = Self::slot(&op.op_key);
            let dst = dir.join(&slot);
            if !root::exists(&dst)? {
                return Ok(());
            }
            if self.read(dir, app, &slot)? != *op {
                return Err(CONFLICT);
            }
            fs::remove_file(&dst).map_err(|_| FAILURE)
        })
    }
}
