use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/floatdock.manifest");
    println!("cargo:rerun-if-changed=build.rs");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR missing"));
    let manifest_path = manifest_dir.join("assets").join("floatdock.manifest");

    if !manifest_path.exists() {
        return;
    }

    let manifest_escaped = manifest_path
        .to_string_lossy()
        .replace('\\', "/");

    let rc_path = out_dir.join("floatdock.rc");
    let rc_content = format!("1 24 \"{}\"\n", manifest_escaped);
    if fs::write(&rc_path, rc_content).is_err() {
        return;
    }

    let res_obj = out_dir.join("floatdock_res.o");
    let candidates = ["x86_64-w64-mingw32-windres", "windres"];
    for tool in candidates {
        let status = Command::new(tool)
            .arg(&rc_path)
            .arg("-O")
            .arg("coff")
            .arg("-o")
            .arg(&res_obj)
            .status();

        if let Ok(s) = status {
            if s.success() && res_obj.exists() {
                println!("cargo:rustc-link-arg={}", res_obj.to_string_lossy());
                return;
            }
        }
    }
}
