//! Only the trusted plan host can pass a consumed native approval. Never put
//! it into the serialized task_space_v1 command or the orchestration menu.
use super::*;
use agent_proto::local_tasks::{hex, Source};
use agent_storage::local_tasks::{authority::Background, store::events};

impl Tasks {
    pub(crate) fn start_loop(&self, op: Value, grant: Background) -> Result<(Value, String)> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Start {
            op: String,
            space: String,
            id: String,
            sources: Vec<Source>,
        }
        let start: Start = serde_json::from_value(op).map_err(|_| CLOSED)?;
        if start.op != "loop.start"
            || !hex(&start.space, 32)
            || !hex(&start.id, 32)
            || start.id != grant.id
        {
            return Err("ERR_SCOPE_INVALID");
        }
        let (progress, run) = self
            .inner
            .lock()
            .map_err(|_| CLOSED)?
            .store_mut()?
            .start_background_loop(
                &start.space,
                &start.id,
                start.sources,
                true,
                self.authority.clone(),
                grant,
            )?;
        events::notify();
        Ok((progress, run.ok_or(CLOSED)?))
    }
}
