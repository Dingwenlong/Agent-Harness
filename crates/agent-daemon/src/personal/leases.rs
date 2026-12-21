//! The resident executor owns the profile lock; a document lease only owns
//! the right to exchange challenges. Reopening a view never replays work.
use super::*;
use crate::desktop::Tasks;

struct Document {
    id: String,
    live: Arc<AtomicBool>,
    inbox: mpsc::SyncSender<Vec<u8>>,
}
impl Drop for Document {
    fn drop(&mut self) {
        self.live.store(false, Ordering::Release);
    }
}
type Start = (String, Arc<AtomicBool>, Inbox);
pub(crate) struct Leases {
    current: Option<Document>,
    queue: Option<mpsc::SyncSender<Start>>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Leases {
    pub(crate) fn new(tasks: Tasks) -> Self {
        let mut host = Self {
            current: None,
            queue: None,
            worker: None,
        };
        if let Ok(peer) = channel::open() {
            let (send, sessions) = mpsc::sync_channel::<Start>(2);
            host.queue = Some(send);
            host.worker = Some(thread::spawn(move || {
                let mut store = None;
                for (id, live, rx) in sessions {
                    if !live.load(Ordering::Acquire) {
                        continue;
                    }
                    if serve(peer, &id, live, rx, &tasks, &mut store).is_err() {
                        let _ = crate::desktop::reply("personal", &id, json!({"closed":true}));
                    }
                    // Drop the sole writer on ambiguous termination. On the
                    // next open, unfinished claims are settled, never resent.
                    if store
                        .as_ref()
                        .is_some_and(|s| s.sealed || s.unsettled().unwrap_or(true))
                    {
                        store.take();
                    }
                }
            }));
        }
        host
    }
    pub(crate) fn paired(&self) -> bool {
        self.queue.is_some()
    }
    pub(crate) fn accept(&mut self, id: String, raw: &str) -> Result<()> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Lease {
            lease: String,
        }
        let Some(queue) = &self.queue else {
            return crate::desktop::reply("personal", &id, json!({"closed":true}));
        };
        if let Ok(Lease { lease }) = serde_json::from_str(raw) {
            match lease.as_str() {
                "open" if self.current.is_none() => {
                    let (inbox, rx) = mpsc::sync_channel(8);
                    let live = Arc::new(AtomicBool::new(true));
                    if queue.try_send((id.clone(), live.clone(), rx)).is_err() {
                        return crate::desktop::reply("personal", &id, json!({"closed":true}));
                    }
                    self.current = Some(Document { id, live, inbox });
                }
                "close" if self.current.as_ref().is_some_and(|d| d.id == id) => {
                    self.current.take();
                }
                "close" => {}
                _ => return crate::desktop::reply("personal", &id, json!({"closed":true})),
            }
        } else if let Some(d) = self.current.as_ref().filter(|d| d.id == id) {
            if d.inbox.try_send(raw.as_bytes().to_vec()).is_err() {
                self.current.take();
                return crate::desktop::reply("personal", &id, json!({"closed":true}));
            }
        }
        Ok(())
    }
}
impl Drop for Leases {
    fn drop(&mut self) {
        self.current.take();
        self.queue.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
