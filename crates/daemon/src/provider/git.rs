//! Read-only Git evidence for the bound project (SPEC §6 `git_status` and
//! `git_recent`). The daemon runs a fixed set of Git subcommands itself: no
//! shell, no model-supplied path or argument, an exact environment without
//! user or system config, and overrides for every config-driven helper that
//! these subcommands can start. Repository config is treated as hostile; a
//! repository that defines content filters is reported as unknown because
//! `git status` would run them. The result is bounded, carries no remote URL
//! and drops labels or subjects that match the excerpt secret patterns.
//! Missing Git, a non-repository or any failure is `unknown`, never an error.
use super::guard;
use serde_json::{Value, json};
use std::{
    env,
    ffi::{OsStr, OsString},
    path::Path,
    sync::atomic::AtomicBool,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const MAX_LABELS: usize = 20;
const MAX_COMMITS: usize = 5;
const MAX_LABEL_BYTES: usize = 200;
const MAX_SUBJECT_CHARS: usize = 120;
const STEP_SECS: u64 = 3;
const TOTAL: Duration = Duration::from_secs(8);

/// Global options placed before every subcommand. Command-line config wins
/// over repository config, and is passed on to any Git child process.
const GLOBAL: &[&str] = &[
    "--no-pager",
    "--no-optional-locks",
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "diff.external=",
    "-c",
    "core.pager=cat",
    "-c",
    "log.showSignature=false",
    "-c",
    "color.ui=false",
    "-c",
    "status.submoduleSummary=false",
];

const UNAVAILABLE: &str = "Git evidence unavailable";

pub(super) fn summary(project: &Path) -> Value {
    summary_with(guard::executable("git").as_deref(), project)
}

/// Files the agent watch lists for review, and the bytes of one patch.
const MAX_FILES: usize = 200;
const MAX_PATCH: usize = 256 * 1024;

/// Changed files in `folder` for the agent watch's review (owner only).
/// `unknown` with a reason when Git is missing, the folder is not a
/// repository or its config defines content filters.
pub(crate) fn changes(folder: &Path) -> Value {
    with_git(guard::executable("git").as_deref(), folder, |g| {
        g.changed_files()
    })
}

/// The patch of one file that `changes` lists, for the review.
pub(crate) fn file_patch(folder: &Path, file: &str) -> Value {
    with_git(guard::executable("git").as_deref(), folder, |g| {
        g.patch(file)
    })
}

fn with_git(
    binary: Option<&Path>,
    folder: &Path,
    f: impl FnOnce(&Git) -> Result<Value, &'static str>,
) -> Value {
    let Some(binary) = binary else {
        return unknown("Git is not available");
    };
    // Git reports the real path, so compare against the real path.
    let Ok(folder) = std::fs::canonicalize(folder) else {
        return unknown("folder not found");
    };
    match Git::new(binary, &folder).and_then(|g| f(&g)) {
        Ok(v) => v,
        Err(reason) => unknown(reason),
    }
}

pub(super) fn known(summary: &Value) -> bool {
    summary["state"] == "known"
}

fn unknown(reason: &str) -> Value {
    json!({"state":"unknown","reason":reason})
}

fn summary_with(binary: Option<&Path>, project: &Path) -> Value {
    let Some(binary) = binary else {
        return unknown("Git is not available");
    };
    match Git::new(binary, project).and_then(|git| git.collect()) {
        Ok(v) => v,
        Err(reason) => unknown(reason),
    }
}

struct Git<'a> {
    binary: &'a Path,
    project: &'a Path,
    env: Vec<(&'static str, OsString)>,
    deadline: Instant,
    cancel: AtomicBool,
    _home: tempfile::TempDir,
}

impl<'a> Git<'a> {
    fn new(binary: &'a Path, project: &'a Path) -> Result<Self, &'static str> {
        // An empty private HOME: no user config, attributes or credentials.
        let home = guard::workspace().map_err(|_| UNAVAILABLE)?;
        let mut env: Vec<(&'static str, OsString)> = vec![
            ("PATH", "/usr/bin:/bin".into()),
            ("HOME", home.path().into()),
            ("XDG_CONFIG_HOME", home.path().into()),
            ("LANG", "C".into()),
            ("LC_ALL", "C".into()),
            ("GIT_CONFIG_NOSYSTEM", "1".into()),
            ("GIT_CONFIG_GLOBAL", "/dev/null".into()),
            ("GIT_ATTR_NOSYSTEM", "1".into()),
            ("GIT_TERMINAL_PROMPT", "0".into()),
            ("GIT_OPTIONAL_LOCKS", "0".into()),
            ("GIT_NO_LAZY_FETCH", "1".into()),
            ("GIT_NO_REPLACE_OBJECTS", "1".into()),
            // Deny every transport, so a promisor remote cannot be contacted.
            ("GIT_ALLOW_PROTOCOL", "".into()),
        ];
        // Never discover a repository at or above the owner's home directory
        // (for example a dotfiles repository) for a project inside it.
        if let Some(owner_home) = env::home_dir().filter(|h| h.is_absolute()) {
            env.push(("GIT_CEILING_DIRECTORIES", owner_home.into()));
        }
        Ok(Self {
            binary,
            project,
            env,
            deadline: Instant::now() + TOTAL,
            cancel: AtomicBool::new(false),
            _home: home,
        })
    }

    fn run(&self, sub: &[&str]) -> Result<(bool, Vec<u8>), &'static str> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        let secs = left.as_secs().min(STEP_SECS);
        if secs == 0 {
            return Err(UNAVAILABLE);
        }
        let args: Vec<&str> = GLOBAL.iter().chain(sub).copied().collect();
        let env: Vec<(&str, &OsStr)> = self.env.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
        guard::run_exact(self.binary, &args, &env, self.project, secs, &self.cancel)
            .map_err(|_| UNAVAILABLE)
    }

    /// Check the repository before any other command: the project must be
    /// what Git sees, and config must define no content filters. Returns the
    /// project's prefix inside the repository.
    fn checked(&self) -> Result<String, &'static str> {
        let (ok, out) = self.run(&["rev-parse", "--show-toplevel", "--show-prefix"])?;
        if !ok {
            return Err("not a Git repository");
        }
        let prefix = self.prefix(&out)?;

        let (ok, keys) = self.run(&["config", "--list", "--name-only", "-z"])?;
        if !ok {
            return Err(UNAVAILABLE);
        }
        // `git status` and `git diff` run clean filters on files they re-read,
        // and a filter driver can only be defined by config. Refuse rather
        // than run it.
        if keys
            .split(|b| *b == 0)
            .any(|k| k.to_ascii_lowercase().starts_with(b"filter."))
        {
            return Err("repository config defines content filters");
        }
        Ok(prefix)
    }

    /// Files changed in the project against `HEAD`, staged or not, plus
    /// untracked files, with line counts. Hidden and sensitive names are
    /// counted but not listed.
    fn changed_files(&self) -> Result<Value, &'static str> {
        self.checked()?;
        let (has_head, _) = self.run(&["rev-parse", "--verify", "--quiet", "HEAD"])?;
        let mut files = Vec::new();
        let mut withheld = 0u64;
        let mut total = 0u64;
        let mut push = |path: &[u8], added: Value, removed: Value, untracked: bool| {
            total += 1;
            match path_label(path) {
                Some(label) if files.len() < MAX_FILES => files.push(json!({
                    "path": label, "added": added, "removed": removed, "untracked": untracked,
                })),
                Some(_) => {}
                None => withheld += 1,
            }
        };
        if has_head {
            let (ok, out) = self.run(&[
                "diff",
                "HEAD",
                "--numstat",
                "-z",
                "--no-renames",
                "--no-ext-diff",
                "--no-textconv",
                "--ignore-submodules=all",
                "--relative",
                "--",
                ".",
            ])?;
            if !ok {
                return Err(UNAVAILABLE);
            }
            for record in out.split(|b| *b == 0).filter(|r| !r.is_empty()) {
                let mut it = record.splitn(3, |b| *b == b'\t');
                let (Some(a), Some(r), Some(path)) = (it.next(), it.next(), it.next()) else {
                    continue;
                };
                let n = |x: &[u8]| {
                    std::str::from_utf8(x)
                        .ok()
                        .and_then(|t| t.parse::<u64>().ok())
                        .map_or(Value::Null, |v| json!(v))
                };
                push(path, n(a), n(r), false);
            }
        }
        let (ok, out) = self.run(&[
            "ls-files",
            "--others",
            "--exclude-standard",
            "-z",
            "--",
            ".",
        ])?;
        if !ok {
            return Err(UNAVAILABLE);
        }
        for path in out.split(|b| *b == 0).filter(|p| !p.is_empty()) {
            push(path, Value::Null, Value::Null, true);
        }
        let listed = files.len() as u64;
        Ok(json!({
            "state": "known",
            "files": files,
            "withheld": withheld,
            "not_listed": total - listed - withheld,
        }))
    }

    /// The patch of one listed file: `git diff HEAD` for a tracked file, or
    /// the whole file as added for an untracked one. Bounded.
    fn patch(&self, file: &str) -> Result<Value, &'static str> {
        let listed = self.changed_files()?;
        let Some(entry) = listed["files"]
            .as_array()
            .and_then(|f| f.iter().find(|e| e["path"] == file))
        else {
            return Err("not a changed file");
        };
        let out = if entry["untracked"] == true {
            // Exits 1 when the files differ, which is the point here.
            self.run(&[
                "diff",
                "--no-index",
                "--no-ext-diff",
                "--no-textconv",
                "--",
                "/dev/null",
                file,
            ])?
            .1
        } else {
            let (ok, out) = self.run(&[
                "diff",
                "HEAD",
                "--no-renames",
                "--no-ext-diff",
                "--no-textconv",
                "--relative",
                "--",
                file,
            ])?;
            if !ok {
                return Err(UNAVAILABLE);
            }
            out
        };
        let cut = out.len() > MAX_PATCH;
        let text = String::from_utf8_lossy(&out[..out.len().min(MAX_PATCH)]).into_owned();
        Ok(json!({"state":"known","path":file,"patch":text,"cut":cut}))
    }

    fn collect(&self) -> Result<Value, &'static str> {
        let prefix = self.checked()?;

        let (ok, status) = self.run(&[
            "status",
            "--porcelain=v2",
            "--branch",
            "-z",
            "--untracked-files=normal",
            "--ignore-submodules=all",
            "--no-renames",
            "--",
            ".",
        ])?;
        if !ok {
            return Err(UNAVAILABLE);
        }
        let mut summary = parse_status(&status, &prefix);

        let commits = if summary.unborn {
            Vec::new()
        } else {
            let mut args = vec![
                "log",
                "-n",
                "5",
                "--no-show-signature",
                "--no-decorate",
                "--no-color",
                "--format=%ct %s",
                "-z",
            ];
            // In a subdirectory project, only commits that touched it.
            if !prefix.is_empty() {
                args.extend(["--", "."]);
            }
            let (ok, log) = self.run(&args)?;
            if !ok {
                return Err(UNAVAILABLE);
            }
            parse_log(&log, now())
        };
        let withheld = commits.iter().filter(|c| c.is_none()).count();
        let commits: Vec<_> = commits.into_iter().flatten().collect();
        summary.value["recent_commits"] = json!(commits);
        if withheld > 0 {
            summary.value["commits_withheld"] = json!(withheld);
        }
        Ok(summary.value)
    }

    /// The project's path inside the repository, verified against the path
    /// Git actually used so a swapped directory or `core.worktree` is refused.
    fn prefix(&self, out: &[u8]) -> Result<String, &'static str> {
        let text = std::str::from_utf8(out).map_err(|_| UNAVAILABLE)?;
        let mut lines = text.split('\n');
        let top = lines.next().filter(|t| !t.is_empty()).ok_or(UNAVAILABLE)?;
        let prefix = lines.next().unwrap_or("");
        if !prefix.is_empty() && !prefix.ends_with('/') {
            return Err(UNAVAILABLE);
        }
        let seen = Path::new(top).join(prefix.trim_end_matches('/'));
        let seen = if prefix.is_empty() {
            Path::new(top).to_path_buf()
        } else {
            seen
        };
        if seen.as_os_str() != self.project.as_os_str() {
            return Err("Git repository does not match the project");
        }
        Ok(prefix.to_owned())
    }
}

struct Status {
    value: Value,
    unborn: bool,
}

fn parse_status(out: &[u8], prefix: &str) -> Status {
    let mut branch = Value::Null;
    let (mut ahead, mut behind) = (Value::Null, Value::Null);
    let mut unborn = false;
    let (mut staged, mut unstaged, mut untracked, mut conflicted) = (0u64, 0u64, 0u64, 0u64);
    let mut labels = Vec::new();
    let mut entries = 0u64;
    let mut fields = out.split(|b| *b == 0);
    while let Some(field) = fields.next() {
        if let Some(header) = field.strip_prefix(b"# ") {
            let Ok(header) = std::str::from_utf8(header) else {
                continue;
            };
            if let Some(head) = header.strip_prefix("branch.head ") {
                branch = json!(branch_label(head));
            } else if header == "branch.oid (initial)" {
                unborn = true;
            } else if let Some(ab) = header.strip_prefix("branch.ab ") {
                let mut it = ab.split(' ');
                ahead = it
                    .next()
                    .and_then(|a| a.strip_prefix('+')?.parse::<u64>().ok())
                    .map_or(Value::Null, |n| json!(n));
                behind = it
                    .next()
                    .and_then(|b| b.strip_prefix('-')?.parse::<u64>().ok())
                    .map_or(Value::Null, |n| json!(n));
            }
            continue;
        }
        let (kind, parts) = match field.first() {
            Some(b'1') => ("1", 9),
            Some(b'2') => ("2", 10),
            Some(b'u') => ("u", 11),
            Some(b'?') => ("?", 2),
            _ => continue,
        };
        if kind == "2" {
            // A rename record is followed by its original path as a field.
            fields.next();
        }
        let mut it = field.splitn(parts, |b| *b == b' ');
        it.next();
        let xy = if kind == "?" {
            &b"??"[..]
        } else {
            it.next().unwrap_or(b"..")
        };
        let Some(path) = it.last() else {
            continue;
        };
        // Pathspec `.` already limits Git to the project; check again here so
        // nothing outside the project is counted or labelled.
        let Some(rel) = path
            .strip_prefix(prefix.as_bytes())
            .filter(|r| !r.is_empty())
        else {
            continue;
        };
        entries += 1;
        let change = match kind {
            "?" => {
                untracked += 1;
                "untracked"
            }
            "u" => {
                conflicted += 1;
                "conflicted"
            }
            _ => {
                let (x, y) = (
                    xy.first().copied().unwrap_or(b'.'),
                    xy.get(1).copied().unwrap_or(b'.'),
                );
                staged += u64::from(x != b'.');
                unstaged += u64::from(y != b'.');
                match (x != b'.', y != b'.') {
                    (true, true) => "staged and unstaged",
                    (true, false) => "staged",
                    _ => "unstaged",
                }
            }
        };
        if labels.len() < MAX_LABELS
            && let Some(label) = path_label(rel)
        {
            labels.push(json!({"path":label,"change":change}));
        }
    }
    let listed = labels.len() as u64;
    Status {
        value: json!({
            "state": "known",
            "branch": branch,
            "ahead": ahead,
            "behind": behind,
            "staged": staged,
            "unstaged": unstaged,
            "untracked": untracked,
            "conflicted": conflicted,
            "changed_paths": labels,
            "paths_not_listed": entries - listed,
        }),
        unborn,
    }
}

fn branch_label(head: &str) -> String {
    if head == "(detached)" {
        return "detached HEAD".into();
    }
    let ok = !head.is_empty()
        && head.len() <= 100
        && head
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._/-+".contains(&b))
        && !guard::suspicious(head);
    if ok { head.into() } else { "withheld".into() }
}

/// A project-relative label, or nothing for hidden, secret-looking or odd names.
fn path_label(rel: &[u8]) -> Option<String> {
    let rel = std::str::from_utf8(rel).ok()?;
    if rel.len() > MAX_LABEL_BYTES
        || rel.starts_with('/')
        || rel.chars().any(char::is_control)
        || guard::suspicious(rel)
    {
        return None;
    }
    for part in rel.split('/').filter(|p| !p.is_empty()) {
        if part.starts_with('.') || guard::sensitive_name(&part.to_ascii_lowercase()) {
            return None;
        }
    }
    Some(rel.to_owned())
}

/// Commits newest first; `None` marks a subject withheld by the secret filter.
fn parse_log(out: &[u8], now: u64) -> Vec<Option<Value>> {
    out.split(|b| *b == 0)
        .filter(|r| !r.is_empty())
        .take(MAX_COMMITS)
        .map(|record| {
            let record = std::str::from_utf8(record).ok()?;
            let (ts, subject) = record.trim_start_matches('\n').split_once(' ')?;
            let ts: u64 = ts.parse().ok()?;
            let subject = subject.trim();
            if subject.is_empty()
                || subject.chars().any(char::is_control)
                || subject
                    .chars()
                    .any(|c| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
                || guard::suspicious(subject)
            {
                return None;
            }
            let subject: String = if subject.chars().count() > MAX_SUBJECT_CHARS {
                let mut cut: String = subject.chars().take(MAX_SUBJECT_CHARS - 1).collect();
                cut.push('…');
                cut
            } else {
                subject.to_owned()
            };
            Some(json!({"subject":subject,"age":age(now, ts)}))
        })
        .collect()
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn age(now: u64, then: u64) -> String {
    let Some(s) = now.checked_sub(then) else {
        return "in the future".into();
    };
    let (n, unit) = match s {
        0..60 => return "just now".into(),
        60..3600 => (s / 60, "minute"),
        3600..86400 => (s / 3600, "hour"),
        86400..5_184_000 => (s / 86400, "day"),
        5_184_000..63_072_000 => (s / 2_592_000, "month"),
        _ => (s / 31_536_000, "year"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf, process::Command};

    fn git_bin() -> Option<PathBuf> {
        let bin = guard::executable("git");
        if bin.is_none() {
            eprintln!("git is not installed; skipping Git evidence fixture test");
        }
        bin
    }

    fn tempdir() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir_in(fs::canonicalize("/tmp").unwrap()).unwrap();
        let path = fs::canonicalize(dir.path()).unwrap();
        (dir, path)
    }

    /// Fixture Git: never reads the developer's own configuration.
    fn g(bin: &Path, dir: &Path, args: &[&str], date: Option<u64>) {
        let mut cmd = Command::new(bin);
        cmd.args(args)
            .current_dir(dir)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", dir)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_AUTHOR_NAME", "Fixture")
            .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
            .env("GIT_COMMITTER_NAME", "Fixture")
            .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid");
        if let Some(ts) = date {
            let d = format!("@{ts} +0000");
            cmd.env("GIT_AUTHOR_DATE", &d).env("GIT_COMMITTER_DATE", &d);
        }
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn init(bin: &Path, dir: &Path) {
        g(bin, dir, &["init", "-q"], None);
        g(bin, dir, &["symbolic-ref", "HEAD", "refs/heads/main"], None);
    }

    fn commit(bin: &Path, dir: &Path, msg: &str, ts: u64) {
        g(bin, dir, &["add", "-A", "."], None);
        g(
            bin,
            dir,
            &["commit", "-q", "--allow-empty", "-m", msg],
            Some(ts),
        );
    }

    #[test]
    fn watch_review_lists_changes_and_patches_only_listed_files() {
        let Some(bin) = git_bin() else { return };
        let (_t, repo) = tempdir();
        init(&bin, &repo);
        fs::write(repo.join("a.rs"), "one\n").unwrap();
        commit(&bin, &repo, "first", 1_700_000_000);
        fs::write(repo.join("a.rs"), "one\ntwo\n").unwrap();
        fs::write(repo.join("b.rs"), "new\n").unwrap();
        fs::write(repo.join(".env"), "TOKEN=x\n").unwrap();
        fs::write(repo.join("outside.txt"), "kept\n").unwrap();
        let v = with_git(Some(&bin), &repo, |g| g.changed_files());
        assert_eq!(v["state"], "known", "{v}");
        let files = v["files"].as_array().unwrap();
        let a = files.iter().find(|f| f["path"] == "a.rs").unwrap();
        assert_eq!(
            (a["added"].clone(), a["removed"].clone()),
            (json!(1), json!(0))
        );
        assert!(
            files
                .iter()
                .any(|f| f["path"] == "b.rs" && f["untracked"] == true)
        );
        // A hidden file is counted, never named or shown.
        assert!(files.iter().all(|f| f["path"] != ".env"));
        assert_eq!(v["withheld"], 1);

        let p = with_git(Some(&bin), &repo, |g| g.patch("a.rs"));
        assert!(p["patch"].as_str().unwrap().contains("+two"), "{p}");
        let p = with_git(Some(&bin), &repo, |g| g.patch("b.rs"));
        assert!(p["patch"].as_str().unwrap().contains("+new"), "{p}");
        for refused in [".env", "../etc/passwd", "/etc/passwd", "missing.rs"] {
            let p = with_git(Some(&bin), &repo, |g| g.patch(refused));
            assert_eq!(p["state"], "unknown", "{refused}: {p}");
        }
        // A subfolder lists only its own changes, relative to it.
        fs::create_dir(repo.join("sub")).unwrap();
        fs::write(repo.join("sub/c.rs"), "c\n").unwrap();
        let v = with_git(Some(&bin), &repo.join("sub"), |g| g.changed_files());
        assert_eq!(
            v["files"],
            json!([{"path":"c.rs","added":null,"removed":null,"untracked":true}])
        );
        // Content filters in repository config are refused before any diff.
        g(&bin, &repo, &["config", "filter.x.clean", "false"], None);
        let v = with_git(Some(&bin), &repo, |g| g.changed_files());
        assert_eq!(v["state"], "unknown");
        assert_eq!(
            with_git(Some(&bin), Path::new("/nonexistent/x"), |g| g
                .changed_files())["state"],
            "unknown"
        );
    }

    fn subjects(v: &Value) -> Vec<&str> {
        v["recent_commits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["subject"].as_str().unwrap())
            .collect()
    }

    fn paths(v: &Value) -> Vec<&str> {
        v["changed_paths"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["path"].as_str().unwrap())
            .collect()
    }

    #[test]
    fn synthetic_repository_summary() {
        let Some(bin) = git_bin() else { return };
        let (_t, repo) = tempdir();
        init(&bin, &repo);
        let now = now();
        fs::write(repo.join("a.rs"), "fn a() {}\n").unwrap();
        commit(&bin, &repo, "first commit", now - 7200);
        g(&bin, &repo, &["branch", "base"], None);
        fs::write(repo.join("b.rs"), "fn b() {}\n").unwrap();
        commit(&bin, &repo, "second commit", now - 120);
        // A local upstream gives ahead/behind; the credential-bearing remote
        // URL must never appear in the summary.
        g(&bin, &repo, &["config", "branch.main.remote", "."], None);
        g(
            &bin,
            &repo,
            &["config", "branch.main.merge", "refs/heads/base"],
            None,
        );
        g(
            &bin,
            &repo,
            &[
                "remote",
                "add",
                "origin",
                "https://user:hunter2@example.com/x.git",
            ],
            None,
        );
        fs::write(repo.join("staged.rs"), "1\n").unwrap();
        g(&bin, &repo, &["add", "staged.rs"], None);
        fs::write(repo.join("a.rs"), "fn a() { 1 }\n").unwrap();
        fs::write(repo.join("new.txt"), "n\n").unwrap();
        fs::write(repo.join(".env"), "X=1\n").unwrap();
        fs::write(repo.join("secret_keys.rs"), "s\n").unwrap();

        let v = summary_with(Some(&bin), &repo);
        assert_eq!(v["state"], "known", "{v}");
        assert_eq!(v["branch"], "main");
        assert_eq!(
            (v["ahead"].clone(), v["behind"].clone()),
            (json!(1), json!(0))
        );
        assert_eq!(
            (v["staged"].clone(), v["unstaged"].clone()),
            (json!(1), json!(1))
        );
        assert_eq!(v["untracked"], 3);
        assert_eq!(paths(&v), ["a.rs", "staged.rs", "new.txt"]);
        assert_eq!(v["changed_paths"][0]["change"], "unstaged");
        assert_eq!(v["changed_paths"][1]["change"], "staged");
        assert_eq!(v["changed_paths"][2]["change"], "untracked");
        assert_eq!(v["paths_not_listed"], 2);
        assert_eq!(subjects(&v), ["second commit", "first commit"]);
        assert_eq!(v["recent_commits"][0]["age"], "2 minutes ago");
        assert_eq!(v["recent_commits"][1]["age"], "2 hours ago");
        let text = v.to_string();
        for leak in [
            "example.com",
            "hunter2",
            "://",
            repo.to_str().unwrap(),
            "X=1",
        ] {
            assert!(!text.contains(leak), "{leak} leaked: {text}");
        }
        // Read-only: nothing in the repository changed.
        let out = Command::new(&bin)
            .args(["status", "--porcelain"])
            .current_dir(&repo)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&out.stdout).contains("A  staged.rs"));
    }

    #[test]
    fn labels_and_commits_are_bounded() {
        let Some(bin) = git_bin() else { return };
        let (_t, repo) = tempdir();
        init(&bin, &repo);
        for i in 0..7 {
            commit(&bin, &repo, &format!("change {i}"), now() - 60 * (10 - i));
        }
        for i in 0..25 {
            fs::write(repo.join(format!("f{i:02}.rs")), "x\n").unwrap();
        }
        let v = summary_with(Some(&bin), &repo);
        assert_eq!(v["untracked"], 25);
        assert_eq!(paths(&v).len(), MAX_LABELS);
        assert_eq!(v["paths_not_listed"], 5);
        assert_eq!(
            subjects(&v),
            ["change 6", "change 5", "change 4", "change 3", "change 2"]
        );
    }

    #[test]
    fn project_subdirectory_never_reports_outside_paths() {
        let Some(bin) = git_bin() else { return };
        let (_t, root) = tempdir();
        init(&bin, &root);
        let project = root.join("proj");
        fs::create_dir_all(project.join("src")).unwrap();
        fs::create_dir(root.join("proj2")).unwrap();
        fs::write(root.join("outside.txt"), "o\n").unwrap();
        commit(&bin, &root, "outside only", now() - 600);
        fs::write(project.join("src/in.rs"), "i\n").unwrap();
        commit(&bin, &root, "inside work", now() - 300);
        fs::write(root.join("outside.txt"), "changed\n").unwrap();
        fs::write(root.join("proj2/sibling.rs"), "s\n").unwrap();
        fs::write(project.join("src/in.rs"), "changed\n").unwrap();

        let v = summary_with(Some(&bin), &project);
        assert_eq!(v["state"], "known", "{v}");
        assert_eq!(paths(&v), ["src/in.rs"]);
        assert_eq!(v["untracked"], 0);
        assert_eq!(v["paths_not_listed"], 0);
        assert_eq!(subjects(&v), ["inside work"]);
        let text = v.to_string();
        for leak in ["outside", "proj2", "sibling", "proj/"] {
            assert!(!text.contains(leak), "{leak} leaked: {text}");
        }
    }

    fn marker_cmd(marker: &Path) -> String {
        format!("touch '{}'; false", marker.display())
    }

    #[test]
    fn hostile_repository_config_is_not_executed() {
        let Some(bin) = git_bin() else { return };
        let (_t, repo) = tempdir();
        let (_m, marks) = tempdir();
        init(&bin, &repo);
        fs::write(repo.join("a.rs"), "a\n").unwrap();
        commit(&bin, &repo, "first", now() - 60);
        fs::write(repo.join("a.rs"), "b\n").unwrap();
        let hooks = marks.join("hooks-dir");
        for dir in [hooks.clone(), repo.join(".git/hooks")] {
            fs::create_dir_all(&dir).unwrap();
            for hook in [
                "post-index-change",
                "post-checkout",
                "reference-transaction",
            ] {
                let script = dir.join(hook);
                let mark = marks.join(format!("hook-{hook}"));
                fs::write(&script, format!("#!/bin/sh\n{}\n", marker_cmd(&mark))).unwrap();
                fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
            }
        }
        let gpg = marks.join("gpg.sh");
        fs::write(
            &gpg,
            format!("#!/bin/sh\n{}\n", marker_cmd(&marks.join("gpg"))),
        )
        .unwrap();
        fs::set_permissions(&gpg, fs::Permissions::from_mode(0o700)).unwrap();
        for (key, value) in [
            ("core.fsmonitor", marker_cmd(&marks.join("fsmonitor"))),
            ("core.hooksPath", hooks.display().to_string()),
            ("core.pager", marker_cmd(&marks.join("pager"))),
            ("pager.status", marker_cmd(&marks.join("pager-status"))),
            ("pager.log", marker_cmd(&marks.join("pager-log"))),
            ("diff.external", marker_cmd(&marks.join("external-diff"))),
            ("log.showSignature", "true".into()),
            ("gpg.program", gpg.display().to_string()),
            ("core.sshCommand", marker_cmd(&marks.join("ssh"))),
            (
                "credential.helper",
                format!("!{}", marker_cmd(&marks.join("cred"))),
            ),
        ] {
            g(&bin, &repo, &["config", key, &value], None);
        }

        let v = summary_with(Some(&bin), &repo);
        assert_eq!(v["state"], "known", "{v}");
        assert_eq!(paths(&v), ["a.rs"]);
        assert_eq!(subjects(&v), ["first"]);
        let fired: Vec<_> = fs::read_dir(&marks)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n != "gpg.sh" && n != "hooks-dir")
            .collect();
        assert!(fired.is_empty(), "repository config executed: {fired:?}");

        // The fixture is armed: an unprotected status does run the monitor.
        let _ = Command::new(&bin)
            .args(["status", "--porcelain"])
            .current_dir(&repo)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        assert!(marks.join("fsmonitor").exists());
    }

    #[test]
    fn content_filters_are_refused_before_status() {
        let Some(bin) = git_bin() else { return };
        let (_t, repo) = tempdir();
        let (_m, marks) = tempdir();
        init(&bin, &repo);
        fs::write(repo.join(".gitattributes"), "* filter=evil\n").unwrap();
        fs::write(repo.join("a.rs"), "a\n").unwrap();
        commit(&bin, &repo, "first", now() - 60);
        let mark = marks.join("filter");
        g(
            &bin,
            &repo,
            &[
                "config",
                "filter.evil.clean",
                &format!("touch '{}'; cat", mark.display()),
            ],
            None,
        );
        let v = summary_with(Some(&bin), &repo);
        assert_eq!(
            v,
            json!({"state":"unknown","reason":"repository config defines content filters"})
        );
        assert!(!mark.exists());
    }

    #[test]
    fn secret_commit_subjects_are_dropped() {
        let Some(bin) = git_bin() else { return };
        let (_t, repo) = tempdir();
        init(&bin, &repo);
        commit(&bin, &repo, "ordinary start", now() - 300);
        commit(&bin, &repo, "rotate api_key=abc123", now() - 200);
        commit(&bin, &repo, "see https://example.com/leak", now() - 100);
        commit(&bin, &repo, "ordinary finish", now() - 50);
        let v = summary_with(Some(&bin), &repo);
        assert_eq!(subjects(&v), ["ordinary finish", "ordinary start"]);
        assert_eq!(v["commits_withheld"], 2);
        let text = v.to_string();
        assert!(!text.contains("abc123") && !text.contains("example.com"));
    }

    #[test]
    fn non_repository_and_missing_git_are_unknown() {
        let (_t, dir) = tempdir();
        fs::write(dir.join("main.rs"), "fn main() {}\n").unwrap();
        assert_eq!(
            summary_with(None, &dir),
            json!({"state":"unknown","reason":"Git is not available"})
        );
        let Some(bin) = git_bin() else { return };
        assert_eq!(
            summary_with(Some(&bin), &dir),
            json!({"state":"unknown","reason":"not a Git repository"})
        );
        // Nothing was created in the project.
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    }

    #[test]
    fn repository_without_commits_is_known() {
        let Some(bin) = git_bin() else { return };
        let (_t, repo) = tempdir();
        init(&bin, &repo);
        fs::write(repo.join("lib.rs"), "x\n").unwrap();
        let v = summary_with(Some(&bin), &repo);
        assert_eq!(v["state"], "known", "{v}");
        assert_eq!(v["branch"], "main");
        assert_eq!(v["untracked"], 1);
        assert_eq!(v["recent_commits"], json!([]));
    }

    #[test]
    fn project_prompt_includes_git_summary() {
        let Some(bin) = git_bin() else { return };
        let (_t, repo) = tempdir();
        init(&bin, &repo);
        fs::write(repo.join("notes.md"), "kestrel release notes\n").unwrap();
        commit(&bin, &repo, "add release notes", now() - 30);
        g(
            &bin,
            &repo,
            &["checkout", "-q", "-b", "feature/login"],
            None,
        );
        let prompt = guard::prompt(&repo, "which branch is this on?").unwrap();
        let data: Value = serde_json::from_str(prompt.rsplit_once('\n').unwrap().1).unwrap();
        assert_eq!(data["git"]["branch"], "feature/login");
        assert_eq!(
            data["git"]["recent_commits"][0]["subject"],
            "add release notes"
        );
        assert!(data["excerpts"].to_string().contains("kestrel"));
        assert!(!prompt.contains(repo.to_str().unwrap()));
    }

    #[test]
    fn status_parser_handles_renames_conflicts_and_prefix() {
        let raw = b"# branch.oid abc\0# branch.head (detached)\0\
1 .M N... 100644 100644 100644 a a proj/x.rs\0\
2 R. N... 100644 100644 100644 a a R100 proj/new.rs\0proj/old.rs\0\
u UU N... 100644 100644 100644 100644 a a a proj/c.rs\0\
? proj2/y.rs\0? proj/.secrets/z\0";
        let s = parse_status(raw, "proj/");
        assert!(!s.unborn);
        let v = s.value;
        assert_eq!(v["branch"], "detached HEAD");
        assert_eq!(v["ahead"], Value::Null);
        assert_eq!(paths(&v), ["x.rs", "new.rs", "c.rs"]);
        assert_eq!(
            (v["staged"].clone(), v["unstaged"].clone()),
            (json!(1), json!(1))
        );
        assert_eq!(
            (v["conflicted"].clone(), v["untracked"].clone()),
            (json!(1), json!(1))
        );
        assert_eq!(v["paths_not_listed"], 1);
        assert!(!v.to_string().contains("old.rs"));
    }

    #[test]
    fn branch_and_age_labels() {
        assert_eq!(branch_label("main"), "main");
        assert_eq!(branch_label("fix/secret-rotation"), "withheld");
        assert_eq!(branch_label("bad branch;rm"), "withheld");
        assert_eq!(age(1000, 1000), "just now");
        assert_eq!(age(1000 + 60, 1000), "1 minute ago");
        assert_eq!(age(1000 + 3 * 86400, 1000), "3 days ago");
        assert_eq!(age(1000 + 90 * 86400, 1000), "3 months ago");
        assert_eq!(age(1000, 2000), "in the future");
    }
}
