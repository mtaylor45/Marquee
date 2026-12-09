//! About and self-update: the running version, a check against the git
//! remote, and a request for the host's update service.
//!
//! The server never rebuilds itself. It only writes
//! `<project>/update/request`; a systemd path unit
//! (`deploy/systemd/marquee-update.path`) sees the file and starts
//! `marquee-update.service`, which runs `scripts/update.sh` (pull, rebuild)
//! and then restarts the server and worker. Progress comes back through
//! `<project>/update/status.json` and `update.log`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};

/// The commit this binary was built from (`build.rs`).
pub const COMMIT: &str = env!("MARQUEE_GIT_COMMIT");
pub const COMMIT_DATE: &str = env!("MARQUEE_GIT_DATE");
pub const COMMIT_SUBJECT: &str = env!("MARQUEE_GIT_SUBJECT");
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Unit file whose presence means the update service is installed.
const PATH_UNIT: &str = "/etc/systemd/system/marquee-update.path";
/// A request that sits this long without the service picking it up is stale.
const STALE_REQUEST_SECS: i64 = 60;

pub fn short(c: &str) -> &str {
    c.get(..7).unwrap_or(c)
}

/// The git checkout the server was installed from: `$MARQUEE_SRC`, else the
/// working directory (the systemd unit runs from the checkout).
pub fn source_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("MARQUEE_SRC")
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())?;
    dir.join(".git").exists().then_some(dir)
}

/// Whether the web app may start an update, and if not, why.
pub fn self_update(src: Option<&Path>) -> (bool, Option<String>) {
    if src.is_none() {
        return (false, Some("Marquee isn't running from a git checkout, so it can't update itself here. With Docker, pull or rebuild the images instead.".into()));
    }
    let forced = std::env::var("MARQUEE_SELF_UPDATE").is_ok_and(|v| v == "1");
    if !forced && !Path::new(PATH_UNIT).exists() {
        return (false, Some("The update service isn't installed. Install deploy/systemd/marquee-update.service and marquee-update.path (see the README), or update from a shell with scripts/update.sh.".into()));
    }
    (true, None)
}

pub fn about(project: &Path) -> Value {
    let src = source_dir();
    let (can_update, reason) = self_update(src.as_deref());
    json!({
        "version": VERSION,
        "commit": COMMIT,
        "commit_short": short(COMMIT),
        "commit_date": COMMIT_DATE,
        "commit_subject": COMMIT_SUBJECT,
        "source": src,
        "project": project,
        "self_update": can_update,
        "self_update_reason": reason,
    })
}

async fn git(dir: &Path, args: &[&str], timeout: Duration) -> Result<String, String> {
    let mut cmd = tokio::process::Command::new("git");
    cmd.arg("-C")
        .arg(dir)
        .args(args)
        // Never wait for a password prompt.
        .env("GIT_TERMINAL_PROMPT", "0")
        .kill_on_drop(true);
    let out = tokio::time::timeout(timeout, cmd.output())
        .await
        .map_err(|_| format!("git {} took too long", args[0]))?
        .map_err(|e| format!("couldn't run git: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            format!("git {} failed", args[0])
        } else {
            err
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Ask the remote what's new compared with the running build. `fetch`
/// false skips the network (tests, and re-reading after a fetch).
pub async fn check(src: &Path, running: &str, fetch: bool) -> Result<Value, String> {
    let quick = Duration::from_secs(10);
    let upstream = git(
        src,
        &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"],
        quick,
    )
    .await
    .map_err(|_| "This checkout has no upstream branch to update from.".to_string())?;
    let remote = upstream.split('/').next().unwrap_or("origin").to_string();
    if fetch {
        git(src, &["fetch", "--quiet", &remote], Duration::from_secs(60))
            .await
            .map_err(|e| format!("Couldn't reach {remote}: {e}"))?;
    }
    let head = git(src, &["rev-parse", "HEAD"], quick).await?;
    // A build without a known commit is compared from the checkout.
    let known = running != "unknown"
        && git(
            src,
            &["cat-file", "-e", &format!("{running}^{{commit}}")],
            quick,
        )
        .await
        .is_ok();
    let base = if known {
        running.to_string()
    } else {
        head.clone()
    };
    let latest = git(
        src,
        &["log", "-1", "--format=%H%x1f%cI%x1f%s", "@{u}"],
        quick,
    )
    .await?;
    let latest = commit_json(&latest);
    let behind: u64 = git(
        src,
        &["rev-list", "--count", &format!("{base}..@{{u}}")],
        quick,
    )
    .await?
    .parse()
    .unwrap_or(0);
    let ahead: u64 = git(
        src,
        &["rev-list", "--count", &format!("@{{u}}..{base}")],
        quick,
    )
    .await?
    .parse()
    .unwrap_or(0);
    let log = git(
        src,
        &[
            "log",
            "-n",
            "30",
            "--first-parent",
            "--format=%H%x1f%cI%x1f%s",
            &format!("{base}..@{{u}}"),
        ],
        quick,
    )
    .await?;
    let commits: Vec<Value> = log
        .lines()
        .filter(|l| !l.is_empty())
        .map(commit_json)
        .collect();
    let url = git(src, &["remote", "get-url", &remote], quick)
        .await
        .ok()
        .and_then(|u| web_url(&u));
    Ok(json!({
        "upstream": upstream,
        "repository": url,
        "running": running,
        "running_known": known,
        "checkout": head,
        "latest": latest,
        "behind": behind,
        "ahead": ahead,
        "up_to_date": behind == 0,
        "commits": commits,
        "checked_at": chrono::Utc::now().to_rfc3339(),
    }))
}

fn commit_json(line: &str) -> Value {
    let mut p = line.split('\u{1f}');
    let sha = p.next().unwrap_or("");
    json!({"commit": sha, "short": short(sha), "date": p.next().unwrap_or(""), "subject": p.next().unwrap_or("")})
}

/// `git@github.com:o/r.git` or `https://…/o/r.git` → `https://github.com/o/r`.
/// Credentials in https URLs are dropped.
pub fn web_url(remote: &str) -> Option<String> {
    let r = remote.trim().trim_end_matches(".git");
    if let Some(rest) = r.strip_prefix("git@") {
        let (host, path) = rest.split_once(':')?;
        return Some(format!("https://{host}/{path}"));
    }
    let rest = r
        .strip_prefix("https://")
        .or_else(|| r.strip_prefix("http://"))?;
    let rest = rest.rsplit_once('@').map_or(rest, |(_, h)| h);
    Some(format!("https://{rest}"))
}

pub fn state_dir(project: &Path) -> PathBuf {
    project.join("update")
}

fn read_json(p: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(p).ok()?).ok()
}

/// The update's progress, as the script reports it, read against the
/// running build: a "restarting" update whose target is this build is done.
pub fn status(project: &Path) -> Value {
    let dir = state_dir(project);
    let requested = read_json(&dir.join("request"));
    let mut st = read_json(&dir.join("status.json")).unwrap_or(json!({"state": "idle"}));
    if let Some(req) = &requested {
        let age = req
            .get("requested_at")
            .and_then(|t| t.as_str())
            .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
            .map(|t| (chrono::Utc::now() - t.with_timezone(&chrono::Utc)).num_seconds())
            .unwrap_or(0);
        st = json!({
            "state": if age > STALE_REQUEST_SECS { "stuck" } else { "queued" },
            "message": if age > STALE_REQUEST_SECS {
                "The update service hasn't picked up the request. Check `systemctl status marquee-update.path`."
            } else {
                "Waiting for the update service to start…"
            },
        });
    } else if st.get("state").and_then(|s| s.as_str()) == Some("restarting") {
        let target = st.get("target").and_then(|t| t.as_str()).unwrap_or("");
        if !target.is_empty() && target == COMMIT {
            st["state"] = json!("done");
            st["message"] = json!(format!("Updated to {}.", short(COMMIT)));
        }
    }
    let log = std::fs::read_to_string(dir.join("update.log")).unwrap_or_default();
    let tail: Vec<&str> = log.lines().rev().take(80).collect();
    st["log"] = json!(tail.into_iter().rev().collect::<Vec<_>>().join("\n"));
    st["running"] = json!(COMMIT);
    st
}

pub fn busy(st: &Value) -> bool {
    matches!(
        st.get("state").and_then(|s| s.as_str()),
        Some("queued" | "running" | "restarting")
    )
}

/// Leave the request for the path unit.
/// `force` rebuilds even when the checkout has nothing new to pull.
pub fn request(project: &Path, force: bool) -> std::io::Result<()> {
    let dir = state_dir(project);
    std::fs::create_dir_all(&dir)?;
    // The previous run's log and status no longer apply.
    let _ = std::fs::remove_file(dir.join("status.json"));
    let _ = std::fs::remove_file(dir.join("update.log"));
    let body =
        json!({"requested_at": chrono::Utc::now().to_rfc3339(), "from": COMMIT, "force": force});
    let tmp = dir.join("request.tmp");
    std::fs::write(&tmp, serde_json::to_vec(&body)?)?;
    std::fs::rename(tmp, dir.join("request"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_urls() {
        assert_eq!(
            web_url("git@github.com:mtaylor45/Marquee.git").as_deref(),
            Some("https://github.com/mtaylor45/Marquee")
        );
        assert_eq!(
            web_url("https://github.com/mtaylor45/Marquee.git").as_deref(),
            Some("https://github.com/mtaylor45/Marquee")
        );
        assert_eq!(
            web_url("https://user:tok@github.com/o/r").as_deref(),
            Some("https://github.com/o/r")
        );
        assert_eq!(web_url("/srv/git/marquee"), None);
    }

    #[test]
    fn status_reads_the_request_and_restart() {
        let dir = std::env::temp_dir().join(format!("marquee-upd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(status(&dir)["state"], "idle");
        request(&dir, false).unwrap();
        let st = status(&dir);
        assert_eq!(st["state"], "queued");
        assert!(busy(&st));
        // The service takes the request and later asks for a restart into this build.
        std::fs::remove_file(state_dir(&dir).join("request")).unwrap();
        std::fs::write(
            state_dir(&dir).join("status.json"),
            json!({"state": "restarting", "target": COMMIT}).to_string(),
        )
        .unwrap();
        std::fs::write(state_dir(&dir).join("update.log"), "a\nb\n").unwrap();
        let st = status(&dir);
        if COMMIT != "unknown" {
            assert_eq!(st["state"], "done");
        }
        assert_eq!(st["log"], "a\nb");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn check_counts_new_commits() {
        // A bare "remote" with two commits; the clone is one commit behind.
        let root = std::env::temp_dir().join(format!("marquee-git-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let sh = |cwd: &Path, args: &[&str]| {
            let ok = std::process::Command::new("git")
                .current_dir(cwd)
                .args(args)
                .env("GIT_AUTHOR_NAME", "t")
                .env("GIT_AUTHOR_EMAIL", "t@example.com")
                .env("GIT_COMMITTER_NAME", "t")
                .env("GIT_COMMITTER_EMAIL", "t@example.com")
                .status()
                .unwrap()
                .success();
            assert!(ok, "git {args:?}");
        };
        let up = root.join("up");
        std::fs::create_dir_all(&up).unwrap();
        sh(&up, &["init", "-q", "-b", "main"]);
        sh(&up, &["commit", "-q", "--allow-empty", "-m", "first"]);
        sh(&root, &["clone", "-q", up.to_str().unwrap(), "clone"]);
        sh(
            &up,
            &["commit", "-q", "--allow-empty", "-m", "Add the about page"],
        );
        let clone = root.join("clone");
        let head = std::process::Command::new("git")
            .current_dir(&clone)
            .args(["rev-parse", "HEAD"])
            .output()
            .unwrap();
        let head = String::from_utf8(head.stdout).unwrap().trim().to_string();
        let r = check(&clone, &head, true).await.unwrap();
        assert_eq!(r["behind"], 1);
        assert_eq!(r["up_to_date"], false);
        assert_eq!(r["commits"][0]["subject"], "Add the about page");
        // An unknown build falls back to the checkout.
        let r = check(&clone, "unknown", false).await.unwrap();
        assert_eq!(r["running_known"], false);
        assert_eq!(r["behind"], 1);
        let _ = std::fs::remove_dir_all(&root);
    }
}
