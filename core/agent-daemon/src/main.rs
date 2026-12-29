//! Local commands and private stdio transport for the desktop workspace.
mod chief;
mod desktop;
mod local_tasks;
#[cfg(windows)]
mod personal;
#[cfg(windows)]
mod runtime;
mod workspace;
fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == "--build-info" {
        println!(
            "{}",
            serde_json::json!({
                "version": env!("CARGO_PKG_VERSION"), "protocol": "task_space_v1", "schema": 8,
                "supported_schemas": [8, 9, 10, 11]
            })
        );
        return;
    }
    if args.len() == 2 && args[0] == "desktop" {
        std::process::exit(i32::from(
            desktop::serve(std::path::Path::new(&args[1])).is_err(),
        ));
    }
    #[cfg(windows)]
    if args.first().is_some_and(|s| s == "runtime") {
        if let Err(code) = runtime::cli(&args[1..]) {
            println!("{}", serde_json::json!({"type":"error","code":code}));
            std::process::exit(1);
        }
        return;
    }
    #[cfg(windows)]
    if (args.len() == 2 || args.len() == 3 && args[2] == "--first-profile")
        && args[0] == "desktop-resident"
    {
        std::process::exit(i32::from(
            desktop::resident(std::path::Path::new(&args[1]), args.len() == 3).is_err(),
        ));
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
