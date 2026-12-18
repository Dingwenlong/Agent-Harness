//! Offline G2 verification. Consumes one completed G0 run and immutable
//! readbacks from trusted local brokers. No process, file, retry or write API.
//! These records remain inside the original authorization domain.
use super::{Live, Run};
use agent_proto::{
    project::{
        tree_digest, versioned_digest, CaseOutcome, CaseReceiptV1, RoundBinding, RoundCoverage,
        TreeEntry,
    },
    project_plan::{ChangeSet, FilePair, FileRole},
    sha256, Digest, Error, Result,
};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

const FILE_MAX: usize = 4 << 20;
const TREE_MAX: usize = 128 << 20;
const ARTIFACT_MAX: usize = 64 << 20;
const NO_EOL: &[u8] = b"\\ No newline at end of file\n";

/// Full byte inventory, including unchanged files. The broker retains ownership
/// of path/handle checks. No path here is ever resolved on the host.
pub struct FileBytes<'a> {
    pub path: &'a str,
    pub original: &'a [u8],
    pub candidate: &'a [u8],
}

use super::capture::portable_path;

fn matches_file(entry: &TreeEntry, content: &[u8]) -> bool {
    entry.kind == "file"
        && entry.byte_length == content.len() as u64
        && entry.raw_sha256 == sha256(content)
}

fn edits<'a>(files: &[FilePair], inventory: &'a [FileBytes<'a>]) -> Result<Vec<&'a FileBytes<'a>>> {
    if !(1..=10_000).contains(&files.len()) || inventory.len() != files.len() {
        return Err(Error::Invalid);
    }
    let mut paths = BTreeSet::new();
    let mut by_path = BTreeMap::new();
    let mut totals = [0; 2];
    for item in inventory {
        if !portable_path(item.path) || !paths.insert(item.path.to_ascii_lowercase()) {
            return Err(Error::Denied);
        }
        for (total, bytes) in totals.iter_mut().zip([item.original, item.candidate]) {
            if bytes.len() > FILE_MAX || *total + bytes.len() > TREE_MAX {
                return Err(Error::Budget);
            }
            *total += bytes.len();
        }
        by_path.insert(item.path, item);
    }
    let mut changed = Vec::new();
    for pair in files {
        let (a, b) = (&pair.original, &pair.candidate);
        let item = by_path.remove(a.path.as_str()).ok_or(Error::Stale)?;
        if a.path != b.path
            || a.executable != b.executable
            || !matches_file(a, item.original)
            || !matches_file(b, item.candidate)
        {
            return Err(Error::Stale);
        }
        if item.original == item.candidate {
            continue;
        }
        if pair.role != FileRole::Editable
            || [item.original, item.candidate]
                .iter()
                .any(|b| b.contains(&0) || std::str::from_utf8(b).is_err())
        {
            return Err(Error::Denied);
        }
        changed.push(item);
    }
    if changed.is_empty() {
        return Err(Error::Invalid);
    }
    changed.sort_unstable_by_key(|f| f.path);
    Ok(changed)
}

fn line_count(bytes: &[u8]) -> usize {
    bytes.split_inclusive(|b| *b == b'\n').count()
}

fn header(item: &FileBytes<'_>) -> String {
    let path = item.path;
    let before = line_count(item.original);
    let after = line_count(item.candidate);
    format!("diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -{},{before} +{},{after} @@\n",
        usize::from(before != 0), usize::from(after != 0))
}

/// Exactly one full-file replacement hunk per modified path. Raw bytes,
/// including CRLF, BOM and unterminated final lines, are never normalized.
pub fn prepare_patch(files: &[FilePair], inventory: &[FileBytes<'_>]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    for file in edits(files, inventory)? {
        let head = header(file);
        let size = [file.original, file.candidate]
            .iter()
            .fold(head.len(), |n, b| {
                n + b.len()
                    + line_count(b)
                    + if !b.is_empty() && !b.ends_with(b"\n") {
                        1 + NO_EOL.len()
                    } else {
                        0
                    }
            });
        if out.len() + size > ARTIFACT_MAX {
            return Err(Error::Budget);
        }
        out.extend_from_slice(head.as_bytes());
        for (sign, bytes) in [(b'-', file.original), (b'+', file.candidate)] {
            for line in bytes.split_inclusive(|b| *b == b'\n') {
                out.push(sign);
                out.extend_from_slice(line);
                if !line.ends_with(b"\n") {
                    out.push(b'\n');
                    out.extend_from_slice(NO_EOL);
                }
            }
        }
    }
    Ok(out)
}

// Strict replay accepts no offsets, context guessing, whitespace changes,
// extra hunks or trailing metadata. Read one bounded side at a time.
fn replay_side(patch: &mut &[u8], sign: u8, count: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    for n in 0..count {
        let body = patch.strip_prefix(&[sign]).ok_or(Error::Invalid)?;
        let end = body
            .iter()
            .position(|&b| b == b'\n')
            .ok_or(Error::Invalid)?;
        *patch = &body[end + 1..];
        let line = if let Some(rest) = patch.strip_prefix(NO_EOL) {
            if n + 1 != count || end == 0 {
                return Err(Error::Invalid);
            }
            *patch = rest;
            &body[..end]
        } else {
            &body[..=end]
        };
        if bytes.len() + line.len() > FILE_MAX {
            return Err(Error::Budget);
        }
        bytes.extend_from_slice(line);
    }
    Ok(bytes)
}

/// Verify the exact reviewed artifact and reconstruct the complete candidate
/// from the baseline, including the unmodified portion of the inventory.
pub fn verify_patch(
    changes: &ChangeSet,
    inventory: &[FileBytes<'_>],
    mut patch: &[u8],
) -> Result<()> {
    if patch.len() > ARTIFACT_MAX {
        return Err(Error::Budget);
    }
    if sha256(patch) != changes.patch_digest {
        return Err(Error::Stale);
    }
    let changed = edits(&changes.files, inventory)?;
    let mut tree: BTreeMap<_, _> = changes
        .files
        .iter()
        .map(|p| (p.original.path.as_str(), p.original.clone()))
        .collect();
    for file in changed {
        patch = patch
            .strip_prefix(header(file).as_bytes())
            .ok_or(Error::Invalid)?;
        if replay_side(&mut patch, b'-', line_count(file.original))? != file.original {
            return Err(Error::Stale);
        }
        let rebuilt = replay_side(&mut patch, b'+', line_count(file.candidate))?;
        if rebuilt != file.candidate {
            return Err(Error::Stale);
        }
        let entry = tree.get_mut(file.path).ok_or(Error::Stale)?;
        entry.byte_length = rebuilt.len() as u64;
        entry.raw_sha256 = sha256(&rebuilt);
    }
    if !patch.is_empty()
        || tree_digest(&tree.into_values().collect::<Vec<_>>())? != changes.replayed_tree_digest
    {
        return Err(Error::Stale);
    }
    Ok(())
}

/// Out-of-band collector proof for the actual compilation units. The trusted
/// adapter must authenticate this frame independently of guest output. The G0
/// build receipt already binds the tree, executable, prerequisites and issuer.
pub fn unit_frame_digest(
    issuer: &str,
    generation: u64,
    build_receipt: &str,
    units: &[TreeEntry],
) -> Result<Digest> {
    versioned_digest(
        "compilation-units",
        &json!({
            "issuer_ref":issuer,"collector_generation":generation,
            "build_receipt_digest":build_receipt,"compilation_units_digest":tree_digest(units)?
        }),
    )
}

/// One immutable, authenticated collector frame and content readbacks. A raw
/// observation is the complete case response, never stdout, logs or JUnit.
pub struct BuildReadback<'a> {
    pub authenticated_unit_frame: &'a str,
    pub units: &'a [TreeEntry],
    pub executable: &'a [u8],
    pub observations: &'a [&'a [u8]],
}

fn verify_readback(
    issuer: &str,
    generation: u64,
    expected: &[TreeEntry],
    cases: &[CaseReceiptV1],
    build: &BuildReadback<'_>,
) -> Result<()> {
    let first = cases.first().ok_or(Error::NeedsReview)?;
    if build.executable.len() > ARTIFACT_MAX || build.observations.iter().any(|b| b.len() > 65536) {
        return Err(Error::Budget);
    }
    if build.units.len() != expected.len()
        || build.executable.is_empty()
        || build.observations.len() != cases.len()
        || build
            .units
            .iter()
            .any(|u| u.path.len() > 4096 || u.kind != "file")
        || tree_digest(build.units)? != tree_digest(expected)?
        || unit_frame_digest(issuer, generation, &first.build_receipt_digest, build.units)?
            != build.authenticated_unit_frame
        || sha256(build.executable) != first.executable_digest
    {
        return Err(Error::Stale);
    }
    for (case, bytes) in cases.iter().zip(build.observations) {
        if case.observed_digest.as_ref() != Some(&sha256(bytes)) {
            return Err(Error::Stale);
        }
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
pub enum DeliveryState {
    Incomplete,
    BaselineMismatch,
    CandidateRegression,
    AwaitingReview,
}

/// Local evidence only. No automatic approval, learning, retry or write grant.
pub struct DeliveryReport {
    pub binding: RoundBinding,
    pub coverage: RoundCoverage,
    pub state: DeliveryState,
    pub(super) authority: Digest,
    pub(super) scope: agent_proto::DataScope,
}

fn compare(coverage: &RoundCoverage) -> DeliveryState {
    let old = &coverage.baseline.required;
    let new = &coverage.candidate.required;
    if old.results.is_empty()
        || old.results.keys().ne(new.results.keys())
        || [old, new]
            .iter()
            .any(|r| r.started != r.results.len() || r.verified() != r.results.len())
    {
        DeliveryState::Incomplete
    } else if old.results.values().any(|v| *v == CaseOutcome::Failed) {
        DeliveryState::BaselineMismatch
    } else if !coverage.required_cases_match() {
        DeliveryState::CandidateRegression
    } else {
        DeliveryState::AwaitingReview
    }
}

impl Run {
    /// The narrow offline profile compiles exactly the editable and read-only
    /// source files plus protected tests. All other inputs remain tree-bound.
    /// Recheck live authority both before readback and at final comparison.
    pub fn review_delivery(
        self,
        live: &impl Live,
        ledger: &agent_storage::project::Ledger,
        changes: &ChangeSet,
        inventory: &[FileBytes<'_>],
        patch: &[u8],
        builds: [BuildReadback<'_>; 2],
    ) -> Result<DeliveryReport> {
        let cases = self.completed_cases(live)?;
        let plan = self.plan();
        plan.verify_changes(changes)?;
        verify_patch(changes, inventory, patch)?;
        for (index, build) in builds.iter().enumerate() {
            let expected: Vec<_> = changes
                .files
                .iter()
                .filter(|p| {
                    matches!(
                        p.role,
                        FileRole::Editable | FileRole::ReadOnly | FileRole::ProtectedTest
                    )
                })
                .map(|p| {
                    if index == 0 {
                        p.original.clone()
                    } else {
                        p.candidate.clone()
                    }
                })
                .collect();
            verify_readback(
                &plan.profile.issuer_ref,
                plan.profile.collector_generation,
                &expected,
                &cases[index],
                build,
            )?;
        }
        let binding = plan.binding().clone();
        let mut auth = live.authority();
        if auth.context()?.binding_digest != plan.context.binding_digest {
            return Err(Error::Denied);
        }
        // The evidence belongs to the completed plan. The preview revision
        // has already been consumed by ledger transitions.
        auth.binding.task_revision = ledger.completed_revision(&plan.context, &plan.id)?;
        let authority = auth.context()?.binding_digest;
        let scope = auth.binding.scope;
        let coverage = self.coverage(live)?;
        let state = compare(&coverage);
        Ok(DeliveryReport {
            authority,
            scope,
            binding,
            coverage,
            state,
        })
    }
}

/// Required checks only. Operational failures are unknown, not defects in a
/// candidate. No result returned here schedules work or consumes approval.
pub fn evaluate(
    state: agent_proto::TaskState,
    report: Option<&DeliveryReport>,
    required: &[agent_proto::Verdict],
) -> agent_proto::Outcome {
    use agent_proto::{Outcome as O, TaskState as T, Verdict as V};
    match state {
        T::Cancelled => return O::Cancelled,
        T::Failed | T::Completed => (),
        _ => return O::Pending,
    }
    if required.contains(&V::Fail)
        || report.is_some_and(|r| r.state == DeliveryState::CandidateRegression)
    {
        return O::Rejected;
    }
    if state == T::Failed
        || required.contains(&V::Unknown)
        || !report.is_some_and(|r| {
            r.state == DeliveryState::AwaitingReview && r.coverage.required_cases_match()
        })
    {
        return O::Inconclusive;
    }
    if required.contains(&V::Partial) {
        return O::Partial;
    }
    if required.is_empty() || required.contains(&V::WaitingHuman) {
        return O::Pending;
    }
    O::Accepted
}

/// Narrow allowlist for one already authorized local view. No arbitrary
/// strings, file names, diagnostics, IDs, raw assertions, hashes or cache data.
#[derive(Clone, Copy)]
pub enum Destination {
    LocalProgress,
    Model,
    Chief,
    Library,
    Learning,
    Log,
    Crash,
    Audit,
    Engine,
}
#[derive(serde::Serialize, Debug, PartialEq)]
pub struct ProgressCounts {
    required: usize,
    baseline_started: usize,
    candidate_started: usize,
    candidate_verified: usize,
}
impl DeliveryReport {
    pub fn counts(
        &self,
        auth: &super::Authority,
        destination: Destination,
    ) -> Result<ProgressCounts> {
        if !matches!(destination, Destination::LocalProgress)
            || auth.binding.scope != self.scope
            || auth.context()?.binding_digest != self.authority
        {
            return Err(Error::Denied);
        }
        let old = &self.coverage.baseline.required;
        let new = &self.coverage.candidate.required;
        Ok(ProgressCounts {
            required: old.results.len(),
            baseline_started: old.started,
            candidate_started: new.started,
            candidate_verified: new.verified(),
        })
    }
}
