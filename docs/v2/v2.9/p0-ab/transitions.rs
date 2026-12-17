//! Executable transition oracle. Values model opaque identities, never tokens.
//! The caller serializes updates to one owner and re-reads Live at each boundary.
use super::*;
use std::collections::BTreeMap;

type Ref = u128;
type Checked<T> = Result<T, Fault>;
const MAX: u64 = (1 << 53) - 1;
#[derive(Clone)]
struct Live {
    ctx: Context,
    now: Millis,
    eligible: bool,
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Account {
    subject: Ref,
    issued: Ref,
}
#[derive(Clone, Copy)]
struct Binding {
    account: Account,
    state: Auth,
    generation: u64,
}
#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Waiting,
    Exchanging,
    Confirm(Account, bool),
}
struct Flow {
    id: Ref,
    ctx: Context,
    expires: Millis,
    last: Millis,
    expected: Option<Account>,
    stage: Stage,
}
struct Stamp {
    ctx: Context,
    account: Account,
    generation: u64,
    id: Ref,
}
struct Picker {
    stamp: Stamp,
    expires: Millis,
    visible: Option<Vec<String>>,
}
struct Index {
    bound: Context,
    rev: Revision,
    active: Option<Binding>,
    flow: Option<Flow>,
    picker: Option<Picker>,
    renewal: Option<Stamp>,
    selected: Option<String>,
    limits: BTreeMap<Ref, Quota>,
    counter: Ref,
    exchanges: usize,
}
impl Index {
    fn new() -> Self {
        Self {
            bound: live().ctx,
            rev: 1,
            active: None,
            flow: None,
            picker: None,
            renewal: None,
            selected: None,
            limits: BTreeMap::new(),
            counter: 0,
            exchanges: 0,
        }
    }
    fn next(&mut self) -> Ref {
        self.counter += 1;
        self.counter
    }
    fn status(&self) -> Auth {
        if self.flow.is_some() {
            Auth::Authorizing
        } else {
            self.active.map_or(Auth::Disconnected, |a| a.state)
        }
    }
    fn same_profile(&self, l: &Live) -> bool {
        l.ctx.owner_id == self.bound.owner_id
            && l.ctx.instance_epoch == self.bound.instance_epoch
            && l.ctx.session_epoch == self.bound.session_epoch
            && l.ctx.policy_revision == self.bound.policy_revision
    }
    fn sweep(&mut self, now: Millis) {
        if self
            .flow
            .as_ref()
            .is_some_and(|x| now >= x.expires || now < x.last)
        {
            self.flow = None
        }
        if self
            .picker
            .as_ref()
            .is_some_and(|x| now >= x.expires || now < x.expires - 120_000)
        {
            self.picker = None
        }
    }
    fn gate(&self, l: &Live) -> Checked<()> {
        if !l.eligible {
            return Err(Fault::Denied);
        }
        if !self.same_profile(l) || l.ctx.config_revision != self.rev || self.rev >= MAX {
            return Err(Fault::Stale);
        }
        Ok(())
    }
    fn begin(&mut self, l: &Live, reauth: bool) -> Checked<Ref> {
        self.gate(l)?;
        self.sweep(l.now);
        if self.flow.is_some() || self.renewal.is_some() {
            return Err(Fault::Busy);
        }
        let expected = if reauth {
            Some(self.active.ok_or(Fault::Unbound)?.account)
        } else {
            None
        };
        let id = self.next();
        self.picker = None;
        self.flow = Some(Flow {
            id,
            ctx: l.ctx.clone(),
            expires: l.now + 300_000,
            last: l.now,
            expected,
            stage: Stage::Waiting,
        });
        Ok(id)
    }
    fn pending(&mut self, l: &Live, id: Ref) -> Checked<&mut Flow> {
        self.gate(l)?;
        if self
            .flow
            .as_ref()
            .is_some_and(|f| f.id == id && f.ctx == l.ctx && (l.now < f.last || l.now >= f.expires))
        {
            self.flow = None;
            return Err(Fault::Expired);
        }
        let f = self.flow.as_mut().ok_or(Fault::Stale)?;
        if f.id != id || f.ctx != l.ctx {
            return Err(Fault::Stale);
        }
        f.last = l.now;
        Ok(f)
    }
    fn callback(&mut self, l: &Live, id: Ref, valid_state: bool) -> Checked<()> {
        let f = self.pending(l, id)?;
        if !valid_state || f.stage != Stage::Waiting {
            return Err(Fault::Callback);
        }
        f.stage = Stage::Exchanging;
        self.exchanges += 1;
        Ok(())
    }
    // Inputs here are the result of verified OIDC plus a vault readback.
    fn stage(
        &mut self,
        l: &Live,
        id: Ref,
        account: Account,
        direct: bool,
        readback: bool,
    ) -> Checked<()> {
        let f = self.pending(l, id)?;
        if f.stage != Stage::Exchanging {
            return Err(Fault::Stale);
        }
        if f.expected.is_some_and(|x| x != account) {
            self.flow = None;
            return Err(Fault::Identity);
        }
        if !readback {
            self.flow = None;
            return Err(Fault::Vault);
        }
        f.expires = f.expires.min(l.now + 120_000);
        f.stage = Stage::Confirm(account, direct);
        Ok(())
    }
    fn confirm(&mut self, l: &Live, id: Ref) -> Checked<()> {
        let f = self.pending(l, id)?;
        let Stage::Confirm(account, direct) = f.stage else {
            return Err(Fault::Stale);
        };
        self.flow = None;
        self.rev += 1;
        self.active = Some(Binding {
            account,
            state: if direct {
                Auth::Authorized
            } else {
                Auth::IdentityOnly
            },
            generation: 1,
        });
        self.selected = None;
        self.picker = None;
        Ok(())
    }
    fn cancel(&mut self, ctx: &Context, id: Ref) {
        if self
            .flow
            .as_ref()
            .is_some_and(|f| f.id == id && f.ctx == *ctx)
        {
            self.flow = None
        }
    }
    fn stamp(&mut self, l: &Live) -> Checked<Stamp> {
        self.gate(l)?;
        if self.flow.is_some() || self.renewal.is_some() {
            return Err(Fault::Busy);
        }
        let b = self.active.ok_or(Fault::Unbound)?;
        if b.state == Auth::ReauthRequired {
            return Err(Fault::NeedsReauth);
        }
        if b.state != Auth::Authorized {
            return Err(Fault::NeedsConsent);
        }
        Ok(Stamp {
            ctx: l.ctx.clone(),
            account: b.account,
            generation: b.generation,
            id: self.next(),
        })
    }
    fn matches(&self, l: &Live, s: &Stamp, id: Ref) -> bool {
        s.id == id
            && s.ctx == l.ctx
            && self.rev == l.ctx.config_revision
            && l.eligible
            && self.active.is_some_and(|b| {
                b.account == s.account
                    && b.generation == s.generation
                    && b.state == Auth::Authorized
            })
    }
    fn catalog(&mut self, l: &Live) -> Checked<Ref> {
        self.gate(l)?;
        self.sweep(l.now);
        if self.picker.is_some() {
            return Err(Fault::Busy);
        }
        let stamp = self.stamp(l)?;
        let id = stamp.id;
        self.picker = Some(Picker {
            stamp,
            expires: l.now + 120_000,
            visible: None,
        });
        Ok(id)
    }
    fn received(&mut self, l: &Live, id: Ref, slugs: Vec<String>) -> Checked<()> {
        self.gate(l)?;
        self.sweep(l.now);
        let p = self.picker.as_ref().ok_or(Fault::Stale)?;
        if !self.matches(l, &p.stamp, id) || p.visible.is_some() {
            return Err(Fault::Stale);
        }
        if slugs.is_empty()
            || slugs.len() > 256
            || slugs
                .iter()
                .enumerate()
                .any(|(i, s)| s.is_empty() || slugs[..i].contains(s))
        {
            self.picker = None;
            return Err(Fault::InvalidCatalog);
        }
        self.picker.as_mut().unwrap().visible = Some(slugs);
        Ok(())
    }
    fn select(&mut self, l: &Live, id: Ref, slug: &str) -> Checked<()> {
        self.gate(l)?;
        self.sweep(l.now);
        let p = self.picker.as_ref().ok_or(Fault::Stale)?;
        if !self.matches(l, &p.stamp, id) {
            return Err(Fault::Stale);
        }
        if !p
            .visible
            .as_ref()
            .is_some_and(|v| v.iter().any(|s| s == slug))
        {
            return Err(Fault::InvalidCatalog);
        }
        self.picker = None;
        self.rev += 1;
        self.selected = Some(slug.into());
        Ok(())
    }
    fn refresh(&mut self, l: &Live) -> Checked<Ref> {
        let s = self.stamp(l)?;
        let id = s.id;
        self.picker = None;
        self.renewal = Some(s);
        Ok(id)
    }
    fn rotated(&mut self, l: &Live, id: Ref, direct: bool) -> Checked<()> {
        let s = self.renewal.as_ref().ok_or(Fault::Stale)?;
        if !self.matches(l, s, id) {
            return Err(Fault::Stale);
        }
        self.renewal = None;
        let b = self.active.as_mut().unwrap();
        b.generation += 1;
        if !direct {
            b.state = Auth::IdentityOnly;
            self.rev += 1;
            self.selected = None;
        }
        Ok(())
    }
    fn refresh_failed(&mut self, id: Ref, reason: RefreshFailure) -> Checked<()> {
        if self.renewal.as_ref().map(|s| s.id) != Some(id) {
            return Err(Fault::Stale);
        }
        self.renewal = None;
        if reason != RefreshFailure::NotSent {
            self.rev += 1;
            self.selected = None;
            self.active.as_mut().unwrap().state = Auth::ReauthRequired;
        }
        Ok(())
    }
    fn recover(&mut self) {
        self.flow = None;
        self.picker = None;
        if let Some(id) = self.renewal.as_ref().map(|s| s.id) {
            self.refresh_failed(id, RefreshFailure::Indeterminate)
                .unwrap();
        }
    }
    fn disconnect(&mut self, l: &Live) -> Checked<()> {
        // Loss of channel eligibility must not prevent local disconnection.
        if !self.same_profile(l) || l.ctx.config_revision != self.rev {
            return Err(Fault::Stale);
        }
        let changed = self.flow.take().is_some() || self.active.is_some();
        self.picker = None;
        self.renewal = None;
        self.selected = None;
        self.active = None;
        if changed {
            self.rev += 1
        }
        Ok(())
    }
}

const A: Account = Account {
    subject: 1,
    issued: 10,
};
fn live() -> Live {
    Live {
        ctx: Context {
            owner_id: "owner".into(),
            instance_epoch: 1,
            session_epoch: 1,
            connection: "channel".into(),
            window: "main".into(),
            document_epoch: 1,
            policy_revision: 1,
            config_revision: 1,
        },
        now: 1000,
        eligible: true,
    }
}
fn connected(direct: bool) -> (Index, Live) {
    let mut d = Index::new();
    let mut l = live();
    let id = d.begin(&l, false).unwrap();
    d.callback(&l, id, true).unwrap();
    d.stage(&l, id, A, direct, true).unwrap();
    d.confirm(&l, id).unwrap();
    l.ctx.config_revision = d.rev;
    (d, l)
}

#[test]
fn m01_eligibility_before_launch() {
    let mut d = Index::new();
    let mut l = live();
    l.eligible = false;
    assert_eq!(d.begin(&l, false), Err(Fault::Denied));
    assert!(d.flow.is_none());
}
#[test]
fn m03_single_exchange_and_cancel_during_exchange() {
    let mut d = Index::new();
    let l = live();
    let f = d.begin(&l, false).unwrap();
    assert_eq!(d.begin(&l, false), Err(Fault::Busy));
    assert!(d.callback(&l, f, false).is_err());
    assert_eq!(d.exchanges, 0);
    d.callback(&l, f, true).unwrap();
    assert!(d.callback(&l, f, true).is_err());
    d.cancel(&l.ctx, f);
    let next = d.begin(&l, false).unwrap();
    d.cancel(&l.ctx, f);
    assert!(d.stage(&l, f, A, true, true).is_err());
    assert_eq!(d.exchanges, 1);
    assert_eq!(d.flow.unwrap().id, next);
}
#[test]
fn m04_reauthorization_cannot_switch_subject_or_registration() {
    for other in [Account { subject: 2, ..A }, Account { issued: 11, ..A }] {
        let (mut d, l) = connected(true);
        let f = d.begin(&l, true).unwrap();
        d.callback(&l, f, true).unwrap();
        assert_eq!(d.stage(&l, f, other, true, true), Err(Fault::Identity));
        assert_eq!(d.status(), Auth::Authorized);
        assert_eq!(d.rev, 2);
    }
}
#[test]
fn m04_confirmation_cannot_cross_a_boundary() {
    let changes: &[fn(&mut Live)] = &[
        |l| l.ctx.owner_id.push('x'),
        |l| l.ctx.instance_epoch += 1,
        |l| l.ctx.session_epoch += 1,
        |l| l.ctx.config_revision += 1,
        |l| l.ctx.policy_revision += 1,
        |l| l.ctx.connection.push('x'),
        |l| l.ctx.document_epoch += 1,
        |l| l.ctx.window.push('x'),
        |l| l.eligible = false,
        |l| l.now += 120_000,
        |l| l.now -= 1,
    ];
    for change in changes {
        let (mut d, mut l) = connected(true);
        let f = d.begin(&l, false).unwrap();
        d.callback(&l, f, true).unwrap();
        d.stage(&l, f, A, true, true).unwrap();
        change(&mut l);
        assert!(d.confirm(&l, f).is_err());
        d.recover();
        assert!(d.confirm(&l, f).is_err());
        assert_eq!(d.rev, 2);
    }
}
#[test]
fn m05_identity_is_not_a_catalog_permit() {
    let (mut d, l) = connected(false);
    assert_eq!(d.status(), Auth::IdentityOnly);
    assert_eq!(d.catalog(&l), Err(Fault::NeedsConsent));
    assert_eq!(d.refresh(&l), Err(Fault::NeedsConsent));
    assert!(d.selected.is_none());
}
#[test]
fn m06_catalog_and_selection_are_separate_and_versioned() {
    let (mut d, l) = connected(true);
    let q = d.catalog(&l).unwrap();
    assert!(d.select(&l, q, "m").is_err());
    d.received(&l, q, vec!["m".into()]).unwrap();
    assert!(d.received(&l, q, vec!["x".into()]).is_err());
    assert!(d.select(&l, q, "x").is_err());
    assert!(d.selected.is_none());
    d.select(&l, q, "m").unwrap();
    assert_eq!(d.rev, 3);
    assert!(d.select(&l, q, "m").is_err());
    assert_eq!(d.selected.as_deref(), Some("m"));
}
#[test]
fn m11_serial_refresh_retires_catalog_and_keeps_limits() {
    let (mut d, mut l) = connected(true);
    d.limits.insert(A.issued, Quota::LimitReached);
    let q = d.catalog(&l).unwrap();
    let attempt = d.refresh(&l).unwrap();
    assert_eq!(d.refresh(&l), Err(Fault::Busy));
    assert!(d.received(&l, q, vec!["a".into()]).is_err());
    d.rotated(&l, attempt, true).unwrap();
    assert_eq!(d.rev, 2);
    assert_eq!(d.active.unwrap().generation, 2);
    let lost = d.refresh(&l).unwrap();
    d.recover();
    assert_eq!(d.status(), Auth::ReauthRequired);
    assert!(d.rotated(&l, lost, true).is_err());
    assert_eq!(d.limits[&A.issued], Quota::LimitReached);
    l.ctx.config_revision = d.rev;
    assert_eq!(d.catalog(&l), Err(Fault::NeedsReauth));
}
#[test]
fn m11_scope_loss_clears_selection() {
    let (mut d, mut l) = connected(true);
    let q = d.catalog(&l).unwrap();
    d.received(&l, q, vec!["a".into()]).unwrap();
    d.select(&l, q, "a").unwrap();
    l.ctx.config_revision = d.rev;
    let attempt = d.refresh(&l).unwrap();
    d.rotated(&l, attempt, false).unwrap();
    assert_eq!(d.status(), Auth::IdentityOnly);
    assert!(d.selected.is_none());
    assert_eq!(d.rev, 4);
}
#[test]
fn m12_disable_beats_late_refresh() {
    let (mut d, mut l) = connected(true);
    let attempt = d.refresh(&l).unwrap();
    l.eligible = false;
    d.disconnect(&l).unwrap();
    assert_eq!(d.rotated(&l, attempt, true), Err(Fault::Stale));
    assert_eq!(d.status(), Auth::Disconnected);
    assert!(d.disconnect(&l).is_err());
}
#[test]
fn m15_readback_fails_without_replacing_old_binding() {
    let (mut d, l) = connected(false);
    let f = d.begin(&l, false).unwrap();
    d.callback(&l, f, true).unwrap();
    assert_eq!(d.stage(&l, f, A, true, false), Err(Fault::Vault));
    assert_eq!(d.status(), Auth::IdentityOnly);
    assert_eq!(d.rev, 2);
}

#[test]
fn m03_timeout_releases_the_next_attempt() {
    let (mut d, mut l) = connected(true);
    let f = d.begin(&l, true).unwrap();
    l.now += 300_000;
    assert_eq!(d.callback(&l, f, true), Err(Fault::Expired));
    assert_eq!(d.status(), Auth::Authorized);
    let p = d.catalog(&l).unwrap();
    l.now += 120_000;
    assert!(d.received(&l, p, vec!["m".into()]).is_err());
    assert!(d.catalog(&l).is_ok());
    assert_eq!(d.exchanges, 1);
}
#[test]
fn m04_only_confirmed_connect_replaces_the_registration() {
    let (mut d, l) = connected(true);
    let other = Account {
        subject: 2,
        issued: 11,
    };
    for cancel in [true, false] {
        let f = d.begin(&l, false).unwrap();
        d.callback(&l, f, true).unwrap();
        d.stage(&l, f, other, true, true).unwrap();
        assert!(d.active.unwrap().account == A);
        assert_eq!(d.catalog(&l), Err(Fault::Busy));
        if cancel {
            d.cancel(&l.ctx, f);
            assert_eq!(d.confirm(&l, f), Err(Fault::Stale));
            assert_eq!(d.rev, 2);
        } else {
            d.confirm(&l, f).unwrap();
            assert_eq!(d.rev, 3);
            assert!(d.active.unwrap().account == other);
            assert!(d.selected.is_none());
            assert_eq!(d.catalog(&l), Err(Fault::Stale));
        }
    }
}
#[test]
fn m12_disconnect_checks_ownership_even_if_the_plan_is_disabled() {
    let (mut d, mut l) = connected(true);
    let mut other = l.clone();
    other.eligible = false;
    other.ctx.owner_id.push('x');
    assert_eq!(d.disconnect(&other), Err(Fault::Stale));
    assert_eq!(d.status(), Auth::Authorized);
    l.eligible = false;
    d.disconnect(&l).unwrap();
    l.ctx.config_revision = d.rev;
    d.disconnect(&l).unwrap();
    assert_eq!(d.rev, 3);
}
#[test]
fn m12_disconnect_during_first_flow_cannot_be_undone_by_confirmation() {
    let mut d = Index::new();
    let l = live();
    let f = d.begin(&l, false).unwrap();
    d.callback(&l, f, true).unwrap();
    d.stage(&l, f, A, true, true).unwrap();
    d.disconnect(&l).unwrap();
    assert_eq!(d.confirm(&l, f), Err(Fault::Stale));
    assert_eq!(d.rev, 2);
    assert_eq!(d.status(), Auth::Disconnected);
}

#[test]
fn m11_preflight_and_uncertain_handoff_have_different_recovery() {
    for reason in [
        RefreshFailure::NotSent,
        RefreshFailure::Terminal,
        RefreshFailure::Indeterminate,
    ] {
        let (mut d, l) = connected(true);
        let id = d.refresh(&l).unwrap();
        assert_eq!(d.refresh_failed(id + 1, reason), Err(Fault::Stale));
        d.refresh_failed(id, reason).unwrap();
        assert_eq!(d.rotated(&l, id, true), Err(Fault::Stale));
        if reason == RefreshFailure::NotSent {
            assert_eq!(d.rev, 2);
            assert!(d.refresh(&l).is_ok());
        } else {
            assert_eq!(d.rev, 3);
            assert_eq!(d.status(), Auth::ReauthRequired);
            assert_eq!(d.refresh(&l), Err(Fault::Stale));
        }
    }
}
