use std::{env, fs, path::PathBuf};

fn main() {
    const SOURCE: &str = "src/studio/plugins/poster/layout.wat";
    println!("cargo:rerun-if-changed={SOURCE}");
    let module = wat::parse_file(SOURCE).expect("invalid first-party layout module");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo build directory"));
    fs::write(out.join("layout.wasm"), module).expect("write layout module");
}
