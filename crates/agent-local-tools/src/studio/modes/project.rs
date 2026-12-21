//! Model output is an ordered set of line replacements. It has no paths,
//! asset IDs, line numbers, operation names or permission to add new files.
use super::{changes, render_patch};
use agent_proto::{workspace::*, Error, Result};

pub struct Inspection {
    pub changed: usize,
    pub matched: Vec<bool>,
    /// Actual replacement text per target, for independent review.
    pub blocks: Vec<String>,
    /// Exact transformed snapshots keyed only by the pinned edit targets.
    pub replacements: std::collections::BTreeMap<i64, String>,
    output: ModeOutput,
}

fn eol(s: &str) -> &'static str {
    if s.ends_with("\r\n") {
        "\r\n"
    } else if s.ends_with('\n') {
        "\n"
    } else {
        ""
    }
}

// Each model slot corresponds to one selected original line. Embedded LF
// inserts lines and an empty slot deletes a nonempty line. Unselected bytes
// never enter this transformation.
fn splice(source: &str, target: &EditRange, slots: &[String]) -> Result<(String, String)> {
    let lines: Vec<_> = source.split_inclusive('\n').collect();
    let selected = &lines[target.start - 1..target.end];
    let default = lines
        .iter()
        .map(|s| eol(s))
        .find(|s| !s.is_empty())
        .unwrap_or("\n");
    let mut block = String::new();
    let mut produced = 0;
    for (line, slot) in selected.iter().zip(slots) {
        if slot.contains('\r') || slot.chars().count() > 384 || slot.ends_with('\n') {
            return Err(Error::Invalid);
        }
        let old = line.trim_end_matches(['\n', '\r']);
        if slot.is_empty() && !old.is_empty() {
            continue;
        }
        let newline = if eol(line).is_empty() {
            default
        } else {
            eol(line)
        };
        for (i, s) in slot.split('\n').enumerate() {
            produced += 1;
            if produced > 24 {
                return Err(Error::Invalid);
            }
            if i != 0 {
                block.push_str(newline);
            }
            // Small models frequently omit the enclosing function's indent.
            if i == 0 && !s.is_empty() && !s.starts_with([' ', '\t']) {
                block.push_str(&old[..old.len() - old.trim_start_matches([' ', '\t']).len()]);
            }
            block.push_str(s);
        }
        block.push_str(eol(line));
    }
    if !source.ends_with('\n') && target.end == lines.len() && block.ends_with('\n') {
        block.truncate(block.len() - eol(&block).len());
    }
    let candidate = format!(
        "{}{}{}",
        lines[..target.start - 1].concat(),
        block,
        lines[target.end..].concat()
    );
    if candidate.len() > PROJECT_BYTES + 4096
        || !valid_code_text(&candidate)
        || source.ends_with('\n') != candidate.ends_with('\n')
    {
        return Err(Error::Invalid);
    }
    Ok((candidate, block))
}

/// This is the sole materialization path for review, verification and
/// delivery. A partial result is never exposed as a deliverable.
pub fn inspect(project: &CodeProject, artifact: &str, required: &[String]) -> Result<Inspection> {
    project.validate()?;
    if artifact.len() > 4096 {
        return Err(Error::Invalid);
    }
    let rows: Vec<String> = serde_json::from_str(artifact).map_err(|_| Error::Invalid)?;
    let mut slots = rows.as_slice();
    let mut state = Inspection {
        changed: 0,
        matched: vec![false; required.len()],
        blocks: vec![],
        replacements: Default::default(),
        output: ModeOutput {
            product: Product {
                name: String::new(),
                mime: "text/x-diff".into(),
                bytes: vec![],
            },
            covered: project.files.len(),
            total: project.files.len(),
            added: 0,
            removed: 0,
        },
    };
    for target in &project.targets {
        let file = project
            .files
            .iter()
            .find(|f| f.id == target.id)
            .ok_or(Error::Invalid)?;
        let text = file.text.as_deref().ok_or(Error::Invalid)?;
        let (replacement, rest) = slots
            .split_at_checked(target.end - target.start + 1)
            .ok_or(Error::Invalid)?;
        slots = rest;
        let (edited, block) = splice(text, target, replacement)?;
        let unchanged = edited == text;
        state.replacements.insert(target.id, edited);
        if unchanged {
            state.blocks.push(block);
            continue;
        }
        state.changed += 1;
        // Diff only inside the pinned range. Matching repeated lines in the
        // rest of the file could shift a deletion to an unauthorized line.
        let lines: Vec<_> = text.split_inclusive('\n').collect();
        let original = lines[target.start - 1..target.end].concat();
        let mut edits = Vec::with_capacity(lines.len() + 24);
        edits.extend(lines[..target.start - 1].iter().map(|s| (' ', *s)));
        edits.extend(changes(&original, &block)?);
        edits.extend(lines[target.end..].iter().map(|s| (' ', *s)));
        // Examine only true additions, never patch headers or context.
        for (_, line) in edits.iter().filter(|(tag, _)| *tag == '+') {
            for (matched, term) in state.matched.iter_mut().zip(required) {
                *matched |= line.contains(term);
            }
        }
        let part = render_patch("project", &file.name, &edits);
        state.blocks.push(block);
        state.output.product.bytes.extend(part.product.bytes);
        state.output.added += part.added;
        state.output.removed += part.removed;
    }
    if !slots.is_empty() {
        return Err(Error::Invalid);
    }
    Ok(state)
}

pub fn project_patch(
    project: &CodeProject,
    artifact: &str,
    required: &[String],
    title: &str,
) -> Result<ModeOutput> {
    let checked = inspect(project, artifact, required)?;
    if checked.changed != project.targets.len() || !checked.matched.iter().all(|b| *b) {
        return Err(Error::Denied);
    }
    let mut output = checked.output;
    output.product.name = format!("{title}.patch");
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_proto::sha256;
    use serde_json::json;

    fn file(id: i64, name: &str, body: &str) -> Material {
        Material {
            id,
            name: name.into(),
            version: 1,
            mime: "text/plain".into(),
            bytes: body.len() as i64,
            hash: sha256(body.as_bytes()),
            text: Some(body.into()),
            raster_base64: None,
        }
    }
    fn fixture() -> CodeProject {
        CodeProject {
            files: vec![
                file(
                    1,
                    "amount.ts",
                    "// 净额\r\n  const x = 1;\r\n  const y = 2;\r\nreturn x + y;",
                ),
                file(2, "read only.txt", "use currency USD"),
                file(3, "sum.ts", "export const sum = 3;\n"),
            ],
            targets: vec![
                EditRange {
                    id: 1,
                    start: 2,
                    end: 3,
                },
                EditRange {
                    id: 3,
                    start: 1,
                    end: 1,
                },
            ],
        }
    }

    #[test]
    fn variable_length_replacements_preserve_surrounding_bytes_and_eol() {
        let p = fixture();
        let a = json!([
            "const x = 5;\n  const z = 6;",
            "const y = 7;",
            "export const sum = 12;"
        ])
        .to_string();
        let out = project_patch(&p, &a, &["sum = 12".into(), "z = 6".into()], "new").unwrap();
        let patch = String::from_utf8(out.product.bytes).unwrap();
        assert_eq!(
            (out.added, out.removed, out.covered, out.total),
            (4, 3, 3, 3)
        );
        assert!(
            patch.starts_with("--- a/amount.ts\n+++ b/amount.ts\n@@ -1,4 +1,5 @@\n // 净额\r\n")
        );
        assert!(patch.contains("+  const x = 5;\r\n+  const z = 6;\r\n+  const y = 7;\r\n return x + y;\n\\ No newline at end of file\n--- a/sum.ts\n"));
        assert!(patch.ends_with("+export const sum = 12;\n"));
        assert!(!patch.contains("USD") && !patch.contains("read only"));
        let b = json!(["", "const y = 7;", "export const sum = 7;"]).to_string();
        let proof = inspect(&p, &b, &[]).unwrap();
        assert_eq!(proof.blocks[0], "  const y = 7;\r\n");
        assert_eq!(proof.replacements.len(), 2);
        assert_eq!(
            proof.replacements[&1],
            "// 净额\r\n  const y = 7;\r\nreturn x + y;"
        );
        assert_eq!(proof.replacements[&3], "export const sum = 7;\n");
        assert!(!proof.replacements.contains_key(&2));
        assert_eq!((proof.output.added, proof.output.removed), (2, 3));
    }

    #[test]
    fn text_outside_added_lines_and_partial_candidates_do_not_pass() {
        let p = fixture();
        let rows = json!(["const x = 1;", "const y = 6;", "export const sum = 7;"]).to_string();
        for missing in ["净额", "USD", "amount.ts", "x = 1", "return x", "sum = 3"] {
            assert!(project_patch(&p, &rows, &[missing.into()], "p").is_err());
        }
        let partial = json!(["const x = 1;", "const y = 6;", "export const sum = 3;"]).to_string();
        let result = inspect(&p, &partial, &[]).unwrap();
        assert_eq!(result.changed, 1);
        assert_eq!(
            result.replacements[&3],
            p.files[2].text.as_ref().unwrap().as_str()
        );
        assert!(project_patch(&p, &partial, &[], "p").is_err());
    }

    #[test]
    fn a_model_cannot_choose_paths_or_escape_the_selected_slots() {
        let p = fixture();
        for invalid in [
            json!({"name":"other.ts","body":"new"}),
            json!(["a", "b"]),
            json!(["a", "b", "c", "d"]),
            json!(["a", "b", ""]),
            json!(["a", "b", "<<<<<<< conflict"]),
            json!(["a", "b", "\u{202e}c"]),
            json!(["a", "b", "bad\rline"]),
            json!(["a", "b", "a".repeat(385)]),
            json!(["a", "b", "n\n".repeat(25) + "x"]),
        ] {
            assert!(
                project_patch(&p, &invalid.to_string(), &[], "p").is_err(),
                "{invalid}"
            );
        }
        let mut p = fixture();
        p.files[2].name = "AMOUNT.ts".into();
        assert!(p.validate().is_err());
        p.files[2].name = "../sum.ts".into();
        assert!(p.validate().is_err());
        p.files[2].name = "sum.ts".into();
        p.files[1].text = Some("tampered".into());
        assert!(p.validate().is_err());
    }

    #[test]
    fn twelve_lines_are_a_shared_limit_not_a_per_file_limit() {
        let mut p = fixture();
        p.files[0] = file(1, "amount.ts", &"a\n".repeat(14));
        p.targets[0].end = 12;
        assert!(p.validate().is_ok());
        p.targets[0].end = 13;
        assert!(p.validate().is_err());
        p.targets[0].end = usize::MAX;
        assert!(p.validate().is_err());
        p.targets[0].end = 2;
        p.files[0] = file(1, "amount.ts", "a\n   \nb\n");
        assert!(p.validate().is_err());
    }
}
