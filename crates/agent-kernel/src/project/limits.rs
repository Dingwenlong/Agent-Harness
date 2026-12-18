//! G1 offline accounting of trusted collector measurements. No guest-sourced
//! counters, logging sinks, process control, or authorization. One instance
//! per root across all rounds. A real supervisor must enforce the same bounds.
use super::capture::portable_path;
use agent_proto::{
    project::ResourceUsage,
    project_plan::{Action, Limits},
    Error, Result,
};
use std::collections::{BTreeMap, BTreeSet};

const STREAM: usize = 256 << 10;
const TOTAL_LOG: usize = 2 << 20;
const FRAME: usize = 64 << 10;
const ARTIFACTS: u64 = 64 << 20;
const IO: u64 = 32 << 30;
const CLEANUP_MS: u64 = 30_000;

pub(super) fn valid(l: &Limits) -> bool {
    (1..=2).contains(&l.vcpus)
        && (1..=128).contains(&l.pids)
        && (1..=2 << 30).contains(&l.memory_bytes)
        && (1..=1200).contains(&l.root_seconds)
}

pub struct Meter {
    limits: Limits,
    deadline: u64,
    cursor: u64,
    cpu_ms: u64,
    io_bytes: u64,
    logs: usize,
    held: bool,
}

/// Independent observations for one stopped process tree. Elapsed time covers
/// execution only. Cleanup is charged separately against the same root clock.
pub struct Measurement {
    pub usage: ResourceUsage,
    pub peak_pids: u32,
    pub peak_disk_bytes: u64,
    pub swapped_or_oom: bool,
    pub cleanup_ms: u64,
    pub stopped_and_clean: bool,
    pub proof_complete: bool,
}

pub enum Stream {
    Stdout,
    Stderr,
}

pub struct Unit<'a> {
    root: &'a mut Meter,
    stage: &'static str,
    limit_ms: u64,
    streams: [usize; 2],
    truncated: bool,
    frame: bool,
    artifacts: BTreeSet<String>,
    directories: BTreeMap<String, String>,
    objects: BTreeSet<u128>,
    bytes: u64,
    failed: bool,
}

impl Meter {
    /// Monotonic milliseconds from the same trusted clock throughout.
    pub fn new(limits: &Limits, started_ms: u64, deadline: u64) -> Result<Self> {
        if !valid(limits)
            || deadline <= started_ms
            || deadline - started_ms > u64::from(limits.root_seconds) * 1000
        {
            return Err(Error::Budget);
        }
        Ok(Self {
            limits: limits.clone(),
            deadline,
            cursor: started_ms,
            cpu_ms: 0,
            io_bytes: 0,
            logs: 0,
            held: false,
        })
    }

    pub fn begin(&mut self, action: &Action, now: u64) -> Result<Unit<'_>> {
        if self.held {
            return Err(Error::NeedsReview);
        }
        // Only complete settlement can release this hold. Dropping a unit,
        // failing a limit check or losing the supervisor leaves it in place.
        self.held = true;
        let max = match action.stage {
            "dependency.prepare" => 120_000,
            "project.build" => 180_000,
            "project.case" => 15_000,
            _ => return Err(Error::Invalid),
        };
        if !(1..=max).contains(&action.execution_limit_ms)
            || action.reserve_ms < action.execution_limit_ms + CLEANUP_MS
            || now < self.cursor
            || self.deadline.saturating_sub(now) < action.reserve_ms
            || self.io_bytes >= IO
            || self.cpu_ms >= 2_400_000
        {
            return Err(Error::Budget);
        }
        self.cursor = now;
        Ok(Unit {
            root: self,
            stage: action.stage,
            limit_ms: action.execution_limit_ms,
            streams: [0; 2],
            truncated: false,
            frame: false,
            artifacts: BTreeSet::new(),
            directories: BTreeMap::new(),
            objects: BTreeSet::new(),
            bytes: 0,
            failed: false,
        })
    }
}

impl Unit<'_> {
    /// Returns the allowed byte count only. Diagnostics remain untrusted and
    /// require separate redaction. A clipped log cannot supply proof bytes.
    pub fn diagnostic(&mut self, stream: Stream, offered: usize) -> usize {
        let used = &mut self.streams[stream as usize];
        let keep = offered.min(STREAM - *used).min(TOTAL_LOG - self.root.logs);
        self.truncated |= keep != offered;
        *used += keep;
        self.root.logs += keep;
        keep
    }

    pub fn logs_truncated(&self) -> bool {
        self.truncated
    }

    /// One complete frame, with schema/issuer verification outside this meter.
    pub fn frame(&mut self, payload: &[u8]) -> Result<()> {
        if self.failed
            || self.stage != "project.case"
            || self.frame
            || payload.is_empty()
            || payload.len() > FRAME
        {
            self.failed = true;
            return Err(Error::Invalid);
        }
        self.frame = true;
        Ok(())
    }

    /// Regular files only, using broker object IDs and measured byte counts.
    /// Reject object aliases, case aliases and file/ancestor collisions in
    /// either insertion order. Never materialize an artifact here.
    pub fn artifact(&mut self, path: &str, object: u128, length: u64) -> Result<()> {
        if self.failed || self.stage == "project.case" || !portable_path(path) || object == 0 {
            self.failed = true;
            return Err(Error::Invalid);
        }
        if self.artifacts.len() >= 2000 || length > ARTIFACTS - self.bytes {
            self.failed = true;
            return Err(Error::Budget);
        }
        let key = path.to_ascii_lowercase();
        let prefix = format!("{key}/");
        if key.match_indices('/').any(|(i, _)| {
            self.artifacts.contains(&key[..i])
                || self
                    .directories
                    .insert(key[..i].to_owned(), path[..i].to_owned())
                    .is_some_and(|seen| seen != path[..i])
        }) || self
            .artifacts
            .range(prefix.clone()..)
            .next()
            .is_some_and(|p| p.starts_with(&prefix))
            || !self.artifacts.insert(key)
            || !self.objects.insert(object)
        {
            self.failed = true;
            return Err(Error::Invalid);
        }
        self.bytes += length;
        Ok(())
    }

    pub fn finish(self, sample: Measurement) -> Result<()> {
        if !sample.stopped_and_clean {
            return Err(Error::NeedsReview);
        }
        if self.failed || !sample.proof_complete || (self.stage == "project.case") != self.frame {
            return Err(Error::Invalid);
        }
        let r = self.root;
        let u = sample.usage;
        if u.elapsed_ms > self.limit_ms
            || sample.cleanup_ms > CLEANUP_MS
            || sample.swapped_or_oom
            || u.peak_memory_bytes > r.limits.memory_bytes
            || sample.peak_pids > r.limits.pids
            || sample.peak_disk_bytes > 1 << 30
            || u.cpu_ms > u.elapsed_ms * u64::from(r.limits.vcpus)
            || u.cpu_ms > 2_400_000 - r.cpu_ms
            || u.io_bytes > IO - r.io_bytes
            || u.elapsed_ms + sample.cleanup_ms > r.deadline - r.cursor
        {
            return Err(Error::Budget);
        }
        r.cursor += u.elapsed_ms + sample.cleanup_ms;
        r.cpu_ms += u.cpu_ms;
        r.io_bytes += u.io_bytes;
        r.held = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_proto::{project::Side, project_plan::Policy};

    fn root() -> Meter {
        Meter::new(
            &Limits {
                memory_bytes: 2 << 30,
                vcpus: 2,
                pids: 128,
                root_seconds: 1200,
            },
            0,
            1_200_000,
        )
        .unwrap()
    }
    fn build() -> Action {
        Action {
            side: Side::Baseline,
            stage: "project.build",
            unit_id: "build".into(),
            attempt_no: 1,
            dependencies: vec![],
            policy: Policy::Ask,
            reserve_ms: 210_000,
            execution_limit_ms: 180_000,
        }
    }
    fn sample() -> Measurement {
        Measurement {
            usage: ResourceUsage {
                elapsed_ms: 1000,
                cpu_ms: 2000,
                peak_memory_bytes: 2 << 30,
                io_bytes: 1,
            },
            peak_pids: 128,
            peak_disk_bytes: 1 << 30,
            swapped_or_oom: false,
            cleanup_ms: 30_000,
            stopped_and_clean: true,
            proof_complete: true,
        }
    }

    #[test]
    fn e12_log_clipping_is_marked_per_stream_and_across_units() {
        let mut m = root();
        for i in 0..4 {
            let mut u = m.begin(&build(), i * 31_000).unwrap();
            assert_eq!(u.diagnostic(Stream::Stdout, STREAM), STREAM);
            assert!(!u.logs_truncated());
            assert_eq!(u.diagnostic(Stream::Stdout, 1), 0);
            assert!(u.logs_truncated());
            assert_eq!(u.diagnostic(Stream::Stderr, usize::MAX), STREAM);
            u.finish(sample()).unwrap();
        }
        let mut u = m.begin(&build(), 124_000).unwrap();
        assert_eq!(u.diagnostic(Stream::Stdout, 1), 0);
        assert!(u.logs_truncated());
        u.finish(sample()).unwrap();
    }

    #[test]
    fn e12_case_needs_exactly_one_complete_bounded_frame() {
        let case = Action {
            stage: "project.case",
            execution_limit_ms: 15_000,
            reserve_ms: 45_000,
            ..build()
        };
        for (length, count, complete, ok) in [
            (FRAME, 1, true, true),
            (FRAME + 1, 1, true, false),
            (1, 0, true, false),
            (1, 2, true, false),
            (0, 1, true, false),
            (1, 1, false, false),
        ] {
            let mut m = root();
            let mut u = m.begin(&case, 0).unwrap();
            for _ in 0..count {
                let _ = u.frame(&vec![1; length]);
            }
            let mut s = sample();
            s.proof_complete = complete;
            assert_eq!(u.finish(s).is_ok(), ok);
        }
    }

    #[test]
    fn e12_artifact_caps_and_aliases_are_fatal_even_when_ignored() {
        for extra in [false, true] {
            let mut m = root();
            let mut u = m.begin(&build(), 0).unwrap();
            for i in 1..=2000 {
                u.artifact(&format!("out/f{i}"), i, if i == 1 { ARTIFACTS } else { 0 })
                    .unwrap();
            }
            if extra {
                assert_eq!(u.artifact("overflow", 2001, 0), Err(Error::Budget));
            }
            assert_eq!(u.finish(sample()).is_ok(), !extra);
        }
        for (path, id, len) in [
            ("ok", 2, 1),
            ("ok", 2, u64::MAX),
            ("../escape", 2, 0),
            ("A/file", 2, 0),
            ("A/other", 2, 0),
            ("a", 2, 0),
            ("a/file/sub", 2, 0),
            ("b", 1, 0),
            ("a:stream", 2, 0),
        ] {
            let mut m = root();
            let mut u = m.begin(&build(), 0).unwrap();
            u.artifact("a/file", 1, ARTIFACTS).unwrap();
            assert!(u.artifact(path, id, len).is_err());
            assert_eq!(u.finish(sample()), Err(Error::Invalid));
            assert!(matches!(m.begin(&build(), 31_000), Err(Error::NeedsReview)));
        }
    }

    #[test]
    fn e12_reject_directory_aliases_in_both_orders() {
        for (a, b) in [("out/x", "Out/y"), ("Out/y", "out/x")] {
            let mut m = root();
            let mut u = m.begin(&build(), 0).unwrap();
            u.artifact(a, 1, 0).unwrap();
            assert!(u.artifact(b, 2, 0).is_err());
        }
    }

    #[test]
    fn e13_resource_or_cleanup_breach_is_terminal() {
        let over: [fn(&mut Measurement); 8] = [
            |s| s.usage.cpu_ms += 1,
            |s| s.usage.peak_memory_bytes += 1,
            |s| s.peak_pids += 1,
            |s| s.usage.io_bytes = IO + 1,
            |s| s.peak_disk_bytes += 1,
            |s| s.usage.elapsed_ms = u64::MAX,
            |s| s.cleanup_ms += 1,
            |s| s.swapped_or_oom = true,
        ];
        for change in over {
            let mut m = root();
            let mut s = sample();
            change(&mut s);
            assert_eq!(m.begin(&build(), 0).unwrap().finish(s), Err(Error::Budget));
            assert!(matches!(m.begin(&build(), 31_000), Err(Error::NeedsReview)));
        }
    }

    #[test]
    fn e13_io_and_waiting_are_charged_across_actions() {
        let mut m = root();
        let mut first = sample();
        first.usage.io_bytes = IO;
        m.begin(&build(), 0).unwrap().finish(first).unwrap();
        assert!(matches!(m.begin(&build(), 31_000), Err(Error::Budget)));
        let mut m = root();
        m.begin(&build(), 0).unwrap().finish(sample()).unwrap();
        let mut second = sample();
        second.usage.io_bytes = IO;
        assert_eq!(
            m.begin(&build(), 31_000).unwrap().finish(second),
            Err(Error::Budget)
        );
        let mut m = root();
        m.begin(&build(), 0).unwrap().finish(sample()).unwrap();
        assert!(matches!(m.begin(&build(), 990_001), Err(Error::Budget)));
        assert!(matches!(
            m.begin(&build(), 990_000),
            Err(Error::NeedsReview)
        ));
        let mut exact = sample();
        exact.usage.elapsed_ms = 180_000;
        exact.usage.cpu_ms = 360_000;
        root()
            .begin(&build(), 990_000)
            .unwrap()
            .finish(exact)
            .unwrap();
    }

    #[test]
    fn e13_lost_unit_or_unproven_stop_holds_the_root() {
        for dropped in [false, true] {
            let mut m = root();
            let u = m.begin(&build(), 0).unwrap();
            if dropped {
                drop(u);
            } else {
                let mut s = sample();
                s.stopped_and_clean = false;
                assert_eq!(u.finish(s), Err(Error::NeedsReview));
            }
            assert!(matches!(m.begin(&build(), 31_000), Err(Error::NeedsReview)));
        }
    }
}
