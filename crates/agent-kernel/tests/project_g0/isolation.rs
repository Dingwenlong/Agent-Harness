//! In-memory G0 -> G1 verification, with an ephemeral synthetic signing key.
use super::*;
use agent_kernel::project::admission::*;
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};

fn policy() -> Isolation {
    Isolation {
        uid: 10001,
        seccomp_digest: h("reviewed"),
        private_namespaces: true,
        read_only_root: true,
        no_new_privileges: true,
        independent_watchdog: true,
        memory_bytes: 1 << 30,
        vcpus: 2,
        pids: 64,
        extra_swap_bytes: 0,
        scratch_bytes: 1 << 30,
        exceptions: vec![],
    }
}

#[derive(Clone, Copy)]
enum Fault {
    None,
    Lost,
    Config,
    Seal,
    Replaced,
    Revoked,
    Stop,
}

struct Fixture {
    auth: Authority,
    fault: Fault,
    pending: Option<(Lease, Observed, Peer)>,
    fake: Port,
    attempts: u32,
}

impl ProjectPort for Fixture {
    fn prepare(&mut self, r: &Reservation<'_>) -> Result<Resource> {
        self.attempts += 1;
        let auth = &self.auth;
        let p = &auth.profile;
        let key = Ed25519KeyPair::from_pkcs8(
            Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
                .unwrap()
                .as_ref(),
        )
        .unwrap();
        let pin = Enrollment {
            device: p.device_binding_ref.clone(),
            instance: p.vm_instance_ref.clone(),
            engine: p.engine_ref.clone(),
            epoch: p.engine_epoch,
            key_ref: "local-supervisor".into(),
            public_key: key.public_key().as_ref().try_into().unwrap(),
        };
        let peer = Peer::Dedicated {
            device: pin.device.clone(),
            instance: pin.instance.clone(),
            engine: pin.engine.clone(),
            epoch: pin.epoch,
            channel_binding: h("observed-local-channel"),
        };
        assert!(Challenge::begin(r, auth, &pin, &Peer::Other, 1000).is_err());
        let mut changed = auth.clone();
        changed.profile.vm_instance_ref = "another".into();
        assert!(Challenge::begin(r, &changed, &pin, &peer, 1000).is_err());
        let begin = || Challenge::begin(r, auth, &pin, &peer, 1000).unwrap();
        let first = begin();
        let stale = key.sign(first.digest().as_bytes());
        let second = begin();
        assert_ne!(first.parameters().0, second.parameters().0);
        assert!(second.verify(auth, &peer, 1001, stale.as_ref()).is_err());
        assert!(first.verify(auth, &peer, 31_000, stale.as_ref()).is_err());
        let prove = |auth: &Authority, endpoint: &Peer| {
            let q = begin();
            let sig = key.sign(q.digest().as_bytes());
            q.verify(auth, endpoint, 1001, sig.as_ref())
        };
        let mut switched = peer.clone();
        if let Peer::Dedicated {
            channel_binding, ..
        } = &mut switched
        {
            *channel_binding = h("reconnected")
        }
        assert!(prove(auth, &switched).is_err());
        changed = auth.clone();
        changed.binding.grant_revision += 1;
        assert!(prove(&changed, &peer).is_err());
        let mut lease = prove(auth, &peer)?;
        let mut row = Observed {
            resource_id: h("created-id"),
            intent_digest: r.intent_digest.into(),
            image_manifest: p.image_manifest_digest.clone(),
            image_id: p.image_id.clone(),
            launcher: p.launcher_digest.clone(),
            isolation: policy(),
            observation_complete: true,
            input: InputState::Empty,
        };
        let id = Some(row.resource_id.clone());
        let mut receipt = Cleanup {
            resource_id: row.resource_id.clone(),
            intent: r.intent_digest.into(),
            channel: h("observed-local-channel"),
            stopped: true,
            removed: true,
        };

        // Each bad observation uses an independent synthetic verification.
        for n in 0..12 {
            let mut bad = row.clone();
            match n {
                0 => bad.image_manifest = h("different"),
                1 => bad.image_id = h("different"),
                2 => bad.launcher = h("different"),
                3 => bad.observation_complete = false,
                4 => bad.isolation.uid = 0,
                5 => bad.isolation.vcpus = 1,
                6 => bad.isolation.no_new_privileges = false,
                7 => bad.isolation.seccomp_digest = h("other"),
                8 => bad.resource_id = h("unrelated"),
                9 => bad.isolation.independent_watchdog = false,
                10 => bad.input = InputState::Other,
                _ => bad.isolation.read_only_root = false,
            }
            let mut trial = prove(auth, &peer)?;
            assert!(trial
                .inspect_empty(auth, &peer, 1002, id.clone(), &bad)
                .is_err());
            assert!(trial
                .inspect_empty(auth, &peer, 1003, id.clone(), &row)
                .is_err());
            assert!(trial.held());
            receipt.resource_id = h("unrelated");
            assert!(trial.reconcile(&receipt).is_err());
            receipt.resource_id = row.resource_id.clone();
            trial.reconcile(&receipt)?;
            assert!(!trial.held());
            assert!(trial.reconcile(&receipt).is_err());
        }
        match self.fault {
            Fault::Lost => {
                assert!(lease.inspect_empty(auth, &peer, 1002, None, &row).is_err());
                assert!(lease.reconcile(&receipt).is_err());
                assert!(lease.held());
                return Err(Error::NeedsReview);
            }
            Fault::Config => row.isolation.exceptions.push(Exception::Network),
            _ => (),
        }
        let resource = lease.inspect_empty(auth, &peer, 1002, id, &row)?;
        self.pending = Some((lease, row, peer));
        Ok(resource)
    }

    fn execute(&mut self, mut t: Ticket<'_>) -> Result<Observation> {
        let (mut lease, mut row, peer) = self.pending.take().unwrap();
        if matches!(self.fault, Fault::Replaced) {
            t.tree_digest = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        }
        if matches!(self.fault, Fault::Revoked) {
            self.auth.binding.grant_revision += 1;
        }
        row.input = InputState::SealedReadOnly(if matches!(self.fault, Fault::Seal) {
            h("other-tree")
        } else {
            t.tree_digest.into()
        });
        lease.verify_seal(&t, &self.auth, &peer, 1003, &row)?;
        assert!(lease
            .verify_seal(&t, &self.auth, &peer, 1003, &row)
            .is_err());
        let observation = self.fake.execute(t)?;
        let receipt = Cleanup {
            resource_id: row.resource_id,
            intent: row.intent_digest,
            channel: h("observed-local-channel"),
            stopped: !matches!(self.fault, Fault::Stop),
            removed: true,
        };
        if lease.reconcile(&receipt).is_err() {
            assert!(lease.held());
            return Err(Error::NeedsReview);
        }
        assert!(!lease.held());
        Ok(observation)
    }
}

#[test]
fn e07_e08_e14_e16_dispatch_bound_to_current_channel_resource_and_tree() {
    for fault in [
        Fault::None,
        Fault::Config,
        Fault::Lost,
        Fault::Seal,
        Fault::Replaced,
        Fault::Revoked,
        Fault::Stop,
    ] {
        let mut w = world();
        w.auth.profile.isolation_digest = policy().digest().unwrap();
        let (mut run, mut db) = start(&w);
        let mut fixture = Fixture {
            auth: w.auth.clone(),
            fault,
            pending: None,
            fake: Port::default(),
            attempts: 0,
        };
        approve(&mut run, &mut db, &w);
        run.advance(&mut db, &w, &mut fixture).unwrap();
        assert_eq!(fixture.attempts, 0);
        let id = run.prepare(&mut db, &w).unwrap();
        let result = run.advance(&mut db, &w, &mut fixture);
        assert_eq!(result.is_ok(), matches!(fault, Fault::None));
        if result.is_err() {
            assert!(run.advance(&mut db, &w, &mut fixture).is_err());
            assert_eq!(
                db.snapshot(&w.auth.context().unwrap(), &id).unwrap().state,
                "needs_review"
            )
        }
        assert_eq!(fixture.attempts, 1);
        assert_eq!(
            fixture.fake.counters.started,
            usize::from(matches!(fault, Fault::None | Fault::Stop))
        );
    }
}

#[test]
fn e09_undeclared_effects_are_never_admissible() {
    use Exception::*;
    let mut smaller = policy();
    smaller.scratch_bytes = 64 << 20;
    assert!(smaller.digest().is_err());
    for e in [
        Unknown,
        Privileged,
        Capability,
        Device,
        HostMount,
        Volume,
        Proxy,
        Network,
        Port,
        ControlSocket,
        LogDriver,
        Pull,
        HealthCheck,
        Restart,
        Command,
        Environment,
        ExternalCache,
    ] {
        let mut observed = policy();
        observed.exceptions.push(e);
        assert!(observed.digest().is_err());
    }
}
