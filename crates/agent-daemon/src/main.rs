//! Local commands and private stdio transport for the desktop workspace.
mod chief;
mod workspace;
fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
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
