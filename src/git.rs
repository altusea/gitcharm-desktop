//! Git command-line backend for GitCharm Desktop.
//!
//! All repository access goes through the user's real `git` binary so hooks,
//! aliases, credential helpers, signing configuration and local policies keep
//! working exactly as they do in a terminal or an IDE.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use chrono::{DateTime, Utc};

pub type GResult<T> = Result<T, String>;

#[derive(Clone, Debug, Default)]
pub struct FileChange {
    pub path: String,
    pub orig_path: Option<String>,
    pub status: char,
    pub untracked: bool,
}

impl FileChange {
    pub fn display_status(&self) -> char {
        if self.untracked { '?' } else { self.status }
    }
}

#[derive(Clone, Debug, Default)]
pub struct RepoStatus {
    pub branch: String,
    pub head_oid: String,
    pub initial: bool,
    pub detached: bool,
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub staged: Vec<FileChange>,
    pub unstaged: Vec<FileChange>,
    pub conflicts: Vec<FileChange>,
    /// MERGING / REBASING / CHERRY-PICKING / REVERTING / BISECTING
    pub state: Option<String>,
}

impl RepoStatus {
    pub fn head_short(&self) -> String {
        self.head_oid.chars().take(7).collect()
    }

    pub fn branch_label(&self) -> String {
        if self.initial {
            format!("{} (no commits yet)", self.branch)
        } else if self.detached {
            format!("HEAD @ {}", self.head_short())
        } else {
            self.branch.clone()
        }
    }

    pub fn is_clean(&self) -> bool {
        self.staged.is_empty() && self.unstaged.is_empty() && self.conflicts.is_empty()
    }

    pub fn change_count(&self) -> usize {
        let mut n = self.staged.len() + self.unstaged.len() + self.conflicts.len();
        // A file staged and then modified again shows up in two groups; count it once.
        if !self.staged.is_empty() && !self.unstaged.is_empty() {
            let mut duplicate = 0;
            for a in &self.staged {
                if self.unstaged.iter().any(|b| b.path == a.path) {
                    duplicate += 1;
                }
            }
            n -= duplicate;
        }
        n
    }

    pub fn upstream_short(&self) -> Option<String> {
        self.upstream
            .as_ref()
            .map(|u| u.rsplit('/').next().unwrap_or(u).to_string())
    }

    pub fn has_operation(&self) -> bool {
        self.state.is_some()
    }
}

#[derive(Clone, Debug, Default)]
pub struct BranchInfo {
    pub name: String,
    pub oid: String,
    pub upstream: String,
    pub is_head: bool,
    pub is_remote: bool,
    pub gone: bool,
    pub ahead: usize,
    pub behind: usize,
    pub subject: String,
    pub date: String,
}

#[derive(Clone, Debug, Default)]
pub struct LogCommit {
    pub oid: String,
    pub short: String,
    pub parents: Vec<String>,
    pub author: String,
    pub email: String,
    pub date: String,
    /// "HEAD -> main", "origin/main", "tag: v1.0" ...
    pub refs: Vec<String>,
    pub subject: String,
}

impl LogCommit {
    pub fn is_head(&self) -> bool {
        self.refs
            .iter()
            .any(|r| r.starts_with("HEAD ->") || r == "HEAD")
    }

    pub fn local_branch_labels(&self) -> Vec<String> {
        let mut out = Vec::new();
        for r in &self.refs {
            if let Some(rest) = r.strip_prefix("HEAD -> ") {
                out.push(rest.to_string());
            } else if r.starts_with("tag:") || r.contains('/') || r == "HEAD" {
                // remote or tag label
            } else {
                out.push(r.clone());
            }
        }
        out
    }
}

#[derive(Clone, Debug, Default)]
pub struct CommitDetails {
    pub oid: String,
    pub short: String,
    pub author: String,
    pub email: String,
    pub author_date: String,
    pub commit_date: String,
    pub parents: Vec<String>,
    pub subject: String,
    pub body: String,
    pub files: Vec<FileChange>,
}

#[derive(Clone, Debug, Default)]
pub struct StashInfo {
    pub index: usize,
    pub selector: String,
    pub oid: String,
    pub message: String,
    pub date: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReflogEntry {
    /// Position in the current HEAD reflog, e.g. `HEAD@{0}`.
    pub selector: String,
    pub oid: String,
    pub short: String,
    /// Parsed operation name such as `commit`, `rebase`, `reset` or `checkout`.
    pub action: String,
    /// Full reflog message, e.g. `commit: fix parser`.
    pub message: String,
    /// ISO-8601 timestamp of the reflog entry.
    pub date: String,
    pub timestamp: i64,
}

/// What "Undo last operation" will do, derived purely from the reflog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UndoPlan {
    /// Operation being undone: `rebase`, `commit`, `checkout`, ...
    pub operation: String,
    /// Commit HEAD (or the previous ref) should return to.
    pub target_oid: String,
    pub target_short: String,
    pub target_message: String,
    /// For `checkout`, the ref/commit HEAD moved away from. Undoing a branch
    /// switch must switch back instead of resetting the new branch.
    pub previous_ref: Option<String>,
}

impl UndoPlan {
    pub fn is_checkout(&self) -> bool {
        self.previous_ref.is_some()
    }

    pub fn title(&self) -> String {
        format!("Undo last {}", self.operation)
    }
}

#[derive(Clone, Debug, Default)]
pub struct TagInfo {
    pub name: String,
    pub oid: String,
    pub date: String,
}

#[derive(Clone, Debug, Default)]
pub struct RemoteInfo {
    pub name: String,
    pub url: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PullMode {
    Merge,
    Rebase,
    FfOnly,
}

impl PullMode {
    pub fn label(&self) -> &'static str {
        match self {
            PullMode::Merge => "Merge",
            PullMode::Rebase => "Rebase",
            PullMode::FfOnly => "Fast-forward only",
        }
    }
}

// ---------------------------------------------------------------------------
// Low-level command helpers
// ---------------------------------------------------------------------------

fn git_command<S: AsRef<OsStr>>(root: &Path, args: &[S]) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(root)
        .arg("-c")
        .arg("core.quotepath=false")
        .args(args)
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .env("GIT_TERMINAL_PROMPT", "0");
    cmd
}

fn run_git<S: AsRef<OsStr>>(root: &Path, args: &[S]) -> GResult<Output> {
    git_command(root, args)
        .output()
        .map_err(|e| format!("Could not run git: {e}"))
}

fn error_from_output(out: &Output) -> String {
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if !stderr.is_empty() {
        stderr
    } else {
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !stdout.is_empty() {
            stdout
        } else {
            format!(
                "git failed with exit code {}",
                out.status.code().unwrap_or(-1)
            )
        }
    }
}

/// Run git and return stdout exactly (no trimming), failing with stderr.
pub fn git_stdout_exact<S: AsRef<OsStr>>(root: &Path, args: &[S]) -> GResult<String> {
    let out = run_git(root, args)?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(error_from_output(&out))
    }
}

/// Run git and return trimmed stdout (stdout + stderr when stdout is empty).
pub fn git_stdout<S: AsRef<OsStr>>(root: &Path, args: &[S]) -> GResult<String> {
    let out = run_git(root, args)?;
    if out.status.success() {
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if stdout.is_empty() {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Ok(stderr)
        } else {
            Ok(stdout)
        }
    } else {
        Err(error_from_output(&out))
    }
}

fn git_ok<S: AsRef<OsStr>>(root: &Path, args: &[S]) -> GResult<()> {
    git_stdout(root, args).map(|_| ())
}

fn first_line(s: &str) -> String {
    s.lines().next().unwrap_or("").to_string()
}

// ---------------------------------------------------------------------------
// Repository discovery and status
// ---------------------------------------------------------------------------

pub fn discover_repo(path: &Path) -> GResult<PathBuf> {
    if !path.exists() {
        return Err(format!("Path does not exist: {}", path.display()));
    }
    let out = git_stdout(path, &["rev-parse", "--show-toplevel"])
        .map_err(|e| format!("Not a Git repository: {}\n{e}", path.display()))?;
    let root = PathBuf::from(out.trim());
    if root.as_os_str().is_empty() {
        return Err(format!("Not a Git repository: {}", path.display()));
    }
    Ok(root)
}

pub fn repo_name(root: &Path) -> String {
    root.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| root.display().to_string())
}

pub fn git_dir(root: &Path) -> Option<PathBuf> {
    let out = git_stdout(root, &["rev-parse", "--git-dir"]).ok()?;
    let p = PathBuf::from(out.trim());
    if p.is_absolute() {
        Some(p)
    } else {
        Some(root.join(p))
    }
}

fn detect_state(root: &Path) -> Option<String> {
    let dir = git_dir(root)?;
    let checks = [
        ("MERGE_HEAD", "MERGING"),
        ("rebase-merge", "REBASING"),
        ("rebase-apply", "REBASING"),
        ("CHERRY_PICK_HEAD", "CHERRY-PICKING"),
        ("REVERT_HEAD", "REVERTING"),
        ("BISECT_LOG", "BISECTING"),
    ];
    for (file, label) in checks {
        if dir.join(file).exists() {
            return Some(label.to_string());
        }
    }
    None
}

fn parse_branch_ab(value: &str) -> (usize, usize) {
    let mut ahead = 0;
    let mut behind = 0;
    for token in value.split_whitespace() {
        if let Some(n) = token.strip_prefix('+') {
            ahead = n.parse().unwrap_or(0);
        } else if let Some(n) = token.strip_prefix('-') {
            behind = n.parse().unwrap_or(0);
        }
    }
    (ahead, behind)
}

pub fn load_status(root: &Path) -> GResult<RepoStatus> {
    let out = git_stdout_exact(
        root,
        &[
            "status",
            "--porcelain=v2",
            "-z",
            "--branch",
            "--untracked-files=all",
            "--renames",
        ],
    )?;
    let mut st = RepoStatus::default();
    let mut records = out.split('\0');
    while let Some(rec) = records.next() {
        if rec.is_empty() {
            continue;
        }
        if let Some(rest) = rec.strip_prefix("# ") {
            if let Some(v) = rest.strip_prefix("branch.oid ") {
                if v == "(initial)" {
                    st.initial = true;
                    st.head_oid.clear();
                } else {
                    st.head_oid = v.to_string();
                }
            } else if let Some(v) = rest.strip_prefix("branch.head ") {
                if v == "(detached)" {
                    st.detached = true;
                    st.branch = "HEAD".into();
                } else {
                    st.branch = v.to_string();
                }
            } else if let Some(v) = rest.strip_prefix("branch.upstream ") {
                st.upstream = Some(v.to_string());
            } else if let Some(v) = rest.strip_prefix("branch.ab ") {
                let (a, b) = parse_branch_ab(v);
                st.ahead = a;
                st.behind = b;
            }
            continue;
        }
        let kind = rec.split(' ').next().unwrap_or("");
        match kind {
            "1" => {
                // 1 <XY> <sub> <mH> <mI> <mW> <hH> <hI> <path>
                let fields: Vec<&str> = rec.splitn(9, ' ').collect();
                if fields.len() < 9 {
                    continue;
                }
                let xy = fields[1];
                let path = fields[8].to_string();
                let mut chars = xy.chars();
                let x = chars.next().unwrap_or('.');
                let y = chars.next().unwrap_or('.');
                if x != '.' {
                    st.staged.push(FileChange {
                        path: path.clone(),
                        orig_path: None,
                        status: x,
                        untracked: false,
                    });
                }
                if y != '.' {
                    st.unstaged.push(FileChange {
                        path,
                        orig_path: None,
                        status: y,
                        untracked: false,
                    });
                }
            }
            "2" => {
                // 2 <XY> <sub> <mH> <mI> <mW> <hH> <hI> <X><score> <path>\0<origPath>\0
                let fields: Vec<&str> = rec.splitn(10, ' ').collect();
                if fields.len() < 10 {
                    continue;
                }
                let xy = fields[1];
                let path = fields[9].to_string();
                let orig = records.next().unwrap_or("").to_string();
                let orig_path = if orig.is_empty() { None } else { Some(orig) };
                let mut chars = xy.chars();
                let x = chars.next().unwrap_or('.');
                let y = chars.next().unwrap_or('.');
                if x != '.' {
                    st.staged.push(FileChange {
                        path: path.clone(),
                        orig_path: orig_path.clone(),
                        status: x,
                        untracked: false,
                    });
                }
                if y != '.' {
                    st.unstaged.push(FileChange {
                        path,
                        orig_path,
                        status: y,
                        untracked: false,
                    });
                }
            }
            "u" => {
                // u <XY> <sub> <m1> <m2> <m3> <mW> <h1> <h2> <h3> <path>
                let fields: Vec<&str> = rec.splitn(11, ' ').collect();
                if fields.len() < 11 {
                    continue;
                }
                let xy = fields[1];
                let path = fields[10].to_string();
                if path.is_empty() {
                    continue;
                }
                st.conflicts.push(FileChange {
                    path,
                    orig_path: None,
                    status: xy.chars().last().unwrap_or('U'),
                    untracked: false,
                });
            }
            "?" => {
                // rec starts with "? " — the rest is the full path.
                let path = rec.get(2..).unwrap_or("").to_string();
                st.unstaged.push(FileChange {
                    path,
                    orig_path: None,
                    status: '?',
                    untracked: true,
                });
            }
            _ => {}
        }
    }
    if st.branch.is_empty() {
        st.branch = "HEAD".into();
    }
    st.state = detect_state(root);
    Ok(st)
}

/// List files a reader can open: tracked files plus untracked files that are not
/// ignored, excluding anything that is not currently a file in the working tree
/// (deleted files, submodules and directories). Results are sorted and unique.
pub fn load_repo_files(root: &Path) -> GResult<Vec<String>> {
    let out = git_stdout_exact(
        root,
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
    )?;
    let mut files: Vec<String> = out
        .split('\0')
        .filter(|p| !p.is_empty())
        .filter(|p| root.join(p).is_file())
        .map(str::to_string)
        .collect();
    files.sort();
    files.dedup();
    Ok(files)
}

pub fn head_exists(root: &Path) -> bool {
    run_git(root, &["rev-parse", "--verify", "--quiet", "HEAD"])
        .map(|o| o.status.success())
        .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// History, branches, tags, stashes, remotes
// ---------------------------------------------------------------------------

pub fn load_branches(root: &Path) -> GResult<(Vec<BranchInfo>, Vec<BranchInfo>)> {
    let fmt = "%(refname)%00%(refname:short)%00%(objectname:short)%00%(upstream:short)%00%(HEAD)%00%(upstream:track)%00%(contents:subject)%00%(committerdate:iso-strict)";
    let out = git_stdout(
        root,
        &[
            "for-each-ref",
            &format!("--format={fmt}"),
            "refs/heads",
            "refs/remotes",
        ],
    )?;
    let mut locals = Vec::new();
    let mut remotes = Vec::new();
    for line in out.lines() {
        let f: Vec<&str> = line.split('\0').collect();
        if f.len() < 8 {
            continue;
        }
        let full = f[0];
        let name = f[1].to_string();
        if name.is_empty() || full.ends_with("/HEAD") || name == "HEAD" {
            continue;
        }
        let is_remote = full.starts_with("refs/remotes/");
        let track = f[5];
        let gone = track.contains("gone");
        let (mut ahead, mut behind) = (0usize, 0usize);
        if let Some(open) = track.find('[') {
            let inside = &track[open + 1..track.find(']').unwrap_or(track.len()).min(track.len())];
            for part in inside.split(',') {
                let p = part.trim();
                if let Some(n) = p.strip_prefix("ahead ") {
                    ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = p.strip_prefix("behind ") {
                    behind = n.parse().unwrap_or(0);
                }
            }
        }
        let info = BranchInfo {
            name,
            oid: f[2].to_string(),
            upstream: f[3].to_string(),
            is_head: f[4].trim() == "*",
            is_remote,
            gone,
            ahead,
            behind,
            subject: f[6].to_string(),
            date: f[7].to_string(),
        };
        if is_remote {
            remotes.push(info);
        } else {
            locals.push(info);
        }
    }
    locals.sort_by(|a, b| {
        b.is_head
            .cmp(&a.is_head)
            .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    remotes.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok((locals, remotes))
}

pub fn load_log(root: &Path, limit: usize) -> GResult<Vec<LogCommit>> {
    let fmt = "%H%x1f%h%x1f%P%x1f%an%x1f%ae%x1f%aI%x1f%s%x1f%D%x1e";
    let limit_s = limit.to_string();
    let mut args: Vec<String> = vec!["log".into()];
    // In an unborn repository (no commits yet) HEAD does not resolve. If HEAD is
    // gone entirely, --branches/--remotes/--tags still list whatever refs exist.
    if head_exists(root) {
        args.push("HEAD".into());
    }
    for flag in ["--branches", "--remotes", "--tags", "--date-order"] {
        args.push(flag.into());
    }
    args.push(format!("--max-count={limit_s}"));
    args.push(format!("--pretty=format:{fmt}"));
    let out = git_stdout(root, &args)?;
    Ok(parse_log_records(&out))
}

fn parse_log_records(out: &str) -> Vec<LogCommit> {
    let mut commits = Vec::new();
    for rec in out.split('\x1e') {
        let rec = rec.trim_start_matches(['\n', '\r']);
        if rec.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = rec.split('\x1f').collect();
        if f.len() < 8 {
            continue;
        }
        let refs = f[7]
            .split(", ")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        commits.push(LogCommit {
            oid: f[0].to_string(),
            short: f[1].to_string(),
            parents: f[2].split_whitespace().map(|s| s.to_string()).collect(),
            author: f[3].to_string(),
            email: f[4].to_string(),
            date: f[5].to_string(),
            subject: f[6].to_string(),
            refs,
        });
    }
    commits
}

fn parse_name_status(out: &str) -> Vec<FileChange> {
    let mut files: Vec<FileChange> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for line in out.lines() {
        if line.trim().is_empty() || !line.contains('\t') {
            continue;
        }
        let mut parts = line.split('\t');
        let code = parts.next().unwrap_or("").trim();
        if code.is_empty()
            || !code
                .chars()
                .next()
                .map(|c| c.is_ascii_alphabetic())
                .unwrap_or(false)
        {
            continue;
        }
        let first = parts.next().unwrap_or("").to_string();
        let second = parts.next().map(|s| s.to_string());
        let status = code.chars().next().unwrap_or('M');
        let (path, orig_path) = if matches!(status, 'R' | 'C') {
            (second.unwrap_or_default(), Some(first))
        } else {
            (first, None)
        };
        if path.is_empty() {
            continue;
        }
        let key = format!("{status}:{path}");
        if !seen.contains(&key) {
            seen.push(key);
            files.push(FileChange {
                path,
                orig_path,
                status,
                untracked: false,
            });
        }
    }
    files
}

pub fn load_commit_files(root: &Path, oid: &str) -> GResult<Vec<FileChange>> {
    let out = git_stdout(
        root,
        &[
            "diff-tree",
            "--root",
            "-r",
            "--no-commit-id",
            "-m",
            "--name-status",
            "-M",
            oid,
        ],
    )?;
    Ok(parse_name_status(&out))
}

pub fn load_commit_details(root: &Path, oid: &str) -> GResult<CommitDetails> {
    let fmt = "%H%x1f%h%x1f%an%x1f%ae%x1f%aI%x1f%cI%x1f%P%x1f%s%x1f%b";
    let out = git_stdout(root, &["show", "-s", &format!("--format={fmt}"), oid])?;
    let f: Vec<&str> = out.splitn(9, '\x1f').collect();
    if f.len() < 9 {
        return Err(format!("Could not read commit {oid}"));
    }
    let files = load_commit_files(root, oid).unwrap_or_default();
    Ok(CommitDetails {
        oid: f[0].to_string(),
        short: f[1].to_string(),
        author: f[2].to_string(),
        email: f[3].to_string(),
        author_date: f[4].to_string(),
        commit_date: f[5].to_string(),
        parents: f[6].split_whitespace().map(|s| s.to_string()).collect(),
        subject: f[7].to_string(),
        body: f[8].trim_end_matches('\n').to_string(),
        files,
    })
}

pub fn load_stashes(root: &Path) -> GResult<Vec<StashInfo>> {
    let out = git_stdout(root, &["stash", "list", "--format=%gd%x1f%H%x1f%gs%x1f%aI"])?;
    let mut stashes = Vec::new();
    for (i, line) in out.lines().enumerate() {
        let f: Vec<&str> = line.split('\x1f').collect();
        if f.len() < 4 {
            continue;
        }
        stashes.push(StashInfo {
            index: i,
            selector: f[0].to_string(),
            oid: f[1].to_string(),
            message: f[2].to_string(),
            date: f[3].to_string(),
        });
    }
    Ok(stashes)
}

pub fn load_tags(root: &Path) -> GResult<Vec<TagInfo>> {
    let out = git_stdout(
        root,
        &[
            "for-each-ref",
            "--sort=-creatordate",
            "--format=%(refname:short)%00%(objectname:short)%00%(creatordate:iso-strict)",
            "refs/tags",
        ],
    )?;
    let mut tags = Vec::new();
    for line in out.lines() {
        let f: Vec<&str> = line.split('\0').collect();
        if f.len() >= 3 && !f[0].is_empty() {
            tags.push(TagInfo {
                name: f[0].to_string(),
                oid: f[1].to_string(),
                date: f[2].to_string(),
            });
        }
    }
    Ok(tags)
}

pub fn load_remotes(root: &Path) -> GResult<Vec<RemoteInfo>> {
    let out = git_stdout(root, &["remote", "-v"])?;
    let mut remotes: Vec<RemoteInfo> = Vec::new();
    for line in out.lines() {
        let mut it = line.split_whitespace();
        let name = it.next().unwrap_or("");
        let url = it.next().unwrap_or("");
        if name.is_empty() || url.is_empty() {
            continue;
        }
        if !remotes.iter().any(|r| r.name == name) {
            remotes.push(RemoteInfo {
                name: name.to_string(),
                url: url.to_string(),
            });
        }
    }
    Ok(remotes)
}

// ---------------------------------------------------------------------------
// Staging and commits
// ---------------------------------------------------------------------------

pub fn stage_paths(root: &Path, paths: &[String]) -> GResult<()> {
    if paths.is_empty() {
        return Ok(());
    }
    let mut args: Vec<String> = vec!["add".into(), "-A".into(), "--".into()];
    args.extend(paths.iter().cloned());
    git_ok(root, &args)
}

pub fn unstage_paths(root: &Path, paths: &[String]) -> GResult<()> {
    if paths.is_empty() {
        return Ok(());
    }
    if head_exists(root) {
        let mut args: Vec<String> = vec!["reset".into(), "-q".into(), "HEAD".into(), "--".into()];
        args.extend(paths.iter().cloned());
        git_ok(root, &args)
    } else {
        let mut args: Vec<String> = vec![
            "rm".into(),
            "-r".into(),
            "--cached".into(),
            "--ignore-unmatch".into(),
            "--".into(),
        ];
        args.extend(paths.iter().cloned());
        git_ok(root, &args)
    }
}

pub fn stage_all(root: &Path) -> GResult<()> {
    git_ok(root, &["add", "-A"])
}

pub fn unstage_all(root: &Path) -> GResult<()> {
    if head_exists(root) {
        git_ok(root, &["reset", "-q", "HEAD"])
    } else {
        git_ok(root, &["rm", "-r", "--cached", "--ignore-unmatch", "."])
    }
}

pub fn commit(
    root: &Path,
    summary: &str,
    description: &str,
    amend: bool,
    signoff: bool,
) -> GResult<String> {
    let mut args: Vec<String> = vec!["commit".into()];
    if amend {
        args.push("--amend".into());
    }
    if signoff {
        args.push("--signoff".into());
    }
    if summary.trim().is_empty() {
        if amend {
            args.push("--no-edit".into());
        } else {
            return Err("Please enter a commit message first.".into());
        }
    } else {
        args.push("-m".into());
        args.push(summary.trim().to_string());
        if !description.trim().is_empty() {
            args.push("-m".into());
            args.push(description.trim().to_string());
        }
    }
    let out = git_stdout(root, &args)?;
    Ok(first_line(&out))
}

pub fn amend_commit(
    root: &Path,
    summary: &str,
    description: &str,
    signoff: bool,
) -> GResult<String> {
    commit(root, summary, description, true, signoff)
}

// ---------------------------------------------------------------------------
// Synchronisation
// ---------------------------------------------------------------------------

pub fn fetch_all(root: &Path) -> GResult<String> {
    let remotes = load_remotes(root)?;
    if remotes.is_empty() {
        return Ok("No remotes configured".into());
    }
    let out = git_stdout(root, &["fetch", "--all", "--prune"])?;
    Ok(if out.is_empty() {
        "Fetched all remotes".into()
    } else {
        out
    })
}

pub fn push(root: &Path) -> GResult<String> {
    let status = load_status(root)?;
    if status.initial {
        return Err("There are no commits to push yet.".into());
    }
    if status.detached {
        return Err("Cannot push a detached HEAD. Check out a branch first.".into());
    }
    if status.upstream.is_some() {
        let out = git_stdout(root, &["push"])?;
        Ok(if out.is_empty() { "Pushed".into() } else { out })
    } else {
        let remotes = load_remotes(root)?;
        let remote = remotes
            .iter()
            .find(|r| r.name == "origin")
            .or_else(|| remotes.first())
            .ok_or_else(|| "No remote is configured. Add a remote before pushing.".to_string())?
            .clone();
        let mut args: Vec<String> = vec![
            "push".into(),
            "--set-upstream".into(),
            remote.name.clone(),
            "HEAD".into(),
        ];
        let out = git_stdout(root, &args)?;
        args.clear();
        Ok(if out.is_empty() {
            format!("Published branch to {}", remote.name)
        } else {
            out
        })
    }
}

pub fn pull(root: &Path, mode: PullMode, autostash: bool) -> GResult<String> {
    let status = load_status(root)?;
    if status.upstream.is_none() {
        return Err("This branch has no upstream. Push it first to publish it.".into());
    }
    let mut args: Vec<String> = vec!["pull".into()];
    match mode {
        PullMode::Merge => {
            args.push("--no-rebase".into());
            args.push("--no-edit".into());
        }
        PullMode::Rebase => args.push("--rebase".into()),
        PullMode::FfOnly => args.push("--ff-only".into()),
    }
    if autostash {
        args.push("--autostash".into());
    }
    let out = git_stdout(root, &args)?;
    Ok(if out.is_empty() {
        "Up to date".into()
    } else {
        out
    })
}

pub fn sync(root: &Path, mode: PullMode, autostash: bool) -> GResult<String> {
    let before = load_status(root)?;
    let remotes = load_remotes(root)?;
    if remotes.is_empty() {
        return Err("No remote is configured.".into());
    }
    if before.initial {
        let _ = fetch_all(root)?;
        return Ok("Fetched all remotes".into());
    }
    let _ = fetch_all(root)?;
    let st = load_status(root)?;
    let mut did = Vec::new();
    if st.behind > 0 {
        pull(root, mode, autostash)?;
        did.push("Pulled");
    }
    let st2 = load_status(root)?;
    if st2.ahead > 0 || st2.upstream.is_none() {
        push(root)?;
        did.push("Pushed");
    }
    Ok(if did.is_empty() {
        "Already up to date".into()
    } else {
        did.join(" · ")
    })
}

// ---------------------------------------------------------------------------
// Branches, tags, history operations
// ---------------------------------------------------------------------------

pub fn checkout_branch(root: &Path, branch: &BranchInfo) -> GResult<String> {
    if branch.is_head {
        return Ok("Already on this branch".into());
    }
    if branch.is_remote {
        let local = branch
            .name
            .split_once('/')
            .map(|(_, b)| b)
            .unwrap_or(&branch.name)
            .to_string();
        let exists = run_git(
            root,
            &[
                "show-ref",
                "--verify",
                "--quiet",
                &format!("refs/heads/{local}"),
            ],
        )
        .map(|o| o.status.success())
        .unwrap_or(false);
        if exists {
            git_stdout(root, &["switch", &local])
        } else {
            git_stdout(root, &["switch", "-c", &local, "--track", &branch.name])
        }
    } else {
        git_stdout(root, &["switch", &branch.name])
    }
}

pub fn create_branch(root: &Path, name: &str, start: Option<&str>) -> GResult<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Please enter a branch name.".into());
    }
    let mut args: Vec<&str> = vec!["switch", "-c", name];
    if let Some(s) = start {
        args.push(s);
    }
    git_stdout(root, &args)
}

pub fn delete_branch(root: &Path, name: &str, force: bool) -> GResult<String> {
    let flag = if force { "-D" } else { "-d" };
    git_stdout(root, &["branch", flag, "--", name])
}

pub fn rename_branch(root: &Path, old: &str, new: &str) -> GResult<String> {
    if new.trim().is_empty() {
        return Err("Please enter a new branch name.".into());
    }
    git_stdout(root, &["branch", "-m", old, new.trim()])
}

pub fn merge_branch(root: &Path, name: &str) -> GResult<String> {
    git_stdout(root, &["merge", "--no-edit", name])
}

pub fn rebase_onto(root: &Path, name: &str) -> GResult<String> {
    git_stdout(root, &["rebase", name])
}

pub fn abort_operation(root: &Path, state: &str) -> GResult<String> {
    let args: Vec<&str> = match state {
        "MERGING" => vec!["merge", "--abort"],
        "REBASING" => vec!["rebase", "--abort"],
        "CHERRY-PICKING" => vec!["cherry-pick", "--abort"],
        "REVERTING" => vec!["revert", "--abort"],
        _ => return Err(format!("Nothing to abort for state {state}")),
    };
    git_stdout(root, &args)
}

pub fn continue_operation(root: &Path, state: &str) -> GResult<String> {
    let args: Vec<&str> = match state {
        "REBASING" => vec!["-c", "core.editor=true", "rebase", "--continue"],
        "CHERRY-PICKING" => vec!["-c", "core.editor=true", "cherry-pick", "--continue"],
        "REVERTING" => vec!["-c", "core.editor=true", "revert", "--continue"],
        "MERGING" => return Ok("Stage the resolved files and commit to finish the merge.".into()),
        _ => return Err(format!("Nothing to continue for state {state}")),
    };
    git_stdout(root, &args)
}

pub fn resolve_conflict(root: &Path, path: &str, use_ours: bool) -> GResult<()> {
    let side = if use_ours { "--ours" } else { "--theirs" };
    let _ = run_git(root, &["checkout", side, "--", path])?;
    git_ok(root, &["add", "--", path])
}

pub fn cherry_pick(root: &Path, oid: &str) -> GResult<String> {
    git_stdout(root, &["cherry-pick", oid])
}

pub fn revert(root: &Path, oid: &str) -> GResult<String> {
    git_stdout(root, &["revert", "--no-edit", oid])
}

pub fn reset_to(root: &Path, oid: &str, mode: &str) -> GResult<String> {
    let flag = match mode {
        "soft" => "--soft",
        "mixed" => "--mixed",
        "hard" => "--hard",
        _ => return Err("Unknown reset mode".into()),
    };
    git_stdout(root, &["reset", flag, oid])
}

pub fn stash_push(root: &Path, message: &str) -> GResult<String> {
    let mut args: Vec<&str> = vec!["stash", "push", "--include-untracked"];
    if !message.trim().is_empty() {
        args.push("-m");
        args.push(message.trim());
    }
    let out = git_stdout(root, &args)?;
    Ok(if out.is_empty() {
        "Stashed changes".into()
    } else {
        out
    })
}

pub fn stash_apply(root: &Path, selector: &str, pop: bool) -> GResult<String> {
    let verb = if pop { "pop" } else { "apply" };
    git_stdout(root, &["stash", verb, selector])
}

pub fn stash_drop(root: &Path, selector: &str) -> GResult<String> {
    git_stdout(root, &["stash", "drop", selector])
}

pub fn create_tag(root: &Path, name: &str, target: &str) -> GResult<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Please enter a tag name.".into());
    }
    git_stdout(root, &["tag", name, target])
}

pub fn delete_tag(root: &Path, name: &str) -> GResult<String> {
    git_stdout(root, &["tag", "-d", name])
}

pub fn push_tag(root: &Path, name: &str) -> GResult<String> {
    let remotes = load_remotes(root)?;
    let remote = remotes
        .iter()
        .find(|r| r.name == "origin")
        .or_else(|| remotes.first())
        .ok_or_else(|| "No remote is configured.".to_string())?;
    git_stdout(root, &["push", &remote.name, "tag", name])
}

// ---------------------------------------------------------------------------
// Diffs
// ---------------------------------------------------------------------------

pub fn diff_for_staged(root: &Path, path: &str) -> GResult<String> {
    git_stdout_exact(
        root,
        &[
            "diff",
            "--cached",
            "--no-color",
            "--no-ext-diff",
            "--unified=3",
            "--",
            path,
        ],
    )
}

pub fn diff_for_unstaged(root: &Path, path: &str) -> GResult<String> {
    git_stdout_exact(
        root,
        &[
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--unified=3",
            "--",
            path,
        ],
    )
}

pub fn diff_for_commit_file(root: &Path, oid: &str, path: &str) -> GResult<String> {
    git_stdout_exact(
        root,
        &[
            "show",
            "--format=",
            "--no-color",
            "--no-ext-diff",
            "--unified=3",
            "-M",
            oid,
            "--",
            path,
        ],
    )
}

pub fn diff_for_stash(root: &Path, selector: &str) -> GResult<String> {
    // `--include-untracked` is supported by newer git; fall back to the plain form.
    match git_stdout_exact(
        root,
        &[
            "stash",
            "show",
            "--patch",
            "--include-untracked",
            "--no-color",
            "--unified=3",
            selector,
        ],
    ) {
        Ok(s) => Ok(s),
        Err(_) => git_stdout_exact(
            root,
            &[
                "stash",
                "show",
                "--patch",
                "--no-color",
                "--unified=3",
                selector,
            ],
        ),
    }
}

pub fn commit_patch(root: &Path, oid: &str) -> GResult<String> {
    git_stdout_exact(
        root,
        &[
            "show",
            "--format=",
            "--no-color",
            "--no-ext-diff",
            "--unified=3",
            "-M",
            oid,
        ],
    )
}

// ---------------------------------------------------------------------------
// Pull requests (optional, via the GitHub CLI)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct PullRequestInfo {
    pub number: u64,
    pub title: String,
    pub author: String,
    pub head: String,
    pub base: String,
    pub draft: bool,
    pub state: String,
    pub url: String,
    pub updated: String,
}

pub fn list_pull_requests(root: &Path) -> GResult<Vec<PullRequestInfo>> {
    let out = Command::new("gh")
        .args([
            "pr",
            "list",
            "--limit",
            "60",
            "--json",
            "number,title,author,headRefName,baseRefName,isDraft,state,url,updatedAt",
        ])
        .current_dir(root)
        .env("LC_ALL", "C")
        .output()
        .map_err(|e| format!("GitHub CLI (gh) is not available: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "gh pr list failed. Is GitHub CLI signed in?".into()
        } else {
            err
        });
    }
    let val: serde_json::Value =
        serde_json::from_slice(&out.stdout).map_err(|e| format!("Invalid gh output: {e}"))?;
    let mut prs = Vec::new();
    if let Some(arr) = val.as_array() {
        for p in arr {
            prs.push(PullRequestInfo {
                number: p.get("number").and_then(|v| v.as_u64()).unwrap_or(0),
                title: p
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                author: p
                    .get("author")
                    .and_then(|a| a.get("login"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                head: p
                    .get("headRefName")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                base: p
                    .get("baseRefName")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                draft: p.get("isDraft").and_then(|v| v.as_bool()).unwrap_or(false),
                state: p
                    .get("state")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                url: p
                    .get("url")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                updated: p
                    .get("updatedAt")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
            });
        }
    }
    Ok(prs)
}

// ---------------------------------------------------------------------------
// Reflog undo
// ---------------------------------------------------------------------------

fn reflog_action(message: &str) -> String {
    let head = message.split(':').next().unwrap_or(message).trim();
    let base = head.split(" (").next().unwrap_or(head).trim();
    match base {
        "commit" => "commit",
        "rebase" => "rebase",
        "reset" => "reset",
        "checkout" => "checkout",
        "merge" => "merge",
        "cherry-pick" => "cherry-pick",
        "revert" => "revert",
        "pull" => "pull",
        "clone" => "clone",
        "am" => "am",
        "branch" => "branch",
        other if other.is_empty() => "head",
        other => other,
    }
    .to_string()
}

fn format_reflog_time(timestamp: i64) -> String {
    if timestamp <= 0 {
        return String::new();
    }
    DateTime::<Utc>::from_timestamp(timestamp, 0)
        .map(|dt| dt.to_rfc3339())
        .unwrap_or_default()
}

fn parse_reflog_records(out: &str) -> Vec<ReflogEntry> {
    let mut entries = Vec::new();
    for rec in out.split('\x1e') {
        let rec = rec.trim_start_matches(['\n', '\r']);
        if rec.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = rec.split('\x1f').collect();
        if f.len() < 4 {
            continue;
        }
        let oid = f[0].trim();
        let short = f[1].trim();
        if oid.is_empty() {
            continue;
        }
        let date_field = f[2].trim();
        let timestamp = date_field
            .split_once("@{")
            .and_then(|(_, rest)| rest.strip_suffix('}'))
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(0);
        let message = f[3].trim().to_string();
        let index = entries.len();
        entries.push(ReflogEntry {
            selector: format!("HEAD@{{{index}}}"),
            oid: oid.to_string(),
            short: short.to_string(),
            action: reflog_action(&message),
            message,
            date: format_reflog_time(timestamp),
            timestamp,
        });
    }
    entries
}

/// Load the most recent entries from the HEAD reflog, newest first.
pub fn load_reflog(root: &Path, limit: usize) -> GResult<Vec<ReflogEntry>> {
    if !head_exists(root) {
        return Ok(Vec::new());
    }
    let fmt = "%H%x1f%h%x1f%gd%x1f%gs%x1e";
    let count = format!("-n{}", limit.max(1));
    let out = git_stdout(
        root,
        &[
            "log",
            "-g",
            &count,
            "--date=unix",
            &format!("--format={fmt}"),
            "HEAD",
        ],
    )?;
    Ok(parse_reflog_records(&out))
}

fn checkout_origin(message: &str) -> Option<String> {
    let rest = message.strip_prefix("checkout: moving from ")?;
    let (from, _to) = rest.split_once(" to ")?;
    let from = from.trim();
    if from.is_empty() {
        None
    } else {
        Some(from.to_string())
    }
}

/// Compute the target of "Undo last operation" from a newest-first reflog.
///
/// A rebase writes many reflog entries (`rebase (start)`, picks/squashes,
/// `exec` amendments, `rebase (finish)`). Undoing it must return to the commit
/// recorded immediately before `rebase (start)`, not to `HEAD@{1}` (which is
/// an intermediate rebased commit). Other single-step operations return to
/// `HEAD@{1}`. Undoing a checkout switches back to the previous ref instead of
/// moving the newly checked-out branch.
pub fn last_undo_plan(entries: &[ReflogEntry]) -> Option<UndoPlan> {
    let top = entries.first()?;
    let previous = entries.get(1)?;
    if top.action == "rebase" {
        if top.message.starts_with("rebase (abort)") {
            // Aborting already returned to the pre-rebase branch. Rewinding to
            // an intermediate pick via reset would not undo the abort.
            return None;
        }
        let start = entries
            .iter()
            .position(|e| e.message.starts_with("rebase (start):"))?;
        let target = entries.get(start + 1)?;
        return Some(UndoPlan {
            operation: "rebase".into(),
            target_oid: target.oid.clone(),
            target_short: target.short.clone(),
            target_message: target.message.clone(),
            previous_ref: None,
        });
    }
    if let Some(from) = checkout_origin(&top.message) {
        return Some(UndoPlan {
            operation: "checkout".into(),
            target_oid: previous.oid.clone(),
            target_short: previous.short.clone(),
            target_message: previous.message.clone(),
            previous_ref: Some(from),
        });
    }
    Some(UndoPlan {
        operation: top.action.clone(),
        target_oid: previous.oid.clone(),
        target_short: previous.short.clone(),
        target_message: previous.message.clone(),
        previous_ref: None,
    })
}

fn ensure_history_ready(root: &Path) -> GResult<()> {
    if let Some(state) = detect_state(root) {
        return Err(format!(
            "Finish or abort the current {state} operation before changing history."
        ));
    }
    let st = load_status(root)?;
    if st.initial {
        return Err("There are no commits yet.".into());
    }
    if !st.is_clean() {
        return Err("Commit or stash your local changes before changing history.".into());
    }
    Ok(())
}

fn resolve_commit(root: &Path, rev: &str) -> GResult<String> {
    let spec = format!("{rev}^{{commit}}");
    git_stdout(root, &["rev-parse", "--verify", &spec])
}

fn local_branch_exists(root: &Path, name: &str) -> bool {
    run_git(
        root,
        &[
            "show-ref",
            "--verify",
            "--quiet",
            &format!("refs/heads/{name}"),
        ],
    )
    .map(|out| out.status.success())
    .unwrap_or(false)
}

fn commit_subject(root: &Path, oid: &str) -> String {
    git_stdout(root, &["log", "-1", "--format=%s", oid]).unwrap_or_default()
}

fn short_oid(oid: &str) -> String {
    oid.chars().take(7).collect()
}

/// Reset the current branch (or detached HEAD) to an arbitrary reflog commit.
pub fn restore_reflog(root: &Path, oid: &str) -> GResult<String> {
    ensure_history_ready(root)?;
    let st = load_status(root)?;
    let full = resolve_commit(root, oid)?;
    if st.head_oid == full {
        return Ok("HEAD is already at that reflog entry".into());
    }
    git_stdout(root, &["reset", "--hard", &full])?;
    let dest = if st.detached {
        "HEAD".to_string()
    } else {
        st.branch.clone()
    };
    Ok(format!(
        "Restored {dest} to {} — {}",
        short_oid(&full),
        commit_subject(root, &full)
    ))
}

/// Undo the most recent HEAD-moving operation using the reflog.
pub fn undo_last_operation(root: &Path) -> GResult<String> {
    ensure_history_ready(root)?;
    let st = load_status(root)?;
    let entries = load_reflog(root, 2000)?;
    let plan = last_undo_plan(&entries)
        .ok_or_else(|| "There is no previous operation to undo.".to_string())?;

    if let Some(from) = plan.previous_ref.as_deref() {
        if local_branch_exists(root, from) {
            git_stdout(root, &["switch", "--", from])?;
            return Ok(format!("Switched back to branch {from}"));
        }
        let target = resolve_commit(root, &plan.target_oid)?;
        git_stdout(root, &["checkout", "--detach", &target])?;
        return Ok(format!(
            "Switched back to detached HEAD at {}",
            short_oid(&target)
        ));
    }

    let target = resolve_commit(root, &plan.target_oid)?;
    if st.head_oid == target {
        return Ok("Already at the previous state".into());
    }
    git_stdout(root, &["reset", "--hard", &target])?;
    let dest = if st.detached {
        "HEAD".to_string()
    } else {
        st.branch.clone()
    };
    Ok(format!(
        "Undid last {} — restored {dest} to {} ({})",
        plan.operation,
        short_oid(&target),
        commit_subject(root, &target)
    ))
}

// ---------------------------------------------------------------------------
// Interactive rebase planning
// ---------------------------------------------------------------------------

/// One entry of an interactive rebase plan, in *application order* (oldest first).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RebaseStep {
    Pick,
    Reword(Option<String>),
    Edit,
    Squash,
    Fixup,
    Drop,
}

/// Commits after `base` on the first-parent chain, oldest first.
///
/// The caller is responsible for checking that the tree is clean and for
/// rejecting ranges containing merge commits (the UI does both).
pub fn commits_after(root: &Path, base: &str) -> GResult<Vec<LogCommit>> {
    let ancestry = run_git(root, &["merge-base", "--is-ancestor", base, "HEAD"])?;
    if !ancestry.status.success() {
        return Err("That commit is not an ancestor of the current HEAD.".into());
    }
    let fmt = "%H%x1f%h%x1f%P%x1f%an%x1f%ae%x1f%aI%x1f%s%x1f%D%x1e";
    let range = format!("{base}..HEAD");
    let out = git_stdout(
        root,
        &[
            "log",
            "--reverse",
            "--first-parent",
            &format!("--format={fmt}"),
            &range,
        ],
    )?;
    Ok(parse_log_records(&out))
}

/// Encode a commit message for `printf '%b'`: backslash escapes become
/// printable, and the result ends with exactly one newline.
fn printf_b_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out.push_str("\\n");
    out
}

fn shell_quote(s: &str) -> String {
    let mut out = String::from("'");
    for ch in s.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

/// Execute an interactive rebase using a generated todo list.
///
/// A tiny `GIT_SEQUENCE_EDITOR` script copies our prepared todo file into the
/// file Git passes to it. `GIT_EDITOR=true` accepts Git's default combined
/// messages for squash. Reword steps use a self-contained one-line
/// `exec printf ... | git commit --amend -F -` todo entry, so no editing
/// session is needed and Git may safely pause for conflicts or `edit`.
pub fn rebase_interactive(
    root: &Path,
    base: &str,
    steps: &[(String, RebaseStep)],
) -> GResult<String> {
    ensure_history_ready(root)?;
    if steps.is_empty() {
        return Err("The rebase plan has no commits.".into());
    }
    let range = commits_after(root, base)?;
    if range.is_empty() {
        return Err("There are no commits after the selected base.".into());
    }
    if range.iter().any(|c| c.parents.len() > 1) {
        return Err(
            "The range contains merge commits. Interactive rebase supports linear history only."
                .into(),
        );
    }
    let range_oids: Vec<&str> = range.iter().map(|c| c.oid.as_str()).collect();
    let mut seen = Vec::with_capacity(steps.len());
    for (oid, step) in steps {
        if !range_oids.contains(&oid.as_str()) {
            return Err(format!(
                "Commit {oid} is not part of the selected rebase range."
            ));
        }
        if seen.contains(&oid.as_str()) {
            return Err(format!(
                "Commit {oid} appears more than once in the rebase plan."
            ));
        }
        seen.push(oid.as_str());
        if let RebaseStep::Reword(Some(message)) = step {
            if message.trim().is_empty() {
                return Err("A reword step has an empty commit message.".into());
            }
        }
    }
    if matches!(
        steps
            .iter()
            .find(|(_, step)| !matches!(step, RebaseStep::Drop))
            .map(|(_, step)| step),
        Some(RebaseStep::Squash | RebaseStep::Fixup)
    ) {
        return Err("Squash and fixup cannot be the first kept commit in a rebase plan.".into());
    }

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("gitcharm-rebase-{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Could not create rebase plan directory: {e}"))?;

    let mut todo = String::new();
    for (i, (oid, step)) in steps.iter().enumerate() {
        match step {
            RebaseStep::Pick => todo.push_str(&format!("pick {oid}\n")),
            RebaseStep::Drop => todo.push_str(&format!("drop {oid}\n")),
            RebaseStep::Edit => todo.push_str(&format!("edit {oid}\n")),
            RebaseStep::Squash => todo.push_str(&format!("squash {oid}\n")),
            RebaseStep::Fixup => todo.push_str(&format!("fixup {oid}\n")),
            RebaseStep::Reword(message) => {
                if let Some(message) = message {
                    // Remember the pre-pick tip inside Git's own rebase state
                    // directory so the guard also survives conflicts/continues.
                    // A pick that becomes empty is dropped by Git; amending in
                    // that case would rewrite the previous commit instead.
                    let before = format!("rebase-merge/gitcharm-reword-{i}.before");
                    todo.push_str(&format!(
                        "exec git rev-parse HEAD > \"$(git rev-parse --git-dir)/{before}\"\n"
                    ));
                    todo.push_str(&format!("pick {oid}\n"));
                    // The todo parser is line-oriented, so the message must not
                    // contain literal newlines. `printf %b` decodes our escaped
                    // copy at execution time and keeps the todo self-contained
                    // (important when Git pauses for a conflict or `edit`).
                    let encoded = printf_b_encode(message);
                    todo.push_str(&format!(
                        "exec test \"$(git rev-parse HEAD)\" = \"$(cat \"$(git rev-parse --git-dir)/{before}\")\" || printf '%b' {} | git commit --amend -F - >/dev/null\n",
                        shell_quote(&encoded)
                    ));
                } else {
                    todo.push_str(&format!("pick {oid}\n"));
                }
            }
        }
    }

    let todo_path = dir.join("todo");
    std::fs::write(&todo_path, todo).map_err(|e| format!("Could not write rebase todo: {e}"))?;
    let editor_path = dir.join("sequence-editor.sh");
    std::fs::write(
        &editor_path,
        "#!/bin/sh\ncat \"$GITCHARM_REBASE_TODO\" > \"$1\"\n",
    )
    .map_err(|e| format!("Could not write sequence editor: {e}"))?;

    let mut cmd = git_command(root, &["rebase", "--interactive", base]);
    cmd.env(
        "GIT_SEQUENCE_EDITOR",
        format!("sh {}", shell_quote(&editor_path.to_string_lossy())),
    )
    .env("GIT_EDITOR", "true")
    .env("GITCHARM_REBASE_TODO", &todo_path);
    let out = cmd
        .output()
        .map_err(|e| format!("Could not run git rebase: {e}"))?;
    let _ = std::fs::remove_dir_all(&dir);
    if out.status.success() {
        if detect_state(root).as_deref() == Some("REBASING") {
            return Ok("Rebase stopped for edit — amend the commit, then click Continue.".into());
        }
        let stdout_text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let stderr_text = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let success = stderr_text
            .split(['\n', '\r'])
            .rev()
            .find(|line| line.contains("Successfully rebased"))
            .map(str::trim)
            .map(str::to_string);
        Ok(if let Some(line) = success {
            line
        } else if stdout_text.is_empty() {
            "Rebase completed".into()
        } else {
            stdout_text
        })
    } else {
        Err(error_from_output(&out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn temp_repo(name: &str) -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!(
            "gitcharm-test-{}-{}-{}",
            name,
            std::process::id(),
            n
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let st = Command::new("git")
            .arg("init")
            .arg("-q")
            .arg("-b")
            .arg("main")
            .arg(&root)
            .status()
            .unwrap();
        assert!(st.success());
        git_stdout(&root, &["config", "user.name", "Test User"]).unwrap();
        git_stdout(&root, &["config", "user.email", "test@example.com"]).unwrap();
        root
    }

    fn write_file(root: &Path, path: &str, body: &str) {
        let full = root.join(path);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(full, body).unwrap();
    }

    fn commit_file(root: &Path, path: &str, body: &str, message: &str) {
        write_file(root, path, body);
        stage_paths(root, &[path.to_string()]).unwrap();
        commit(root, message, "", false, false).unwrap();
    }

    #[test]
    fn initial_repository_reports_unborn_branch() {
        let root = temp_repo("initial");
        let st = load_status(&root).unwrap();
        assert!(st.initial);
        assert_eq!(st.branch, "main");
        assert!(st.is_clean());
        assert!(load_log(&root, 10).unwrap().is_empty());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn repo_files_lists_tracked_and_untracked_but_not_ignored() {
        let root = temp_repo("files");
        write_file(&root, ".gitignore", "*.log\n");
        commit_file(&root, ".gitignore", "*.log\n", "ignore logs");
        commit_file(&root, "src/lib.rs", "pub fn hi() {}\n", "first");
        write_file(&root, "notes/new.md", "untracked\n");
        write_file(&root, "debug.log", "ignored\n");
        write_file(&root, "removed.txt", "gone\n");
        commit_file(&root, "removed.txt", "gone\n", "add removed");
        fs::remove_file(root.join("removed.txt")).unwrap();

        let files = load_repo_files(&root).unwrap();
        assert!(files.contains(&"src/lib.rs".to_string()));
        assert!(files.contains(&"notes/new.md".to_string()));
        assert!(!files.contains(&"debug.log".to_string()));
        assert!(!files.contains(&"removed.txt".to_string()));
        let mut sorted = files.clone();
        sorted.sort();
        assert_eq!(files, sorted);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn status_groups_staged_unstaged_and_untracked_files() {
        let root = temp_repo("status");
        commit_file(&root, "a.txt", "one\n", "first");
        write_file(&root, "a.txt", "two\n");
        write_file(&root, "b.txt", "new\n");
        stage_paths(&root, &["b.txt".to_string()]).unwrap();
        write_file(&root, "c.txt", "untracked\n");

        let st = load_status(&root).unwrap();
        assert_eq!(st.staged.len(), 1);
        assert_eq!(st.staged[0].path, "b.txt");
        assert_eq!(st.unstaged.len(), 2);
        assert!(
            st.unstaged
                .iter()
                .any(|c| c.path == "a.txt" && c.status == 'M')
        );
        assert!(st.unstaged.iter().any(|c| c.path == "c.txt" && c.untracked));
        assert_eq!(st.branch, "main");

        unstage_all(&root).unwrap();
        let st = load_status(&root).unwrap();
        assert!(st.staged.is_empty());
        stage_all(&root).unwrap();
        let st = load_status(&root).unwrap();
        assert_eq!(st.staged.len(), 3);
        assert!(st.unstaged.is_empty());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn commit_details_and_log_are_loaded() {
        let root = temp_repo("details");
        commit_file(&root, "a.txt", "one\n", "first commit");
        commit_file(&root, "src/lib.rs", "pub fn hi() {}\n", "second commit");
        let log = load_log(&root, 20).unwrap();
        assert_eq!(log.len(), 2);
        assert_eq!(log[0].subject, "second commit");
        let details = load_commit_details(&root, &log[0].oid).unwrap();
        assert_eq!(details.author, "Test User");
        assert!(
            details
                .files
                .iter()
                .any(|f| f.path == "src/lib.rs" && f.status == 'A')
        );
        let patch = diff_for_commit_file(&root, &log[0].oid, "src/lib.rs").unwrap();
        assert!(patch.contains("pub fn hi"));
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn branches_tags_and_stash_roundtrip() {
        let root = temp_repo("branches");
        commit_file(&root, "a.txt", "one\n", "first");
        create_branch(&root, "feature/demo", None).unwrap();
        let (locals, _remotes) = load_branches(&root).unwrap();
        assert!(locals.iter().any(|b| b.name == "feature/demo" && b.is_head));
        assert!(locals.iter().any(|b| b.name == "main" && !b.is_head));

        create_tag(&root, "v0.1.0", "HEAD").unwrap();
        assert!(load_tags(&root).unwrap().iter().any(|t| t.name == "v0.1.0"));

        write_file(&root, "a.txt", "stashed change\n");
        write_file(&root, "extra.txt", "untracked\n");
        stash_push(&root, "wip").unwrap();
        let st = load_status(&root).unwrap();
        assert!(st.is_clean(), "stash should leave a clean tree");
        let stashes = load_stashes(&root).unwrap();
        assert_eq!(stashes.len(), 1);
        assert!(stashes[0].message.contains("wip"));
        // The stash's internal commits must not leak into the shared graph.
        let log = load_log(&root, 50).unwrap();
        assert_eq!(log.len(), 1);

        stash_apply(&root, &stashes[0].selector, false).unwrap();
        let st = load_status(&root).unwrap();
        assert!(st.unstaged.iter().any(|c| c.path == "a.txt"));
        assert!(
            st.unstaged
                .iter()
                .any(|c| c.path == "extra.txt" && c.untracked)
        );
        stash_drop(&root, &stashes[0].selector).unwrap();
        assert!(load_stashes(&root).unwrap().is_empty());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn merge_conflict_can_be_resolved_with_ours() {
        let root = temp_repo("conflict");
        commit_file(&root, "notes.txt", "base\n", "base");
        create_branch(&root, "side", None).unwrap();
        commit_file(&root, "notes.txt", "side\n", "side change");
        git_stdout(&root, &["switch", "main"]).unwrap();
        commit_file(&root, "notes.txt", "main\n", "main change");
        let err = merge_branch(&root, "side").unwrap_err();
        assert!(!err.is_empty());
        let st = load_status(&root).unwrap();
        assert_eq!(st.state.as_deref(), Some("MERGING"));
        assert_eq!(st.conflicts.len(), 1);
        assert_eq!(st.conflicts[0].path, "notes.txt");
        resolve_conflict(&root, "notes.txt", true).unwrap();
        let st = load_status(&root).unwrap();
        assert!(st.conflicts.is_empty());
        commit(&root, "merge side", "", false, false).unwrap();
        assert_eq!(
            fs::read_to_string(root.join("notes.txt")).unwrap(),
            "main\n"
        );
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn commits_after_lists_oldest_first_and_rebase_can_reword_and_drop() {
        let root = temp_repo("rebase");
        commit_file(&root, "a.txt", "a\n", "a");
        let a = load_log(&root, 10).unwrap()[0].oid.clone();
        commit_file(&root, "b.txt", "b\n", "b");
        let b = load_log(&root, 10).unwrap()[0].oid.clone();
        commit_file(&root, "c.txt", "c\n", "c");
        commit_file(&root, "d.txt", "d\n", "d");
        let log = load_log(&root, 10).unwrap();
        let c = log.iter().find(|x| x.subject == "c").unwrap().oid.clone();
        let d = log.iter().find(|x| x.subject == "d").unwrap().oid.clone();

        let after = commits_after(&root, &a).unwrap();
        assert_eq!(
            after.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(),
            vec!["b", "c", "d"]
        );

        let steps = vec![
            (b.clone(), RebaseStep::Pick),
            (c.clone(), RebaseStep::Reword(Some("c reworded\n".into()))),
            (d.clone(), RebaseStep::Drop),
        ];
        rebase_interactive(&root, &a, &steps).unwrap();
        let subjects: Vec<String> = load_log(&root, 10)
            .unwrap()
            .into_iter()
            .filter(|x| x.oid != a)
            .map(|x| x.subject)
            // All-branch log also includes the pre-rebase history only if refs point at it.
            .filter(|s| s == "b" || s == "c reworded" || s == "c" || s == "d")
            .collect();
        assert!(subjects.contains(&"b".to_string()));
        assert!(subjects.contains(&"c reworded".to_string()));
        assert!(!subjects.contains(&"d".to_string()));
        assert!(load_status(&root).unwrap().is_clean());

        // Squash folds the second commit into the first and accepts Git's
        // default combined message because GIT_EDITOR=true.
        let full_log = load_log(&root, 20).unwrap();
        let current = full_log
            .iter()
            .find(|x| x.subject == "b")
            .unwrap()
            .oid
            .clone();
        let reworded = full_log
            .iter()
            .find(|x| x.subject == "c reworded")
            .unwrap()
            .oid
            .clone();
        rebase_interactive(
            &root,
            &a,
            &[(current, RebaseStep::Pick), (reworded, RebaseStep::Squash)],
        )
        .unwrap();
        let squashed = load_log(&root, 20).unwrap();
        assert_eq!(squashed.len(), 2, "a plus the squashed commit");
        assert!(squashed[0].subject.starts_with("b"));
        assert!(load_status(&root).unwrap().is_clean());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn reflog_undo_last_commit_and_restore_arbitrary_entry() {
        let root = temp_repo("reflog-commit");
        commit_file(&root, "a.txt", "a\n", "a");
        let a = load_status(&root).unwrap().head_oid;
        commit_file(&root, "b.txt", "b\n", "b");
        let b = load_status(&root).unwrap().head_oid;
        commit_file(&root, "c.txt", "c\n", "c");
        let c = load_status(&root).unwrap().head_oid;

        let entries = load_reflog(&root, 20).unwrap();
        assert_eq!(entries[0].selector, "HEAD@{0}");
        assert_eq!(entries[0].oid, c);
        assert_eq!(entries[0].action, "commit");
        assert!(entries[0].message.contains("commit: c"));
        assert!(!entries[0].date.is_empty());
        assert_eq!(entries[1].oid, b);

        // Uncommitted work blocks history rewrites and is left untouched.
        write_file(&root, "dirty.txt", "keep me\n");
        let err = undo_last_operation(&root).unwrap_err();
        assert!(err.contains("Commit or stash"), "{err}");
        assert_eq!(load_status(&root).unwrap().head_oid, c);
        assert_eq!(
            fs::read_to_string(root.join("dirty.txt")).unwrap(),
            "keep me\n"
        );
        fs::remove_file(root.join("dirty.txt")).unwrap();

        let msg = undo_last_operation(&root).unwrap();
        assert!(msg.contains("Undid last commit"), "{msg}");
        assert_eq!(load_status(&root).unwrap().head_oid, b);
        assert!(!root.join("c.txt").exists());
        assert!(load_status(&root).unwrap().is_clean());

        // Undoing the undo moves forward again through the reflog.
        let entries = load_reflog(&root, 20).unwrap();
        assert_eq!(entries[0].action, "reset");
        let msg = undo_last_operation(&root).unwrap();
        assert!(msg.contains("Undid last reset"), "{msg}");
        assert_eq!(load_status(&root).unwrap().head_oid, c);
        assert_eq!(fs::read_to_string(root.join("c.txt")).unwrap(), "c\n");

        // Arbitrary reflog entries can be restored directly.
        restore_reflog(&root, &a).unwrap();
        assert_eq!(load_status(&root).unwrap().head_oid, a);
        assert!(load_status(&root).unwrap().is_clean());
        assert!(!root.join("b.txt").exists());
        assert!(!root.join("c.txt").exists());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn reflog_undo_rebase_returns_to_pre_rebase_tip() {
        let root = temp_repo("reflog-rebase");
        commit_file(&root, "a.txt", "a\n", "a");
        let a = load_status(&root).unwrap().head_oid;
        commit_file(&root, "b.txt", "b\n", "b");
        let b = load_status(&root).unwrap().head_oid;
        commit_file(&root, "c.txt", "c\n", "c");
        let c = load_status(&root).unwrap().head_oid;

        let message = "b reworded\n\nbody with 'quotes' and a \\ backslash\n";
        rebase_interactive(
            &root,
            &a,
            &[
                (b.clone(), RebaseStep::Reword(Some(message.into()))),
                (c.clone(), RebaseStep::Pick),
            ],
        )
        .unwrap();
        let head = load_status(&root).unwrap().head_oid;
        assert_ne!(head, c, "rebase should rewrite the commits");
        let log = load_log(&root, 20).unwrap();
        let reworded = log.iter().find(|x| x.subject == "b reworded").unwrap();
        let details = load_commit_details(&root, &reworded.oid).unwrap();
        assert!(details.body.contains("'quotes'"), "{}", details.body);
        assert!(details.body.contains('\\'), "{}", details.body);

        // Rebase emits many intermediate reflog entries; undo must skip them.
        let entries = load_reflog(&root, 30).unwrap();
        assert_eq!(entries[0].action, "rebase");
        assert!(entries[0].message.starts_with("rebase (finish):"));
        let msg = undo_last_operation(&root).unwrap();
        assert!(msg.contains("Undid last rebase"), "{msg}");
        assert_eq!(load_status(&root).unwrap().head_oid, c);
        let log = load_log(&root, 20).unwrap();
        assert_eq!(log[0].subject, "c");
        assert_eq!(fs::read_to_string(root.join("b.txt")).unwrap(), "b\n");
        assert!(load_status(&root).unwrap().is_clean());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn reflog_undo_checkout_switches_back_to_previous_branch() {
        let root = temp_repo("reflog-checkout");
        commit_file(&root, "a.txt", "a\n", "a");
        create_branch(&root, "feature", None).unwrap();
        git_stdout(&root, &["switch", "main"]).unwrap();
        commit_file(&root, "b.txt", "b\n", "b");
        let main_tip = load_status(&root).unwrap().head_oid;
        git_stdout(&root, &["switch", "feature"]).unwrap();
        assert_eq!(load_status(&root).unwrap().branch, "feature");

        let entries = load_reflog(&root, 20).unwrap();
        assert_eq!(entries[0].action, "checkout");
        let plan = last_undo_plan(&entries).unwrap();
        assert!(plan.is_checkout());
        assert_eq!(plan.previous_ref.as_deref(), Some("main"));

        let msg = undo_last_operation(&root).unwrap();
        assert!(msg.contains("Switched back to branch main"), "{msg}");
        let st = load_status(&root).unwrap();
        assert_eq!(st.branch, "main");
        assert_eq!(st.head_oid, main_tip);
        assert!(st.is_clean());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn interactive_rebase_rejects_dirty_tree_and_bad_plans() {
        let root = temp_repo("rebase-guard");
        commit_file(&root, "a.txt", "a\n", "a");
        let a = load_status(&root).unwrap().head_oid;
        commit_file(&root, "b.txt", "b\n", "b");
        let b = load_status(&root).unwrap().head_oid;
        commit_file(&root, "c.txt", "c\n", "c");
        let c = load_status(&root).unwrap().head_oid;

        write_file(&root, "dirty.txt", "x\n");
        let err = rebase_interactive(
            &root,
            &a,
            &[(b.clone(), RebaseStep::Pick), (c.clone(), RebaseStep::Pick)],
        )
        .unwrap_err();
        assert!(err.contains("Commit or stash"), "{err}");
        assert_eq!(load_status(&root).unwrap().head_oid, c);
        fs::remove_file(root.join("dirty.txt")).unwrap();

        let err = rebase_interactive(
            &root,
            &a,
            &[
                (b.clone(), RebaseStep::Squash),
                (c.clone(), RebaseStep::Pick),
            ],
        )
        .unwrap_err();
        assert!(err.contains("first kept"), "{err}");

        let err = rebase_interactive(&root, &a, &[(a.clone(), RebaseStep::Pick)]).unwrap_err();
        assert!(err.contains("not part of"), "{err}");

        let err = rebase_interactive(
            &root,
            &a,
            &[(b.clone(), RebaseStep::Pick), (b, RebaseStep::Pick)],
        )
        .unwrap_err();
        assert!(err.contains("more than once"), "{err}");
        assert_eq!(load_status(&root).unwrap().head_oid, c);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn interactive_rebase_conflict_can_continue_and_apply_pending_reword() {
        let root = temp_repo("rebase-conflict");
        commit_file(&root, "x.txt", "base\n", "a");
        let a = load_status(&root).unwrap().head_oid;
        commit_file(&root, "x.txt", "b\n", "b");
        let b = load_status(&root).unwrap().head_oid;
        commit_file(&root, "x.txt", "c\n", "c");
        let c = load_status(&root).unwrap().head_oid;

        // Reordering these conflicting edits must stop for conflict resolution.
        let err = rebase_interactive(
            &root,
            &a,
            &[
                (c, RebaseStep::Pick),
                (b, RebaseStep::Reword(Some("b reworded\n".into()))),
            ],
        )
        .unwrap_err();
        assert!(!err.is_empty());
        let st = load_status(&root).unwrap();
        assert_eq!(st.state.as_deref(), Some("REBASING"));
        assert!(!st.conflicts.is_empty());

        // Resolve each conflict Git stops on; the reword `exec` step must
        // survive in Git's copied todo after our temp dir has been removed.
        for round in 0..6 {
            let st = load_status(&root).unwrap();
            if st.state.is_none() {
                break;
            }
            assert_eq!(st.state.as_deref(), Some("REBASING"));
            let conflicts: Vec<String> = st.conflicts.iter().map(|f| f.path.clone()).collect();
            assert!(!conflicts.is_empty());
            let body = format!("resolved-{round}\n");
            for path in &conflicts {
                write_file(&root, path, &body);
            }
            stage_paths(&root, &conflicts).unwrap();
            let _ = continue_operation(&root, "REBASING");
        }
        let st = load_status(&root).unwrap();
        assert_eq!(st.state, None);
        assert!(st.is_clean());
        let subjects: Vec<String> = load_log(&root, 20)
            .unwrap()
            .into_iter()
            .map(|c| c.subject)
            .collect();
        assert_eq!(subjects, vec!["b reworded", "c", "a"]);
        assert_eq!(
            fs::read_to_string(root.join("x.txt")).unwrap(),
            "resolved-1\n"
        );
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn interactive_rebase_reword_does_not_amend_previous_commit_when_pick_is_empty() {
        let root = temp_repo("rebase-empty-reword");
        commit_file(&root, "x.txt", "base\n", "a");
        let a = load_status(&root).unwrap().head_oid;
        commit_file(&root, "x.txt", "b\n", "b");
        let b = load_status(&root).unwrap().head_oid;
        commit_file(&root, "x.txt", "c\n", "c");
        let c = load_status(&root).unwrap().head_oid;

        let _ = rebase_interactive(
            &root,
            &a,
            &[
                (c, RebaseStep::Pick),
                (b, RebaseStep::Reword(Some("b reworded\n".into()))),
            ],
        );
        assert_eq!(
            load_status(&root).unwrap().state.as_deref(),
            Some("REBASING")
        );
        for _ in 0..4 {
            let st = load_status(&root).unwrap();
            if st.state.is_none() {
                break;
            }
            let conflicts: Vec<String> = st.conflicts.iter().map(|f| f.path.clone()).collect();
            assert!(!conflicts.is_empty());
            for path in &conflicts {
                write_file(&root, path, "same\n");
            }
            stage_paths(&root, &conflicts).unwrap();
            let _ = continue_operation(&root, "REBASING");
        }
        let st = load_status(&root).unwrap();
        assert_eq!(st.state, None);
        assert!(st.is_clean());
        // `b` becomes empty after `c` is resolved to the same content, so Git
        // drops it. The pending reword must not amend `c` instead.
        let subjects: Vec<String> = load_log(&root, 20)
            .unwrap()
            .into_iter()
            .map(|c| c.subject)
            .collect();
        assert_eq!(subjects, vec!["c", "a"]);
        assert_eq!(fs::read_to_string(root.join("x.txt")).unwrap(), "same\n");
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn interactive_rebase_edit_stops_and_continue_finishes() {
        let root = temp_repo("rebase-edit");
        commit_file(&root, "a.txt", "a\n", "a");
        let a = load_status(&root).unwrap().head_oid;
        commit_file(&root, "b.txt", "b\n", "b");
        let b = load_status(&root).unwrap().head_oid;
        commit_file(&root, "c.txt", "c\n", "c");
        let c = load_status(&root).unwrap().head_oid;

        let msg =
            rebase_interactive(&root, &a, &[(b, RebaseStep::Edit), (c, RebaseStep::Pick)]).unwrap();
        assert!(msg.contains("stopped for edit"), "{msg}");
        let st = load_status(&root).unwrap();
        assert_eq!(st.state.as_deref(), Some("REBASING"));
        assert!(st.is_clean());

        continue_operation(&root, "REBASING").unwrap();
        let st = load_status(&root).unwrap();
        assert_eq!(st.state, None);
        assert!(st.is_clean());
        let subjects: Vec<String> = load_log(&root, 20)
            .unwrap()
            .into_iter()
            .map(|c| c.subject)
            .collect();
        assert_eq!(subjects, vec!["c", "b", "a"]);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn interactive_rebase_can_reorder_and_fixup_commits() {
        let root = temp_repo("rebase-order");
        commit_file(&root, "a.txt", "a\n", "a");
        let a = load_status(&root).unwrap().head_oid;
        commit_file(&root, "b.txt", "b\n", "b");
        let b = load_status(&root).unwrap().head_oid;
        commit_file(&root, "c.txt", "c\n", "c");
        let c = load_status(&root).unwrap().head_oid;

        rebase_interactive(&root, &a, &[(c, RebaseStep::Pick), (b, RebaseStep::Fixup)]).unwrap();
        let log = load_log(&root, 20).unwrap();
        assert_eq!(log.len(), 2, "a plus the combined commit");
        assert!(log[0].subject.starts_with("c"));
        assert_eq!(fs::read_to_string(root.join("b.txt")).unwrap(), "b\n");
        assert_eq!(fs::read_to_string(root.join("c.txt")).unwrap(), "c\n");
        assert!(load_status(&root).unwrap().is_clean());
        fs::remove_dir_all(&root).ok();
    }
}
