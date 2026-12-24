//! Bind a task service to the closed set of local executors and its own
//! trusted verification adapter. The storage layer cannot discover a model,
//! open a verifier or substitute a caller-selected tool.
use agent_local_tools::execute;
use agent_proto::local_tasks::{Executors, VerifyCases};

pub fn executors(verify_cases: VerifyCases) -> Executors {
    Executors {
        produce: execute::produce_planned,
        package: execute::package,
        verify_cases,
    }
}
