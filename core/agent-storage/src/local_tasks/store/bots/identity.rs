//! Resolve every write from current authority, twice: at disclosure and inside
//! BEGIN IMMEDIATE. Role text is descriptive and never supplies an action grant.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    action: String,
    label: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Save {
    #[serde(default)]
    model: bool,
    tools: Option<Vec<String>>,
    base_version: i64,
    draft_id: Option<String>,
    role: String,
    instructions: String,
    deliverable: String,
    requirements: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Trial {
    draft_id: String,
    draft_rev: i64,
    sample: String,
    #[serde(default)]
    skills: Vec<trial::Skill>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Publish {
    space: String,
    trial_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Enable {
    version: i64,
    trial_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Control {}

enum Effect {
    Create(String),
    Save {
        base: i64,
        role: Value,
    },
    Trial {
        draft: String,
        rev: i64,
        sample: String,
        config: Value,
        profile_epoch: i64,
    },
    Publish {
        source: Publish,
        draft: String,
        rev: i64,
    },
    Enable {
        source: Enable,
        change: i64,
        seal: String,
    },
    Control(&'static str),
}

pub(super) struct Plan {
    pub bot: String,
    pub target: String,
    pub expected: i64,
    pub disclosure: Value,
    pub deadline: i64,
    effect: Effect,
}

fn check_text(s: &str, limit: usize) -> Result<()> {
    if s.trim().is_empty()
        || s.chars().count() > limit
        || s.chars().any(|c| {
            c.is_control() && c != '\n'
                || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
    {
        return Err(INVALID);
    }
    Ok(())
}

fn control(action: &str, profile: &Value, binding: &Value) -> Result<&'static str> {
    let status = profile["status"].as_str().ok_or(DENIED)?;
    let bound = binding["status"].as_str();
    match action {
        "bot.pause" if status == "active" => Ok("paused"),
        "bot.resume" if status == "paused" => Ok("active"),
        "bot.archive" if status != "archived" => Ok("archived"),
        "bot.restore" if status == "archived" => Ok("active"),
        "bot.binding.pause"
            if matches!(
                bound,
                Some("pending" | "verified" | "applied_unverified" | "failed")
            ) =>
        {
            Ok("paused")
        }
        "bot.binding.resume"
            if status != "archived"
                && bound == Some("paused")
                && binding["phase"] == "verified"
                && !binding["binding_rev"].is_null() =>
        {
            Ok("verified")
        }
        "bot.binding.revoke" if !matches!(bound, None | Some("new" | "revoked")) => Ok("revoked"),
        _ => Err(STALE),
    }
}

fn parse<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T> {
    serde_json::from_value(v.clone()).map_err(|_| INVALID)
}

pub(super) fn plan(
    db: &Connection,
    owner: &str,
    ctx: &Caller,
    key: &str,
    input: &Value,
    now: i64,
) -> Result<Plan> {
    let action = input["action"].as_str().ok_or(INVALID)?;
    let id = operation_ref(owner, ctx, key, action)[..32].to_owned();
    let mut disclosure = json!({"request":input,"boundary":trial::boundary(),"project":null});
    if action == "bot.create" {
        let create: Create = parse(input)?;
        check_text(&create.label, 64)?;
        if create.action != action
            || create.label.contains('\n')
            || create.label.trim() != create.label
        {
            return Err(INVALID);
        }
        disclosure["new_bot"] = json!(id);
        disclosure["expected"] = json!(0);
        return Ok(Plan {
            bot: id.clone(),
            target: id,
            expected: 0,
            disclosure,
            deadline: i64::MAX,
            effect: Effect::Create(create.label),
        });
    }
    let mut data = input.clone();
    let obj = data.as_object_mut().ok_or(INVALID)?;
    let bot = obj
        .remove("bot_id")
        .and_then(|s| s.as_str().map(str::to_owned))
        .filter(|s| valid_id(s))
        .ok_or(INVALID)?;
    let expected = obj
        .remove("expected")
        .and_then(|s| s.as_i64())
        .filter(|v| (0..i64::MAX).contains(v))
        .ok_or(INVALID)?;
    obj.remove("action");
    let profile = queries::profile(db, owner, &bot)?;
    let profile_epoch = profile["control_epoch"].as_i64().ok_or(DENIED)?;
    let mut target = bot.clone();
    let mut deadline = i64::MAX;
    disclosure["profile"] = profile.clone();
    let scope = if action == "bot.revision.publish" {
        Some(input["space"].as_str().ok_or(INVALID)?)
    } else {
        ctx.space.as_deref()
    };
    let binding = if let Some(space) = scope {
        disclosure["project"] = queries::project(db, owner, space)?;
        let state = queries::binding(db, owner, space, &bot)?;
        disclosure["binding"] = state.clone();
        state
    } else {
        Value::Null
    };
    if ctx.space.is_some() && binding["control_epoch"] != expected {
        return Err(STALE);
    }
    let effect = match action {
        "bot.revision.save" => {
            let s: Save = parse(&data)?;
            if profile["status"] == "archived" || profile["head_version"] != s.base_version {
                return Err(STALE);
            }
            check_text(&s.role, 128)?;
            check_text(&s.instructions, 2000)?;
            check_text(&s.deliverable, 200)?;
            if !(1..=8).contains(&s.requirements.len()) {
                return Err(INVALID);
            }
            for r in &s.requirements {
                check_text(r, 200)?;
            }
            target = match s.draft_id {
                Some(id) if expected > 0 && valid_id(&id) => id,
                None if expected == 0 => id,
                _ => return Err(INVALID),
            };
            // A concurrent publication can leave an editable candidate
            // based on an older head. Keep that candidate for comparison,
            // but a new head needs a fresh draft, never a client-side rebase.
            let (rev, published, changed_base): (i64, bool, bool) = db
                .query_row(
                    "SELECT coalesce(max(draft_rev),0),
              EXISTS(SELECT 1 FROM bot_revision WHERE owner_id=?1 AND bot_id=?2 AND draft_id=?3),
              EXISTS(SELECT 1 FROM bot_draft WHERE owner_id=?1 AND bot_id=?2 AND draft_id=?3 AND base_version<>?4)
              FROM bot_draft WHERE owner_id=?1 AND bot_id=?2 AND draft_id=?3",
                    params![owner,bot,target,s.base_version],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .map_err(db_error)?;
            if expected != rev || published || changed_base {
                return Err(STALE);
            }
            let boundary = match (s.model, s.tools) {
                (true, Some(names)) => model_trial::with_tools(&names)?,
                (true, None) => model_trial::boundary(),
                (false, None) => trial::boundary(),
                _ => return Err(INVALID),
            };
            disclosure["boundary"] = boundary.clone();
            let role = json!({"role":s.role,"deliverable":s.deliverable,"instructions":s.instructions,
              "requirements":s.requirements,"boundary":boundary});
            disclosure["draft_id"] = json!(target);
            Effect::Save {
                base: s.base_version,
                role,
            }
        }
        "bot.trial" => {
            let t: Trial = parse(&data)?;
            if profile["status"] != "active" || !valid_id(&t.draft_id) || t.draft_rev < 1 {
                return Err(STALE);
            }
            check_text(&t.sample, 500)?;
            agent_proto::local_tasks::checklist(&t.sample)?;
            let deps = trial::dependencies(db, owner, ctx.project(), &t.skills)?;
            order::check_scope(db, owner, ctx.project(), &bot, &deps)?;
            let config = trial::resolve(
                db,
                owner,
                ctx.project(),
                &bot,
                &t.draft_id,
                t.draft_rev,
                &deps,
            )?;
            target = id;
            disclosure["trial_id"] = json!(target);
            disclosure["config"] = config.clone();
            Effect::Trial {
                draft: t.draft_id,
                rev: t.draft_rev,
                sample: t.sample,
                config,
                profile_epoch,
            }
        }
        "bot.revision.publish" | "bot.binding.enable" => {
            let space = scope.ok_or(INVALID)?;
            let trial = data["trial_id"]
                .as_str()
                .filter(|v| valid_id(v))
                .ok_or(INVALID)?;
            if action == "bot.binding.enable" && !queries::fresh_trial(db, owner, space, trial)? {
                return Err(STALE);
            }
            let t = trial::verified(db, owner, space, &bot, trial)?;
            if profile["status"] != "active"
                || t.profile_epoch != profile_epoch
                || t.binding_epoch != binding["control_epoch"]
                || t.expires <= now
            {
                return Err(STALE);
            }
            deadline = t.expires;
            disclosure["config"] = t.config.clone();
            disclosure["boundary"] = t.config["boundary"].clone();
            disclosure["expires_ms"] = json!(t.expires);
            disclosure["draft"] = json!({"draft_id":t.draft,"draft_rev":t.rev});
            if action == "bot.revision.publish" {
                let source: Publish = parse(&data)?;
                let (base,raw):(i64,String)=db.query_row("SELECT base_version,role_json FROM bot_draft WHERE owner_id=? AND bot_id=? AND draft_id=? AND draft_rev=?",
                    params![owner,bot,t.draft,t.rev],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db_error)?;
                if base != expected || profile["head_version"] != expected {
                    return Err(STALE);
                }
                disclosure["role"] = serde_json::from_str(&raw).map_err(|_| DENIED)?;
                disclosure["version"] = json!(expected + 1);
                Effect::Publish {
                    source,
                    draft: t.draft,
                    rev: t.rev,
                }
            } else {
                let source: Enable = parse(&data)?;
                let version = queries::activation_version(db, owner, space, &bot, source.version)?;
                if version["draft_id"] != t.draft
                    || version["draft_rev"] != t.rev
                    || matches!(
                        binding["status"].as_str(),
                        Some("pending" | "applied_unverified" | "paused")
                    )
                {
                    return Err(STALE);
                }
                let change = binding["change_rev"]
                    .as_i64()
                    .and_then(|n| n.checked_add(1))
                    .ok_or(DENIED)?;
                disclosure["revision"] = version;
                disclosure["change_rev"] = json!(change);
                Effect::Enable {
                    source,
                    change,
                    seal: digest(&t.config),
                }
            }
        }
        _ => {
            let _: Control = parse(&data)?;
            if ctx.space.is_none() {
                if profile_epoch != expected {
                    return Err(STALE);
                }
                disclosure["affected"] = queries::affected(db, owner, &bot)?;
            }
            let status = control(action, &profile, &binding)?;
            if action == "bot.binding.resume" {
                disclosure["config"] = binding::pointer_config(db, owner, ctx.project(), &bot)?;
            }
            disclosure["next_status"] = json!(status);
            Effect::Control(status)
        }
    };
    learning::require_methods(db, &disclosure["config"])?;
    Ok(Plan {
        bot,
        target,
        expected,
        disclosure,
        deadline,
        effect,
    })
}

pub(super) fn apply(
    db: &Connection,
    owner: &str,
    ctx: &Caller,
    plan: &Plan,
    now: i64,
    op: &str,
    executors: Executors,
) -> Result<Option<i64>> {
    let Plan {
        bot,
        target,
        expected,
        effect,
        ..
    } = plan;
    let space = ctx.project();
    let next = expected.checked_add(1).ok_or(INVALID)?;
    match effect {
        Effect::Create(label) => {
            db.execute(
                "INSERT INTO bot_profile(owner_id,bot_id,label,op_ref) VALUES(?,?,?,?)",
                params![owner, bot, label, op],
            )
            .map_err(db_error)?;
        }
        Effect::Save { base, role } => {
            let raw = role.to_string();
            db.execute(
                "INSERT INTO bot_draft VALUES(?,?,?,?,?,?,1,?,?)",
                params![owner, bot, target, next, base, raw, digest(&(1, &raw)), op],
            )
            .map_err(db_error)?;
        }
        Effect::Trial {
            draft,
            rev,
            sample,
            config,
            profile_epoch,
        } => {
            trial::Sample {
                bot,
                trial: target,
                draft,
                rev: *rev,
                sample,
                config,
                profile_epoch: *profile_epoch,
                binding_epoch: *expected,
                op,
                now,
            }
            .run(db, owner, space, executors)?;
        }
        Effect::Publish { source, draft, rev } => {
            db.execute(
                "INSERT INTO bot_revision VALUES(?,?,?,?,?,?,?,?,?)",
                params![
                    owner,
                    bot,
                    next,
                    expected,
                    draft,
                    rev,
                    source.space,
                    source.trial_id,
                    op
                ],
            )
            .map_err(db_error)?;
        }
        Effect::Enable {
            source,
            change,
            seal,
        } => {
            db.execute(
                "INSERT INTO bot_binding_revision VALUES(?,?,?,?,?,?,?,?)",
                params![
                    owner,
                    space,
                    bot,
                    change,
                    source.version,
                    source.trial_id,
                    seal,
                    op
                ],
            )
            .map_err(db_error)?;
            return Ok(Some(*change));
        }
        Effect::Control(status) => {
            db.execute(
                "INSERT INTO bot_control VALUES(?,?,?,?,?,?)",
                params![owner, space, bot, next, status, op],
            )
            .map_err(db_error)?;
        }
    }
    Ok(None)
}
