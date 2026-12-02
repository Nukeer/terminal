//! Locates the pinned libghostty-vt install tree and links it (ADR 0001).
//!
//! Lookup order: `GHOSTTY_VT_DIR` env var, else
//! `<workspace>/third_party/libghostty-vt/<VERSION>/<platform>/` as produced by
//! `scripts/fetch-libghostty.sh`. The build never downloads anything itself.
use std::env;
use std::path::{Path, PathBuf};

const VERSION: &str = "1.0.2";

fn main() {
    println!("cargo:rerun-if-env-changed=GHOSTTY_VT_DIR");
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let workspace = manifest.parent().unwrap().parent().unwrap();

    let root = match env::var_os("GHOSTTY_VT_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => workspace
            .join("third_party/libghostty-vt")
            .join(VERSION)
            .join(platform_dir(&target_os)),
    };
    let lib_dir = find_lib_dir(&root).unwrap_or_else(|| {
        panic!(
            "libghostty-vt {VERSION} not found under {}.\n\
             Run `scripts/fetch-libghostty.sh` (or set GHOSTTY_VT_DIR to an install prefix).",
            root.display()
        )
    });
    println!("cargo:rerun-if-changed={}", lib_dir.display());

    if target_os == "windows" {
        println!("cargo:rustc-link-search=native={}", lib_dir.display());
        // Built from source for the MSVC ABI (scripts/fetch-libghostty.sh). The official
        // prebuilt zip is GNU ABI, whose static lib MSVC's link.exe rejects (LNK1143).
        println!("cargo:rustc-link-lib=static=ghostty-vt-static");
        for sys in [
            "ntdll", "kernel32", "advapi32", "ws2_32", "userenv", "bcrypt",
        ] {
            println!("cargo:rustc-link-lib=dylib={sys}");
        }
    } else {
        // The install tree also holds the shared library, and ld64 (macOS) picks a .dylib over
        // a .a of the same name whatever `static=` says: the crate's own test binary then
        // needed libghostty-vt.1.dylib at run time (first macOS CI run). Link from a directory
        // that holds the static archive alone.
        let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("static-lib");
        std::fs::create_dir_all(&out).unwrap();
        let archive = lib_dir.join("libghostty-vt.a");
        std::fs::copy(&archive, out.join("libghostty-vt.a"))
            .unwrap_or_else(|e| panic!("copy {}: {e}", archive.display()));
        println!("cargo:rustc-link-search=native={}", out.display());
        println!("cargo:rustc-link-lib=static=ghostty-vt");
        if target_os == "macos" {
            println!("cargo:rustc-link-lib=dylib=c++");
        }
    }
}

fn platform_dir(os: &str) -> &'static str {
    match os {
        "windows" => "x86_64-windows-msvc",
        "macos" => "macos",
        "linux" => "linux",
        other => panic!("unsupported target OS for libghostty-vt: {other}"),
    }
}

/// Find the `lib/` directory of the install tree (release zips nest one extra folder).
fn find_lib_dir(root: &Path) -> Option<PathBuf> {
    let direct = root.join("lib");
    if direct.is_dir() {
        return Some(direct);
    }
    std::fs::read_dir(root)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path().join("lib"))
        .find(|p| p.is_dir())
}
