//! Local commands and private stdio transport for the desktop workspace.
mod chief;
mod local_tasks;
#[cfg(windows)]
mod personal;
mod workspace;
fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == "--build-info" {
        let manifest: serde_json::Value =
            serde_json::from_str(include_str!("../../../apps/desktop/package.json"))
                .expect("desktop package manifest");
        println!(
            "{}",
            serde_json::json!({
                "version": manifest["version"], "protocol": "task_space_v1", "schema": 4
            })
        );
        return;
    }
    if args.len() == 2 && args[0] == "local-tasks" {
        std::process::exit(i32::from(
            local_tasks::serve(std::path::Path::new(&args[1])).is_err(),
        ));
    }
    #[cfg(windows)]
    if args.len() == 1 {
        if args[0] == "personal-vault-check" {
            std::process::exit(i32::from(!personal::vault::verify_worker()));
        }
        if args[0] == "personal" {
            std::process::exit(i32::from(personal::serve().is_err()));
        }
    }
    let result = if args.len() == 2 && args[0] == "workspace" {
        workspace::serve(std::path::Path::new(&args[1]))
    } else {
        agent_daemon::run(std::env::args().skip(1))
    };
    if let Err(err) = result {
        eprintln!("{err}");
        std::process::exit(1);
    }
}
