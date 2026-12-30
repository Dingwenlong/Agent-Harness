//! Only signed-in-build resources define approval language. Raw parameters
//! are appended once, never scanned as resource keys or format strings.
use super::*;
use std::{collections::BTreeMap, sync::OnceLock};
pub(super) const LOCALES: [&str; 3] = ["zh-CN", "en", "zh-TW"];
const CATALOG: &str = include_str!("words.tsv");
type Table = BTreeMap<&'static str, [&'static str; 3]>;
fn parse(source: &'static str) -> Result<Table> {
    let mut map = Table::new();
    for line in source.lines() {
        let mut parts = line.split('\t');
        let key = parts.next().ok_or(DENIED)?;
        let mut values: [&str; 3] = std::array::from_fn(|_| parts.next().unwrap_or_default());
        if key.trim().is_empty() || parts.next().is_some() || values[0].trim().is_empty() {
            return Err(DENIED);
        }
        let expected = values[0].matches("{}").count();
        for value in &mut values {
            if value.contains(['\r', '\n', '\0']) {
                return Err(DENIED);
            }
            if value.trim().is_empty() {
                // A blank translation must survive composition as missing.
                *value = "";
            } else if value.matches("{}").count() != expected
                || value.split("{}").any(|s| s.contains(['{', '}']))
            {
                return Err(DENIED);
            }
        }
        if map.insert(key, values).is_some() {
            return Err(DENIED);
        }
    }
    Ok(map)
}
fn table() -> Result<&'static Table> {
    static SET: OnceLock<Result<Table>> = OnceLock::new();
    SET.get_or_init(|| parse(CATALOG)).as_ref().map_err(|e| *e)
}
pub(super) fn fingerprint() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| agent_proto::sha256(CATALOG.as_bytes()))
}
pub(in crate::runtime::lite) fn language(locale: &str) -> Result<usize> {
    LOCALES.iter().position(|&s| s == locale).ok_or(DENIED)
}
pub(super) fn label(key: &str, index: usize) -> Result<&'static str> {
    table()?
        .get(key)
        .and_then(|v| v.get(index))
        .filter(|v| !v.contains("{}"))
        .copied()
        .ok_or(DENIED)
}

pub(super) struct Text(pub [String; 3]);
impl From<String> for Text {
    fn from(value: String) -> Self {
        Self(std::array::from_fn(|_| value.clone()))
    }
}
impl From<&str> for Text {
    fn from(value: &str) -> Self {
        Self::from(value.to_owned())
    }
}
impl Text {
    pub fn join(self, other: Self) -> Self {
        Self(std::array::from_fn(|i| {
            if self.0[i].trim().is_empty() || other.0[i].trim().is_empty() {
                String::new()
            } else {
                format!("{} {}", self.0[i], other.0[i])
            }
        }))
    }
}
pub(super) fn words(key: &str, params: &[&str]) -> Result<Text> {
    let template = table()?.get(key).ok_or(DENIED)?;
    if template[0].matches("{}").count() != params.len() {
        return Err(DENIED);
    }
    Ok(Text(template.map(|s| {
        if s.is_empty() {
            return String::new();
        }
        let mut pieces = s.split("{}");
        let mut out = pieces.next().unwrap_or_default().to_owned();
        for p in params {
            out.push_str(p);
            out.push_str(pieces.next().unwrap_or_default())
        }
        out
    })))
}
pub(super) fn word(key: &str) -> Result<Text> {
    words(key, &[])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_missing_translations_can_fall_back() {
        let catalog = parse("key\t用量 {}\t　 \t用量 {}").unwrap();
        assert_eq!(catalog["key"][1], "");
        assert!(Text::from("　 ").join("digest".into()).0[1].is_empty());
        assert!(parse("key\t　\tUsage\t用量").is_err());
        assert!(parse("key\t用量 {}\tUsage\t用量 {}").is_err());
        assert!(parse("key\t用量\tUsage {value}\t用量").is_err());
        assert!(parse("key\t用量 {}\tUsage {{}}\t用量 {}").is_err());
        assert!(label("client", 1).is_err());
    }
    #[test]
    fn actions_share_a_complete_catalog_and_never_format_originals_twice() {
        for (k, v) in table().unwrap() {
            assert!(v.iter().all(|s| !s.is_empty()), "{k}");
        }
        for &(key, _) in SCHEMA
            .iter()
            .chain(task::layout())
            .chain(bot::FIELDS)
            .chain(learning::FIELDS)
            .chain(learning::HISTORY_FIELDS)
            .chain(bot_model::FIELDS)
        {
            for i in 0..3 {
                assert!(!label(key, i).unwrap().is_empty());
            }
        }
        for line in words("client", &["{} 支付\t原文"]).unwrap().0 {
            assert!(line.ends_with("{} 支付\t原文"));
        }
        assert!(word("client").is_err());
        assert!(word("unrecognized").is_err());
    }
}
