// Records when and from which commit this binary was built (shown in dev builds; releases show only the version).
use std::{path::Path, process::Command, time::{SystemTime, UNIX_EPOCH}};

fn git(args: &[&str]) -> Option<String> {
    let o = Command::new("git").args(args).output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&o.stdout).trim().to_string())
}

fn main() {
    let number = git(&["rev-list", "--count", "HEAD"]).unwrap_or_default();
    let sha = git(&["rev-parse", "--short", "HEAD"]).unwrap_or_default();
    let dirty = git(&["status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty());
    let epoch = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    println!("cargo:rustc-env=BUILD_NUMBER={number}");
    println!("cargo:rustc-env=BUILD_SHA={sha}");
    println!("cargo:rustc-env=BUILD_DIRTY={}", if dirty { "1" } else { "0" });
    println!("cargo:rustc-env=BUILD_EPOCH={epoch}");
    // Run again whenever the code or the commit changes, so the time is the time of the latest build.
    for p in ["build.rs", "src", "migrations", "static/sw.js", "CHANGELOG.md", ".git/HEAD", ".git/index"] {
        if Path::new(p).exists() {
            println!("cargo:rerun-if-changed={p}");
        }
    }
}
