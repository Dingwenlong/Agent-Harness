//! Proof of an independent, local-only checklist. Every source is resolved anew
//! from the writer snapshot, including at C2 release and first unit claim.
use super::*;
use identity::Fields;
use std::fs;

fn directory(path: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(path).map_err(|_| REQUIRED)?;
    if !meta.is_dir() || meta.is_symlink() {
        return Err(REQUIRED);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(REQUIRED);
        }
    }
    Ok(())
}

fn absent(db: &Connection) -> Result<()> {
    // The host holds the root and profile pins for this connection's entire
    // lifetime. Never follow a caller-supplied path, or open/migrate Studio.
    let path = Path::new(db.path().ok_or(REQUIRED)?);
    if !path.ends_with("project-tasks/tasks.sqlite3") {
        return Err(REQUIRED);
    }
    let profile = path.parent().ok_or(REQUIRED)?;
    let root = profile.parent().ok_or(REQUIRED)?;
    directory(root)?;
    directory(profile)?;
    for entry in [
        "content.binding",
        "content",
        "content.sqlite3",
        "studio.sqlite3",
    ] {
        for suffix in ["", "-journal", "-shm", "-wal"] {
            match fs::symlink_metadata(root.join(format!("{entry}{suffix}"))) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                _ => return Err(REQUIRED),
            }
        }
    }
    Ok(())
}

// Encode the permitted scalar grammar of a validated code test. These cases
// apply to coding only, but editing the policy must change a checklist intent.
fn scalar(h: &mut Fields, v: &Value) -> Result<()> {
    match v {
        Value::String(s) => {
            h.text("string");
            h.text(s)
        }
        Value::Bool(b) => {
            h.text("bool");
            h.flag(*b)
        }
        Value::Null => h.text("null"),
        Value::Number(n) => {
            h.text("integer");
            h.number(n.as_i64().ok_or(REQUIRED)? as u64)
        }
        _ => return Err(REQUIRED),
    }
    Ok(())
}

pub(super) struct Projection {
    pub digest: String,
    pub required: String,
    pub policy: i64,
    pub turn: Option<Value>,
}

pub(super) fn projection(
    executors: Executors,
    db: &Connection,
    owner: &str,
    d: &Draft,
) -> Result<Projection> {
    transition::enabled(db, owner, &d.space)?;
    let (enabled, generation) = transition::gate(db, owner, &d.space)?;
    if !enabled || generation <= 0 {
        return Err(DENIED);
    }
    let (policy, settings) = context::profile(db, owner, &d.space).map_err(|_| REQUIRED)?;
    if policy != d.policy.unwrap_or(1) {
        return Err(STALE);
    }
    // Revision one means the LEFT JOIN in profile found no policy. Never
    // interpret a malformed persisted row as the default project rules.
    if policy == 1
        && db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM task_profiles WHERE owner_id=? AND space_id=?)",
                [owner, &d.space],
                |r| r.get::<_, bool>(0),
            )
            .map_err(|_| REQUIRED)?
    {
        return Err(REQUIRED);
    }
    if policy < 1
        || settings.model != "off"
        || settings.required.chars().count() > 120
        || settings.required.trim() != settings.required
        || settings.required.chars().any(char::is_control)
        || !context::valid_cases(&settings.cases)
        || d.generation.is_none()
        || d.mode != "work"
        || d.action != "checklist"
        || d.executor.as_deref().unwrap_or("tool") != "tool"
        || d.delivery.is_some()
        || !d.sources.is_empty()
        || !d.knowledge.is_empty()
        || !d.bindings.is_empty()
    {
        return Err(REQUIRED);
    }
    absent(db)?;
    let imported: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM source_imports
        WHERE owner_id=? AND space_id=? AND source='studio')",
            [owner, &d.space],
            |r| r.get(0),
        )
        .map_err(|_| REQUIRED)?;
    if imported {
        return Err(REQUIRED);
    }
    let route = context::resolve(executors, db, owner, d).map_err(|_| REQUIRED)?;
    if route["mode"] != "work"
        || route["executor"] != "tool"
        || route["model"] != "off"
        || route["network"] != false
        || route["privacy"] != "local_only"
        || route["billing"] != "device"
        || route["maxModelCalls"] != 0
        || route["required"] != settings.required
        || route["delivery"] != "file"
        || !route["knowledge"].is_null()
        || !route["packageHash"].is_null()
        || route["units"].as_array().map(Vec::len) != Some(1)
        || route["units"][0]["unit"] != "checklist"
        || route["units"][0]["mode"] != "work"
        || route["units"][0]["maxCalls"] != 0
        || !route["units"][0]["dependency"].is_null()
    {
        return Err(REQUIRED);
    }
    let local = memory::checked_local(db, owner, &d.space, &d.session).map_err(|_| REQUIRED)?;
    let preferences = local.labels;
    // Checklist production satisfies list formatting, and context::run adds
    // detailed evidence. Never pretend to have applied arbitrary instructions.
    if preferences
        .iter()
        .any(|s| !matches!(s.as_str(), "详细说明步骤与依据" | "优先整理为清单"))
    {
        return Err(REQUIRED);
    }
    let selection=db.query_row(
        "SELECT slug,version,package_hash FROM learned_selection WHERE owner_id=? AND space_id=? AND session_id=?",
        [owner,&d.space,&d.session],|r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?,r.get::<_,String>(2)?))
    ).optional().map_err(|_|REQUIRED)?;
    let loaded = learn::loaded(db, owner, &d.space, &d.session).map_err(|_| REQUIRED)?;
    let skill = match (selection, loaded) {
        (None, None) => None,
        (Some((slug, version, hash)), Some(s))
            if s["slug"] == slug
                && s["version"] == version
                && version > 0
                && s["digest"] == hash
                && s["scripts"] == false
                && hex(&hash, 64)
                && s["name"].is_string() =>
        {
            Some(json!({"slug":slug,"version":version,"digest":hash,"name":s["name"]}))
        }
        _ => return Err(REQUIRED),
    };
    let expected = if preferences.is_empty() && skill.is_none() {
        None
    } else {
        let mut turn = json!({"preferences":preferences,"skill":skill});
        if let Some(key) = local.learning {
            turn["learning"] = json!(key);
        }
        Some(turn)
    };
    if route.get("turn") != expected.as_ref() {
        return Err(REQUIRED);
    }
    let mut h = Fields::new("r1-checklist-context-v1");
    h.text(owner);
    h.text(&d.space);
    h.text(&d.session);
    h.number(policy as u64);
    h.text(&settings.model);
    h.flag(settings.no_model);
    h.flag(settings.skill);
    h.flag(settings.inspector);
    h.flag(settings.poster);
    h.text(&settings.required);
    h.number(settings.cases.len() as u64);
    for c in settings.cases {
        h.text(c["symbol"].as_str().ok_or(REQUIRED)?);
        let args = c["args"].as_array().ok_or(REQUIRED)?;
        h.number(args.len() as u64);
        for x in args {
            scalar(&mut h, x)?;
        }
        scalar(&mut h, &c["expected"])?;
        h.flag(c["keep"].as_bool().ok_or(REQUIRED)?);
    }
    h.flag(enabled);
    h.number(generation as u64);
    h.number(preferences.len() as u64);
    for s in preferences {
        h.text(&s);
    }
    h.number(local.versions.len() as u64);
    for (id, version) in local.versions {
        if version <= 0 {
            return Err(REQUIRED);
        }
        h.text(&id);
        h.number(version as u64);
    }
    h.flag(skill.is_some());
    if let Some(s) = skill {
        h.text(s["slug"].as_str().ok_or(REQUIRED)?);
        h.number(s["version"].as_u64().ok_or(REQUIRED)?);
        h.text(s["digest"].as_str().ok_or(REQUIRED)?);
        h.text(s["name"].as_str().ok_or(REQUIRED)?);
    }
    h.text("no-studio");
    h.number(0); // No required or selected external sources.
    Ok(Projection {
        digest: h.end(),
        policy,
        required: settings.required,
        turn: expected,
    })
}

pub(in crate::local_tasks::store) fn original(
    db: &Connection,
    owner: &str,
    d: &Draft,
    run: &str,
) -> Result<bool> {
    db.query_row("SELECT EXISTS(SELECT 1 FROM task_operations o JOIN task_runs r
        USING(owner_id,space_id,task_id) WHERE o.owner_id=? AND o.space_id=? AND o.task_id=?
        AND o.kind='r1.submit.v1' AND o.operation_key=o.task_id AND r.attempt=1 AND r.execution_id=?)",
        [owner,&d.space,&d.id,run],|r|r.get(0)).map_err(db_error)
}

pub(in crate::local_tasks::store) fn dependencies(
    executors: Executors,
    db: &Connection,
    owner: &str,
    d: &Draft,
) -> Result<String> {
    Ok(projection(executors, db, owner, d)?.digest)
}

pub(in crate::local_tasks::store) fn revalidate(
    executors: Executors,
    db: &Connection,
    owner: &str,
    d: &Draft,
    run: &str,
) -> Result<()> {
    let saved:Option<String>=db.query_row(
        "SELECT json_extract(e.rules,'$.r1_context_digest') FROM execution_routes e
          JOIN dispatch_gates g ON g.run_id=e.execution_id JOIN task_writers w USING(owner_id,space_id,task_id)
          WHERE g.owner_id=? AND g.space_id=? AND g.task_id=? AND g.run_id=? AND g.kind='local'
          AND w.writer='core' AND w.generation=g.writer_generation",
        [owner,&d.space,&d.id,run],|r|r.get(0)).optional().map_err(db_error)?.flatten();
    if saved.as_deref() != Some(&dependencies(executors, db, owner, d)?) {
        return Err(REQUIRED);
    }
    Ok(())
}
