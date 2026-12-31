//! B1 reads the two existing ledgers. No writer, execution handle or user
//! supplied file path crosses the service mutex with this reader.
use super::*;
use crate::studio::center as studio;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

mod links;
mod members;
mod model;
#[cfg(test)]
pub(super) use members::assert_local_member;
pub(super) use model::receipt as model_receipt;
#[cfg(test)]
pub(super) mod meter;
mod page;
mod roots;

const CHANGED: &str = "ERR_CONSOLE_STALE";
const PAGE: usize = 50;
type Key = (String, String);
type Flag = Arc<AtomicBool>;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Request {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    bots: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    rail: bool,
    space: Option<String>,
    source: String,
    board: Option<i64>,
    mode: String,
    group: String,
    query: String,
    legacy_status: Option<String>,
    #[serde(skip_serializing)]
    cursor: Option<Cursor>,
    #[serde(skip_serializing)]
    resolve: Option<Locate>,
}

impl Request {
    pub fn bots(&self) -> bool {
        self.bots
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    snapshot: String,
    offset: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Locate {
    snapshot: String,
    kind: String,
    space: String,
    id: String,
}

pub struct Reader {
    schema: i64,
    owner: String,
    path: PathBuf,
    physical: String,
    absent: bool,
    workers: Vec<(String, String, Flag)>,
    run: Option<plans::PlanRun>,
    leases: Option<crate::local_tasks::authority::RunPresence>,
}

fn root(path: &Path) -> Result<&Path> {
    let parent = path.parent().ok_or(DENIED)?;
    if !path.ends_with("project-tasks/tasks.sqlite3")
        || !std::fs::symlink_metadata(parent).is_ok_and(|m| m.is_dir())
    {
        return Err(DENIED);
    }
    parent.parent().ok_or(DENIED)
}

fn file(path: &Path) -> Result<String> {
    crate::studio::content::physical(path).map_err(|_| DENIED)
}

pub(super) fn observable(db: &Connection, owner: &str, space: &str) -> Result<bool> {
    Ok(studio::absent(root(Path::new(db.path().ok_or(DENIED)?))?) &&
        db.query_row("SELECT NOT EXISTS (SELECT 1 FROM projection_views WHERE owner_id=? AND space_id=?)",
        [owner,space], |r|r.get::<_,bool>(0)).map_err(db_error)?)
}

impl Store {
    fn center_leases(&self) -> Option<crate::local_tasks::authority::RunPresence> {
        self.authority.as_ref().and_then(|a| a.presence().ok())
    }

    pub fn center_reader(&self) -> Result<Reader> {
        let path = PathBuf::from(self.db.path().ok_or(DENIED)?);
        Ok(Reader {
            owner: self.owner.clone(),
            schema: self.schema_version()?,
            physical: file(&path)?,
            absent: studio::absent(root(&path)?),
            path,
            workers: self.workers.observations(),
            run: self.active.as_ref().map(plans::Run::observation),
            leases: self.center_leases(),
        })
    }
}

fn version(db: &Connection) -> Result<i64> {
    db.query_row("PRAGMA data_version", [], |r| r.get(0))
        .map_err(db_error)
}

fn now(db: &Connection) -> Result<i64> {
    db.query_row(
        "SELECT CAST(unixepoch('subsec')*1000 AS INTEGER)",
        [],
        |r| r.get(0),
    )
    .map_err(db_error)
}

impl Reader {
    /// Recheck under the same short lock used to create the reader. Compare
    /// object identity, not counts: a finished worker can be replaced at once.
    pub fn verify(&self, store: &Store) -> Result<()> {
        let current = store.workers.observations();
        if store.owner != self.owner
            || store.db.path().map(Path::new) != Some(&self.path)
            || self.physical != file(&self.path)?
            || self.absent != studio::absent(root(&self.path)?)
            || self.leases != store.center_leases()
            || self.workers.len() != current.len()
            || self
                .workers
                .iter()
                .zip(current)
                .any(|((space, key, flag), (s, k, f))| {
                    *space != s
                        || *key != k
                        || !Arc::ptr_eq(flag, &f)
                        || !flag.load(Ordering::Acquire)
                })
        {
            return Err(CHANGED);
        }
        match (
            &self.run,
            store.active.as_ref().map(plans::Run::observation),
        ) {
            (None, None) => Ok(()),
            (Some(old), Some(new))
                if Arc::ptr_eq(&old.flag, &new.flag)
                    && old.step == new.step
                    && old.binding == new.binding =>
            {
                Ok(())
            }
            _ => Err(CHANGED),
        }
    }

    pub fn page(&self, input: Request) -> Result<(Value, Option<events::Watch>)> {
        input.validate()?;
        let db = events::Reader::open_center(&self.path)?.into_connection();
        #[cfg(test)]
        let db = meter::attach(db, false);
        let root = root(&self.path)?;
        if self.physical != file(&self.path)? {
            return Err(CHANGED);
        }
        // If a source changes during verification, discard both snapshots.
        // A bounded final pass may expose independent CTSK records only.
        let attempts = if self.absent { 2 } else { 3 };
        for attempt in 0..attempts {
            let before = version(&db)?;
            let tx = db.unchecked_transaction().map_err(db_error)?;
            events::Reader::verify_snapshot(&tx, self.schema)?;
            if input.bots() && !matches!(self.schema, 10 | 11) {
                return Err(DENIED);
            }
            let home = home(&tx, &self.owner)?;
            let at = now(&tx)?;
            let mut ctx = page::Page::start(&tx, &self.owner, &input, at)?;
            #[cfg(test)]
            meter::mark("open");
            let probe = if attempt == 2 {
                studio::Probe::Unavailable
            } else {
                studio::probe(root)
            };
            let mut changed = false;
            let mut can_watch = false;
            match probe {
                studio::Probe::Absent => {
                    can_watch = self.absent;
                    ctx.collect(self, &tx, &input, None)?;
                    changed = !studio::absent(root);
                }
                studio::Probe::Unavailable => {
                    ctx.partial = true;
                    ctx.collect(self, &tx, &input, None)?;
                }
                studio::Probe::Open(source, library) => {
                    #[cfg(test)]
                    let source = meter::attach(source, true);
                    let combined = (|| {
                        if !studio::bound(root, &source, &library) {
                            return Err(CHANGED);
                        }
                        let stamp = version(&source)?;
                        let rx = source.unchecked_transaction().map_err(db_error)?;
                        let old = studio::read(&rx, &home)?;
                        ctx.collect(self, &tx, &input, Some((&rx, &library, old)))?;
                        rx.commit().map_err(db_error)?;
                        if stamp != version(&source)? || !studio::bound(root, &source, &library) {
                            return Err(CHANGED);
                        }
                        Ok(())
                    })();
                    if let Err(reason) = combined {
                        if reason == CHANGED {
                            continue;
                        }
                        // Do not publish any partially decoded Studio rows.
                        ctx = page::Page::start(&tx, &self.owner, &input, at)?;
                        ctx.partial = true;
                        ctx.collect(self, &tx, &input, None)?;
                    }
                }
            }
            let result = ctx.finish(self, &tx, &input, can_watch)?;
            #[cfg(test)]
            meter::mark("page");
            let boundary = ctx.boundary;
            tx.commit().map_err(db_error)?;
            #[cfg(test)]
            meter::split("verify_read_end");
            // A database-wide update may be wholly outside the selected
            // project. Only C1b has complete per-project watermarks and no
            // Studio dependencies. Recheck all scope labels and the mark
            // together before accepting such a concurrent update.
            let current = version(&db)?;
            #[cfg(test)]
            meter::split("verify_data_version");
            if before != current {
                let Some(watch) = result.1.as_ref().filter(|_| attempt > 0) else {
                    continue;
                };
                let stamp = version(&db)?;
                let confirm = db.unchecked_transaction().map_err(db_error)?;
                events::Reader::verify_snapshot(&confirm, self.schema)?;
                let latest = page::Page::start(&confirm, &self.owner, &input, at)?;
                if latest.stamps != ctx.stamps
                    || latest.projects != ctx.projects
                    || watch.check(&confirm)? != watch.mark
                {
                    continue;
                }
                confirm.commit().map_err(db_error)?;
                if stamp != version(&db)? || !studio::absent(root) {
                    continue;
                }
            }
            #[cfg(test)]
            meter::split("verify_recheck");
            let after = now(&db)?;
            #[cfg(test)]
            meter::split("verify_clock");
            if !changed && after >= at && after < boundary && self.physical == file(&self.path)? {
                #[cfg(test)]
                {
                    meter::split("verify_file");
                    drop(ctx);
                    meter::split("verify_page_drop");
                    drop(db);
                    meter::split("verify_db_drop");
                }
                return Ok(result);
            }
        }
        Err(CHANGED)
    }
}
