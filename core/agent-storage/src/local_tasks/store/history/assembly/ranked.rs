//! CTSK 11. Only an effective, user-confirmed correction may settle a
//! disagreement. Words such as "corrected" in message text confer no rank.
use super::*;

const DECISIONS: &[&str] = &[
    "最后的决定",
    "最後的決定",
    "最后决定",
    "最後決定",
    "最终决定",
    "最終決定",
    "最新决定",
    "最新決定",
    "最新的决定",
    "最新的決定",
    "最新结论",
    "最新結論",
    "latest decision",
    "final decision",
];

fn literal(text: &str, name: &str) -> bool {
    if name.is_ascii() && words(name).next() == Some(name) {
        return words(text).any(|word| word == name);
    }
    text.match_indices(name).any(|(at, _)| {
        let close = match text[..at].chars().next_back() {
            Some('《') => '》',
            Some('「') => '」',
            Some('“') => '”',
            _ => return true,
        };
        text[at + name.len()..].starts_with(close)
    })
}

struct Topic {
    words: HashSet<String>,
    identifiers: HashSet<String>,
    // A quoted name is one literal. Adjacent CJK pairs alone cannot
    // distinguish e.g. 《潮汐发布会》 from 《潮汐发布会场》.
    names: Vec<String>,
    decision: bool,
}

// A corrected goal stands on its own. Its ordinary reply may match a
// different query, but neither role supplies terms for the other one.
// Ordinary answers still use their question for context.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Evidence {
    Goal,
    Reply,
    Pair,
}

impl Evidence {
    fn role(self) -> usize {
        usize::from(self != Self::Goal)
    }

    fn fields<T>(self, [goal, reply]: [Option<T>; 2]) -> [Option<T>; 2] {
        match self {
            Self::Goal => [goal, None],
            Self::Reply => [None, reply],
            Self::Pair => [goal, reply],
        }
    }
}

fn version_token(word: &str) -> bool {
    if let Some(version) = word.strip_prefix('v') {
        return version.starts_with(|c: char| c.is_ascii_digit());
    }
    word.split_once('.').is_some_and(|(major, minor)| {
        !major.is_empty()
            && major.bytes().all(|b| b.is_ascii_digit())
            && minor.starts_with(|c: char| c.is_ascii_digit())
    })
}

impl Topic {
    fn new(query: &str) -> Self {
        let decision = contains(query, DECISIONS);
        // Intent markers are not topic evidence. A bare request for the last
        // decision may resolve a unique head, a named request must match it.
        let mut subject = query.to_owned();
        if decision {
            for marker in DECISIONS.iter().copied().chain([
                "再写一版",
                "再寫一版",
                "重写",
                "重寫",
                "按照",
                "根据",
                "根據",
                "请按",
                "請按",
                "关于",
                "關於",
                "是什么",
                "是什麼",
                "rewrite",
                "using",
                "based on",
            ]) {
                subject = subject.replace(marker, " ");
            }
        }
        let mut words = terms(&subject);
        // Short numbers and versions (including v2) are discriminators too.
        let mut identifiers: HashSet<_> = super::words(query)
            .filter(|w| w.bytes().any(|b| b.is_ascii_digit()))
            .map(str::to_owned)
            .collect();
        // A product name immediately qualifying a version is part of the
        // identifier. A competing product with the same version and number
        // must not become a fallback when the named product is missing.
        for (name, version) in super::words(&subject).zip(super::words(&subject).skip(1)) {
            let short_name = name.len() == 2
                && name.bytes().all(|b| b.is_ascii_alphabetic())
                && !matches!(
                    name,
                    "an" | "as" | "at" | "by" | "in" | "is" | "of" | "on" | "to"
                );
            if version_token(version)
                && (short_name || words.contains(name))
                && !matches!(name, "version" | "check" | "find" | "release")
            {
                identifiers.insert(name.to_owned());
            }
        }
        words.extend(identifiers.iter().cloned());
        let mut names = Vec::new();
        for (open, close) in [
            ('《', '》'),
            ('“', '”'),
            ('「', '」'),
            ('"', '"'),
            ('`', '`'),
        ] {
            let mut rest = query;
            while let Some((_, tail)) = rest.split_once(open) {
                let Some((name, remaining)) = tail.split_once(close) else {
                    break;
                };
                if !name.trim().is_empty() {
                    names.push(name.trim().to_owned());
                }
                rest = remaining;
            }
        }
        Self {
            words,
            identifiers,
            names,
            decision,
        }
    }

    fn matches<'a>(&'a self, body: [Option<&str>; 2]) -> HashSet<&'a String> {
        let mut found = HashSet::new();
        for side in body.into_iter().flatten() {
            let text = side.to_lowercase();
            found.extend(self.names.iter().filter(|name| literal(&text, name)));
            let mut keys = terms(&text);
            keys.extend(
                words(&text)
                    .filter(|word| self.identifiers.contains(*word))
                    .map(str::to_owned),
            );
            found.extend(self.words.iter().filter(|w| keys.contains(*w)));
        }
        found
    }

    fn score(&self, body: [Option<&str>; 2], fixed: [bool; 2]) -> Option<(bool, usize, Evidence)> {
        if fixed == [true, false] {
            return self
                .score_role(body, Evidence::Goal, true)
                .or_else(|| self.score_role(body, Evidence::Reply, false));
        }
        self.score_role(body, Evidence::Pair, fixed[1])
    }

    fn score_role(
        &self,
        body: [Option<&str>; 2],
        evidence: Evidence,
        corrected: bool,
    ) -> Option<(bool, usize, Evidence)> {
        body[evidence.role()]?;
        if self.decision && !corrected {
            return None;
        }
        let found = self.matches(evidence.fields(body));
        if !self
            .identifiers
            .iter()
            .chain(&self.names)
            .all(|word| found.contains(word))
        {
            return None;
        }
        let strong = !self.identifiers.is_empty()
            || !self.names.is_empty()
            || found.len() >= 2
            || found.iter().any(|word| {
                word.is_ascii() && word.len() >= 4
                    || matches!(
                        word.as_str(),
                        "顶栏" | "頂欄" | "侧栏" | "側欄" | "色值" | "字号" | "字號"
                    )
            });
        (strong || (self.decision && (self.words.is_empty() || found.len() == self.words.len())))
            .then_some((corrected, found.len(), evidence))
    }
}

pub(super) fn select(reader: &mut Reader, assembly: &mut Assembly, query: &str) -> Result<bool> {
    let topic = Topic::new(query);
    if topic.words.is_empty() && topic.names.is_empty() && !topic.decision {
        return Ok(false);
    }
    let mut chosen: Vec<(bool, HashSet<&String>, Piece)> = vec![];
    let mut sessions = HashSet::new();
    let mut conflict = false;
    let mut matched = false;
    let mut excluded = HashSet::new();
    reader.ranked(
        |body, fixed| topic.score(body, fixed),
        |(corrected, _, evidence), pair| {
            matched = true;
            let pair = evidence.fields(pair);
            let terms = topic.matches(pair.each_ref().map(|s| s.as_ref().map(Piece::text)));
            if pair
                .iter()
                .flatten()
                .any(|p| assembly.excluded.contains(&p.id))
            {
                if corrected {
                    excluded.extend(terms);
                }
                return true;
            }
            if !excluded.is_disjoint(&terms) {
                return true;
            }
            let Some(piece) = &pair[evidence.role()] else {
                return true;
            };
            if let Some((fixed, keys, prior)) = chosen
                .iter()
                .find(|(_, keys, _)| topic.decision || !keys.is_disjoint(&terms))
            {
                // A partial match on a number/version alone is not a rival
                // to a more specific match on the same named item.
                if !topic.decision
                    && terms.len() < keys.len()
                    && terms.is_subset(keys)
                    && keys.difference(&terms).any(|key| key.is_ascii())
                {
                    return true;
                }
                if prior.text() != piece.text() && (!*fixed || corrected) {
                    conflict = true;
                    return false;
                }
                return true;
            }
            // This is a subset of the four-turn recent budget for the local
            // session. Other sessions use the existing three-excerpt cap.
            let sid = &piece.turn.sid;
            if chosen.len() >= 3
                || (sid != reader.t.session && sessions.len() == 2 && !sessions.contains(sid))
            {
                return true;
            }
            if sid != reader.t.session {
                sessions.insert(sid.clone());
            }
            chosen.push((corrected, terms, piece.clone()));
            true
        },
    )?;
    if conflict || (topic.decision && chosen.is_empty()) {
        return Err(CHOOSE);
    }
    for (_, _, piece) in chosen {
        let how = if piece.turn.sid == reader.t.session {
            "recent"
        } else {
            "project"
        };
        let item = reader.piece(&piece.turn.task, piece.role(), how)?;
        assembly.push(&[item], true)?;
    }
    // Do not fill an exact lookup with the latest unrelated answer. Fresh
    // requests containing numbers are still allowed without any history.
    Ok(matched || !topic.identifiers.is_empty() || !topic.names.is_empty())
}

#[test]
fn corrected_goal_does_not_mask_the_answer() {
    let body = [Some("Atlas 方案"), Some("Sparrow 通知")];
    let fixed = [true, false];
    assert_eq!(
        Topic::new("atlas sparrow").score(body, fixed),
        Some((true, 1, Evidence::Goal))
    );
    assert_eq!(
        Topic::new("sparrow").score(body, fixed),
        Some((false, 1, Evidence::Reply))
    );
    assert!(Topic::new("sparrow 最新决定").score(body, fixed).is_none());
    assert!(Topic::new("sparrow")
        .score([body[0], None], fixed)
        .is_none());
}

#[test]
fn short_product_and_bare_version_stay_together() {
    for name in ["atlas", "ai"] {
        for version in ["2.1", "v2.1"] {
            let query = Topic::new(&format!("请查 {name} {version}"));
            let other = format!("Other {version}");
            let actual = format!("已采用 {version}");
            assert!(query.score([None, Some(&other)], [false; 2]).is_none());
            assert!(query
                .score([Some(name), Some(&actual)], [false; 2])
                .is_some());
        }
    }
    for q in ["check 2.1", "upgrade to v2.1"] {
        assert!(Topic::new(q)
            .score([None, Some("Other 2.1 v2.1")], [false; 2])
            .is_some());
    }
}

#[test]
fn phrase_and_version_match_whole_identifiers() {
    let topic = Topic::new("核实《潮汐发布会》 v2.1 42");
    for text in [
        "潮汐发布 v2.1 42",
        "《潮汐发布会场》 v2.1 42",
        "潮汐发布会 v2.10 42",
        "潮汐发布会 v2.1 420",
    ] {
        assert!(topic.score([None, Some(text)], [false; 2]).is_none());
    }
    assert!(topic
        .score([Some("潮汐发布会"), Some("采用 v2.1 42")], [false; 2])
        .is_some());
}

#[test]
fn exact_number_alone_is_not_a_combined_identifier_match() {
    let record = [Some("记录 42"), Some("Atlas v2.10 420 噪声。")];
    let query = Topic::new("请查 atlas v2.1 42");
    assert!(Topic::new("42").score(record, [false; 2]).is_some());
    assert!(query.score(record, [false; 2]).is_none());
    assert!(query
        .score([Some("记录 42"), Some("Other v2.1")], [false; 2])
        .is_none());
    assert!(query
        .score([Some("Atlas v2.1"), Some("记录 42")], [false; 2])
        .is_some());
}

#[test]
fn last_decision_requires_its_own_topic() {
    let body = [Some("顶栏高度"), Some("最新决定为 36 px")];
    for q in [
        "上次预算的最新决定",
        "latest decision about atlas",
        "最后的决定是关于配色的",
    ] {
        assert!(Topic::new(q).score(body, [false, true]).is_none(), "{q}");
    }
    for q in [
        "按最后的决定再写一版",
        "顶栏高度的最新决定",
        "the latest decision",
    ] {
        assert!(Topic::new(q).score(body, [false, true]).is_some(), "{q}");
        assert!(Topic::new(q).score(body, [false, false]).is_none(), "{q}");
    }
}
