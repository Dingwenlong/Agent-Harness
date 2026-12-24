//! Two views of the same pure analyses. API calls own literal arguments;
//! project plans can refer only to frozen inputs by one-based ordinal.
use super::{json, Deserialize, Result, Serialize, Value, INVALID};
use agent_proto::local_tasks::Source;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Analysis {
    TextStats,
    GroupItems,
}

#[derive(Clone, Copy, Default)]
pub struct ProjectTools {
    count: u8,
    measure: bool,
    dedupe: bool,
}

fn definitions(project: Option<ProjectTools>) -> Vec<Value> {
    use Analysis::*;
    [TextStats, GroupItems].into_iter()
        .filter(|&tool| project.is_none_or(|scope| scope.offered(tool)))
        .map(|name|{
            let (description, properties, required) = match (name,project) {
                (TextStats, None) => ("Count characters, lines and whitespace-separated words in supplied text, up to 4096 UTF-8 bytes.",
                    json!({"text":{"type":"string"}}),json!(["text"])),
                (GroupItems,None) => ("Group 1 to 64 strings by exact equality. Return each group's one-based input positions.",
                    json!({"items":{"type":"array","items":{"type":"string"}}}),json!(["items"])),
                (TextStats, Some(p)) => ("measure：按序号统计行数和字符数。省略 index 汇总全部输入。",
                    json!({"index":{"type":"integer","minimum":1,"maximum":p.count}}),json!([])),
                (GroupItems,Some(_)) => ("dedupe：按相同正文分组并保留全部来源，仅返回组数和重复数。",
                    json!({}),json!([])),
            };
            json!({"name":name,"description":description,"parameters":{"type":"object","properties":properties,
                 "required":required,"additionalProperties":false}})
        }).collect()
}

pub(super) fn literal_tools() -> Vec<Value> {
    definitions(None)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Call {
    name: Analysis,
    arguments: Args,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Args {
    One { index: u8 },
    All {},
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectAnalysis {
    TextStats(Option<u8>),
    GroupItems,
}

impl ProjectTools {
    /// Derive availability exclusively from validated inspect counts and
    /// the current menu. No extra discovery request consumes a model turn.
    pub fn new(count: u32, measure: bool, dedupe: bool) -> Self {
        if !(1..=8).contains(&count) {
            return Self::default();
        }
        Self {
            count: count as u8,
            measure,
            dedupe,
        }
    }

    fn offered(self, tool: Analysis) -> bool {
        match tool {
            Analysis::TextStats => self.measure,
            Analysis::GroupItems => self.dedupe && self.count > 1,
        }
    }

    pub fn catalog(self) -> Vec<Value> {
        definitions(Some(self))
    }

    pub fn parse(self, input: &str) -> Result<ProjectAnalysis> {
        if input.len() > 256 || !input.starts_with('{') {
            return Err(INVALID);
        }
        let call: Call = serde_json::from_str(input).map_err(|_| INVALID)?;
        if !self.offered(call.name) {
            return Err(INVALID);
        }
        match (call.name, call.arguments) {
            (Analysis::TextStats, Args::All {}) => Ok(ProjectAnalysis::TextStats(None)),
            (Analysis::TextStats, Args::One { index }) if (1..=self.count).contains(&index) => {
                Ok(ProjectAnalysis::TextStats(Some(index)))
            }
            (Analysis::GroupItems, Args::All {}) => Ok(ProjectAnalysis::GroupItems),
            _ => Err(INVALID),
        }
    }
}

pub(super) enum Literal<'a> {
    Stats(&'a str),
    Groups(Vec<&'a str>),
}

pub(super) fn literal<'a>(name: &str, args: &'a Value) -> Result<Literal<'a>> {
    if args.as_object().is_none_or(|v| v.len() != 1) {
        return Err(INVALID);
    }
    let name: Analysis = serde_json::from_value(json!(name)).map_err(|_| INVALID)?;
    let text = |value: &'a Value, max: usize| {
        value
            .as_str()
            .filter(|s| s.len() <= max && super::visible(s))
            .ok_or(INVALID)
    };
    match name {
        Analysis::TextStats => Ok(Literal::Stats(text(&args["text"], 4096)?)),
        Analysis::GroupItems => {
            let items = args["items"]
                .as_array()
                .filter(|items| (1..=64).contains(&items.len()))
                .ok_or(INVALID)?;
            Ok(Literal::Groups(
                items
                    .iter()
                    .map(|v| text(v, 128))
                    .collect::<Result<Vec<_>>>()?,
            ))
        }
    }
}

impl Literal<'_> {
    pub(super) fn compute(self) -> Value {
        match self {
            Self::Stats(t) => {
                let (lines, characters) = stats(t);
                json!({"characters":characters,"lines":lines,"words":t.split_whitespace().count()})
            }
            Self::Groups(items) => json!({"positions":groups(items.into_iter())}),
        }
    }
}

fn stats(text: &str) -> (usize, usize) {
    (text.lines().count(), text.chars().count())
}

fn groups<'a>(items: impl Iterator<Item = &'a str>) -> Vec<Vec<usize>> {
    let mut groups = BTreeMap::<&str, Vec<usize>>::new();
    for (i, x) in items.enumerate() {
        groups.entry(x).or_default().push(i + 1);
    }
    groups.into_values().collect()
}

impl ProjectAnalysis {
    /// Independently compute the only two numbers allowed to leave the
    /// local journal. No positions, filenames or excerpts cross this boundary.
    pub(crate) fn summary(self, sources: &[Source]) -> Result<(usize, usize)> {
        if !(1..=8).contains(&sources.len()) {
            return Err(INVALID);
        }
        let texts = sources.iter().map(|s| s.text.as_str());
        Ok(match self {
            Self::TextStats(Some(n)) => {
                let i = n.checked_sub(1).ok_or(INVALID)?;
                stats(&sources.get(i as usize).ok_or(INVALID)?.text)
            }
            Self::TextStats(None) => texts
                .map(stats)
                .fold((0, 0), |(l, c), (lines, chars)| (l + lines, c + chars)),
            Self::GroupItems => {
                let count = groups(texts).len();
                (count, sources.len() - count)
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool_calling::Invocation;

    #[test]
    fn shared_tools_have_the_same_results_but_separate_argument_scopes() {
        let scoped = ProjectTools::new(3, true, true);
        let words = ["private", "甲\r\n🙂", "private"];
        let sources = words.map(|text| Source {
            name: "local.txt".into(),
            text: text.into(),
        });
        let call = |name: &str, args: Value| {
            Invocation::parse(&json!({"id":"one","name":name,"arguments":args}))
        };
        let stats = call("text_stats", json!({"text":words[1]}))
            .unwrap()
            .compute()
            .unwrap();
        assert_eq!(stats, json!({"lines":2,"characters":4,"words":2}));
        let summary = scoped
            .parse(r#"{"name":"text_stats","arguments":{"index":2}}"#)
            .unwrap();
        assert_eq!(summary.summary(&sources), Ok((2, 4)));
        let grouped = call("group_items", json!({"items":words}))
            .unwrap()
            .compute()
            .unwrap();
        assert_eq!(grouped, json!({"positions":[[1,3],[2]]}));
        let count = scoped
            .parse(r#"{"name":"group_items","arguments":{}}"#)
            .unwrap();
        assert_eq!(count.summary(&sources), Ok((2, 1)));
        assert!(call("text_stats", json!({"index":2})).is_err());
        assert!(call("group_items", json!({})).is_err());
        assert!(scoped
            .parse(r#"{"name":"text_stats","arguments":{"text":"secret"}}"#)
            .is_err());
        assert!(scoped
            .parse(r#"{"name":"group_items","arguments":{"items":["secret"]}}"#)
            .is_err());
        assert!(ProjectTools::new(9, true, true).catalog().is_empty());
    }
}
