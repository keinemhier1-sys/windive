//! The package goes into the exe: WINDIVE_PAYLOAD names the .tar.gz that
//! build-installer.ps1 made. Without it the setup builds empty and says so,
//! so a plain `cargo build` of the workspace still works.

fn main() {
    println!("cargo:rerun-if-env-changed=WINDIVE_PAYLOAD");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("payload.tgz");
    match std::env::var("WINDIVE_PAYLOAD") {
        Ok(p) if !p.is_empty() => {
            println!("cargo:rerun-if-changed={p}");
            std::fs::copy(&p, &out).expect("WINDIVE_PAYLOAD");
        }
        _ => std::fs::write(&out, b"").unwrap(),
    }
}
