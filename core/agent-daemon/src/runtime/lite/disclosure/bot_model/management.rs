//! Configuring a member and sending text always require separate decisions.
use super::*;

pub(in crate::runtime::lite::disclosure) struct Settings {
    pub rules: Text,
    pub limits: Text,
    pub billing: Text,
    pub cost: Text,
    pub calls: Text,
}

pub(in crate::runtime::lite::disclosure) fn settings(
    action: &str,
    d: &Value,
) -> Result<Option<Settings>> {
    let cfg = &d["config"];
    let model = cfg["route"]["channel"] == "model";
    let request = &d["request"];
    if action == "bot.revision.save" && request.get("tools").is_some() && request["model"] != true {
        return Err(DENIED);
    }
    // Never infer an outbound authority from a role draft, pause, revocation
    // or workspace-wide lifecycle operation. Some bindings may be metered.
    if cfg.is_null() {
        let draft = action == "bot.revision.save" && request["model"] == true;
        let control = matches!(
            action,
            "bot.pause"
                | "bot.resume"
                | "bot.archive"
                | "bot.restore"
                | "bot.binding.pause"
                | "bot.binding.revoke"
        );
        if !draft && !control {
            return Ok(None);
        }
        let rules = if draft {
            let tools = Tools::check(request, true)?;
            if d["boundary"] != tools.boundary() {
                return Err(DENIED);
            }
            word("bot.model.draftOnly")?
                .join(word("bot.model.scope")?)
                .join(tools.display(false)?)
        } else {
            word("bot.model.control")?
        };
        return Ok(Some(Settings {
            rules,
            limits: word("bot.model.separate")?,
            billing: word("bot.model.noRequest")?,
            cost: word("bot.model.noRequest")?,
            calls: word("calls")?,
        }));
    }
    if !model {
        return Ok(None);
    }
    let valid = match action {
        "bot.revision.publish" => {
            d["role"]["boundary"] == cfg["boundary"]
                && d["boundary"] == cfg["boundary"]
                && d["project"]["space"] == request["space"]
        }
        "bot.binding.enable" => {
            d["revision"]["role"]["boundary"] == cfg["boundary"] && d["boundary"] == cfg["boundary"]
        }
        // A resume reads the frozen pointer config, not a new draft.
        "bot.binding.resume" => d["next_status"] == "verified",
        _ => false,
    };
    if !valid || text(&cfg["instructions"])?.trim().is_empty() {
        return Err(DENIED);
    }
    let (route, label, cap, tools) = config(cfg)?;
    let r = BotModel::routing(route, label, cap)?;
    Ok(Some(Settings {
        rules: word("bot.model.future")?
            .join(r.recipient)
            .join(bot::original(&cfg["instructions"])?.into()),
        limits: word("bot.model.separate")?
            .join(word("bot.model.scope")?)
            .join(tools.display(false)?),
        billing: word("bot.model.future")?.join(r.billing),
        cost: word("bot.model.future")?.join(r.cost),
        calls: word("bot.model.noRequest")?
            .join(word("bot.model.future")?)
            .join(tools.calls(false)?),
    }))
}
