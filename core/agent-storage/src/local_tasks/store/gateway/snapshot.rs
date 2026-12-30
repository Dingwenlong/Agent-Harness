//! A synchronous call may visit the same method through several ancestors
//! and a second WAL reader. Never perform discovery from inside a transaction.
use super::*;
use std::{cell::RefCell, collections::HashMap, marker::PhantomData, rc::Rc};

// A missing read capability cannot establish that a previously approved
// directory reference was revoked. Fail the read without retiring its owner.
pub(in crate::local_tasks::store) const NO_SNAPSHOT: &str = "ERR_DIRECTORY_CONTEXT_UNAVAILABLE";

struct Snapshot {
    owner: String,
    space: String,
    pins: (PathBuf, String, String),
    next: i64,
    methods: HashMap<String, (Value, String)>,
}

thread_local! {
    static CURRENT: RefCell<Option<Rc<Snapshot>>> = const { RefCell::new(None) };
    static NEXT: RefCell<Option<Preparation>> = const { RefCell::new(None) };
}

struct Preparation {
    owner: String,
    space: String,
    snapshot: Option<Rc<Snapshot>>,
}

/// One synchronous call, including its nested checks. Each transaction
/// checks the pins, gate, reservation and exact grant again. Publication
/// and binding phase readbacks run independently outside this scope.
pub struct Prepared(PhantomData<Rc<()>>);
impl Drop for Prepared {
    fn drop(&mut self) {
        NEXT.set(None);
    }
}
impl Prepared {
    // Preserve an explicit negative preflight across the service lock too.
    // A newly arriving task must not trigger fallback I/O while it is held.
    pub(in crate::local_tasks::store) fn empty(owner: String, space: String) -> Result<Self> {
        ensure(NEXT.with_borrow(Option::is_none))?;
        NEXT.set(Some(Preparation {
            owner,
            space,
            snapshot: None,
        }));
        Ok(Self(PhantomData))
    }
}
impl Access {
    pub fn prepare(&self, space: &str) -> Result<Prepared> {
        ensure(NEXT.with_borrow(Option::is_none))?;
        let db = events::Reader::open(&self.path)?.into_connection();
        ensure(ctsk10::physical(&db)? == self.file)?;
        bind(&db, self.hooks.as_ref())?;
        Store::bind_recall(&db, self.recall.clone().ok_or(DENIED)?)?;
        let snapshot = collect(&db, &self.owner, space).ok().map(Rc::new);
        NEXT.set(Some(Preparation {
            owner: self.owner.clone(),
            space: space.into(),
            snapshot,
        }));
        Ok(Prepared(PhantomData))
    }
}

// Never transferable across the synchronous call/thread boundary. Restore
// the previous scope even when an inner verification fails or unwinds.
pub(in crate::local_tasks::store) struct Guard(Option<Rc<Snapshot>>);
impl Drop for Guard {
    fn drop(&mut self) {
        CURRENT.set(self.0.take());
    }
}

pub(in crate::local_tasks::store) fn prefetch(
    db: &Connection,
    owner: &str,
    space: &str,
) -> Result<Guard> {
    ensure(db.is_autocommit())?;
    let guard = Guard(CURRENT.replace(None));
    if space.is_empty() || !recalling(db) {
        return Ok(guard);
    }
    // Unavailable resources deny only consumers of that reference. In
    // particular an unrelated broken root cannot block a withdrawal.
    let snapshot = NEXT.with_borrow(|slot| -> Result<_> {
        match slot {
            Some(prepared) => {
                ensure(prepared.owner == owner && prepared.space == space)?;
                Ok(prepared.snapshot.clone())
            }
            None => Ok(collect(db, owner, space).ok().map(Rc::new)),
        }
    })?;
    CURRENT.set(snapshot);
    Ok(guard)
}

fn collect(db: &Connection, owner: &str, space: &str) -> Result<Snapshot> {
    ensure(db.is_autocommit() && recalling(db))?;
    transition::authorize(db, owner, space)?;
    if !db.query_row("SELECT EXISTS(SELECT 1 FROM directory_order WHERE owner_id=? AND space_id=? AND action='enable')",
        [owner,space],|r|r.get::<_,bool>(0)).map_err(db_error)? {
        return Err(STALE);
    }
    let mut g = Gateway::new(db, owner, space)?;
    g.cache_sources = true;
    let next = g.epoch()?;
    ensure(g.pending()?.is_empty())?;
    let dir = g.open(false)?;
    g.observe(&dir, None)?;
    let refs = values(
        db,
        "SELECT ref_json FROM directory_eligible WHERE owner_id=? AND space_id=?",
        [owner, space],
    )?;
    let mut methods = HashMap::new();
    for reference in refs {
        let key = field(&reference, "key")?;
        if let Ok(body) = g.attest(&dir, &reference) {
            methods.insert(key.to_owned(), (reference, body));
        }
    }
    g.verify()?;
    ensure(next == g.epoch()? && g.pending()?.is_empty())?;
    Ok(Snapshot {
        owner: owner.into(),
        space: space.into(),
        pins: (g.path, g.binding, g.identity),
        next,
        methods,
    })
}

pub(super) fn checked(
    db: &Connection,
    owner: &str,
    space: &str,
    reference: &Value,
) -> Result<(String, String)> {
    CURRENT.with_borrow(|current| {
        let snap = current.as_ref().filter(|_| recalling(db)).ok_or(NO_SNAPSHOT)?;
        ensure(snap.owner == owner && snap.space == space && pin(db)? == snap.pins)?;
        transition::authorize(db, owner, space)?;
        let (enabled, generation) = transition::gate(db, owner, space)?;
        ensure(enabled && reference["generation"] == generation)?;
        let key = field(reference,"key")?;
        let (actual, body) = snap.methods.get(key).ok_or(STALE)?;
        ensure(actual == reference && reference["seal"] == digest(&(field(reference,"digest")?,body)))?;
        // A negative reservation advances epoch *before* DIR may change.
        // Check the exact serialized grant and project gate in this snapshot.
        let ok:bool = db.query_row(
            "SELECT (SELECT coalesce(max(epoch),0)+1 FROM directory_order WHERE owner_id=?1 AND space_id=?2)=?3
             AND NOT EXISTS(SELECT 1 FROM directory_pending WHERE owner_id=?1 AND space_id=?2)
             AND EXISTS(SELECT 1 FROM directory_eligible WHERE owner_id=?1 AND space_id=?2 AND grant_key=?4 AND ref_json=?5)",
            params![owner,space,snap.next,key,reference.to_string()],|r|r.get(0)).map_err(db_error)?;
        ensure(ok)?;
        Ok((source::title(body), body.clone()))
    })
}
