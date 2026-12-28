//! Private desktop frames. The storage layer decodes the nested, action-specific
//! request and denies unknown fields. No command accepts an approval or fee.
use super::*;

// Workspace scope is represented by absence, never a null/empty project.
fn project<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    let id = String::deserialize(d)?;
    if !hex(&id, 32) {
        return Err(serde::de::Error::custom("invalid project"));
    }
    Ok(Some(id))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ticket {
    #[serde(default, deserialize_with = "project")]
    pub space: Option<String>,
    pub action: String,
    pub op_key: String,
    pub request_digest: String,
    pub intent_ref: String,
}

#[derive(Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
pub enum Command {
    #[serde(rename = "bot.read")]
    Read {
        #[serde(default, deserialize_with = "project")]
        space: Option<String>,
        request: Value,
    },
    #[serde(rename = "bot.prepare")]
    Prepare {
        #[serde(default, deserialize_with = "project")]
        space: Option<String>,
        op_key: String,
        request: Value,
    },
    #[serde(rename = "bot.commit")]
    Commit(Ticket),
    #[serde(rename = "bot.cancel")]
    Cancel(Ticket),
    #[serde(rename = "operation.get")]
    Receipt {
        #[serde(default, deserialize_with = "project")]
        space: Option<String>,
        action: String,
        op_key: String,
        request_digest: String,
    },
}
