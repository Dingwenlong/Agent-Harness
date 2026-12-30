use agent_proto::local_tasks::{correction_body, disclosure_chars, memory_body};
use serde::Deserialize;

#[derive(Deserialize)]
struct Cases {
    forbidden: Vec<[char; 2]>,
    extra: Vec<String>,
    blank: Vec<String>,
    allowed: Vec<String>,
    pair: String,
    max_utf16: usize,
}

#[test]
fn correction_text_matches_desktop_units_and_controls() {
    let cases: Cases =
        serde_json::from_str(include_str!("../../../docs/regression/disclosure.json")).unwrap();
    let forbidden = cases
        .forbidden
        .into_iter()
        .flat_map(|[a, b]| a..=b)
        .map(|c| c.to_string());
    for sep in forbidden.chain(cases.extra) {
        let body = format!("first{sep}second");
        assert!(
            !disclosure_chars(&body) && !correction_body(&body) && !memory_body(&body),
            "{sep:?}"
        );
    }
    for s in cases.blank {
        assert!(!correction_body(&s) && !memory_body(&s), "{s:?}");
    }
    for s in cases.allowed {
        assert!(
            disclosure_chars(&s) && correction_body(&s) && memory_body(&s),
            "{s:?}"
        );
    }
    let note = cases.pair.repeat(512);
    assert!(memory_body(&note));
    assert!(!memory_body(&(note + "a")));
    let limit = cases.pair.repeat(cases.max_utf16 / 2);
    assert_eq!(limit.encode_utf16().count(), 4096);
    assert!(correction_body(&limit));
    assert!(!correction_body(&(limit + "a")));
}
