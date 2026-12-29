//! CTSK 11 commits the ordered method list separately from the historical
//! local-skill projection. Both are derived from the verified trial.
use super::*;

const ACTION: &str = "assignment.request";

pub(in crate::local_tasks::store) fn learn(goal: &str) -> bool {
    // Match the desktop command boundary, including ECMAScript's BOM
    // whitespace and Unicode NEXT LINE.
    goal.split(|ch: char| ch.is_whitespace() || ch == '\u{feff}')
        .find(|token| !token.is_empty())
        .is_some_and(|token| token.eq_ignore_ascii_case("/learn"))
}

pub(super) fn check_scope(
    db: &Connection,
    owner: &str,
    space: &str,
    bot: &str,
    deps: &Value,
) -> Result<()> {
    if version(db)? == 11 {
        // Do not disclose even a trial result to an unscoped recipient.
        // The signed bot_method_current view repeats this check at activation.
        for spec in deps.as_array().ok_or(DENIED)? {
            let allowed: bool = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM method_scope s WHERE s.owner_id=?1 AND s.space_id=?2
                   AND s.kind='skill' AND s.object_id=?3 AND s.method_version=?4 AND s.digest=?5
                   AND (s.bot_id IS NULL OR s.bot_id=?6)
                   AND NOT EXISTS(SELECT 1 FROM method_disable d WHERE d.owner_id=s.owner_id
                     AND d.space_id=s.space_id AND d.kind=s.kind AND d.object_id=s.object_id
                     AND d.method_version=s.method_version AND d.digest=s.digest
                     AND d.recipient IN ('',?6)))",
                params![owner, space, spec["id"].as_str(), spec["version"].as_i64(),
                    spec["digest"].as_str(), bot],
                |r| r.get(0),
            ).map_err(db_error)?;
            if !allowed {
                return Err(DENIED);
            }
        }
    }
    Ok(())
}

pub(super) fn configure(db: &Connection, mut config: Value) -> Result<Value> {
    if version(db)? == 11 {
        // Directory grants require an independent readback. Until that path
        // is available this writer only constructs explicit local methods.
        let methods = config["dependencies"].clone();
        config["method_count"] = json!(methods.as_array().ok_or(DENIED)?.len());
        config["method_digest"] = json!(digest(&methods));
        config["methods"] = methods;
    }
    Ok(config)
}

fn list(config: &Value) -> Result<&[Value]> {
    // Only bot_trial_current can return a legacy config without methods.
    let local = &config["dependencies"];
    let methods = config.get("methods").unwrap_or(local);
    if methods != local {
        return Err(DENIED);
    }
    methods.as_array().map(Vec::as_slice).ok_or(DENIED)
}

/// The signed DDL verifies the hash against the actual task at insertion.
/// Keep the original B2 operation binding inside the v11 evidence field.
pub(super) fn request(
    db: &Connection,
    owner: &str,
    ctx: &Caller,
    key: &str,
    d: &Value,
) -> Result<(String, String)> {
    let model = d["network"] == true;
    let domain = if model {
        model_assignment::DOMAIN
    } else {
        "b2.assignment.v1"
    };
    let bound = fingerprint(owner, ctx, key, ACTION, domain, d);
    if version(db)? == 10 {
        return Ok((bound, digest(d)));
    }
    let space = ctx.project();
    let member = &d["member"];
    let config = &member["config"];
    let methods = list(config)?;
    let intent = d["intent_id"].as_str().ok_or(DENIED)?;
    let goal = d["input"].as_str().ok_or(DENIED)?;
    let (kind, task, run, assignment, acceptance, route) = if model {
        let task = d["task_id"].as_str().ok_or(DENIED)?.to_owned();
        let assignment = digest(&(domain, intent))[..32].to_owned();
        let op = operation_ref(owner, ctx, key, ACTION);
        let run = digest(&("b2.run.model.v1", owner, space, &task, &assignment, op));
        // The personal ledger creates the same home-bound acceptance. A
        // different shape, including changed human criteria, must fail closed.
        let mut scope = scope(
            owner,
            space,
            json!([{"space_id":space,
            "resource_ref":digest(&(owner,&task,"input")),"revision":1,"policy_revision":1}]),
        );
        scope["privacy_mode"] = json!("sync_to_platform");
        let acceptance = json!({"revision":1,"scope":scope,"criteria":[{
            "criterion_id":"answer","kind":"human","required":true,"scope":scope,
            "rule":{"prompt":"是否接受该任务的交付结果？"}}]});
        // SQLite appends permit to the verified route. Re-serializing as
        // a sorted object would produce different bytes.
        let route = db
            .query_row(
                "SELECT json_set(?1,'$.permit',?2)",
                params![
                    config["route"].to_string(),
                    d["permit"].as_str().ok_or(DENIED)?
                ],
                |r| r.get::<_, String>(0),
            )
            .map_err(db_error)?;
        ("bot_model", task, run, assignment, acceptance, route)
    } else {
        let task = digest(&("b2.root.local.v1", intent))[..32].to_owned();
        let assignment = digest(&("b2.assignment.local.v1", intent))[..32].to_owned();
        let run = digest(&(owner, space, &task, "local", 1));
        let (_, scope) = record::source_for(owner, space, &task, None);
        let acceptance = record::first_acceptance(&scope, d["criterion"].as_str().ok_or(DENIED)?);
        (
            "local",
            task,
            run,
            assignment,
            acceptance,
            config["route"].to_string(),
        )
    };
    let commitment = json!([
        "assignment.v11",
        owner,
        space,
        task,
        d["session"],
        run,
        assignment,
        kind,
        d["bot_id"],
        member["version"],
        member["binding_rev"],
        member["grant_epoch"],
        member["profile_epoch"],
        member["binding_epoch"],
        member["project_epoch"],
        intent,
        sha256(goal.as_bytes()),
        digest(&acceptance),
        bound,
        d["max_attempts"],
        route,
        digest(&config["dependencies"]),
        digest(config),
        methods.len(),
        digest(&methods)
    ]);
    Ok((digest(&commitment), bound))
}

pub(super) fn insert(
    db: &Connection,
    owner: &str,
    space: &str,
    task: &str,
    run: &str,
    assignment: &str,
    d: &Value,
) -> Result<()> {
    if version(db)? == 10 {
        return Ok(());
    }
    let methods = list(&d["member"]["config"])?;
    db.execute(
        "INSERT INTO assignment_order VALUES(?,?,?,?,?,?,?)",
        params![
            owner,
            space,
            task,
            run,
            assignment,
            methods.len(),
            digest(&methods)
        ],
    )
    .map_err(db_error)?;
    for (i, spec) in methods.iter().enumerate() {
        db.execute(
            "INSERT INTO assignment_method(owner_id,space_id,assignment_id,ordinal,spec)
            VALUES(?,?,?,?,?)",
            params![owner, space, assignment, i + 1, spec.to_string()],
        )
        .map_err(db_error)?;
    }
    Ok(())
}
