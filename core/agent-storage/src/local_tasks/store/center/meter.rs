//! Test only. Count all SQL between opening a verified reader and dropping
//! it. No process-wide tracing, SQL text, parameters or row data retained.
use rusqlite::Connection;
use std::cell::{Cell, RefCell};
use std::time::Instant;

#[derive(Debug, Default, Copy, Clone, PartialEq, Eq)]
pub(in crate::local_tasks::store) struct Counts {
    pub statements: usize,
    pub begin: usize,
    pub commit: usize,
}

thread_local! {
    static MONITOR: Cell<bool> = const { Cell::new(false) };
    static COUNTS: Cell<Option<[Counts; 2]>> = const { Cell::new(None) };
    static STAGES: RefCell<Option<(Instant,Vec<(&'static str,u128)>)>> = const { RefCell::new(None) };
}

pub(in crate::local_tasks::store) fn monitor(db: &mut Connection) {
    MONITOR.set(true);
    db.trace(Some(|sql| count(sql, 0)));
}

pub(in crate::local_tasks::store) fn reader(mut db: Connection) -> Connection {
    if MONITOR.get() {
        db.trace(Some(|sql| count(sql, 0)));
    }
    db
}

pub(in crate::local_tasks::store) fn mark(name: &'static str) {
    STAGES.with_borrow_mut(|current| {
        if let Some((at, phases)) = current.as_mut() {
            phases.push((name, at.elapsed().as_micros()));
            *at = Instant::now();
        }
    });
}

pub(in crate::local_tasks::store) fn measure<T>(
    run: impl FnOnce() -> T,
) -> (T, [Counts; 2], Vec<(&'static str, u128)>) {
    COUNTS.set(Some(Default::default()));
    STAGES.set(Some((Instant::now(), vec![])));
    let value = run();
    mark("verify");
    (value, COUNTS.take().unwrap(), STAGES.take().unwrap().1)
}

fn count(sql: &str, index: usize) {
    if let Some(mut pair) = COUNTS.get() {
        let c = &mut pair[index];
        c.statements += 1;
        c.begin += usize::from(sql.starts_with("BEGIN"));
        c.commit += usize::from(sql.starts_with("COMMIT"));
        COUNTS.set(Some(pair));
    }
}

pub(super) fn attach(mut db: Connection, studio: bool) -> Connection {
    if COUNTS.get().is_some() {
        db.trace(Some(if studio {
            |s| count(s, 1)
        } else {
            |s| count(s, 0)
        }));
    }
    db
}
