//! Build script -- capture les infos git (SHA court + date du dernier commit)
//! et les expose en env vars consommables par `env!()` côté code.
//!
//! Fallback `"unknown"` si compilation hors repo git (tarball release).

use std::process::Command;

fn main() {
    // Recompile quand le commit courant change : HEAD couvre le changement de
    // branche, logs/HEAD est mis à jour à chaque commit, merge et rebase. Un
    // répertoire comme .git/refs n'est pas surveillé récursivement, d'où un
    // GIT_SHA parfois obsolète après un commit sur une branche existante.
    println!("cargo:rerun-if-changed=.git/HEAD");
    println!("cargo:rerun-if-changed=.git/logs/HEAD");

    let git_sha = run_git(&["rev-parse", "--short=9", "HEAD"]);
    let build_date = run_git(&["log", "-1", "--format=%cs", "HEAD"]);

    println!("cargo:rustc-env=GIT_SHA={}", git_sha);
    println!("cargo:rustc-env=BUILD_DATE={}", build_date);
}

fn run_git(args: &[&str]) -> String {
    Command::new("git")
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "unknown".to_string())
}
