//! The same task identities and round-parent checks as taskRows and
//! invalidRoundJobs. Batch metadata only; never request asset text or a scene.
use super::*;
use crate::studio::{list, modes, JOBS_SQL};
use std::collections::HashMap;

type Items = BTreeMap<i64, Value>;

fn index(rows: Vec<Value>) -> Result<Items> {
    rows.into_iter()
        .map(|row| Ok((row["id"].as_i64().ok_or(Error::Invalid)?, row)))
        .collect()
}

const RUNS: &str = "SELECT json_object('key',operation,'board',board,'state',state,
    'job',job,'mode',mode_task,'coding',coding,'created',created,
    'task_key',json_extract(task,'$.key'),'task_board',json_extract(task,'$.board'),
    'title',json_extract(task,'$.goal')) FROM chief_runs ORDER BY created DESC, operation";

// Only keys that occur in the historical ledger. Asset bytes, names and
// excerpts can dominate a large catalog, even without any previous jobs.
const ASSETS: &str = "refs(id) AS (
    SELECT output FROM jobs UNION SELECT output FROM mode_tasks
    UNION SELECT i.value FROM jobs j,json_each(j.inputs) i
    UNION SELECT i.value FROM mode_tasks m,json_each(m.manifest,'$.inputs') i
    ) SELECT a.id,a.origin,a.hash,s.space_id FROM assets a
      LEFT JOIN asset_spaces s ON s.asset=a.id WHERE a.id IN refs";

struct Asset {
    output: bool,
    hash: String,
    space: String,
}

struct Ledger {
    jobs: Items,
    modes: Items,
    assets: HashMap<i64, Asset>,
}

impl Ledger {
    fn load(c: &Connection, plugins: bool, scoped: bool, home: &str) -> Result<Self> {
        let jobs_sql = if plugins {
            JOBS_SQL.to_owned()
        } else {
            format!("WITH job_plugins(job,binding) AS (SELECT NULL,NULL WHERE 0) {JOBS_SQL}")
        };
        let jobs = index(list(c, &jobs_sql)?)?;
        let modes = index(modes::snapshot(c)?)?;
        // A damaged history must not silently drop a task from the totals.
        let n: i64 = c
            .query_row("SELECT count(*) FROM mode_tasks", [], |r| r.get(0))
            .map_err(db)?;
        if n != modes.len() as i64 {
            return Err(Error::Invalid);
        }
        let sql = if scoped {
            format!("WITH {ASSETS}")
        } else {
            format!("WITH asset_spaces(asset,space_id) AS (SELECT NULL,NULL WHERE 0), {ASSETS}")
        };
        let mut stmt = c.prepare(&sql).map_err(db)?;
        let mut rows = stmt.query([]).map_err(db)?;
        let mut assets = HashMap::new();
        while let Some(row) = rows.next().map_err(db)? {
            let space: Option<String> = row.get(3).map_err(db)?;
            if !valid_space(&space) {
                return Err(Error::Invalid);
            }
            assets.insert(
                row.get(0).map_err(db)?,
                Asset {
                    output: row.get::<_, String>(1).map_err(db)? == "output",
                    hash: row.get(2).map_err(db)?,
                    space: space.unwrap_or_else(|| home.to_owned()),
                },
            );
        }
        Ok(Self {
            jobs,
            modes,
            assets,
        })
    }

    fn output(&self, row: &Value, space: &str) -> Option<&Asset> {
        self.assets
            .get(&row["output"].as_i64()?)
            .filter(|a| a.output && a.space == space)
    }

    fn accepted_parent(&self, key: &str, board: i64, space: &str) -> Option<()> {
        // Regenerate the whole operation key. Reject a malformed suffix,
        // leading zeros, mismatched board or output, and overlapping IDs.
        let (kind, table, suffix) = if let Some(rest) = key.strip_prefix("wp2-r") {
            ("r", &self.modes, rest)
        } else {
            ("i", &self.jobs, key.strip_prefix("wp2-i")?)
        };
        let id = suffix.split_once("-b")?.0.parse::<i64>().ok()?;
        let row = table.get(&id)?;
        let output = self.output(row, space)?;
        let output_id = row["output"].as_i64()?;
        let inputs = row["inputs"].as_array()?;
        let atoms = row["atoms"].as_array()?;
        if id <= 0
            || output_id <= 0
            || row["board"] != board
            || !row["after"].is_null()
            || key != format!("wp2-{kind}{id}-b{board}-o{output_id}")
            || !(1..=8).contains(&inputs.len())
            || atoms.len() > 6
        {
            return None;
        }
        let mut seen = HashSet::new();
        for input in inputs {
            let id = input.as_i64()?;
            let asset = self.assets.get(&id)?;
            if asset.output || asset.space != space || !seen.insert(id) {
                return None;
            }
        }
        if kind == "r" {
            (row["outcome"] == "accepted"
                && row["task_mode"] == "work"
                && row["action"] == "report"
                && row["covered"] == inputs.len()
                && row["total"] == row["covered"]
                && row["hash"] == output.hash)
                .then_some(())
        } else {
            let plugin = &row["plugin"];
            (row["state"] == "accepted"
                && row["kind"] == "inspect"
                && atoms.is_empty()
                && plugin["tool"] == "harness.asset-inspector.inspect"
                && plugin["task_mode"] == "work"
                && plugin["board"] == board)
                .then_some(())
        }
    }

    fn project(&self, snapshot: &mut Snapshot, run_rows: &[Value]) -> Result<()> {
        let mut jobs = HashMap::new();
        let mut modes = HashMap::new();
        let mut orphan = Vec::new();
        let mut conflicts = HashSet::new();
        for run in run_rows {
            let key = run["key"].as_str().ok_or(Error::Invalid)?;
            let board = run["board"].as_i64().ok_or(Error::Invalid)?;
            let mut quarantine = || {
                for kind in ["job", "mode"] {
                    if let Some(id) = run[kind].as_i64() {
                        conflicts.insert((kind, id));
                    }
                }
            };
            if key.is_empty()
                || key.len() > 128
                || key.chars().any(|ch| ch.is_control() || ch == ':')
                || run["task_key"] != key
                || run["task_board"] != board
                || run["title"].as_str().is_none()
                || !snapshot.boards.contains_key(&board)
            {
                quarantine();
                snapshot.partial = true;
                continue;
            }
            let link = match (run["job"].as_i64(), run["mode"].as_i64()) {
                (Some(id), None) if run["coding"] == 0 => Some((id, &self.jobs, &mut jobs)),
                (None, Some(id)) if run["coding"] == 1 => Some((id, &self.modes, &mut modes)),
                (None, None) if run["state"] != "delivered" => {
                    orphan.push(run);
                    continue;
                }
                _ => None,
            };
            if let Some((id, table, links)) = link {
                if run["state"] == "delivered"
                    && table.get(&id).is_some_and(|r| r["board"] == board)
                {
                    links.insert(id, run);
                    continue;
                }
            }
            // A mismatched link has no safe original route. An unlinked run
            // can still be checked independently by its own operation key.
            quarantine();
            snapshot.partial = true;
            if run["job"].is_null() && run["mode"].is_null() {
                orphan.push(run);
            }
        }
        for (kind, table, links) in [("job", &self.jobs, jobs), ("mode", &self.modes, modes)] {
            for (&id, row) in table.iter().rev() {
                if conflicts.contains(&(kind, id)) {
                    continue;
                }
                let board = row["board"].as_i64().ok_or(Error::Invalid)?;
                let Some((space, _)) = snapshot.boards.get(&board) else {
                    snapshot.partial = true;
                    continue;
                };
                let run = links.get(&id).copied();
                let key = run
                    .and_then(|r| r["key"].as_str())
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("{kind}:{id}"));
                let (group, stage, outcome, invalidated) = if kind == "job" {
                    self.job_status(row, board, &key, space)?
                } else {
                    self.mode_status(row, space)?
                };
                let title = match run {
                    Some(r) => title(r, kind == "job")?,
                    None => row["title"].as_str().ok_or(Error::Invalid)?,
                };
                let status = if kind == "mode" {
                    outcome
                } else if invalidated {
                    "invalidated"
                } else if outcome == "pending" {
                    if row["output"].is_null() {
                        "processing"
                    } else {
                        "pending"
                    }
                } else {
                    stage
                };
                let output = self.output(row, space).map(|o| &o.hash);
                snapshot.rows.push(json!({
                    "kind":kind,"space":space,"board":board,"id":key,"title":title,
                    "mode":row["task_mode"].as_str().unwrap_or("work"),"group":group,
                    "stage":stage,"legacyStatus":status,"outcome":outcome,
                    "invalidated":invalidated,"withdrawn":outcome == "revoked",
                    "created":row["created"],"version":digest(&(row,run,output)),
                }));
            }
        }
        for run in orphan {
            let board = run["board"].as_i64().ok_or(Error::Invalid)?;
            let state = run["state"].as_str().ok_or(Error::Invalid)?;
            let status = format!("run_{state}");
            // A historical SQLite state alone cannot prove a live worker.
            let (group, stage) = match state {
                "cancelled" | "rejected" => ("ended", status.as_str()),
                "failed" | "interrupted" => ("attention", status.as_str()),
                _ => ("attention", "needs_review"),
            };
            snapshot.rows.push(json!({
                "space":snapshot.boards[&board].0,"board":board,"kind":"run","id":run["key"],
                "title":title(run,true)?,"mode":if run["coding"] == 1 {"coding"} else {"work"},
                "group":group,"stage":stage,"outcome":state,"legacyStatus":status,
                "invalidated":false,"withdrawn":false,"created":run["created"],"version":digest(run),
            }));
        }
        Ok(())
    }

    fn job_status<'a>(
        &self,
        row: &'a Value,
        board: i64,
        key: &str,
        space: &str,
    ) -> Result<Status<'a>> {
        let invalid = key.starts_with("wp2-") && self.accepted_parent(key, board, space).is_none();
        let outcome = row["state"].as_str().ok_or(Error::Invalid)?;
        let (group, stage) = match outcome {
            "accepted" => ("ended", "accepted"),
            "rejected" => ("ended", "closed"),
            "pending" if invalid => ("attention", "invalidated"),
            "pending"
                if row["after"].as_i64().is_some_and(|id| {
                    !self
                        .jobs
                        .get(&id)
                        .is_some_and(|p| p["board"] == board && p["state"] == "accepted")
                }) =>
            {
                ("attention", "blocked")
            }
            "pending" if row["output"].is_null() => ("attention", "processing"),
            "pending" if self.output(row, space).is_some() => ("acceptance", "pending"),
            "pending" => ("attention", "needs_review"),
            _ => return Err(Error::Invalid),
        };
        Ok((group, stage, outcome, invalid))
    }

    fn mode_status<'a>(&self, row: &'a Value, space: &str) -> Result<Status<'a>> {
        let outcome = row["outcome"].as_str().ok_or(Error::Invalid)?;
        let evidence = self
            .output(row, space)
            .is_some_and(|o| row["hash"] == o.hash)
            && row["covered"].as_u64().is_some_and(|n| n > 0)
            && row["covered"] == row["total"];
        let (group, stage) = match outcome {
            "pending" if evidence => ("acceptance", outcome),
            "pending" => ("attention", "needs_review"),
            "stale" | "blocked" => ("attention", outcome),
            "accepted" | "rejected" | "revoked" | "partial" => ("ended", outcome),
            _ => return Err(Error::Invalid),
        };
        Ok((group, stage, outcome, outcome == "stale"))
    }
}

type Status<'a> = (&'static str, &'a str, &'a str, bool);

fn title(run: &Value, round: bool) -> Result<&str> {
    let title = run["title"].as_str().ok_or(Error::Invalid)?;
    if round
        && run["key"]
            .as_str()
            .is_some_and(|key| key.starts_with("wp2-"))
    {
        if let Some((goal, _)) = title.split_once("\n【本机工具反馈】") {
            return Ok(goal);
        }
    }
    Ok(title)
}

pub(super) fn collect(
    c: &Connection,
    snapshot: &mut Snapshot,
    plugins: bool,
    scoped: bool,
    home: &str,
) -> Result<()> {
    let ledger = Ledger::load(c, plugins, scoped, home)?;
    ledger.project(snapshot, &list(c, RUNS)?)
}
