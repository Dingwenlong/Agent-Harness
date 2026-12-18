//! Pure checks on facts supplied by the trusted file broker. This is NOT an
//! OS handle resolver. No path in this module is opened, normalized or repaired.
use agent_proto::{
    project::{tree_digest, TreeEntry},
    sha256, Digest, Error, Result,
};
use std::collections::{BTreeMap, BTreeSet};

/// Narrow portable subset shared with the unquoted Git patch encoding.
/// Reject unsupported dotfiles, Unicode and 8.3 aliases rather than guessing.
pub(super) fn portable_path(path: &str) -> bool {
    path.len() <= 4096
        && path.split('/').count() <= 24
        && path.split('/').all(|part| {
            if part.is_empty()
                || part.len() > 255
                || part.starts_with('.')
                || part.ends_with('.')
                || !part
                    .bytes()
                    .all(|v| v.is_ascii_alphanumeric() || b"._-".contains(&v))
            {
                return false;
            }
            let lower = part.to_ascii_lowercase();
            let stem = lower.split('.').next().unwrap_or_default();
            !matches!(
                stem,
                "con" | "prn" | "aux" | "nul" | "credentials" | "id_rsa" | "id_ed25519"
            ) && !matches!(
                stem.as_bytes(),
                [b'c', b'o', b'm', b'0'..=b'9'] | [b'l', b'p', b't', b'0'..=b'9']
            ) && !matches!(
                lower.as_str(),
                "node_modules" | "dist" | "target" | "build" | "coverage"
            ) && ![".pem", ".key", ".pfx", ".p12"]
                .iter()
                .any(|suffix| lower.ends_with(suffix))
        })
}

/// Facts include volume, file ID, change stamp and security metadata. Directory
/// chains include the root. Unknown facts cannot be represented as safe defaults.
#[derive(Clone, Eq, PartialEq)]
pub struct Object {
    pub volume: u64,
    pub id: u128,
    pub change: u64,
    pub security_digest: Digest,
    pub kind: Kind,
    pub reparse: bool,
    pub alternate_streams: bool,
}
#[derive(Clone, Eq, PartialEq)]
pub enum Kind {
    Directory,
    Regular { links: u32, length: u64 },
    Unsupported,
}

#[derive(Clone, Eq, PartialEq)]
pub struct Readback {
    pub ancestors: Vec<Object>,
    pub leaf: Object,
    pub raw_digest: Digest,
    pub executable: bool,
}
pub struct Input<'a> {
    pub path: &'a str,
    pub before: Readback,
    pub after: Readback,
    pub bytes: &'a [u8],
    pub untracked: bool,
    pub approved_untracked: bool,
    pub content_permitted: bool,
}

pub struct Selection<'a> {
    pub root: &'a Object,
    pub local_fixed_volume: bool,
    pub complete: bool,
    pub members_before: &'a str,
    pub members_after: &'a str,
    /// Frozen independently of the editor index, including dependency inputs.
    pub expected: &'a [TreeEntry],
}

fn check_size(count: usize, total: usize, next: usize) -> Result<usize> {
    if count > 10_000 || next > 4 << 20 {
        return Err(Error::Budget);
    }
    total
        .checked_add(next)
        .filter(|n| *n <= 128 << 20)
        .ok_or(Error::Budget)
}

/// No partial tree on a missing member, alias, policy exclusion or torn read.
pub fn verify(selection: &Selection<'_>, inputs: &[Input<'_>]) -> Result<Digest> {
    let root = selection.root;
    if !selection.local_fixed_volume
        || !selection.complete
        || root.kind != Kind::Directory
        || !super::hash(selection.members_before)
        || selection.members_before != selection.members_after
        || selection.expected.len() != inputs.len()
        || inputs.len() > 10_000
    {
        return Err(Error::Denied);
    }
    let digest = tree_digest(selection.expected)?;
    let mut remaining: BTreeMap<_, _> = selection
        .expected
        .iter()
        .map(|e| (e.path.as_str(), e))
        .collect();
    let mut objects = BTreeSet::new();
    let mut names = BTreeMap::new();
    let mut total = 0;
    for input in inputs {
        let path = input.path;
        let read = &input.before;
        if !portable_path(path)
            || !input.content_permitted
            || (input.untracked && !input.approved_untracked)
            || read.ancestors.len() != path.split('/').count()
            || read.ancestors.first() != Some(root)
            || read != &input.after
        {
            return Err(Error::Denied);
        }
        let entry = remaining.remove(path).ok_or(Error::Stale)?;
        total = check_size(inputs.len(), total, input.bytes.len())?;
        if entry.kind != "file"
            || entry.byte_length != input.bytes.len() as u64
            || read.leaf.kind
                != (Kind::Regular {
                    links: 1,
                    length: entry.byte_length,
                })
            || read.raw_digest != entry.raw_sha256
            || read.executable != entry.executable
            || sha256(input.bytes) != entry.raw_sha256
        {
            return Err(Error::Stale);
        }
        // Compare prefixes too: A/x and a/y must never silently merge.
        let prefixes = std::iter::once("").chain(path.match_indices('/').map(|(n, _)| &path[..n]));
        for (name, obj) in prefixes
            .zip(&read.ancestors)
            .chain(std::iter::once((path, &read.leaf)))
        {
            if obj.volume != root.volume
                || obj.id == 0
                || obj.reparse
                || obj.alternate_streams
                || !super::hash(&obj.security_digest)
                || (name != path && obj.kind != Kind::Directory)
            {
                return Err(Error::Denied);
            }
            match names.insert(name.to_ascii_lowercase(), (name, obj)) {
                Some(old) if old != (name, obj) => return Err(Error::Stale),
                None if !objects.insert(obj.id) => return Err(Error::Denied),
                _ => (),
            }
        }
    }
    if !remaining.is_empty()
        || !["package.json", "package-lock.json"]
            .iter()
            .all(|p| selection.expected.iter().any(|e| e.path == *p))
    {
        return Err(Error::Invalid);
    }
    Ok(digest)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn object(id: u128, kind: Kind) -> Object {
        Object {
            volume: 1,
            id,
            change: 1,
            security_digest: sha256(b"acl"),
            kind,
            reparse: false,
            alternate_streams: false,
        }
    }
    fn sample(edit: impl FnOnce(&mut Vec<Input<'_>>, &mut Selection<'_>)) -> Result<Digest> {
        let root = object(1, Kind::Directory);
        let bytes = b"\xef\xbb\xbfconst x=1;\r\n";
        let paths: Vec<_> = ["package.json".to_owned(), "package-lock.json".to_owned()]
            .into_iter()
            .chain((0..601).map(|n| format!("src/{n}.ts")))
            .collect();
        let expected: Vec<_> = paths
            .iter()
            .map(|path| TreeEntry {
                path: path.clone(),
                kind: "file".into(),
                byte_length: bytes.len() as u64,
                raw_sha256: sha256(bytes),
                executable: false,
            })
            .collect();
        let mut inputs: Vec<_> = paths
            .iter()
            .enumerate()
            .map(|(i, path)| {
                let mut ancestors = vec![root.clone()];
                if i >= 2 {
                    ancestors.push(object(2, Kind::Directory))
                }
                let before = Readback {
                    ancestors,
                    leaf: object(
                        i as u128 + 3,
                        Kind::Regular {
                            links: 1,
                            length: bytes.len() as u64,
                        },
                    ),
                    raw_digest: sha256(bytes),
                    executable: false,
                };
                Input {
                    path,
                    before: before.clone(),
                    after: before,
                    bytes,
                    untracked: i == 2,
                    approved_untracked: true,
                    content_permitted: true,
                }
            })
            .collect();
        let members = tree_digest(&expected)?;
        let mut selection = Selection {
            root: &root,
            complete: true,
            local_fixed_volume: true,
            members_before: &members,
            members_after: &members,
            expected: &expected,
        };
        edit(&mut inputs, &mut selection);
        verify(&selection, &inputs)
    }
    #[test]
    fn e04_e05_inventory_is_not_editor_index_or_normalized_text() {
        assert_eq!(
            sample(|_, _| {}).unwrap(),
            sample(|inputs, _| inputs.reverse()).unwrap()
        );
        assert!(sample(|inputs, _| {
            inputs.remove(1);
        })
        .is_err());
        assert!(sample(|_, s| s.complete = false).is_err());
        assert!(sample(|items, _| {
            items[2].before.executable = true;
            items[2].after.executable = true;
        })
        .is_err());
        assert!(sample(|i, _| i[2].approved_untracked = false).is_err());
        assert!(sample(|i, _| i[2].bytes = b"const x=1;\n").is_err());
        assert!(sample(|i, _| i[2].content_permitted = false).is_err());
    }
    #[test]
    fn e06_reject_aliases_torn_reads_and_unsafe_handles() {
        for name in [
            "NUL.txt",
            "a/CON",
            "c:/x",
            "../foo",
            "a//b",
            "x.",
            "x:y",
            "vendor~1",
            "a\\x",
            "ab\u{301}",
            ".git/a",
            ".env.local",
            "a/.npmrc",
            "a/key.pem",
            "node_modules/x",
            "dist/x",
        ] {
            assert!(!portable_path(name), "{name}")
        }
        assert!(sample(|i, _| i[2].after.ancestors[0].id = 88).is_err());
        assert!(sample(|i, _| i[2].after.ancestors[1].id = 88).is_err());
        assert!(sample(|i, _| i[2].after.leaf.id = 88).is_err());
        assert!(sample(|_, s| s.members_after = "").is_err());
        for n in 0..6 {
            assert!(sample(|i, _| {
                let item = &mut i[2];
                let read = &mut item.before;
                match n {
                    0 => read.leaf.reparse = true,
                    1 => read.leaf.alternate_streams = true,
                    2 => {
                        read.leaf.kind = Kind::Regular {
                            links: 2,
                            length: item.bytes.len() as u64,
                        }
                    }
                    3 => read.leaf.volume = 2,
                    4 => read.ancestors[1].reparse = true,
                    _ => read.leaf.id = 3,
                }
                item.after = read.clone();
            })
            .is_err())
        }
    }
    #[test]
    fn e12_input_boundaries() {
        assert!(portable_path(&format!("{}x", "a/".repeat(23))));
        assert!(!portable_path(&format!("{}x", "a/".repeat(24))));
        assert!(check_size(10_000, 124 << 20, 4 << 20).is_ok());
        assert!(check_size(10_001, 0, 0).is_err());
        assert!(check_size(1, 0, (4 << 20) + 1).is_err());
        assert!(check_size(100, 128 << 20, 1).is_err());
    }
}
