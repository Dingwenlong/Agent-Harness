//! Only frozen function calls on the selected in-memory modules can authorize
//! this profile. Baseline observations are evidence, not expected values.
use super::*;
use agent_proto::{Check, Rule, TestReport};

fn scalar(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(_) => true,
        Value::Number(n) => n.as_i64().is_some_and(|i| i32::try_from(i).is_ok()),
        Value::String(s) => {
            s.chars().count() <= 64
                && !s.contains("<|")
                && !s.chars().any(|c| {
                    c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                })
        }
        _ => false,
    }
}

fn symbol(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 48
        && !matches!(name, "__proto__" | "constructor" | "prototype")
        && name.bytes().enumerate().all(|(i, b)| {
            b.is_ascii_alphabetic() || matches!(b, b'_' | b'$') || (i > 0 && b.is_ascii_digit())
        })
}

pub(super) fn validate(files: &[Material], cases: &[Probe]) -> Result<()> {
    if cases.is_empty() {
        return Ok(());
    }
    let mut stems = HashSet::new();
    for file in files {
        let (stem, ext) = file.name.rsplit_once('.').ok_or(Error::Invalid)?;
        if !matches!(ext, "ts" | "js")
            || file.name.to_lowercase().ends_with(".d.ts")
            || !stems.insert(stem.to_lowercase())
        {
            return Err(Error::Invalid);
        }
    }
    if cases.len() > 4
        || cases.iter().enumerate().any(|(i, case)| {
            !files.iter().any(|f| f.id == case.file)
                || !symbol(&case.symbol)
                || case.args.len() > 4
                || !case.args.iter().all(scalar)
                || !scalar(&case.expected)
                || cases[..i].iter().any(|earlier| {
                    case.file == earlier.file
                        && case.symbol == earlier.symbol
                        && case.args == earlier.args
                })
        })
    {
        return Err(Error::Invalid);
    }
    Ok(())
}

// Reconstruct the expected keys from the immutable task, independently of
// both the worker's claim of success and the model's review.
pub(super) fn matches_report(task: &ChiefTask, criteria: &[Check], report: &TestReport) -> bool {
    let mut expected = vec![
        ("coverage".to_owned(), "all".to_owned()),
        ("scope".to_owned(), "pinned".to_owned()),
    ];
    for i in 1..=task.required.len() {
        expected.push((format!("term{i}"), "present".to_owned()));
    }
    expected.push(("build".to_owned(), "ok".to_owned()));
    for (i, probe) in task.cases.iter().enumerate() {
        expected.push((format!("case{}", i + 1), probe.expected.to_string()));
    }
    let observed = &report.observed;
    let has_baseline = |key: &str| observed.get(key).is_some_and(|s| !s.is_empty());
    report.environment == PROBE_PROFILE
        && report.executed == observed.len() as u64
        && observed.len() == expected.len() + 1 + task.cases.len()
        && has_baseline("base_build")
        && (1..=task.cases.len()).all(|i| has_baseline(&format!("base{i}")))
        && criteria.len() == expected.len()
        && criteria.iter().zip(expected).all(|(rule, (id, value))| {
            rule.required
                && observed.get(&id) == Some(&value)
                && matches!(&rule.rule, Rule::RequiredCases { expected }
                    if expected.len() == 1 && expected.get(&id) == Some(&value))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn frozen_case_evidence_cannot_be_substituted_by_counts_or_an_opinion() {
        let t: ChiefTask = serde_json::from_value(json!({
            "key":"probe-01","board":1,"revision":1,"goal":"调整单价",
            "inputs":[1],"atoms":[],"required":["price"],"retries":1,
            "cases":[{"file":1,"symbol":"getPrice","args":[],"expected":3}]
        }))
        .unwrap();
        let checks = [
            ("coverage", "all"),
            ("scope", "pinned"),
            ("term1", "present"),
            ("build", "ok"),
            ("case1", "3"),
        ];
        let criteria: Vec<_> = checks
            .iter()
            .map(|&(k, v)| Check {
                criterion_id: k.into(),
                required: true,
                rule: Rule::RequiredCases {
                    expected: BTreeMap::from([(k.into(), v.into())]),
                },
            })
            .collect();
        let report = TestReport {
            candidate_digest: "candidate".into(),
            environment: PROBE_PROFILE.into(),
            complete: true,
            executed: 7,
            failures: 0,
            errors: 0,
            observed: checks
                .into_iter()
                .chain([("base_build", "ok"), ("base1", "2")])
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect(),
        };
        assert!(matches_report(&t, &criteria, &report));
        let mut swapped = criteria.clone();
        swapped.swap(3, 4);
        assert!(!matches_report(&t, &swapped, &report));
        let mut wrong_profile = report.clone();
        wrong_profile.environment = PROJECT_PROFILE.into();
        assert!(!matches_report(&t, &criteria, &wrong_profile));
        let mut inflated = report.clone();
        inflated.executed += 1;
        assert!(!matches_report(&t, &criteria, &inflated));
        for (key, bad) in [
            ("case1", "\"3\""),
            ("case1", "2"),
            ("build", "!error"),
            ("scope", "missing"),
            ("term1", "missing"),
            ("base1", ""),
        ] {
            let mut altered = report.clone();
            altered.observed.insert(key.into(), bad.into());
            assert!(!matches_report(&t, &criteria, &altered));
        }
        for key in ["case1", "base1", "base_build", "build"] {
            let mut altered = report.clone();
            altered.observed.remove(key);
            altered.observed.insert("other".into(), "ok".into());
            assert!(!matches_report(&t, &criteria, &altered));
        }
    }
}
