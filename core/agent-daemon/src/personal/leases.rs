//! The resident executor owns the profile lock; a document lease only owns
//! the right to exchange challenges. Reopening a view never replays work.
use super::*;
use crate::desktop::Tasks;

struct Document {
    id: String,
    authority: ExecutionAuthority,
    inbox: mpsc::SyncSender<Vec<u8>>,
}
impl Drop for Document {
    fn drop(&mut self) {
        // Closing the document races even the very first dispatch, before
        // the main process has received any renewal proof.
        self.authority.close_document();
    }
}
use crate::desktop::Output;
type Start = (String, Arc<AtomicBool>, Inbox, Output, channel::Peer, Tasks);
pub(crate) struct Leases {
    current: Option<Document>,
    queue: Option<mpsc::SyncSender<Start>>,
    worker: Option<thread::JoinHandle<()>>,
    peer: Option<channel::Peer>,
    tasks: Tasks,
}
impl Leases {
    pub(crate) fn new(tasks: Tasks, peer: Option<channel::Peer>) -> Self {
        let mut host = Self {
            current: None,
            queue: None,
            worker: None,
            peer,
            tasks,
        };
        if peer.is_some() {
            let (send, sessions) = mpsc::sync_channel::<Start>(2);
            host.queue = Some(send);
            host.worker = Some(thread::spawn(move || {
                let mut store = None;
                for (id, live, rx, output, peer, tasks) in sessions {
                    if !live.load(Ordering::Acquire) {
                        continue;
                    }
                    if serve(peer, output.clone(), &id, live, rx, &tasks, &mut store).is_err() {
                        let _ = output.reply("personal", &id, json!({"closed":true}));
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
    // A document and everything already queued on it keep the old generation.
    // A confirmed plan can keep its original background grant but cannot borrow
    // foreground eligibility from the next project or document.
    pub(crate) fn rebind_tasks(&mut self, tasks: Tasks) {
        self.current.take();
        self.tasks = tasks;
    }
    pub(crate) fn disconnect(&mut self) {
        self.current.take();
        self.peer = None;
    }
    pub(crate) fn attach(&mut self, peer: channel::Peer) {
        self.disconnect();
        self.peer = Some(peer);
    }
    pub(crate) fn accept(&mut self, id: String, raw: &str, output: &Output) -> Result<()> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Lease {
            lease: String,
        }
        let (Some(queue), Some(peer)) = (&self.queue, self.peer) else {
            return output.reply("personal", &id, json!({"closed":true}));
        };
        if let Ok(Lease { lease }) = serde_json::from_str(raw) {
            match lease.as_str() {
                "open" if self.current.is_none() && self.tasks.background().is_none() => {
                    let (inbox, rx) = mpsc::sync_channel(8);
                    let live = Arc::new(AtomicBool::new(true));
                    let mut tasks = self.tasks.clone();
                    tasks.authority = tasks.authority.document(live.clone());
                    let authority = tasks.authority.clone();
                    if queue
                        .try_send((id.clone(), live, rx, output.clone(), peer, tasks))
                        .is_err()
                    {
                        return output.reply("personal", &id, json!({"closed":true}));
                    }
                    self.current = Some(Document {
                        id,
                        authority,
                        inbox,
                    });
                }
                "close" if self.current.as_ref().is_some_and(|d| d.id == id) => {
                    self.current.take();
                }
                "close" => {}
                _ => return output.reply("personal", &id, json!({"closed":true})),
            }
        } else if let Some(d) = self.current.as_ref().filter(|d| d.id == id) {
            if d.inbox.try_send(raw.as_bytes().to_vec()).is_err() {
                self.current.take();
                return output.reply("personal", &id, json!({"closed":true}));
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
