use std::env;
use std::path::Path;

fn resource_compiler_candidates(target_env: &str) -> &'static [&'static str] {
    match target_env {
        "msvc" => &["rc.exe"],
        "gnu" => &[
            "windres.exe",
            "windres",
            "x86_64-w64-mingw32-windres.exe",
            "x86_64-w64-mingw32-windres",
        ],
        _ => &[],
    }
}

fn find_resource_compiler(target_env: &str) -> bool {
    let candidates = resource_compiler_candidates(target_env);
    if candidates.is_empty() {
        return false;
    }
    let Some(path_var) = env::var_os("PATH") else {
        return false;
    };
    for dir in env::split_paths(&path_var) {
        for candidate in candidates {
            let full: &Path = &dir.join(candidate);
            if full.is_file() {
                return true;
            }
        }
    }
    false
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../assets/icon.ico");
    println!("cargo:rerun-if-env-changed=PATH");
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_ENV");
    println!("cargo:rerun-if-env-changed=OZ_REQUIRE_RESOURCES");

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if find_resource_compiler(&target_env) {
        let mut res = winres::WindowsResource::new();
        res.set_icon("../assets/icon.ico");
        res.set("FileDescription", "Oz Complex Word Translator");
        res.set("ProductName", "Oz Complex Word Translator");
        res.set("CompanyName", "Mt-bite");
        res.set("FileVersion", "1.0.0");
        res.set("ProductVersion", "1.0.0");
        res.set("LegalCopyright", "MIT");
        res.compile().expect("failed to compile Windows resources");
    } else if env::var("OZ_REQUIRE_RESOURCES").as_deref() == Ok("1") {
        panic!(
            "resource compiler for target_env='{target_env}' not found; required for release builds"
        );
    } else {
        println!(
            "cargo:warning=resource compiler for target_env='{target_env}' not found; skipping icon/VERSIONINFO embed"
        );
    }
}
