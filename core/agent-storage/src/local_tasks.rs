//! Durable project state. No model provider or daemon dependency.
use agent_proto::{digest, local_tasks::*, sha256};
use serde_json::{json, Value};

pub mod authority;
pub mod store;

#[cfg(test)]
fn test_executors() -> Executors {
    Executors {
        produce: agent_local_tools::execute::produce_planned,
        package: agent_local_tools::execute::package,
        verify_cases: |_, _, _, _, _| Err(agent_proto::Error::Denied),
    }
}
