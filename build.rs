//! Puts the parts for other machines into the program: releases set WHODO_FAR to a folder with a small build of whodo for
//! every system, packed with gzip and named like `Linux-x86_64.gz`. Without it, whodo can only bring itself to machines
//! of its own kind.

use std::path::PathBuf;
use std::{env, fs};

fn main() {
    println!("cargo::rerun-if-env-changed=WHODO_FAR");
    let mut parts = String::new();
    if let Some(folder) = env::var_os("WHODO_FAR").filter(|v| !v.is_empty()) {
        let folder = PathBuf::from(folder);
        println!("cargo::rerun-if-changed={}", folder.display());
        let mut files: Vec<PathBuf> = fs::read_dir(&folder).expect("WHODO_FAR is a folder").map(|e| e.unwrap().path()).collect();
        files.sort();
        for path in files.iter().filter(|p| p.extension().is_some_and(|e| e == "gz")) {
            let kind = path.file_stem().unwrap().to_string_lossy().replacen('-', " ", 1);
            let path = path.canonicalize().unwrap();
            parts += &format!("({kind:?}, include_bytes!({:?})),", path.display().to_string());
        }
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("far.rs");
    fs::write(out, format!("&[{parts}]")).unwrap();
}
