//! Verified resident peer only. Neither queue can issue an ordinary task or
//! take the writer mutex. A reopened window always gets a new view and sink.
use super::*;
use crate::runtime::Host;
use agent_storage::local_tasks::store::checklist::history::{History, Query};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

#[derive(Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
enum Read {
    #[serde(rename = "conversation.find")]
    Find { query: Query },
}

pub(super) struct Lanes {
    live: Arc<AtomicBool>,
    locale: mpsc::SyncSender<Frame>,
    history: mpsc::SyncSender<Frame>,
    workers: Vec<thread::JoinHandle<()>>,
}

fn worker(
    rx: mpsc::Receiver<Frame>,
    sink: Output,
    live: Arc<AtomicBool>,
    mut read: impl FnMut(&Frame) -> Result<Value> + Send + 'static,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        for frame in rx {
            if !live.load(Ordering::Acquire) {
                break;
            }
            let payload = match read(&frame) {
                Ok(value) => json!({"ok":value}),
                Err(code) => json!({"error":code}),
            };
            if !live.load(Ordering::Acquire) || sink.reply(&frame.lane, &frame.id, payload).is_err()
            {
                break;
            }
        }
    })
}

impl Lanes {
    pub fn start(host: Option<&Host>, sink: Output, opened: Arc<AtomicBool>) -> Self {
        let (locale, rx) = mpsc::sync_channel(4);
        let (history, history_rx) = mpsc::sync_channel(4);
        let live = Arc::new(AtomicBool::new(true));
        let mut workers = vec![];
        if let Some(host) = host {
            let app = host.application();
            if let Ok(settings) = &app {
                let changes = settings.subscribe();
                let active = live.clone();
                let events = sink.clone();
                workers.push(thread::spawn(move||{
                    while active.load(Ordering::Acquire) {
                        match changes.recv_timeout(Duration::from_millis(125)) {
                            Ok(revision) if active.load(Ordering::Acquire)=>{
                                if events.reply("locale","locale",json!({"event":"settings.locale.changed","revision":revision})).is_err(){break}
                            }
                            Err(mpsc::RecvTimeoutError::Timeout)=>continue,
                            _=>break
                        }
                    }
                }));
            }
            let connected = live.clone();
            workers.push(worker(rx, sink.clone(), live.clone(), move |frame| {
                let input: Value =
                    serde_json::from_str(frame.payload.get()).map_err(|_| "invalid_request")?;
                app.as_ref()
                    .map_err(|e| *e)?
                    .handle_live(input, connected.clone())
            }));
            let readers = host.readers();
            let pool = host.read_pool();
            let mut state: Option<(String, History)> = None;
            workers.push(worker(history_rx, sink, live.clone(), move |frame| {
                let actor = frame.caller.as_ref().ok_or(CLOSED)?;
                if !opened.load(Ordering::Acquire) || actor.check().is_err() {
                    return Err("unavailable");
                }
                let Read::Find { query } =
                    serde_json::from_str(frame.payload.get()).map_err(|_| "invalid_request")?;
                let mut view = state
                    .take()
                    .filter(|(id, _)| id == actor.connection_id())
                    .unwrap_or_else(|| (actor.connection_id().to_owned(), History::default()));
                let caller = actor.clone();
                let db = readers.clone();
                let (retained, result) = pool.read(move || {
                    let reader = db.open(&caller)?;
                    let result = view.1.find(&reader, query)?;
                    Ok((view, result))
                })?;
                actor.check()?;
                state = Some(retained);
                Ok(result)
            }));
        }
        Self {
            live,
            locale,
            history,
            workers,
        }
    }
    pub fn queue(&self, frame: Frame, out: &Output) -> Result<()> {
        let tx = if frame.lane == "locale" {
            &self.locale
        } else {
            &self.history
        };
        let (frame, error) = match tx.try_send(frame) {
            Ok(()) => return Ok(()),
            Err(mpsc::TrySendError::Disconnected(f)) => (f, "unavailable"),
            Err(mpsc::TrySendError::Full(f)) => (f, "busy"),
        };
        out.reply(&frame.lane, &frame.id, json!({"error":error}))
    }
    pub fn cancel(&self) {
        self.live.store(false, Ordering::Release)
    }
    pub fn join(self) -> Result<()> {
        drop((self.locale, self.history));
        let mut result = Ok(());
        for w in self.workers {
            if w.join().is_err() {
                result = Err(CLOSED)
            }
        }
        result
    }
}
