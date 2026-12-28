//! Project policy bounds both directions. Session grants remain independent.
//! The first use of a project default freezes the inherited grant in the
//! same transaction as the first claim; preview is always read-only.
use super::*;

pub(super) fn rank(scope: &str) -> Result<u8> {
    match scope {
        "none" => Ok(0),
        "session" => Ok(1),
        "project" => Ok(2),
        _ => Err(INVALID),
    }
}
pub(super) fn narrow<'a>(a: &'a str, b: &'a str) -> Result<&'a str> {
    if rank(a)? <= rank(b)? {
        Ok(a)
    } else {
        Ok(b)
    }
}

#[derive(Clone, Serialize)]
struct Policy {
    revision: i64,
    epoch: i64,
    read: String,
    future: String,
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            revision: 0,
            epoch: 0,
            read: "none".into(),
            future: "none".into(),
        }
    }
}

pub(super) struct Grants {
    project: Policy,
    project_read_revocations: i64,
    source: Policy,
    target: Policy,
}
impl Grants {
    pub(super) fn read(&self) -> Result<&str> {
        if self.target.revision == 0 {
            return Ok(self.project_read());
        }
        narrow(&self.project.read, &self.target.read)
    }
    fn project_read(&self) -> &str {
        if self.project.read == "project" {
            "project"
        } else {
            "none"
        }
    }
    pub(super) fn future(&self) -> Result<&str> {
        if self.source.revision == 0 {
            return Ok(if self.project.future == "project" {
                "project"
            } else {
                "none"
            });
        }
        narrow(&self.project.future, &self.source.future)
    }
    pub(super) fn epochs(&self) -> [i64; 3] {
        [
            self.project.epoch,
            self.target.epoch.max(1) + self.project_read_revocations,
            self.source.epoch.max(1),
        ]
    }
    pub(super) fn stamp(&self, t: &Target) -> String {
        digest(&(
            "ctsk9.policy-state.v1",
            t.owner,
            t.space,
            t.session,
            t.recipient(),
            &self.project,
            &self.source,
            &self.target,
        ))
    }
}

pub(super) fn grants(db: &Connection, t: &Target) -> Result<Grants> {
    t.check(db)?;
    // A blank project picker has no session yet. A supplied id, however,
    // cannot fall back to project defaults if it was archived or removed.
    if !db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM visible_sessions WHERE owner_id=?1 AND space_id=?2
          AND ((?3='' AND first_session=1) OR (session_id=?3 AND archived=0)))",
            [t.owner, t.space, t.session],
            |r| r.get::<_, bool>(0),
        )
        .map_err(db_error)?
    {
        return Err(ABSENT);
    }
    let recipient = t.recipient();
    let load = |kind: &str, subject: &str| -> Result<Policy> {
        Ok(db
            .query_row(
                "SELECT revision,read_scope,future_scope,epoch FROM history_current
            WHERE owner_id=? AND space_id=? AND recipient=? AND subject_kind=? AND subject_id=?",
                [t.owner, t.space, &recipient, kind, subject],
                |r| {
                    Ok(Policy {
                        revision: r.get(0)?,
                        epoch: r.get(3)?,
                        read: r.get(1)?,
                        future: r.get(2)?,
                    })
                },
            )
            .optional()
            .map_err(db_error)?
            .unwrap_or_default())
    };
    Ok(Grants {
        project: load("project", t.space)?,
        project_read_revocations: db.query_row(
            "SELECT read_revocations FROM history_project WHERE owner_id=? AND space_id=? AND recipient=?",
            [t.owner, t.space, &recipient], |r| r.get(0)
        ).optional().map_err(db_error)?.unwrap_or(0),
        source: load("source", t.session)?,
        target: load("target", t.session)?,
    })
}

pub fn policy(db: &Connection, t: &Target) -> Result<Value> {
    let g = grants(db, t)?;
    Ok(
        json!({"read":g.read()?,"future":g.future()?,"revision":g.stamp(t),"project":g.project_read(),
         "projectFuture":if g.project.future=="project"{"project"}else{"none"}}),
    )
}

pub fn policy_lookup(db: &Connection, t: &Target, op_key: &str, op_digest: &str) -> Result<bool> {
    t.check(db)?;
    sessions::head(db, t.owner, t.space, t.session)?;
    let row:Option<(String,String,String)>=db.query_row("SELECT o.request_digest,p.recipient,p.subject_id
        FROM history_operations o JOIN history_policy p USING(owner_id,space_id,op_ref)
        WHERE o.owner_id=? AND o.space_id=? AND o.registration_id=? AND o.action='policy' AND o.op_key=?",
        [t.owner,t.space,t.registration,op_key],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))
        .optional().map_err(db_error)?;
    match row {
        None => Ok(false),
        Some((_, account, sid)) if account != t.recipient() || sid != t.session => Err(ABSENT),
        Some((d, _, _)) if d != op_digest => Err(CONFLICT),
        Some(_) => Ok(true),
    }
}

struct Change<'a> {
    owner: &'a str,
    space: &'a str,
    recipient: &'a str,
    kind: &'a str,
    subject: &'a str,
    revision: i64,
    read: &'a str,
    future: &'a str,
}
impl Change<'_> {
    fn write(&self, db: &Connection, registration: &str, key: &str, request: &str) -> Result<()> {
        if db.is_autocommit() {
            return Err(DENIED);
        }
        let next = self.revision.checked_add(1).ok_or(INVALID)?;
        let epoch = if self.revision == 0 {
            1
        } else {
            let (previous, read, future): (i64, String, String) = db.query_row(
                "SELECT epoch,read_scope,future_scope FROM history_policy WHERE owner_id=? AND space_id=?
                 AND recipient=? AND subject_kind=? AND subject_id=? AND revision=?",
                params![self.owner, self.space, self.recipient, self.kind, self.subject, self.revision],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            ).map_err(db_error)?;
            let revoked = if self.kind == "target" {
                rank(self.read)? < rank(&read)?
            } else {
                rank(self.future)? < rank(&future)?
            };
            previous + i64::from(revoked)
        };
        let result = digest(&(self.recipient, self.kind, self.subject, next));
        let reference = op_ref(self.owner, self.space, registration, "policy", key);
        db.execute(
            "INSERT INTO history_operations(owner_id,space_id,registration_id,action,op_key,
              op_ref,request_digest,expected_revision,result_ref) VALUES(?,?,?,'policy',?,?,?,?,?)",
            params![
                self.owner,
                self.space,
                registration,
                key,
                reference,
                request,
                self.revision,
                result
            ],
        )
        .map_err(db_error)?;
        db.execute(
            "INSERT INTO history_policy(owner_id,space_id,op_ref,recipient,subject_kind,subject_id,
             revision,epoch,read_scope,future_scope,cross_session,disclosure_version)
             VALUES(?,?,?,?,?,?,?,?,?,?,?,1)",
            params![
                self.owner,
                self.space,
                reference,
                self.recipient,
                self.kind,
                self.subject,
                next,
                epoch,
                self.read,
                self.future,
                self.read == "project" || self.future == "project"
            ],
        )
        .map_err(db_error)?;
        Ok(())
    }
}
pub fn set_policy(
    db: &Connection,
    t: &Target,
    op_key: &str,
    expected: &Value,
    read: &str,
    future: &str,
) -> Result<Value> {
    if db.is_autocommit() || !valid_id(op_key) || !expected.as_str().is_some_and(hash) {
        return Err(INVALID);
    }
    let disable = read == "disable_project" && future == "none";
    if !disable {
        rank(read)?;
    }
    rank(future)?;
    let request = digest(&("ctsk9.policy.v1", op_key, expected, read, future));
    if policy_lookup(db, t, op_key, &request)? {
        return policy(db, t);
    }
    let grants = grants(db, t)?;
    if expected != &grants.stamp(t) {
        return Err(STALE);
    }
    if !disable && (read != "none" || future != "none") {
        cloud::permit(db, t.owner, t.space, t.session)?;
    }
    let recipient = t.recipient();
    let change = |kind: &str, subject: &str, revision: i64, r: &str, f: &str, key: &str| {
        Change {
            owner: t.owner,
            space: t.space,
            recipient: &recipient,
            kind,
            subject,
            revision,
            read: r,
            future: f,
        }
        .write(db, t.registration, key, &request)
    };
    let p = &grants.project;
    // The public operation key must identify one session row even for a
    // future-only edit or an explicit affirmation of the existing scopes.
    let next_read = if disable { "none" } else { read };
    let write_target = grants.target.revision == 0 || next_read != grants.target.read;
    let (anchor, revision) = if write_target {
        ("target", grants.target.revision)
    } else {
        ("source", grants.source.revision)
    };
    if disable {
        // No dormant opt-in may become effective when the ceiling is raised again.
        let mut q = db
            .prepare(
                "SELECT subject_id,subject_kind,revision FROM history_current WHERE
            owner_id=? AND space_id=? AND recipient=? AND subject_kind<>'project' AND
            (read_scope<>'none' OR future_scope<>'none')",
            )
            .map_err(db_error)?;
        let rows = q
            .query_map([t.owner, t.space, &recipient], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })
            .map_err(db_error)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db_error)?;
        for (subject, kind, revision) in rows {
            if kind != anchor || subject != t.session {
                change(
                    &kind,
                    &subject,
                    revision,
                    "none",
                    "none",
                    &format!("{kind}:{subject}:{op_key}"),
                )?;
            }
        }
        change(
            "project",
            t.space,
            p.revision,
            "none",
            "none",
            &format!("project:{op_key}"),
        )?;
        change(anchor, t.session, revision, "none", "none", op_key)?;
        return policy(db, t);
    }
    // "session" raises the project ceiling only to "session"; other
    // sessions never inherit that ceiling. Only "project" opts them in.
    let pr = if rank(read)? > rank(&p.read)? {
        read
    } else {
        &p.read
    };
    let pf = if rank(future)? > rank(&p.future)? {
        future
    } else {
        &p.future
    };
    if p.revision == 0 || pr != p.read || pf != p.future {
        change(
            "project",
            t.space,
            p.revision,
            pr,
            pf,
            &format!("project:{op_key}"),
        )?;
    }
    if write_target && (grants.source.revision == 0 || future != grants.source.future) {
        change(
            "source",
            t.session,
            grants.source.revision,
            "none",
            future,
            &format!("source:{op_key}"),
        )?;
    }
    change(
        anchor,
        t.session,
        revision,
        if write_target { read } else { "none" },
        if write_target { "none" } else { future },
        op_key,
    )?;
    policy(db, t)
}

pub(super) fn inherit(
    db: &Connection,
    t: &Target,
    g: &Grants,
    key: &str,
    request: &str,
) -> Result<()> {
    let recipient = t.recipient();
    if g.project.revision == 0 {
        return Err(DENIED);
    }
    for (kind, version, read, future) in [
        ("source", g.source.revision, "none", g.future()?),
        ("target", g.target.revision, g.read()?, "none"),
    ] {
        if version == 0 {
            Change {
                owner: t.owner,
                space: t.space,
                recipient: &recipient,
                kind,
                subject: t.session,
                revision: 0,
                read,
                future,
            }
            .write(
                db,
                t.registration,
                &format!("inherit-{kind}:{key}"),
                request,
            )?;
        }
    }
    Ok(())
}

// Runs inside the same writer transaction as archive or network revocation.
// Cover every previous recipient, not only the currently selected account.
pub fn revoke_session(db: &Connection, owner: &str, space: &str, sid: &str) -> Result<()> {
    revoke(db, owner, space, Some(sid))
}

// A project restriction also retires defaults, even if no session inherits them.
pub(in crate::local_tasks::store) fn revoke_project(
    db: &Connection,
    owner: &str,
    space: &str,
) -> Result<()> {
    revoke(db, owner, space, None)
}

fn revoke(db: &Connection, owner: &str, space: &str, sid: Option<&str>) -> Result<()> {
    if !enabled(db)? {
        return Ok(());
    }
    if db.is_autocommit() {
        return Err(DENIED);
    }
    let mut q = db
        .prepare(
            "SELECT recipient,subject_kind,subject_id,revision FROM history_current
         WHERE owner_id=?1 AND space_id=?2 AND (?3 IS NULL OR (subject_id=?3 AND subject_kind<>'project'))
          AND (read_scope<>'none' OR future_scope<>'none')",
        )
        .map_err(db_error)?;
    let rows = q
        .query_map(params![owner, space, sid], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })
        .map_err(db_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_error)?;
    for (recipient, kind, subject, revision) in rows {
        let key = digest(&(
            "ctsk9.revoke.v1",
            owner,
            space,
            &subject,
            &recipient,
            &kind,
            revision,
        ));
        Change {
            owner,
            space,
            recipient: &recipient,
            kind: &kind,
            subject: &subject,
            revision,
            read: "none",
            future: "none",
        }
        .write(db, "ctsk9.revoke", &key, &key)?;
    }
    Ok(())
}
