//! Records which git commit the server was built from, for the About page
//! and the update check. Builds without git (e.g. a Docker context without
//! `.git`) report "unknown"; `MARQUEE_GIT_COMMIT` overrides the commit.

use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (!s.is_empty()).then_some(s)
}

fn main() {
    println!("cargo:rerun-if-env-changed=MARQUEE_GIT_COMMIT");
    if let Some(dir) = git(&["rev-parse", "--absolute-git-dir"]) {
        let dir = std::path::Path::new(&dir);
        // HEAD moves on checkout; refs/heads on commit, pull or merge.
        for p in ["HEAD", "refs/heads", "packed-refs"] {
            if dir.join(p).exists() {
                println!("cargo:rerun-if-changed={}", dir.join(p).display());
            }
        }
    }
    let commit = std::env::var("MARQUEE_GIT_COMMIT")
        .ok()
        .filter(|c| !c.is_empty())
        .or_else(|| git(&["rev-parse", "HEAD"]))
        .unwrap_or_else(|| "unknown".into());
    let (date, subject) = if commit == "unknown" {
        (String::new(), String::new())
    } else {
        git(&["log", "-1", "--format=%cI%x1f%s", &commit])
            .and_then(|l| {
                l.split_once('\u{1f}')
                    .map(|(d, s)| (d.to_string(), s.to_string()))
            })
            .unwrap_or_default()
    };
    println!("cargo:rustc-env=MARQUEE_GIT_COMMIT={commit}");
    println!("cargo:rustc-env=MARQUEE_GIT_DATE={date}");
    println!("cargo:rustc-env=MARQUEE_GIT_SUBJECT={subject}");
}
