//! The checklist reader factory can predate the desktop handshake. Share
//! only its read hooks, not a connection, service mutex or cached grant.
use super::*;
use std::sync::Mutex;

#[derive(Default)]
pub(in crate::local_tasks::store) struct ReaderState {
    pub(in crate::local_tasks::store) hooks: Option<Hooks>,
    pub(in crate::local_tasks::store) recall: Option<Arc<AtomicBool>>,
}

#[derive(Clone)]
pub struct ReaderBindings {
    file: Option<String>,
    state: Arc<Mutex<ReaderState>>,
}

impl Store {
    pub fn reader_bindings(&self) -> ReaderBindings {
        ReaderBindings {
            file: ctsk11::writer(&self.db).ok(),
            state: self.workers.reader_state.clone(),
        }
    }
}

impl ReaderBindings {
    /// Use only on an independently verified connection. All callbacks consult
    /// the current negotiation, including readers opened before it completed.
    pub fn bind(&self, db: &Connection) -> Result<()> {
        let version: i64 = db
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(db_error)?;
        if version != 11 {
            return ensure(self.file.is_none() && (8..=10).contains(&version));
        }
        ensure(self.file.as_ref().ok_or(DENIED)? == &ctsk10::physical(db)?)?;
        let state = self.state.clone();
        db.create_scalar_function(
            "learning_recall",
            0,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DIRECTONLY,
            move |_| {
                Ok(state
                    .lock()
                    .is_ok_and(|s| s.recall.as_ref().is_some_and(|v| v.load(Ordering::Acquire))))
            },
        )
        .map_err(db_error)?;
        let pins = self.clone();
        let packages = self.clone();
        // Clone the active callback before invoking it. Discovery never
        // holds the registry lock and cannot delay revoking the live gate.
        bind(
            db,
            Some(&Hooks {
                pin: Arc::new(move || (pins.active()?.pin)()),
                source: Arc::new(move |q| (packages.active()?.source)(q)),
            }),
        )
    }

    fn active(&self) -> Result<Hooks> {
        let state = self.state.lock().map_err(|_| DENIED)?;
        ensure(
            state
                .recall
                .as_ref()
                .is_some_and(|v| v.load(Ordering::Acquire)),
        )?;
        state.hooks.clone().ok_or(DENIED)
    }
}
