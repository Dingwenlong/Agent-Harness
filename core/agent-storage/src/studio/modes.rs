//! Studio's local-only, deterministic task path. No user paths, child processes
//! or model calls. A draft is a request, never an assertion about the result.
use super::*;

type Transform = fn(&ModeDraft, &[Material], &[Citation]) -> Result<ModeOutput>;
const PROFILE: u32 = 1;

pub(super) fn install(c: &Connection, version: i64) -> Result<()> {
    if version < 2 {
        c.execute_batch(include_str!("../../migrations/studio-modes-001.sql"))
            .map_err(db)?;
    }
    let ok: bool = c
        .query_row(
            "SELECT (SELECT v FROM preferences WHERE k='mode_schema')=1
         AND (SELECT user_version FROM pragma_user_version)=2
         AND NOT EXISTS(SELECT 1 FROM mode_tasks t LEFT JOIN current_modes m ON m.id=t.id
             WHERE m.id IS NULL OR json_extract(t.manifest,'$.profile_revision') IS NOT 1)",
            [],
            |r| r.get(0),
        )
        .map_err(db)?;
    if !ok {
        return Err(Error::Invalid);
    }
    Ok(())
}

pub(super) const MODES_SQL: &str =
    "SELECT json_object('id',id,'key',operation,'board',board,'board_revision',board_revision,
        'revision',revision,'task_mode',task_mode,'action',action,'title',title,
        'inputs',json_extract(manifest,'$.inputs'),'atoms',json_extract(manifest,'$.atoms'),
        'profile_revision',json_extract(manifest,'$.profile_revision'),
        'after',dependency,'output',output,'outcome',outcome,
        'covered',json_extract(evidence,'$.covered'),'total',json_extract(evidence,'$.total'),
        'added',json_extract(evidence,'$.added'),'removed',json_extract(evidence,'$.removed'),
        'hash',json_extract(evidence,'$.hash'),'name',json_extract(evidence,'$.name'),
        'created',(SELECT created FROM mode_decisions WHERE task=m.id AND revision=1))
        FROM current_modes m";

pub(super) fn snapshot(c: &Connection) -> Result<Vec<Value>> {
    list(c, &format!("{MODES_SQL} ORDER BY id DESC"))
}

// Legacy commands have no dependency or invalidation protocol.
pub(super) fn guard_legacy(c: &Connection, key: &str, inputs: &[i64]) -> Result<()> {
    let conflict: bool = c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM mode_tasks WHERE operation=?1
        OR output IN (SELECT value FROM json_each(?2))
        UNION ALL SELECT 1 FROM chief_runs WHERE operation=?1)",
            params![key, json!(inputs).to_string()],
            |r| r.get(0),
        )
        .map_err(db)?;
    if conflict {
        return Err(Error::Denied);
    }
    Ok(())
}

struct Prepared {
    draft: ModeDraft,
    dependency_revision: Option<i64>,
    manifest: Value,
    evidence: Value,
    digest: String,
    product: Product,
    outcome: &'static str,
}

pub(super) fn material(c: &Connection, id: i64, output: Option<bool>) -> Result<Material> {
    let m = c
        .query_row(
            "SELECT id,name,version,mime,length(bytes),hash,body FROM assets
         WHERE id=?1 AND (?2 IS NULL OR (origin='output')=?2) AND (body IS NULL OR length(bytes)<=1048576)",
            params![id, output],
            |r| {
                Ok(Material {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    version: r.get(2)?,
                    mime: r.get(3)?,
                    bytes: r.get(4)?,
                    hash: r.get(5)?,
                    text: r.get(6)?,
                    raster_base64: None,
                })
            },
        )
        .optional()
        .map_err(db)?
        .ok_or(Error::Denied)?;
    // The transformer verifies any text against this pinned SHA-256.
    Ok(m)
}

fn prepare(c: &Connection, mut d: ModeDraft, produce: Transform) -> Result<Prepared> {
    if !(8..=100).contains(&d.key.len())
        || !d
            .key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        || !valid_name(&d.title)
        || d.title.chars().count() > 96
        || d.inputs.len() > 64
        || d.atoms.len() > 16
    {
        return Err(Error::Invalid);
    }
    let occupied: bool = c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM jobs WHERE operation=?1
        UNION ALL SELECT 1 FROM chief_runs WHERE operation=?1
        UNION ALL SELECT 1 FROM mode_tasks WHERE operation=?1)",
            [&d.key],
            |r| r.get(0),
        )
        .map_err(db)?;
    if occupied {
        return Err(Error::Stale);
    }
    let scene = get_scene(c, d.board, d.revision)?;
    let citations = knowledge::resolve(c, d.board, &d.atoms)?;
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    for &i in &d.inputs {
        if !seen.insert(i) || !scene.nodes.iter().any(|n| n.id == i) {
            return Err(Error::Denied);
        }
        items.push(material(c, i, Some(false))?);
    }
    let dependency_revision = if let Some(parent) = d.after {
        let (output, revision, hash): (i64, i64, String) = c
            .query_row(
                "SELECT output,revision,json_extract(evidence,'$.hash') FROM current_modes
             WHERE id=? AND board=? AND outcome='accepted'",
                params![parent, d.board],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(db)?
            .ok_or(Error::Denied)?;
        let m = material(c, output, Some(true))?;
        if m.hash != hash || !seen.insert(output) {
            return Err(Error::Stale);
        }
        items.push(m);
        d.inputs.push(output);
        Some(revision)
    } else {
        None
    };
    let result = produce(&d, &items, &citations)?;
    let mut prepared = describe(d, dependency_revision, &items, &citations, result, None)?;
    if prepared.draft.key.starts_with("wp3-") {
        // Recompute inside the submission transaction, even if the catalog was
        // disabled and re-enabled after the host's last permission check.
        prepared.digest = digest(&("work_tools_v1", &prepared.digest, plugins::generation(c)?));
    }
    Ok(prepared)
}

fn describe(
    d: ModeDraft,
    dependency_revision: Option<i64>,
    items: &[Material],
    citations: &[Citation],
    result: ModeOutput,
    code_evidence: Option<Value>,
) -> Result<Prepared> {
    if result.total != items.len()
        || result.covered > result.total
        || result.product.bytes.is_empty()
        || result.product.bytes.len() > 8 * 1024 * 1024
    {
        return Err(Error::Invalid);
    }
    let outcome = match d.action {
        ModeAction::VerifiedPatch => "blocked",
        _ if result.covered == 0 => "rejected",
        _ if result.covered < result.total => "partial",
        _ => "pending",
    };
    let refs = items
        .iter()
        .map(|m| (&m.id, m.version, &m.hash))
        .collect::<Vec<_>>();
    let rules = citations
        .iter()
        .map(|k| (k.id, k.version, digest(&k.body)))
        .collect::<Vec<_>>();
    let profile = match &code_evidence {
        Some(proof) => proof["environment"].as_str().ok_or(Error::Invalid)?,
        None => "no_process",
    };
    let manifest = json!({"inputs":d.inputs,"atoms":d.atoms,"versions":refs,"rules":rules,
        "profile_revision":PROFILE,"dependency_revision":dependency_revision,
        "profile_digest":digest(&(d.task_mode,d.action,PROFILE,"local_only",profile))});
    let mut evidence = json!({"covered":result.covered,"total":result.total,"added":result.added,
        "removed":result.removed,"name":result.product.name,"hash":sha256(&result.product.bytes),
        "tests_executed":false,"outcome":outcome});
    if profile == PROBE_PROFILE {
        // Function-level evidence only. A project-wide suite remains unverified.
        evidence["tests_executed"] = json!(true);
        evidence["test_scope"] = json!("selected_export_cases");
    }
    if let Some(proof) = code_evidence {
        evidence["code_review"] = proof;
    }
    let digest = digest(&("task_modes_v1", &d, &manifest, &evidence));
    Ok(Prepared {
        draft: d,
        dependency_revision,
        manifest,
        evidence,
        digest,
        product: result.product,
        outcome,
    })
}

fn submit(
    c: &Connection,
    draft: ModeDraft,
    expected: &str,
    fp: &str,
    produce: Transform,
) -> Result<i64> {
    // An exact retry must work even if the default, board or decision has since changed.
    let old: Option<(i64, String)> = c
        .query_row(
            "SELECT id,fingerprint FROM mode_tasks WHERE operation=?",
            [&draft.key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(db)?;
    if let Some((id, hash)) = old {
        return if hash == fp {
            Ok(id)
        } else {
            Err(Error::Stale)
        };
    }
    let prepared = prepare(c, draft, produce)?;
    if prepared.digest != expected {
        return Err(Error::Stale);
    }
    insert(c, prepared, fp)
}

/// Store every pinned file, including read-only references, in the manifest.
/// Only the review ledger retains the full candidate.
pub(super) fn insert_code(
    c: &Connection,
    t: &ChiefTask,
    files: &[Material],
    citations: &[Citation],
    patch: ModeOutput,
    proof: Value,
    fp: &str,
) -> Result<i64> {
    if patch.product.mime != "text/x-diff"
        || (patch.added == 0 && patch.removed == 0)
        || patch.covered != files.len()
        || !files.iter().map(|m| m.id).eq(t.inputs.iter().copied())
    {
        return Err(Error::Invalid);
    }
    let draft = ModeDraft {
        key: t.key.clone(),
        board: t.board,
        revision: t.revision,
        task_mode: TaskMode::Coding,
        action: ModeAction::Patch,
        title: t
            .goal
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(96)
            .collect(),
        inputs: t.inputs.clone(),
        atoms: t.atoms.clone(),
        after: None,
    };
    let prepared = describe(draft, None, files, citations, patch, Some(proof))?;
    insert(c, prepared, fp)
}

fn insert(c: &Connection, prepared: Prepared, fp: &str) -> Result<i64> {
    let d = prepared.draft;
    let out = put(c, prepared.product, "output", None)?;
    c.execute("INSERT INTO mode_tasks(operation,fingerprint,preview_digest,board,board_revision,task_mode,
        action,title,manifest,evidence,output,dependency,dependency_revision) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
        params![d.key,fp,prepared.digest,d.board,d.revision,json!(d.task_mode).as_str(),json!(d.action).as_str(),
            d.title,prepared.manifest.to_string(),prepared.evidence.to_string(),out,d.after,prepared.dependency_revision]).map_err(db)?;
    let id = c.last_insert_rowid();
    c.execute(
        "INSERT INTO mode_decisions(task,revision,outcome) VALUES(?,1,?)",
        params![id, prepared.outcome],
    )
    .map_err(db)?;
    Ok(id)
}

fn decide(c: &Connection, id: i64, revision: i64, decision: ModeDecision) -> Result<()> {
    let (from, to) = match decision {
        ModeDecision::Accept => ("pending", "accepted"),
        ModeDecision::Reject => ("pending", "rejected"),
        ModeDecision::Revoke => ("accepted", "revoked"),
    };
    if decision == ModeDecision::Accept {
        let (bytes, hash): (Vec<u8>, String) = c
            .query_row(
            "SELECT a.bytes,json_extract(m.evidence,'$.hash') FROM current_modes m JOIN assets a ON a.id=m.output
             LEFT JOIN current_modes p ON p.id=m.dependency AND p.board=m.board
             WHERE m.id=? AND m.revision=? AND m.outcome='pending' AND m.action!='verified_patch'
             AND (m.dependency IS NULL OR (p.revision=m.dependency_revision AND p.outcome='accepted'))",
                params![id, revision],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(db)?
            .ok_or(Error::Stale)?;
        if sha256(&bytes) != hash {
            return Err(Error::Stale);
        }
    }
    let n = c
        .execute(
            "INSERT INTO mode_decisions(task,revision,outcome)
        SELECT id,revision+1,? FROM current_modes WHERE id=? AND revision=? AND outcome=?",
            params![to, id, revision, from],
        )
        .map_err(db)?;
    if n != 1 {
        return Err(Error::Stale);
    }
    if decision == ModeDecision::Revoke {
        c.execute(
            "WITH RECURSIVE affected(id) AS (
            SELECT id FROM mode_tasks WHERE dependency=?1
            UNION SELECT m.id FROM mode_tasks m JOIN affected a ON m.dependency=a.id
        ) INSERT INTO mode_decisions(task,revision,outcome)
        SELECT id,revision+1,'stale' FROM current_modes
        WHERE id IN affected AND outcome NOT IN ('stale','revoked','rejected')",
            [id],
        )
        .map_err(db)?;
    }
    Ok(())
}

impl Studio {
    pub fn apply_mode(&mut self, cmd: Command, produce: Transform) -> Result<Value> {
        let fp = digest(&cmd);
        // The first read pins a WAL snapshot. A stale read-to-write upgrade
        // must abort, never publish a result against a different snapshot.
        let tx = self.0.transaction().map_err(db)?;
        let mut preview = None;
        let mut result = None;
        match cmd {
            Command::ModeDefault {
                board,
                revision,
                task_mode,
            } => {
                let changed = tx.execute(
                    "UPDATE boards SET default_task_mode=?,revision=revision+1 WHERE id=? AND revision=?",
                    params![json!(task_mode).as_str(), board, revision],
                ).map_err(db)?;
                if changed != 1 {
                    return Err(Error::Stale);
                }
            }
            Command::ModePreview { draft } => {
                let p = prepare(&tx, draft, produce)?;
                let mut details = p.evidence;
                details["inputs"] = json!(p.draft.inputs);
                details["profile_revision"] = json!(PROFILE);
                details["digest"] = json!(p.digest);
                preview = Some(details);
            }
            Command::ModeSubmit { draft, digest } => {
                result = Some(submit(&tx, draft, &digest, &fp, produce)?);
            }
            Command::ModeDecide {
                id,
                revision,
                decision,
            } => {
                decide(&tx, id, revision, decision)?;
            }
            _ => return Err(Error::Invalid),
        }
        let mut state = super::snapshot(&tx)?;
        state["result"] = json!(result);
        if let Some(details) = preview {
            state["mode_preview"] = details;
        }
        tx.commit().map_err(db)?;
        Ok(state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn legacy() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(SCHEMA).unwrap();
        knowledge::install(&c).unwrap();
        c.execute_batch(include_str!("../../migrations/studio-chief-001.sql"))
            .unwrap();
        c.execute_batch(
            "INSERT INTO boards(name,scene) VALUES ('legacy','{}');
            INSERT INTO jobs(operation,fingerprint,board,board_revision,kind,title,inputs,state)
            VALUES ('job-00001','hash',1,1,'todo','remember','[]','accepted');",
        )
        .unwrap();
        c
    }

    #[test]
    fn studio_upgrade_leaves_old_jobs_unclassified() {
        let mut c = legacy();
        let tx = c.transaction().unwrap();
        install(&tx, 1).unwrap();
        chief::install(&tx).unwrap();
        super::super::documents::install(&tx).unwrap();
        tx.execute_batch(super::super::SPACES_SQL).unwrap();
        tx.commit().unwrap();
        install(&c, 2).unwrap();
        super::super::documents::install(&c).unwrap();
        super::super::plugins::install(&c).unwrap();
        super::super::plugins::install(&c).unwrap();
        let result = super::super::snapshot(&c).unwrap();
        assert!(result["jobs"][0]["plugin"].is_null());
        assert_eq!(result["jobs"][0]["state"], "accepted");
        assert_eq!(result["boards"][0]["default_task_mode"], "work");
        assert_eq!(result["mode_tasks"], json!([]));
        c.execute_batch("UPDATE preferences SET v=999 WHERE k='mode_schema'")
            .unwrap();
        assert!(install(&c, 2).is_err());
    }

    #[test]
    fn chief_upgrade_preserves_writing_and_rejects_unlinked_delivery() {
        let mut c = legacy();
        install(&c, 1).unwrap();
        c.execute_batch(
            "INSERT INTO chief_runs(operation,fingerprint,board,task,state,summary,job,placed)
             VALUES('old-writer','hash',1,'{}','delivered','{}',1,1);",
        )
        .unwrap();
        let tx = c.transaction().unwrap();
        chief::install(&tx).unwrap();
        tx.commit().unwrap();
        chief::install(&c).unwrap();
        let old = &chief::runs(&c).unwrap()[0];
        assert_eq!(old["coding"], false);
        assert_eq!(old["targets"], json!([]));
        assert_eq!(old["task"], json!({}));
        assert_eq!(old["job"], 1);
        assert_eq!(old["placed"], 1);
        assert!(old["mode_task"].is_null());
        assert!(c
            .execute_batch(
                "INSERT INTO chief_runs(operation,fingerprint,board,task,state,summary,coding)
             VALUES('new-code','hash',1,'{}','delivered','{}',1);",
            )
            .is_err());
        c.execute_batch("UPDATE preferences SET v=999 WHERE k='chief_schema'")
            .unwrap();
        assert!(chief::install(&c).is_err());
    }

    #[test]
    fn failed_chief_upgrade_rolls_back_new_columns_and_version() {
        let mut c = legacy();
        install(&c, 1).unwrap();
        c.execute_batch("CREATE INDEX one_code_delivery ON jobs(board)")
            .unwrap();
        {
            let tx = c.transaction().unwrap();
            assert!(chief::install(&tx).is_err());
        }
        assert!(c.prepare("SELECT coding FROM chief_runs").is_err());
        assert!(c.prepare("SELECT mode_task FROM chief_runs").is_err());
        let version: i64 = c
            .query_row(
                "SELECT v FROM preferences WHERE k='chief_schema'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(version, 1);
    }

    #[test]
    fn failed_studio_migration_rolls_back_every_change() {
        let mut c = legacy();
        c.execute_batch("CREATE TABLE mode_decisions(existing TEXT)")
            .unwrap();
        {
            let tx = c.transaction().unwrap();
            assert!(install(&tx, 1).is_err());
        }
        let version: i64 = c
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 1);
        assert!(c.prepare("SELECT default_task_mode FROM boards").is_err());
        assert!(c.prepare("SELECT id FROM mode_tasks").is_err());
        let job: String = c
            .query_row("SELECT title FROM jobs WHERE id=1", [], |r| r.get(0))
            .unwrap();
        assert_eq!(job, "remember");
    }
}
