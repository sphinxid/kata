use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=KATA_RELEASE_TAG");
    println!("cargo:rerun-if-env-changed=KATA_GIT_SHA");
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    println!("cargo:rerun-if-changed=../../.git/refs");

    let tag = std::env::var("KATA_RELEASE_TAG")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| git(&["describe", "--tags", "--exact-match"]))
        .unwrap_or_else(|| format!("v{}", env!("CARGO_PKG_VERSION")));

    let sha = std::env::var("KATA_GIT_SHA")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.chars().take(8).collect::<String>())
        .or_else(|| git(&["rev-parse", "--short=8", "HEAD"]))
        .unwrap_or_else(|| "dev".to_string());

    let full = format!("{tag} ({sha})");
    println!("cargo:rustc-env=KATA_RELEASE_TAG={tag}");
    println!("cargo:rustc-env=KATA_GIT_SHA={sha}");
    println!("cargo:rustc-env=KATA_FULL_VERSION={full}");
}

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() { None } else { Some(s) }
}
