//! Packs Veyl into Veyl Setup. Set VEYL_PAYLOAD to a folder holding veyl.exe,
//! veyl-host.exe, START-HERE.txt and extension\ (installer\build.ps1 does).
//! Without it, setup is built empty, for checks and tests, and says so when
//! run.

#[path = "src/pack.rs"]
#[allow(dead_code)]
mod pack;

use std::path::{Path, PathBuf};

/// Must be in every payload.
const NEEDED: [&str; 3] = ["veyl.exe", "veyl-host.exe", "extension/manifest.json"];

fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            walk(root, &path, out);
        } else {
            println!("cargo:rerun-if-changed={}", path.display());
            let name = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            out.push((name, std::fs::read(&path).unwrap()));
        }
    }
}

fn main() {
    println!("cargo:rerun-if-env-changed=VEYL_PAYLOAD");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("payload.deflate");
    let mut files = Vec::new();
    if let Some(root) = std::env::var_os("VEYL_PAYLOAD").filter(|p| !p.is_empty()) {
        let root = PathBuf::from(root);
        walk(&root, &root, &mut files);
        for needed in NEEDED {
            assert!(files.iter().any(|(n, _)| n == needed), "VEYL_PAYLOAD has no {needed}");
        }
    }
    let size: usize = files.iter().map(|(_, d)| d.len()).sum();
    let packed = if files.is_empty() { Vec::new() } else { pack::pack(&files).unwrap() };
    std::fs::write(&out, packed).unwrap();
    println!("cargo:rustc-env=VEYL_PAYLOAD_SIZE={size}");

    println!("cargo:rerun-if-changed=../veyl-desktop/assets/veyl.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../veyl-desktop/assets/veyl.ico");
    res.set("ProductName", "Veyl");
    res.set("FileDescription", "Veyl Setup");
    if let Err(e) = res.compile() {
        println!("cargo:warning=built without an icon: {e}");
    }
}
