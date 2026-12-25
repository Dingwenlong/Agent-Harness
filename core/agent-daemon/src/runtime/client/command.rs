//! A single command on the second stdin line. No caller-supplied refs, keys,
//! approval fields, session generations or control revisions on this interface.
use super::*;
use serde::{Deserialize, Deserializer};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Action {
    Open,
    Find,
    Previous,
    OnlyThis,
    Submit,
    Recover,
    ResolveUnknown,
    Get,
    Takeover,
    Release,
    Artifact,
}

// Missing selects the default. Explicit null must not silently select a new
// session or the home project when an existing destination was intended.
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::runtime) struct Command {
    pub(super) action: Action,
    #[serde(default, deserialize_with = "present")]
    pub(super) space: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub(super) slot: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub(super) session_id: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub(super) task_id: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub(super) text: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub(super) version: Option<u64>,
    #[serde(default, deserialize_with = "present")]
    pub(super) hash: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub(super) page: Option<u16>,
}

pub(in crate::runtime) fn parse(line: &str) -> Result<Command> {
    if !line.starts_with('{') || line.len() > 4095 {
        return Err(INVALID);
    }
    let c: Command = serde_json::from_str(line).map_err(|_| INVALID)?;
    let submit = matches!(c.action, Action::Submit);
    let find = matches!(c.action, Action::Find);
    let previous = matches!(c.action, Action::Previous);
    let artifact = matches!(c.action, Action::Artifact);
    let need_task = matches!(
        c.action,
        Action::Get | Action::Artifact | Action::Takeover | Action::Release
    );
    if [&c.space, &c.session_id, &c.task_id]
        .into_iter()
        .flatten()
        .any(|s| !hex(s, 32))
        || c.slot.is_some() != matches!(c.action, Action::ResolveUnknown)
        || c.slot.as_ref().is_some_and(|s| !hex(s, 64))
        || c.task_id.is_some() != need_task
        || matches!(c.action, Action::Release) && c.space.is_none()
        || !submit && c.session_id.is_some() != previous
        || c.page.is_some_and(|n| {
            !matches!(c.action, Action::Open | Action::Find) || !(1..=MAX_PAGES).contains(&n)
        })
        || !find && c.text.is_some() != submit
        || find
            && c.text
                .as_ref()
                .is_some_and(|s| s.len() > 256 || s.chars().any(char::is_control))
        || c.text.as_ref().is_some_and(|s| {
            s.trim().is_empty()
                || s.chars().count() > 500
                || s.chars()
                    .any(|x| x.is_control() && !matches!(x, '\r' | '\n' | '\t'))
        })
        || c.version.is_some() != artifact
        || c.version.is_some_and(|v| v == 0 || v > i64::MAX as u64)
        || c.hash.is_some() != artifact
        || c.hash.as_ref().is_some_and(|h| !hex(h, 64))
    {
        return Err(INVALID);
    }
    Ok(c)
}
