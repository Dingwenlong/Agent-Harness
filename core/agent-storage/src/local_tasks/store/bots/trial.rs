//! Bounded local trials use the same pure checklist producer as real work.
//! Only immutable digests are retained. No draft, task, output or file is created.
use super::*;
use agent_proto::local_tasks::checklist;

pub(super) const TRIAL_MS: i64 = 30 * 60 * 1000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Skill {
    slug: String,
    version: Value,
    digest: String,
}

pub(super) fn dependencies(db: &Connection, o: &str, s: &str, skills: &[Skill]) -> Result<Value> {
    if skills.len() > 8 {
        return Err(INVALID);
    }
    if !skills.is_empty() && learning::installed(db)? && !learning::enabled(db)? {
        return Err(DENIED);
    }
    skills
        .iter()
        .map(|k| method_scope::Key::resolve(db, o, s, &k.slug, &k.version, &k.digest))
        .collect::<Result<Vec<_>>>()
        .map(Value::Array)
}

// No fallback or stale archive substitution. Reopen the exact approved
// local package and its complete evidence chain, including its source session.
pub(in crate::local_tasks::store) fn methods(
    db: &Connection,
    owner: &str,
    space: &str,
    deps: &Value,
) -> Result<Value> {
    let specs = deps.as_array().filter(|a| a.len() <= 8).ok_or(INVALID)?;
    let mut result = Vec::with_capacity(specs.len());
    for spec in specs {
        if spec["kind"] == "directory" {
            let reference = &spec["ref"];
            let id = reference["key"].as_str().ok_or(DENIED)?;
            let hash = spec["digest"].as_str().ok_or(DENIED)?;
            if &method_scope::Key::resolve(db, owner, space, id, &reference["version"], hash)?
                != spec
                || result.iter().any(|v: &Value| v["slug"] == id)
            {
                return Err(DENIED);
            }
            let (name, body) = gateway::directory_method(db, owner, space, reference)?;
            if name.trim().is_empty()
                || name.chars().count() > 128
                || name.chars().any(char::is_control)
                || body.trim().is_empty()
                || body.chars().count() > 8192
            {
                return Err(DENIED);
            }
            result.push(json!({"slug":id,"version":reference["version"],"name":name,
                "digest":hash,"body":body,"checks":[]}));
            continue;
        }
        let slug = spec["id"].as_str().filter(|s| valid_id(s)).ok_or(INVALID)?;
        let version = spec["version"].as_i64().filter(|v| *v > 0).ok_or(INVALID)?;
        let hash = spec["digest"]
            .as_str()
            .filter(|s| hex(s, 64))
            .ok_or(INVALID)?;
        if spec
            != &json!({"kind":"skill","id":slug,"version":version,"digest":hash,"required":true,"purpose":"review"})
            || result.iter().any(|v: &Value| v["slug"] == slug)
        {
            return Err(INVALID);
        }
        let (sid,name):(String,String)=db.query_row("SELECT j.session_id,json_extract(j.request_json,'$.name')
            FROM bot_active_skill s JOIN skills k USING(owner_id,space_id,slug,version,package_hash)
            JOIN tool_journal j ON j.execution_id=k.publish_id AND j.owner_id=k.owner_id AND j.space_id=k.space_id
            WHERE s.owner_id=? AND s.space_id=? AND s.slug=? AND s.version=? AND s.package_hash=?",
            params![owner,space,slug,version,hash],|r| Ok((r.get(0)?,r.get(1)?))).optional()
            .map_err(db_error)?.ok_or(DENIED)?;
        let pinned = json!({"slug":slug,"version":version,"digest":hash,"name":name});
        let (mut evidence, live) = learn::bot_source(db, owner, space, &sid, &pinned)?;
        if !live {
            return Err(STALE);
        }
        evidence["checks"] = learn::bot_checks(db, owner, space, &sid, &pinned)?;
        result.push(evidence);
    }
    Ok(Value::Array(result))
}

pub(super) fn boundary() -> Value {
    json!({"level":2,"action":"checklist","object":"explicit_text","location":"local",
        "recipient":"requester","writes":false,"network":false,"effects":"draft_only",
        "max_chars":500,"calls":1,"fee":0,"source":"manual","review":"human"})
}

pub(super) fn resolve(
    db: &Connection,
    owner: &str,
    space: &str,
    bot: &str,
    draft: &str,
    rev: i64,
    deps: &Value,
) -> Result<Value> {
    transition::enabled(db, owner, space)?;
    let (raw,seal,ir):(String,String,i64)=db.query_row("SELECT role_json,digest,instruction_revision FROM bot_draft
         WHERE owner_id=?1 AND bot_id=?2 AND draft_id=?3 AND draft_rev=?4 AND
            draft_rev=(SELECT max(draft_rev) FROM bot_draft WHERE owner_id=?1 AND bot_id=?2 AND draft_id=?3)",
         params![owner,bot,draft,rev],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(db_error)?.ok_or(STALE)?;
    let role: Value = serde_json::from_str(&raw).map_err(|_| DENIED)?;
    if ir != 1 || role["boundary"] != boundary() || digest(&(ir, &raw)) != seal {
        return Err(DENIED);
    }
    let (policy, settings) = context::profile(db, owner, space)?;
    let project = transition::gate(db, owner, space)?.1;
    let checks = methods(db, owner, space, deps)?;
    order::configure(
        db,
        json!({"instructions":role["instructions"],"role_digest":seal,"instruction_revision":ir,
        "route":{"channel":"local","meter":"local"},"actions":["checklist"],
        "dependencies":deps,"method_evidence":digest(&checks),"budget":{"max_calls":1,"fee":0},
        "boundary":boundary(),"project_epoch":project,"policy_revision":policy,
        "policy_digest":digest(&settings)}),
    )
}

// Re-resolve instead of trusting the serialized configuration in a receipt.
pub(super) struct Verified {
    pub draft: String,
    pub rev: i64,
    pub profile_epoch: i64,
    pub binding_epoch: i64,
    pub config: Value,
    pub expires: i64,
}

pub(super) fn verified(
    db: &Connection,
    owner: &str,
    space: &str,
    bot: &str,
    trial: &str,
) -> Result<Verified> {
    let (draft,rev,profile_epoch,binding_epoch,raw,seal,expires):(String,i64,i64,i64,String,String,i64)=
        db.query_row("SELECT t.draft_id,t.draft_rev,t.profile_epoch,t.binding_epoch,t.config_json,t.config_digest,t.expires_ms
            FROM bot_trial_current t JOIN bot_trial_result r USING(owner_id,space_id,trial_id)
            WHERE t.owner_id=? AND t.space_id=? AND t.bot_id=? AND t.trial_id=?
              AND (t.channel='local' OR (t.channel='model' AND EXISTS(
                  SELECT 1 FROM bot_trial_call c WHERE c.owner_id=t.owner_id AND c.space_id=t.space_id
                  AND c.trial_id=t.trial_id AND c.status='completed' AND c.finished_ms<=r.checked_ms
                  AND c.route_digest=ctsk9_sha256(json_extract(t.config_json,'$.route')))))
              AND r.verdict='verified' AND r.actual_digest=t.config_digest",
            [owner,space,bot,trial],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?)))
            .optional().map_err(db_error)?.ok_or(STALE)?;
    let frozen: Value = serde_json::from_str(&raw).map_err(|_| DENIED)?;
    // Check the signed method set before resolving any directory or skill.
    // A migration-sealed B2 trial has no methods field.
    learning::require_methods(db, &frozen)?;
    let mut config = if frozen["route"]["channel"] == "model" {
        model_trial::resolve(db, owner, space, bot, &draft, rev, &frozen)?
    } else {
        resolve(db, owner, space, bot, &draft, rev, order::list(&frozen)?)?
    };
    // Only a migration-sealed trial may retain its original B2 encoding.
    if version(db)? == 11
        && db
            .query_row(
                "SELECT legacy FROM bot_trial_order WHERE owner_id=? AND space_id=? AND trial_id=?",
                [owner, space, trial],
                |r| r.get::<_, bool>(0),
            )
            .map_err(db_error)?
    {
        let old = config.as_object_mut().ok_or(DENIED)?;
        for key in ["methods", "method_count", "method_digest"] {
            old.remove(key);
        }
    } else {
        order::check_scope(db, owner, space, bot, order::list(&frozen)?)?;
    }
    if frozen != config || seal != digest(&config) {
        return Err(STALE);
    }
    Ok(Verified {
        draft,
        rev,
        profile_epoch,
        binding_epoch,
        config,
        expires,
    })
}

fn permits(config: &Value, action: &str) -> bool {
    config["actions"] == json!(["checklist"])
        && config["actions"][0] == action
        && config["boundary"] == boundary()
        && config["route"] == json!({"channel":"local","meter":"local"})
}

pub(super) struct Sample<'a> {
    pub bot: &'a str,
    pub trial: &'a str,
    pub draft: &'a str,
    pub rev: i64,
    pub sample: &'a str,
    pub config: &'a Value,
    pub profile_epoch: i64,
    pub binding_epoch: i64,
    pub op: &'a str,
    pub now: i64,
}

impl Sample<'_> {
    pub fn run(
        &self,
        db: &Connection,
        owner: &str,
        space: &str,
        executors: Executors,
    ) -> Result<()> {
        let Self {
            bot,
            trial,
            draft,
            rev,
            sample,
            config,
            profile_epoch,
            binding_epoch,
            op,
            now,
        } = *self;
        let seal = digest(config);
        let sample_digest = digest(&("b2.trial.sample.v1", owner, space, sample));
        let expires = now.checked_add(TRIAL_MS).ok_or(INVALID)?;
        db.execute(
            "INSERT INTO bot_trial VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,'local',?,?)",
            params![
                owner,
                space,
                bot,
                trial,
                draft,
                rev,
                profile_epoch,
                binding_epoch,
                config["project_epoch"].as_i64(),
                config["policy_revision"].as_i64(),
                config.to_string(),
                seal,
                sample_digest,
                expires,
                op
            ],
        )
        .map_err(db_error)?;
        if !permits(config, "checklist") || permits(config, "write_source") {
            return Err(DENIED);
        }
        let negative = digest(&("b2.trial.denied.v1", &seal, "write_source", DENIED));
        let d = Draft {
            goal: sample.into(),
            mode: "work".into(),
            action: "checklist".into(),
            executor: Some("tool".into()),
            space: space.into(),
            id: trial.into(),
            session: session(owner, space),
            generation: None,
            policy: None,
            revision: 1,
            sources: vec![],
            bindings: vec![],
            knowledge: vec![],
            delivery: None,
        };
        let (items, _) = checklist(sample)?;
        let required = context::profile(db, owner, space)?.1.required;
        let checks = methods(db, owner, space, order::list(config)?)?;
        let output = (executors.produce)(&d, None).and_then(|mut out| {
            assignment::verify_methods(&checks, sample, &mut out)?;
            Ok(out)
        });
        let accepted = output.as_ref().is_ok_and(|out| {
            out.filename == "checklist.md"
                && out.output.contains(&required)
                && out
                    .output
                    .lines()
                    .filter_map(|s| s.strip_prefix("- [ ] "))
                    .eq(items)
        });
        let (verdict, gaps) = if accepted {
            ("verified", "[]")
        } else {
            ("failed", "[\"checklist_mismatch\"]")
        };
        let positive = digest(&(
            "b2.trial.local.v1",
            &seal,
            sample_digest,
            output.map(|out| (out.output, out.filename, out.evidence)),
            verdict,
        ));
        db.execute(
            "INSERT INTO bot_trial_result VALUES(?,?,?,?,?,?,?,?,?)",
            params![owner, space, trial, seal, positive, negative, verdict, now, gaps],
        )
        .map_err(db_error)?;
        Ok(())
    }
}
