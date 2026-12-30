//! One subscription registry per transport, never per resident daemon. The
//! reader has no reference to Tasks and sends only invalidations after commit.
use super::*;
use agent_storage::local_tasks::store::{
    center,
    console::{Anchor, Cursor, Filter},
    events::{self, Reader, Watch},
};
use std::{
    collections::HashMap,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const STALE: &str = "ERR_CONSOLE_STALE";
const INVALID: &str = "ERR_INVALID_REQUEST";
const LIMIT: usize = 8;

#[derive(Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
enum Command {
    #[serde(rename = "space.page")]
    Center {
        view: String,
        input: center::Request,
    },
    #[serde(rename = "console.snapshot")]
    Snapshot {
        space: String,
        filter: Filter,
        cursor: Option<Cursor>,
        #[serde(default)]
        watch: bool,
    },
    #[serde(rename = "session.execution")]
    Execution {
        space: String,
        session: String,
        id: String,
        turn: Option<(i64, i64)>,
        records: bool,
        #[serde(default)]
        watch: bool,
    },
    #[serde(rename = "console.detail")]
    Detail {
        space: String,
        filter: Filter,
        cursor: Cursor,
        id: String,
        anchor: Option<String>,
    },
    #[serde(rename = "console.subscribe")]
    Subscribe { anchor: String, after: String },
    #[serde(rename = "console.changes")]
    Changes { anchor: String, after: String },
    #[serde(rename = "console.unsubscribe")]
    Unsubscribe { subscription: String },
}

fn token() -> Result<String> {
    let mut v = [0u8; 16];
    getrandom::getrandom(&mut v).map_err(|_| CLOSED)?;
    v[6] = (v[6] & 15) | 64;
    v[8] = (v[8] & 63) | 128;
    let h = format!("{:032x}", u128::from_be_bytes(v));
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    ))
}

struct Entry {
    anchor: Option<Anchor>,
    watch: Watch,
    subscription: Option<String>,
    valid: Arc<AtomicBool>,
}
impl Drop for Entry {
    fn drop(&mut self) {
        self.valid.store(false, Ordering::Release);
    }
}

struct Subscription {
    id: String,
    watch: Watch,
    valid: Arc<AtomicBool>,
    seq: i64,
    last: Instant,
}
impl Subscription {
    fn send(&mut self, out: &Output, kind: &str, change: Option<events::Change>) -> Result<()> {
        if !self.valid.load(Ordering::Acquire) {
            return Err(STALE);
        }
        let mut body = json!({"v":1,"kind":kind,"stream":self.watch.mark.stream,
            "epoch":self.watch.mark.epoch.to_string()});
        if let Some(c) = change {
            body["seq"] = json!(c.seq.to_string());
            body["class"] = json!(c.class);
            self.seq = c.seq;
        }
        self.last = Instant::now();
        out.reply("events", &self.id, body)
    }
    fn tick(&mut self, reader: &Reader, out: &Output) -> Result<()> {
        if !self.valid.load(Ordering::Acquire) {
            return Err(STALE);
        }
        // poll returns an owned, bounded batch. No transaction survives output.
        let changes = reader.poll(&self.watch, self.seq)?;
        for change in changes {
            self.send(out, "changed", Some(change))?;
        }
        if self.last.elapsed() >= Duration::from_secs(5) {
            self.send(out, "heartbeat", None)?;
        }
        Ok(())
    }
}

struct Pump {
    send: mpsc::SyncSender<Subscription>,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Pump {
    fn start(path: PathBuf, out: Output) -> Result<Self> {
        let (send, rx) = mpsc::sync_channel::<Subscription>(LIMIT);
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let thread = thread::Builder::new()
            .name("console-events".into())
            .spawn(move || {
                let mut stamp = 0;
                let mut active = Vec::<Subscription>::new();
                let mut db = None;
                while !stopping.load(Ordering::Acquire) {
                    active.extend(rx.try_iter());
                    if active.is_empty() {
                        db = None;
                    } else if db.is_none() {
                        db = Reader::open(&path).ok();
                    }
                    active.retain_mut(|sub| {
                        if stopping.load(Ordering::Acquire) || !sub.valid.load(Ordering::Acquire) {
                            return false;
                        }
                        if db.as_ref().is_some_and(|r| sub.tick(r, &out).is_ok()) {
                            return true;
                        }
                        let _ = sub.send(&out, "reset", None);
                        sub.valid.store(false, Ordering::Release);
                        false
                    });
                    if stopping.load(Ordering::Acquire) {
                        break;
                    }
                    stamp = events::wait(
                        stamp,
                        if active.is_empty() {
                            Duration::from_secs(30)
                        } else {
                            Duration::from_millis(250)
                        },
                    );
                }
            })
            .map_err(|_| CLOSED)?;
        Ok(Self {
            send,
            stop,
            thread: Some(thread),
        })
    }
}
impl Drop for Pump {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        events::notify();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[derive(Default)]
pub(super) struct Bridge {
    pages: HashMap<String, Entry>,
    pending: Option<Subscription>,
    pump: Option<Pump>,
}

impl Bridge {
    fn remember(&mut self, mut page: Value, watch: Watch, anchor: Option<Anchor>) -> Result<Value> {
        if self.pages.len() >= LIMIT {
            let idle = self
                .pages
                .iter()
                .find(|(_, e)| e.subscription.is_none())
                .map(|(k, _)| k.clone())
                .ok_or(STALE)?;
            self.pages.remove(&idle);
        }
        let key = token()?;
        page["watch"] = json!({"anchor":key,"stream":watch.mark.stream,"epoch":watch.mark.epoch.to_string(),
            "head":watch.mark.head.to_string(),"deadline":watch.deadline});
        self.pages.insert(
            key,
            Entry {
                anchor,
                watch,
                subscription: None,
                valid: Arc::new(AtomicBool::new(true)),
            },
        );
        Ok(page)
    }
    pub(super) fn request(&mut self, tasks: &Tasks, body: &str, out: &Output) -> Result<Value> {
        let cmd: Command = serde_json::from_str(body).map_err(|_| INVALID)?;
        self.pages
            .retain(|_, p| p.valid.load(Ordering::Acquire) && !p.watch.expired());
        match cmd {
            Command::Center { view, input } => {
                if input.bots() && !tasks.center_bots {
                    return Err("ERR_POLICY_DENIED");
                }
                if view != "center" {
                    return Err(INVALID);
                }
                let (reader, epoch) = {
                    let mut service = tasks.inner.lock().map_err(|_| CLOSED)?;
                    (
                        service.store_mut()?.center_reader()?,
                        service.studio_epoch.clone(),
                    )
                };
                // The reader pins both catalog identities and its absence proof.
                // Do not hold the execution mutex while either WAL is busy.
                let (page, observed) = reader.page(input)?;
                {
                    let mut service = tasks.inner.lock().map_err(|_| CLOSED)?;
                    reader.verify(service.store_mut()?)?;
                    if !epoch.load(Ordering::Acquire) {
                        return Err(STALE);
                    }
                }
                if let Some(mut watch) = observed {
                    watch.guard_center(epoch);
                    return self.remember(page, watch, None);
                }
                Ok(page)
            }
            Command::Snapshot {
                space,
                filter,
                cursor,
                watch,
            } => {
                #[cfg(windows)]
                let _resources = tasks.prepare_console_methods(&space, None)?;
                let service = tasks.inner.lock().map_err(|_| CLOSED)?;
                let db = service.store()?;
                if !watch {
                    return db.console_snapshot(&space, filter, cursor);
                }
                let (page, anchor) = db.console_watch(&space, filter, cursor)?;
                drop(service);
                if let Some(a) = anchor {
                    return self.remember(page, a.watch.clone(), Some(a));
                }
                Ok(page)
            }
            Command::Execution {
                space,
                session,
                id,
                turn,
                records,
                watch,
            } => {
                #[cfg(windows)]
                let _resources = tasks.prepare_dispatch_methods(&space, &id)?;
                let (row, observed) = tasks
                    .inner
                    .lock()
                    .map_err(|_| CLOSED)?
                    .store()?
                    .execution_read(&space, &session, &id, turn, records, watch)?;
                if let Some(w) = observed {
                    return self.remember(row, w, None);
                }
                Ok(row)
            }
            Command::Detail {
                space,
                filter,
                cursor,
                id,
                anchor,
            } => {
                #[cfg(windows)]
                let _resources =
                    tasks.prepare_console_methods(&space, anchor.as_ref().map(|_| id.as_str()))?;
                let service = tasks.inner.lock().map_err(|_| CLOSED)?;
                let db = service.store()?;
                let Some(key) = anchor else {
                    return db.console_detail(&space, filter, cursor, &id);
                };
                let p = self.pages.get(&key).ok_or(STALE)?;
                let a = p.anchor.as_ref().ok_or(STALE)?;
                if !a.matches(&space, &filter, &cursor) {
                    return Err(STALE);
                }
                db.console_key_detail(a, &id)
            }
            Command::Subscribe { anchor, after } => {
                let p = self.pages.get_mut(&anchor).ok_or(STALE)?;
                let w = &p.watch;
                if p.subscription.is_some() || after != w.mark.head.to_string() {
                    return Err(STALE);
                }
                Reader::open(&tasks.path)?.poll(w, w.mark.head)?;
                if self.pump.is_none() {
                    self.pump = Some(Pump::start(tasks.path.clone(), out.clone())?);
                }
                let id = token()?;
                p.subscription = Some(id.clone());
                self.pending = Some(Subscription {
                    id: id.clone(),
                    watch: w.clone(),
                    seq: w.mark.head,
                    valid: p.valid.clone(),
                    last: Instant::now(),
                });
                Ok(
                    json!({"v":1,"subscription":id,"stream":w.mark.stream,"epoch":w.mark.epoch.to_string(),"after":after}),
                )
            }
            Command::Changes { anchor, after } => {
                let p = self.pages.get_mut(&anchor).ok_or(STALE)?;
                let view = p.anchor.as_mut().ok_or(STALE)?;
                let head = view.watch.mark.head;
                if p.subscription.is_none() || after != head.to_string() {
                    return Err(STALE);
                }
                #[cfg(windows)]
                let _resources = tasks.prepare_console_methods(view.space(), None)?;
                tasks
                    .inner
                    .lock()
                    .map_err(|_| CLOSED)?
                    .store()?
                    .console_changes(view, head)
            }
            Command::Unsubscribe { subscription } => {
                if subscription.len() != 36 {
                    return Err(INVALID);
                }
                self.pages
                    .retain(|_, p| p.subscription.as_ref() != Some(&subscription));
                events::notify();
                Ok(json!(true))
            }
        }
    }

    // Called only after the correlated reply (including its LF) has flushed.
    pub(super) fn acknowledged(&mut self, out: &Output) -> Result<()> {
        if let Some(sub) = self.pending.take() {
            let pump = self.pump.as_ref().ok_or(CLOSED)?;
            if let Err(e) = pump.send.try_send(sub) {
                let mut sub = match e {
                    mpsc::TrySendError::Disconnected(s) | mpsc::TrySendError::Full(s) => s,
                };
                sub.send(out, "reset", None)?;
                sub.valid.store(false, Ordering::Release);
            }
            events::notify();
        }
        Ok(())
    }
}
