//! Offline gate for one npm v3 project, flat unscoped dependencies, exact versions.
//! No extractor, installer, cache lookup or execution authority. A trusted content
//! broker must attest archive structure and bind the embedded manifest to these
//! exact bytes. A digest here is NOT an installed tree or a successful build.
use super::{hash, valid_id, version};
use agent_proto::{project::versioned_digest, sha256, Digest, PrivacyMode, WorkspaceMode};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{de, Deserialize, Deserializer, Serialize};
use serde_json::json;
use sha2::{Digest as _, Sha512};
use std::collections::{BTreeMap, BTreeSet};

const INSTALL: &str = "npm ci --offline --ignore-scripts --no-audit --no-fund --no-bin-links";
const MIB: usize = 1024 * 1024;

/// Derived from trusted authority and the pinned profile, never from the project.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct Scope {
    pub workspace: WorkspaceMode,
    pub owner: String,
    pub space: String,
    pub purpose: String,
    pub privacy: PrivacyMode,
    pub policy_revision: u64,
    pub toolchain_digest: Digest,
    pub platform: String,
    pub npm_version: String,
    pub lock_digest: Digest,
}

/// Broker projection only, not a wire type. The review covers the same tgz and
/// its sole package.json, safe paths, regular files, absence of binding.gyp,
/// native installers, nested archives, links and bundled dependencies.
#[derive(Clone)]
pub struct ApprovedPack<'a> {
    pub scope: &'a Scope,
    pub read_only: bool,
    pub reviewed: bool,
    pub source: &'a str,
    pub redirected: bool,
    pub needs_auth: bool,
    pub archive: &'a [u8],
    pub archive_digest: &'a str,
    pub manifest: &'a [u8],
    pub manifest_digest: &'a str,
    pub expanded_bytes: u64,
    pub entries: u64,
}

// Serde's default map silently overwrites duplicate (including escaped) names.
fn unique<'de, D: Deserializer<'de>, V: Deserialize<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, V>, D::Error> {
    struct Map<V>(std::marker::PhantomData<V>);
    impl<'de, V: Deserialize<'de>> de::Visitor<'de> for Map<V> {
        type Value = BTreeMap<String, V>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("unique keys")
        }
        fn visit_map<A: de::MapAccess<'de>>(self, mut m: A) -> Result<Self::Value, A::Error> {
            let mut out = BTreeMap::new();
            while let Some((k, v)) = m.next_entry::<String, V>()? {
                if out.len() >= 257 || out.insert(k, v).is_some() {
                    return Err(de::Error::custom("invalid dependency map"));
                }
            }
            Ok(out)
        }
    }
    deserializer.deserialize_map(Map(std::marker::PhantomData))
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Manifest {
    name: String,
    version: String,
    #[serde(default, deserialize_with = "unique")]
    dependencies: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Locked {
    version: String,
    resolved: String,
    integrity: String,
    #[serde(default, deserialize_with = "unique")]
    dependencies: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Entry {
    Root(Manifest),
    Package(Locked),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Lock {
    name: String,
    version: String,
    lockfile_version: u8,
    requires: bool,
    #[serde(deserialize_with = "unique")]
    packages: BTreeMap<String, Entry>,
}

fn decode<T: de::DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    // No arrays in this subset, including positional encodings of structs.
    if bytes.len() > 4 * MIB || bytes.contains(&b'[') {
        return None;
    }
    serde_json::from_slice(bytes).ok()
}

fn exact(v: &str) -> bool {
    v.split('.').count() == 3
        && v.split('.')
            .all(|n| n.parse::<u32>().is_ok_and(|i| i.to_string() == n))
}

fn name_ok(s: &str) -> bool {
    s.len() <= 64
        && s.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !matches!(
            s,
            "constructor" | "prototype" | "con" | "aux" | "prn" | "nul"
        )
        && !(s.len() == 4
            && (s.starts_with("com") || s.starts_with("lpt"))
            && s.as_bytes()[3].is_ascii_digit())
}

pub struct Verified {
    scope: Scope,
    digest: Digest,
}

impl Verified {
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// Check the caller's domain before touching cache bytes. Never trust a prior hit.
    pub fn revalidate(
        &self,
        scope: &Scope,
        manifest: &[u8],
        lock: &[u8],
        packs: &[ApprovedPack<'_>],
    ) -> bool {
        &self.scope == scope
            && verify(scope, manifest, lock, packs).is_some_and(|v| v.digest == self.digest)
    }
}

/// All misses and refusals have one outcome. No lookup outside the supplied domain.
/// The caller must resolve current approval and supply fresh read-only bytes each time.
pub fn verify(
    scope: &Scope,
    manifest: &[u8],
    lock: &[u8],
    packs: &[ApprovedPack<'_>],
) -> Option<Verified> {
    if ![&scope.owner, &scope.space, &scope.purpose]
        .iter()
        .all(|v| valid_id(v))
        || !version(scope.policy_revision)
        || !hash(&scope.toolchain_digest)
        || scope.platform != "linux/amd64"
        || !exact(&scope.npm_version)
        || !scope.npm_version.starts_with("11.")
        || lock.len() > 4 * MIB
        || scope.lock_digest != sha256(lock)
        || packs.len() > 256
        || packs.iter().any(|p| {
            p.scope != scope || !p.read_only || !p.reviewed || p.redirected || p.needs_auth
        })
    {
        return None;
    }
    let root: Manifest = decode(manifest)?;
    let index: Lock = decode(lock)?;
    if index.lockfile_version != 3
        || !index.requires
        || index.packages.len() != packs.len() + 1
        || !name_ok(&root.name)
        || !exact(&root.version)
        || root.name != index.name
        || root.version != index.version
        || !matches!(index.packages.get(""), Some(Entry::Root(m)) if m == &root)
    {
        return None;
    }

    let (mut compressed, mut expanded, mut entries, mut metadata) = (0u64, 0u64, 0u64, 0usize);
    let mut packages = BTreeMap::new();
    let mut contents = BTreeMap::new();
    for p in packs {
        let bytes = p.archive.len() as u64;
        compressed = compressed.checked_add(bytes)?;
        expanded = expanded.checked_add(p.expanded_bytes)?;
        entries = entries.checked_add(p.entries)?;
        metadata = metadata.checked_add(p.manifest.len())?;
        if compressed > 256 << 20
            || expanded > 512 << 20
            || entries > 50_000
            || p.entries == 0
            || p.expanded_bytes > bytes * 50
            || p.expanded_bytes < p.manifest.len() as u64
            || metadata > 4 * MIB
            || !p.archive.starts_with(&[0x1f, 0x8b, 8])
            || sha256(p.archive) != p.archive_digest
            || sha256(p.manifest) != p.manifest_digest
        {
            return None;
        }
        let m: Manifest = decode(p.manifest)?;
        let (n, v) = (&m.name, &m.version);
        if !name_ok(n) || n == &root.name || !exact(v) {
            return None;
        }
        let Entry::Package(row) = index.packages.get(&format!("node_modules/{n}"))? else {
            return None;
        };
        if row.version != *v
            || row.dependencies != m.dependencies
            || row.resolved != format!("https://registry.npmjs.org/{n}/-/{n}-{v}.tgz")
            || row.resolved != p.source
            || row.integrity != format!("sha512-{}", STANDARD.encode(Sha512::digest(p.archive)))
        {
            return None;
        }
        contents.insert(
            n.clone(),
            (
                p.archive_digest,
                p.manifest_digest,
                p.entries,
                p.expanded_bytes,
            ),
        );
        if packages.insert(n.clone(), m).is_some() {
            return None;
        }
    }

    // Resolve every edge, including repeated references. Reject unreachable extras.
    let mut pending: Vec<_> = root.dependencies.iter().collect();
    let mut visited = BTreeSet::new();
    while let Some((name, wanted)) = pending.pop() {
        let p = packages.get(name)?;
        if &p.version != wanted {
            return None;
        }
        if visited.insert(name) {
            pending.extend(&p.dependencies);
        }
    }
    if visited.len() != packs.len() {
        return None;
    }
    let digest = versioned_digest(
        "npm-closure",
        &json!({
            "scope": scope, "manifest": sha256(manifest), "install": INSTALL, "packs": contents,
        }),
    )
    .ok()?;
    Some(Verified {
        scope: scope.clone(),
        digest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const ROOT: &str = r#"{"name":"app","version":"1.0.0","dependencies":{"leaf":"1.2.3"}}"#;
    const URL: &str = "https://registry.npmjs.org/leaf/-/leaf-1.2.3.tgz";

    fn fixture() -> (Scope, Vec<u8>, String) {
        // Single-file tgz fixture containing package/package.json.
        let bytes = STANDARD.decode("H4sIAAAAAAACCitITM5OTE/VL4DQelnF+XkMVAYGQGBmYgKmgQCdNjAwMUSwQeKGhmZGhgwKBgx0AKXFJYlFQOsZRiaoVspLzE1VslLKSU1MU9JRKkstKs7MzwMKGOoZ6Rkr1TKMglEwCkbBKBiOAADAICEhAAgAAA==").unwrap();
        let root: serde_json::Value = serde_json::from_str(ROOT).unwrap();
        let lock = json!({"name":"app","version":"1.0.0","lockfileVersion":3,"requires":true,
            "packages":{"":root,"node_modules/leaf":{"version":"1.2.3","resolved":URL,
            "integrity":format!("sha512-{}", STANDARD.encode(Sha512::digest(&bytes)))}}})
        .to_string();
        let scope = Scope {
            workspace: WorkspaceMode::Personal,
            privacy: PrivacyMode::LocalOnly,
            owner: "alice".into(),
            space: "dev".into(),
            purpose: "build".into(),
            policy_revision: 1,
            toolchain_digest: sha256(b"fixed"),
            lock_digest: sha256(lock.as_bytes()),
            platform: "linux/amd64".into(),
            npm_version: "11.13.0".into(),
        };
        (scope, bytes, lock)
    }

    fn pack<'a>(scope: &'a Scope, archive: &'a [u8]) -> ApprovedPack<'a> {
        ApprovedPack {
            scope,
            archive,
            read_only: true,
            reviewed: true,
            source: URL,
            redirected: false,
            needs_auth: false,
            entries: 1,
            expanded_bytes: 2048,
            manifest: br#"{"name":"leaf","version":"1.2.3"}"#,
            manifest_digest: "cee21cf238a7356a13f164098cc8c6134e9151a65f2f127d3911c4df175200f5",
            archive_digest: "eaf7059eca32e21ce17d382e2f633fa89d9164b0f8a577c3bc6980a3c0320cb7",
        }
    }

    #[test]
    fn e10_rejects_alternate_sources_hidden_scripts_and_lock_ambiguity() {
        let (mut s, bytes, lock) = fixture();
        let p = pack(&s, &bytes);
        let hidden = br#"{"name":"leaf","version":"1.2.3","scripts":{"install":"x"}}"#;
        let digest = sha256(hidden);
        for bad in [
            ApprovedPack {
                manifest: hidden,
                manifest_digest: &digest,
                ..p.clone()
            },
            ApprovedPack {
                redirected: true,
                ..p.clone()
            },
            ApprovedPack {
                needs_auth: true,
                ..p.clone()
            },
            ApprovedPack {
                entries: 50_001,
                ..p.clone()
            },
            ApprovedPack {
                expanded_bytes: 9999,
                ..p.clone()
            },
        ] {
            assert!(verify(&s, ROOT.as_bytes(), lock.as_bytes(), &[bad]).is_none());
        }
        for bad in [
            lock.replace(URL, "file:leaf"),
            lock.replace(URL, "https://registry.npmjs.org.evil/leaf"),
            lock.replace("sha512-", "sha1-"),
            lock.replace("integrity", "absent"),
            lock.replace("\"resolved\":", "\"hasInstallScript\":true,\"resolved\":"),
            lock.replace("\"packages\":", "\"packages\":{},\"packages\":"),
            lock.replace("1.2.3", "1.2.4"),
            lock.replace("lockfileVersion\":3", "lockfileVersion\":2"),
        ] {
            assert_ne!(bad, lock);
            s.lock_digest = sha256(bad.as_bytes());
            assert!(verify(&s, ROOT.as_bytes(), bad.as_bytes(), &[pack(&s, &bytes)]).is_none());
        }
    }

    #[test]
    fn e11_read_only_domain_bound_reverification() {
        let (s, bytes, lock) = fixture();
        let (root, lock, p) = (ROOT.as_bytes(), lock.as_bytes(), pack(&s, &bytes));
        let original = verify(&s, root, lock, &[p.clone()]).unwrap();
        assert!(original.revalidate(&s, root, lock, &[p.clone()]));
        assert!(!original.revalidate(&s, root, lock, &[]));
        let mut damaged = bytes.clone();
        damaged[20] ^= 1;
        for bad in [
            pack(&s, &damaged),
            ApprovedPack {
                read_only: false,
                ..p.clone()
            },
            ApprovedPack {
                reviewed: false,
                ..p.clone()
            },
        ] {
            assert!(!original.revalidate(&s, root, lock, &[bad]));
        }
        for other in [
            Scope {
                owner: "bob".into(),
                ..s.clone()
            },
            Scope {
                space: "ops".into(),
                ..s.clone()
            },
            Scope {
                purpose: "test".into(),
                ..s.clone()
            },
            Scope {
                policy_revision: 2,
                ..s.clone()
            },
            Scope {
                privacy: PrivacyMode::SyncToPlatform,
                ..s.clone()
            },
            Scope {
                workspace: WorkspaceMode::Enterprise,
                ..s.clone()
            },
            Scope {
                toolchain_digest: sha256(b"new"),
                ..s.clone()
            },
        ] {
            assert!(verify(&other, root, lock, &[p.clone()]).is_none());
            assert!(!original.revalidate(&other, root, lock, &[pack(&other, &bytes)]));
        }
    }
}
