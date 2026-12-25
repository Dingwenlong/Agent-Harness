//! One application configuration, one lock owner. Never attach a workspace DB.
use super::*;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};

const DB: &str = "preferences-v1.sqlite3";
pub(super) const CAPABILITIES: &str =
    "settings.locale.get,settings.locale.set,settings.locale.changed,operation.get,client.revoke";
const SCHEMA: &str = include_str!("preferences.sql");
const COLUMNS: &str = "SELECT op_ref,status,result_revision,result_locale FROM locale_receipts";

pub(super) struct Database {
    conn: Connection,
    scope: Arc<Scope>,
    path: PathBuf,
    pin: File,
    epoch: String,
    blocked: bool,
}

fn read(conn: &Connection) -> Result<Value> {
    conn.query_row("SELECT ui_locale,revision FROM locale_settings", [], |r| {
        Ok(json!({"uiLocale":r.get::<_,String>(0)?,"revision":r.get::<_,i64>(1)?}))
    })
    .map_err(|_| FAILED)
}
fn lookup(db: &Connection, key: Option<&str>) -> Result<Option<Grant>> {
    let record = db
        .query_row(
            "SELECT registration_id,auth_epoch,valid_until,state,capabilities FROM app_clients
        WHERE client_id=?1 AND ((?2 IS NULL AND state!='revoked') OR public_key=?2)",
            params![ROLE, key],
            |r| {
                let grant = Grant {
                    project: None,
                    history: false,
                    checklist: false,
                    id: r.get(0)?,
                    epoch: r.get(1)?,
                    until: r.get(2)?,
                    state: r.get(3)?,
                };
                Ok((grant, r.get::<_, String>(4)?))
            },
        )
        .optional()
        .map_err(|_| FAILED)?;
    match record {
        Some((grant, scope)) if scope == CAPABILITIES => Ok(Some(grant)),
        Some(_) => Err(DENIED),
        None => Ok(None),
    }
}
fn receipt(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    Ok(
        json!({"op_ref":row.get::<_,String>(0)?,"status":row.get::<_,String>(1)?,
        "result_revision":row.get::<_,i64>(2)?,"result_locale":row.get::<_,String>(3)?}),
    )
}
fn find(db: &Connection, s: &Scope, id: &str, key: &str, digest: &str) -> Result<Option<Value>> {
    db.query_row(
        "SELECT op_ref,status,result_revision,result_locale,request_digest FROM locale_receipts
          WHERE user_key=? AND config_id=? AND registration_id=? AND action=? AND op_key=?",
        params![s.user, s.config_id, id, SET, key],
        |r| Ok((receipt(r)?, r.get::<_, String>(4)?)),
    )
    .optional()
    .map_err(|_| FAILED)?
    .map(|(value, d)| {
        if d == digest {
            Ok(value)
        } else {
            Err(CONFLICT)
        }
    })
    .transpose()
}
// Only a certified application-level source may supply a legacy value. p21
// had none. A failed read must stop before creating either the file or witness.
pub(super) fn initial(source: Result<Option<&str>>) -> Result<(&str, &'static str)> {
    Ok(match source? {
        None => ("zh-CN", "absent"),
        Some(v @ ("zh-CN" | "en" | "zh-TW")) => (v, "imported"),
        Some(_) => ("zh-CN", "invalid"),
    })
}
impl Database {
    #[cfg(test)]
    pub(super) fn inject(&self, sql: &str) {
        assert!(self.scope.config.isolated);
        self.conn.execute_batch(sql).unwrap()
    }
    pub(super) fn open(scope: Arc<Scope>, epoch: &str) -> Result<Self> {
        // p21 has no certified application-level language preference.
        Self::open_with_legacy(scope, epoch, || Ok(None))
    }
    pub(super) fn open_with_legacy<'a>(
        scope: Arc<Scope>,
        epoch: &str,
        read_legacy: impl FnOnce() -> Result<Option<&'a str>>,
    ) -> Result<Self> {
        let base = &scope.config.path;
        let path = base.join(DB);
        let marker = base.join("preferences.bound");
        let first = !root::exists(&marker)?;
        let initial = if first {
            Some(initial(read_legacy())?)
        } else {
            None
        };
        if first {
            for suffix in ["", "-wal", "-shm", "-journal"] {
                if root::exists(&base.join(format!("{DB}{suffix}")))? {
                    return Err(FAILED);
                }
            }
            root::fresh(&marker, scope.id.as_bytes())?;
            root::fresh(&path, &[])?;
        } else if root::read(&marker, 64)? != scope.id.as_bytes() {
            return Err(FAILED);
        }
        root::check_db(base, DB)?;
        let pin = root::checked(&path)?;
        let mut conn = Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|_| FAILED)?;
        conn.execute_batch("PRAGMA foreign_keys=ON;PRAGMA trusted_schema=OFF;PRAGMA busy_timeout=2000;PRAGMA synchronous=FULL;").map_err(|_|FAILED)?;
        if first {
            conn.execute_batch("PRAGMA journal_mode=WAL;")
                .map_err(|_| FAILED)?;
        }
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| FAILED)?;
        if let Some((locale, legacy)) = initial {
            tx.execute_batch(SCHEMA).map_err(|_| FAILED)?;
            tx.execute(
                "INSERT INTO app_writer_state VALUES(?,?,?,0)",
                params![scope.user, scope.config_id, epoch],
            )
            .map_err(|_| FAILED)?;
            tx.execute(
                "INSERT INTO locale_settings VALUES(?,?,?,1,?)",
                params![scope.user, scope.config_id, locale, legacy],
            )
            .map_err(|_| FAILED)?;
        } else {
            let expected = Connection::open_in_memory().map_err(|_| FAILED)?;
            expected.execute_batch(SCHEMA).map_err(|_| FAILED)?;
            if registry::definition(&tx).map_err(|_| FAILED)?
                != registry::definition(&expected).map_err(|_| FAILED)?
            {
                return Err(FAILED);
            }
            let clean:bool=tx.query_row("SELECT clean_shutdown FROM app_writer_state WHERE user_key=? AND config_id=?
              AND (SELECT count(*) FROM app_writer_state)=1 AND (SELECT count(*) FROM locale_settings)=1
              AND (SELECT user_version FROM pragma_user_version)=1 AND (SELECT journal_mode FROM pragma_journal_mode)='wal'
              AND (SELECT integrity_check FROM pragma_integrity_check LIMIT 1)='ok'
              AND NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",params![scope.user,scope.config_id],|r|r.get(0)).map_err(|_|FAILED)?;
            if !clean {
                tx.execute("UPDATE app_clients SET state='frozen',auth_epoch=auth_epoch+1 WHERE state='active'",[]).map_err(|_|FAILED)?;
            }
            tx.execute(
                "UPDATE app_writer_state SET clean_shutdown=0,writer_epoch=?",
                [epoch],
            )
            .map_err(|_| FAILED)?;
        }
        tx.commit().map_err(|_| FAILED)?;
        let db = Self {
            conn,
            scope,
            path,
            pin,
            epoch: epoch.into(),
            blocked: false,
        };
        let replica = db.reader(false)?;
        if let Some((locale, legacy)) = initial {
            replica.query_row("SELECT 1 FROM locale_settings WHERE revision=1 AND ui_locale=? AND legacy_state=?",
                [locale,legacy],|_|Ok(())).map_err(|_|FAILED)?;
        }
        Ok(db)
    }

    fn reader(&self, clean: bool) -> Result<Connection> {
        self.pin_ok()?;
        let db = Connection::open_with_flags(
            &self.path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|_| FAILED)?;
        db.execute_batch("PRAGMA query_only=ON;PRAGMA trusted_schema=OFF;PRAGMA busy_timeout=2000")
            .map_err(|_| FAILED)?;
        db.query_row(
            "SELECT 1 FROM app_writer_state WHERE writer_epoch=? AND clean_shutdown=?",
            params![self.epoch, clean],
            |_| Ok(()),
        )
        .map_err(|_| FAILED)?;
        Ok(db)
    }
    fn pin_ok(&self) -> Result<()> {
        if root::key(&root::checked(&self.path)?)? != root::key(&self.pin)? {
            return Err(FAILED);
        }
        Ok(())
    }
    pub(super) fn finish(&mut self) -> Result<()> {
        self.ensure()?;
        self.blocked = true;
        if self.conn.execute("UPDATE app_writer_state SET clean_shutdown=1 WHERE writer_epoch=? AND clean_shutdown=0",[&self.epoch]).map_err(|_|FAILED)?!=1{return Err(FAILED)}
        self.reader(true).map(|_| ())
    }
    fn ensure(&self) -> Result<()> {
        if self.blocked {
            return Err(FAILED);
        }
        self.pin_ok()?;
        self.conn
            .query_row(
                "SELECT 1 FROM app_writer_state WHERE writer_epoch=? AND clean_shutdown=0",
                [&self.epoch],
                |_| Ok(()),
            )
            .map_err(|_| FAILED)
    }
    pub(super) fn current(&self, key: Option<&str>) -> Result<Option<Grant>> {
        self.ensure()?;
        lookup(&self.conn, key)
    }
    pub(super) fn language(&self) -> Result<String> {
        self.ensure()?;
        self.conn
            .query_row("SELECT ui_locale FROM locale_settings", [], |r| r.get(0))
            .map_err(|_| FAILED)
    }
    pub(super) fn pair(
        &mut self,
        key: &str,
        previous: Option<&Grant>,
        restore: bool,
        until: i64,
        consume: impl FnOnce() -> bool,
    ) -> Result<Grant> {
        self.ensure()?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| FAILED)?;
        if lookup(&tx, None)?.as_ref() != previous {
            return Err(DENIED);
        }
        let count=if restore {
            let g=previous.filter(|g|g.state=="frozen"&&g.until==until).ok_or(DENIED)?;
            tx.execute("UPDATE app_clients SET state='active',auth_epoch=auth_epoch+1
                WHERE registration_id=? AND auth_epoch=? AND public_key=? AND state='frozen' AND valid_until=?",
                 params![g.id,g.epoch,key,until])
        } else {
            if lookup(&tx,Some(key))?.is_some(){return Err(DENIED)}
            tx.execute("UPDATE app_clients SET state='revoked',auth_epoch=auth_epoch+1
                WHERE client_id=? AND state!='revoked'",[ROLE]).map_err(|_|FAILED)?;
            tx.execute("INSERT INTO app_clients SELECT user_key,config_id,?,?,?,?,
              1,?,'active' FROM app_writer_state WHERE writer_epoch=? AND clean_shutdown=0",
              params![random(16)?,ROLE,key,CAPABILITIES,until,self.epoch])
        }.map_err(|_|FAILED)?;
        if count != 1 || until <= now()? || until > now()? + registry::TTL || !consume() {
            return Err("cancelled");
        }
        let grant = lookup(&tx, Some(key))?.ok_or(FAILED)?;
        self.blocked = true;
        tx.commit().map_err(|_| FAILED)?;
        if lookup(&self.reader(false)?, Some(key))?.as_ref() != Some(&grant) {
            return Err(FAILED);
        }
        self.blocked = false;
        Ok(grant)
    }
    pub(super) fn revoke(&mut self, key: &str, grant: &Grant) -> Result<()> {
        self.ensure()?;
        self.blocked = true;
        if self.conn.execute("UPDATE app_clients SET state='revoked',auth_epoch=auth_epoch+1
            WHERE registration_id=? AND auth_epoch=? AND public_key=? AND state IN ('active','frozen')",
            params![grant.id,grant.epoch,key]).map_err(|_|FAILED)?!=1{return Err(FAILED)}
        let expected = Grant {
            project: None,
            state: "revoked".into(),
            epoch: grant.epoch + 1,
            ..grant.clone()
        };
        if lookup(&self.reader(false)?, Some(key))?.as_ref() != Some(&expected) {
            return Err(FAILED);
        }
        self.blocked = false;
        Ok(())
    }
    pub(super) fn perform(
        &mut self,
        key: &str,
        grant: &Grant,
        command: &Action,
        active: impl Fn() -> bool,
    ) -> Result<(Value, bool)> {
        // Only the authenticated writer can certify a pre-commit rejection.
        // Commit and rollback failures must remain indeterminate to the caller.
        let writing = matches!(command, Action::Set { .. });
        let refused = |e| {
            if writing && e != CONFLICT {
                NOT_COMMITTED
            } else {
                e
            }
        };
        self.ensure().map_err(refused)?;
        let s = &self.scope;
        let tx = self
            .conn
            .transaction_with_behavior(if writing {
                TransactionBehavior::Immediate
            } else {
                TransactionBehavior::Deferred
            })
            .map_err(|_| refused(FAILED))?;
        let work = || -> Result<(Value, bool)> {
            if !active()
                || grant.state != "active"
                || grant.until <= now()?
                || lookup(&tx, Some(key))?.as_ref() != Some(grant)
            {
                return Err(REQUIRED);
            }
            match command {
                Action::Get => Ok((read(&tx)?, false)),
                Action::Lookup {
                    op_ref,
                    op_key,
                    request_digest,
                } => {
                    let result=match (op_ref,op_key,request_digest){
                        (Some(id),None,None) if hex(id,32)=>tx.query_row(&format!("{COLUMNS} WHERE user_key=? AND config_id=? AND registration_id=? AND action=? AND op_ref=?"),
                            params![s.user,s.config_id,grant.id,SET,id],receipt).optional().map_err(|_|FAILED)?,
                        (None,Some(k),Some(d)) if hex(k,32)&&hex(d,64)=>match find(&tx,s,&grant.id,k,d) {
                            Err(CONFLICT)=>None,other=>other?,
                        },
                        _=>return Err(INVALID),
                    };
                    Ok((result.unwrap_or(Value::Null), false))
                }
                Action::Set {
                    ui_locale,
                    expected_revision,
                    op_key: Some(op_key),
                } => {
                    let d = digest(ui_locale, *expected_revision, op_key)?;
                    if let Some(result) = find(&tx, s, &grant.id, op_key, &d)? {
                        return Ok((result, false));
                    }
                    let changed = tx
                        .execute(
                            "UPDATE locale_settings SET ui_locale=?,revision=revision+1
                       WHERE user_key=? AND config_id=? AND revision=?",
                            params![ui_locale, s.user, s.config_id, expected_revision],
                        )
                        .map_err(|_| FAILED)?
                        == 1;
                    let current = read(&tx)?;
                    let status = if changed { "committed" } else { "conflict" };
                    tx.execute(
                        "INSERT INTO locale_receipts VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
                        params![
                            s.user,
                            s.config_id,
                            grant.id,
                            SET,
                            op_key,
                            random(16)?,
                            d,
                            expected_revision,
                            ui_locale,
                            status,
                            current["revision"].as_i64().ok_or(FAILED)?,
                            current["uiLocale"].as_str().ok_or(FAILED)?,
                            now()?
                        ],
                    )
                    .map_err(|_| FAILED)?;
                    Ok((find(&tx, s, &grant.id, op_key, &d)?.ok_or(FAILED)?, changed))
                }
                _ => Err(INVALID),
            }
        };
        match work().and_then(|result| {
            if !active() || grant.until <= now()? {
                return Err(DENIED);
            }
            Ok(result)
        }) {
            Ok(value) => {
                tx.commit().map_err(|_| FAILED)?;
                Ok(value)
            }
            Err(e) => {
                // SQLite may already have rolled back (e.g. RAISE(ROLLBACK)).
                if !tx.is_autocommit() {
                    tx.rollback().map_err(|_| FAILED)?;
                }
                Err(refused(e))
            }
        }
    }
}
