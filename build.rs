//! Records which commit this build was made from, for the version shown in Settings and by
//! `cedarhub --version`. Without git (a source archive) the build is "unknown".

use std::process::Command;

fn main() {
    let git = |args: &[&str]| Command::new("git").args(args).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let commit = git(&["rev-parse", "--short", "HEAD"]).unwrap_or_else(|| "unknown".to_string());
    // Uncommitted changes are part of what was built, so the build says so.
    let dirty = git(&["status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty());
    let date = git(&["log", "-1", "--format=%cs"]).unwrap_or_default();
    println!("cargo:rustc-env=CEDARHUB_BUILD={commit}{}{}", if dirty { "+" } else { "" }, if date.is_empty() { String::new() } else { format!(" {date}") });
    println!("cargo:rerun-if-changed=.git/HEAD");
    println!("cargo:rerun-if-changed=.git/index");
}
