//! One pull stream per authenticated R2 view. There is no background sender:
//! one opaque cursor acknowledges a coalesced hint and permits the next read.
use super::*;
use agent_storage::local_tasks::store::{checklist::reader::ProjectEvents, events::wait};

pub(super) struct Stream {
    watch: ProjectEvents,
    cursor: String,
    previous: Option<String>,
    seq: u64,
}
impl Stream {
    fn matches(&self, key: &str) -> bool {
        self.cursor == key || self.previous.as_deref() == Some(key)
    }
}

impl Session<'_> {
    fn subscription_scope(&self, space: &str) -> Result<()> {
        self.view.inside(space)?;
        if self.grant.project.as_deref() != Some(space) {
            return Err(DENIED);
        }
        self.actor.check()
    }

    pub(super) fn snapshot(&mut self, space: String) -> Result<Value> {
        self.subscription_scope(&space)?;
        let id = space.clone();
        let (page, watch) = self.read(move |r| r.project_snapshot(&id))?;
        let mut page = self.publish(space, page)?;
        page["subscription"] = if let Some(watch) = watch {
            let cursor = random(16)?;
            let token = json!({"cursor":cursor, "seq":0});
            self.view.stream = Some(Stream {
                cursor,
                watch,
                previous: None,
                seq: 0,
            });
            token
        } else {
            Value::Null
        };
        Ok(page)
    }

    pub(super) fn cancel(&mut self, space: &str, cursor: &str) -> Result<Value> {
        self.subscription_scope(space)?;
        if self.view.stream.as_ref().is_some_and(|s| s.matches(cursor)) {
            self.view.stream = None;
            return Ok(json!({"status":"cancelled"}));
        }
        // A delayed cancellation cannot remove a replacement stream.
        Ok(json!({"status":"reset"}))
    }

    pub(super) fn next(&mut self, space: &str, cursor: String, wait_ms: u64) -> Result<Value> {
        self.subscription_scope(space)?;
        if wait_ms > 1000 {
            return Err(INVALID);
        }
        let Some(stream) = self.view.stream.as_ref().filter(|s| s.matches(&cursor)) else {
            return Ok(json!({"status":"reset"}));
        };
        let replay = stream.previous.as_ref() == Some(&cursor);
        let mut stream = self.view.stream.take().ok_or(DENIED)?;
        let deadline = Instant::now() + Duration::from_millis(wait_ms);
        // Take the process wake stamp before pinning the WAL snapshot. A wake
        // is only a hint. Other projects must not cause an early idle reply.
        let mut stamp = wait(0, Duration::ZERO);
        let status = loop {
            if !self.view.session_until.is_some_and(|t| Instant::now() < t) {
                return Ok(self.reset_stream(space));
            }
            let id = space.to_owned();
            let result = self.read(move |reader| {
                let changed = reader.project_changes(&id, &mut stream.watch, replay)?;
                Ok((stream, changed))
            });
            self.actor.check()?;
            let Ok((current, changed)) = result else {
                return Ok(self.reset_stream(space));
            };
            stream = current;
            if replay {
                break "changed";
            }
            if changed {
                stream.previous = Some(cursor);
                stream.cursor = random(16)?;
                stream.seq += 1;
                break "changed";
            }
            if Instant::now() >= deadline {
                break "idle";
            }
            // No reader, WAL transaction, queue slot or writer is held here.
            // Bound both cancellation latency and wake storms on other projects.
            let start = Instant::now();
            loop {
                if !self.state.open() {
                    return Err(DENIED);
                }
                self.actor.check()?;
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                let next = wait(stamp, left.min(Duration::from_millis(40)));
                if next != stamp {
                    stamp = next;
                    let debounce = Duration::from_millis(40).saturating_sub(start.elapsed());
                    thread::sleep(debounce.min(deadline.saturating_duration_since(Instant::now())));
                    break;
                }
            }
        };
        let reply = json!({"status":status, "seq":stream.seq, "cursor":stream.cursor});
        self.view.stream = Some(stream);
        Ok(reply)
    }
    fn reset_stream(&mut self, space: &str) -> Value {
        // No continuity proof. Discard private references before returning
        // reset, without renewing or releasing any run.
        self.view = View {
            space: space.to_owned(),
            leases: std::mem::take(&mut self.view.leases),
            ..Default::default()
        };
        json!({"status":"reset"})
    }
}
