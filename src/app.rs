//! Application state, data loading and command handlers for GitCharm Desktop.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::prelude::*;
use gpui::*;

use crate::diff::{FileDiff, parse_unified_diff, synthesize_text, synthesize_untracked};
use crate::git::{
    self, BranchInfo, CommitDetails, GResult, LogCommit, PullRequestInfo, ReflogEntry, RepoStatus,
    StashInfo, TagInfo,
};
use crate::reader::{self, OpenFile};
use crate::state::{self, PersistedState};
use crate::text_input::TextInput;

actions!(
    gitcharm,
    [
        Quit,
        Commit,
        Refresh,
        OpenRepo,
        CommandPalette,
        FocusLog,
        ConfirmModal,
        CancelModal,
        NextTab,
        PrevTab,
    ]
);

/// Register keyboard shortcuts that reach the root GitCharm view.
pub fn bind_app_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-enter", Commit, None),
        KeyBinding::new("cmd-r", Refresh, None),
        KeyBinding::new("cmd-o", OpenRepo, None),
        KeyBinding::new("cmd-shift-p", CommandPalette, None),
        KeyBinding::new("cmd-k", CommandPalette, None),
        KeyBinding::new("cmd-alt-l", FocusLog, None),
        KeyBinding::new("cmd-alt-right", NextTab, None),
        KeyBinding::new("cmd-alt-left", PrevTab, None),
        KeyBinding::new("enter", ConfirmModal, None),
        KeyBinding::new("escape", CancelModal, None),
    ]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PaletteCmd {
    GoTab(Tab),
    Refresh,
    Fetch,
    Pull,
    Push,
    Sync,
    StageAll,
    UnstageAll,
    NewBranch,
    Stash,
    UndoLast,
    OpenRepo,
    Quit,
}

impl PaletteCmd {
    pub(crate) fn label(self) -> &'static str {
        match self {
            PaletteCmd::GoTab(Tab::Changes) => "Go to: Changes",
            PaletteCmd::GoTab(Tab::Files) => "Go to: Files",
            PaletteCmd::GoTab(Tab::Log) => "Go to: Log",
            PaletteCmd::GoTab(Tab::Reflog) => "Go to: Reflog",
            PaletteCmd::GoTab(Tab::Branches) => "Go to: Branches",
            PaletteCmd::GoTab(Tab::Stash) => "Go to: Stash",
            PaletteCmd::GoTab(Tab::PullRequests) => "Go to: Pull Requests",
            PaletteCmd::GoTab(Tab::Settings) => "Go to: Settings",
            PaletteCmd::Refresh => "Refresh repository",
            PaletteCmd::Fetch => "Fetch all remotes",
            PaletteCmd::Pull => "Pull",
            PaletteCmd::Push => "Push",
            PaletteCmd::Sync => "Sync (pull + push)",
            PaletteCmd::StageAll => "Stage all changes",
            PaletteCmd::UnstageAll => "Unstage all changes",
            PaletteCmd::NewBranch => "Create new branch…",
            PaletteCmd::Stash => "Stash changes…",
            PaletteCmd::UndoLast => "Undo last operation (reflog)",
            PaletteCmd::OpenRepo => "Open repository…",
            PaletteCmd::Quit => "Quit GitCharm",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tab {
    Changes,
    Files,
    Log,
    Reflog,
    Branches,
    Stash,
    PullRequests,
    Settings,
}

impl Tab {
    pub(crate) const ALL: [Tab; 8] = [
        Tab::Changes,
        Tab::Files,
        Tab::Log,
        Tab::Reflog,
        Tab::Branches,
        Tab::Stash,
        Tab::PullRequests,
        Tab::Settings,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Tab::Changes => "Changes",
            Tab::Files => "Files",
            Tab::Log => "Log",
            Tab::Reflog => "Reflog",
            Tab::Branches => "Branches",
            Tab::Stash => "Stash",
            Tab::PullRequests => "Pull Requests",
            Tab::Settings => "Settings",
        }
    }

    pub(crate) fn glyph(self) -> &'static str {
        match self {
            Tab::Changes => "◆",
            Tab::Files => "▤",
            Tab::Log => "≡",
            Tab::Reflog => "↺",
            Tab::Branches => "⑂",
            Tab::Stash => "▣",
            Tab::PullRequests => "⇄",
            Tab::Settings => "⚙",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DiffSelection {
    Staged(String),
    Unstaged(String),
    Conflict(String),
    CommitFile { oid: String, path: String },
    Stash { selector: String },
}

#[derive(Clone, Debug)]
pub(crate) struct Toast {
    pub(crate) id: u64,
    pub(crate) text: String,
    pub(crate) error: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct GraphRow {
    pub(crate) lane: usize,
    pub(crate) top: Vec<bool>,
    pub(crate) bottom: Vec<bool>,
    pub(crate) parents: Vec<usize>,
    pub(crate) num_lanes: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ModalKind {
    NewBranch { start: Option<String> },
    RenameBranch { old: String },
    CreateTag { target: String },
    StashPush,
    Reword { index: usize },
}

pub(crate) struct ModalState {
    pub(crate) kind: ModalKind,
    pub(crate) title: SharedString,
    pub(crate) subtitle: SharedString,
    pub(crate) confirm_label: SharedString,
    pub(crate) input: Entity<TextInput>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RebaseAction {
    Pick,
    Reword,
    Edit,
    Squash,
    Fixup,
    Drop,
}

impl RebaseAction {
    pub(crate) const ALL: [RebaseAction; 6] = [
        RebaseAction::Pick,
        RebaseAction::Reword,
        RebaseAction::Edit,
        RebaseAction::Squash,
        RebaseAction::Fixup,
        RebaseAction::Drop,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            RebaseAction::Pick => "Pick",
            RebaseAction::Reword => "Reword",
            RebaseAction::Edit => "Edit",
            RebaseAction::Squash => "Squash",
            RebaseAction::Fixup => "Fixup",
            RebaseAction::Drop => "Drop",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct RebaseItem {
    pub(crate) oid: String,
    pub(crate) short: String,
    pub(crate) subject: String,
    pub(crate) action: RebaseAction,
    pub(crate) message: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct RebasePlan {
    pub(crate) base_oid: String,
    pub(crate) base_short: String,
    pub(crate) base_subject: String,
    /// Oldest first — the same order Git's interactive rebase todo uses.
    pub(crate) items: Vec<RebaseItem>,
}

#[derive(Clone, Debug)]
pub(crate) enum OpPost {
    None,
    CommitDone,
    Staged(String),
    Unstaged(String),
}

pub struct GitCharmApp {
    pub(crate) repos: Vec<PathBuf>,
    pub(crate) active_repo: usize,
    pub(crate) status: RepoStatus,
    pub(crate) local_branches: Vec<BranchInfo>,
    pub(crate) remote_branches: Vec<BranchInfo>,
    pub(crate) log: Vec<LogCommit>,
    pub(crate) graph: Vec<GraphRow>,
    pub(crate) reflog: Vec<ReflogEntry>,
    pub(crate) undo_plan: Option<git::UndoPlan>,
    pub(crate) tags: Vec<TagInfo>,
    pub(crate) stashes: Vec<StashInfo>,
    pub(crate) remotes: Vec<git::RemoteInfo>,
    pub(crate) selected_commit: Option<String>,
    pub(crate) details: Option<CommitDetails>,
    pub(crate) diff_selection: Option<DiffSelection>,
    pub(crate) diff_files: Vec<FileDiff>,
    pub(crate) diff_error: Option<String>,
    pub(crate) tab: Tab,
    pub(crate) repo_files: Vec<String>,
    pub(crate) file_filter: Entity<TextInput>,
    pub(crate) selected_file: Option<String>,
    pub(crate) open_file: Option<OpenFile>,
    pub(crate) open_file_error: Option<String>,
    pub(crate) file_scroll: ScrollHandle,
    pub(crate) filter: Entity<TextInput>,
    pub(crate) commit_summary: Entity<TextInput>,
    pub(crate) commit_description: Entity<TextInput>,
    pub(crate) palette_query: Entity<TextInput>,
    pub(crate) palette_open: bool,
    pub(crate) palette_index: usize,
    pub(crate) amend: bool,
    pub(crate) busy: Option<String>,
    pub(crate) toast: Option<Toast>,
    pub(crate) toast_seq: u64,
    pub(crate) persisted: PersistedState,
    pub(crate) modal: Option<ModalState>,
    pub(crate) rebase_plan: Option<RebasePlan>,
    pub(crate) log_scroll: UniformListScrollHandle,
    pub(crate) prs: Option<Vec<PullRequestInfo>>,
    pub(crate) pr_error: Option<String>,
    pub(crate) pr_loading: bool,
    pub(crate) _subscriptions: Vec<Subscription>,
}

impl GitCharmApp {
    pub fn new(cx: &mut Context<Self>, cli_repos: Vec<PathBuf>) -> Self {
        let persisted = state::load_state();
        let filter = cx.new(|cx| TextInput::new("Filter commits, authors or refs…", cx));
        let file_filter = cx.new(|cx| TextInput::new("Filter files by path…", cx));
        let commit_summary = cx.new(|cx| TextInput::new("Commit message", cx));
        let commit_description = cx.new(|cx| TextInput::new("Description (optional)", cx));
        let palette_query = cx.new(|cx| TextInput::new("Type a command…", cx));

        let mut this = Self {
            repos: Vec::new(),
            active_repo: 0,
            status: RepoStatus::default(),
            local_branches: Vec::new(),
            remote_branches: Vec::new(),
            log: Vec::new(),
            graph: Vec::new(),
            reflog: Vec::new(),
            undo_plan: None,
            tags: Vec::new(),
            stashes: Vec::new(),
            remotes: Vec::new(),
            selected_commit: None,
            details: None,
            diff_selection: None,
            diff_files: Vec::new(),
            diff_error: None,
            tab: Tab::Changes,
            repo_files: Vec::new(),
            file_filter,
            selected_file: None,
            open_file: None,
            open_file_error: None,
            file_scroll: ScrollHandle::new(),
            filter,
            commit_summary,
            commit_description,
            palette_query,
            palette_open: false,
            palette_index: 0,
            amend: false,
            busy: None,
            toast: None,
            toast_seq: 0,
            persisted,
            modal: None,
            rebase_plan: None,
            log_scroll: UniformListScrollHandle::new(),
            prs: None,
            pr_error: None,
            pr_loading: false,
            _subscriptions: Vec::new(),
        };

        let subs = {
            let filter = this.filter.clone();
            let file_filter = this.file_filter.clone();
            let palette = this.palette_query.clone();
            vec![
                cx.observe(&filter, |_this, _input, cx| cx.notify()),
                cx.observe(&file_filter, |_this, _input, cx| cx.notify()),
                cx.observe(&palette, |_this, _input, cx| cx.notify()),
            ]
        };
        this._subscriptions = subs;

        // Open explicitly requested repositories first.
        let mut opened_any = false;
        for path in cli_repos {
            if this.open_repo_path(&path, cx) {
                opened_any = true;
            }
        }
        // Otherwise restore the last repository, or use the working directory.
        // Failures here are silent: launching from a non-repository should show
        // the welcome page, not an error toast.
        if !opened_any {
            let mut fallback: Vec<PathBuf> = Vec::new();
            if let Some(last) = this.persisted.last_repo.clone() {
                fallback.push(PathBuf::from(last));
            }
            if let Ok(cwd) = std::env::current_dir() {
                fallback.push(cwd);
            }
            for path in fallback {
                if git::discover_repo(&path).is_ok() && this.open_repo_path(&path, cx) {
                    break;
                }
            }
        }
        this
    }

    pub(crate) fn active_root(&self) -> Option<PathBuf> {
        self.repos.get(self.active_repo).cloned()
    }

    pub(crate) fn remember_state(&mut self) {
        state::save_state(&self.persisted);
    }

    pub(crate) fn show_toast(
        &mut self,
        text: impl Into<String>,
        error: bool,
        cx: &mut Context<Self>,
    ) {
        let id = self.toast_seq + 1;
        self.toast_seq = id;
        let text = text.into();
        self.toast = Some(Toast { id, text, error });
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(if error { 7 } else { 4 }))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.toast.as_ref().map(|t| t.id) == Some(id) {
                    this.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn open_repo_path(&mut self, path: &Path, cx: &mut Context<Self>) -> bool {
        match git::discover_repo(path) {
            Ok(root) => {
                if let Some(i) = self.repos.iter().position(|p| p == &root) {
                    self.active_repo = i;
                } else {
                    self.repos.push(root.clone());
                    self.active_repo = self.repos.len() - 1;
                }
                let path_str = root.display().to_string();
                self.persisted.recent_repos.retain(|p| p != &path_str);
                self.persisted.recent_repos.insert(0, path_str.clone());
                self.persisted.recent_repos.truncate(12);
                self.persisted.last_repo = Some(path_str);
                self.remember_state();
                self.reset_repo_view(cx);
                self.reload(cx);
                true
            }
            Err(e) => {
                self.show_toast(e, true, cx);
                false
            }
        }
    }

    pub(crate) fn switch_repo(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.repos.len() || index == self.active_repo {
            return;
        }
        self.active_repo = index;
        if let Some(root) = self.active_root() {
            self.persisted.last_repo = Some(root.display().to_string());
            self.remember_state();
        }
        self.reset_repo_view(cx);
        self.reload(cx);
    }

    pub(crate) fn reset_repo_view(&mut self, cx: &mut Context<Self>) {
        self.status = RepoStatus::default();
        self.local_branches.clear();
        self.remote_branches.clear();
        self.log.clear();
        self.graph.clear();
        self.reflog.clear();
        self.undo_plan = None;
        self.tags.clear();
        self.stashes.clear();
        self.remotes.clear();
        self.selected_commit = None;
        self.details = None;
        self.diff_selection = None;
        self.diff_files.clear();
        self.diff_error = None;
        self.repo_files.clear();
        self.selected_file = None;
        self.open_file = None;
        self.open_file_error = None;
        self.file_scroll.set_offset(Point::new(px(0.), px(0.)));
        self.file_filter
            .update(cx, |input, cx| input.clear_without_window(cx));
        self.amend = false;
        self.prs = None;
        self.pr_error = None;
        self.pr_loading = false;
        self.modal = None;
        self.rebase_plan = None;
        self.palette_open = false;
    }

    pub(crate) fn reload(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.active_root() else {
            return;
        };
        let mut warnings: Vec<String> = Vec::new();
        match git::load_status(&root) {
            Ok(st) => self.status = st,
            Err(e) => warnings.push(format!("status: {e}")),
        }
        match git::load_branches(&root) {
            Ok((locals, remotes)) => {
                self.local_branches = locals;
                self.remote_branches = remotes;
            }
            Err(e) => warnings.push(format!("branches: {e}")),
        }
        match git::load_log(&root, self.persisted.settings.log_limit) {
            Ok(log) => {
                self.log = log;
                self.graph = compute_graph(&self.log);
            }
            Err(_) => {
                self.log.clear();
                self.graph.clear();
            }
        }
        let mut reflog = git::load_reflog(&root, 2000).unwrap_or_default();
        self.undo_plan = git::last_undo_plan(&reflog);
        reflog.truncate(300);
        self.reflog = reflog;
        self.tags = git::load_tags(&root).unwrap_or_default();
        self.stashes = git::load_stashes(&root).unwrap_or_default();
        self.remotes = git::load_remotes(&root).unwrap_or_default();
        match git::load_repo_files(&root) {
            Ok(files) => self.repo_files = files,
            Err(e) => {
                self.repo_files.clear();
                warnings.push(format!("files: {e}"));
            }
        }
        if let Some(selected) = &self.selected_file {
            if !self.repo_files.iter().any(|f| f == selected) {
                self.selected_file = None;
                self.open_file = None;
                self.open_file_error = None;
            }
        }
        if self.selected_file.is_some() {
            self.reload_open_file();
        }

        // Validate the selected commit after the log was refreshed.
        if let Some(oid) = self.selected_commit.clone() {
            if self.log.iter().any(|c| c.oid == oid) {
                match git::load_commit_details(&root, &oid) {
                    Ok(d) => self.details = Some(d),
                    Err(_) => {
                        self.selected_commit = None;
                        self.details = None;
                    }
                }
            } else {
                self.selected_commit = None;
                self.details = None;
            }
        } else {
            self.details = None;
        }

        self.ensure_tab_selection();
        self.reload_diff();

        if !warnings.is_empty() {
            self.show_toast(warnings.join(" · "), true, cx);
        }
        cx.notify();
    }

    fn ensure_tab_selection(&mut self) {
        match self.tab {
            Tab::Changes => {
                let selection_valid = matches!(
                    self.diff_selection,
                    Some(DiffSelection::Staged(_))
                        | Some(DiffSelection::Unstaged(_))
                        | Some(DiffSelection::Conflict(_))
                );
                if !selection_valid {
                    self.diff_selection = self.first_change_selection();
                }
            }
            Tab::Log => {
                if self.selected_commit.is_none() {
                    if let Some(first) = self.log.first().cloned() {
                        self.selected_commit = Some(first.oid.clone());
                        if let Ok(d) =
                            git::load_commit_details(&self.active_root().unwrap(), &first.oid)
                        {
                            self.diff_selection =
                                d.files.first().map(|f| DiffSelection::CommitFile {
                                    oid: first.oid.clone(),
                                    path: f.path.clone(),
                                });
                            self.details = Some(d);
                        }
                    }
                }
            }
            Tab::Files => {
                if self.selected_file.is_none() {
                    self.selected_file = self.repo_files.first().cloned();
                    self.reload_open_file();
                }
            }
            Tab::Stash => {
                let valid = match &self.diff_selection {
                    Some(DiffSelection::Stash { selector }) => {
                        self.stashes.iter().any(|s| &s.selector == selector)
                    }
                    _ => false,
                };
                if !valid {
                    self.diff_selection = self.stashes.first().map(|s| DiffSelection::Stash {
                        selector: s.selector.clone(),
                    });
                }
            }
            _ => {}
        }
    }

    pub(crate) fn first_change_selection(&self) -> Option<DiffSelection> {
        if let Some(c) = self.status.conflicts.first() {
            return Some(DiffSelection::Conflict(c.path.clone()));
        }
        if let Some(c) = self.status.staged.first() {
            return Some(DiffSelection::Staged(c.path.clone()));
        }
        if let Some(c) = self.status.unstaged.first() {
            return Some(DiffSelection::Unstaged(c.path.clone()));
        }
        None
    }

    pub(crate) fn reload_diff(&mut self) {
        let Some(root) = self.active_root() else {
            return;
        };
        let Some(sel) = self.diff_selection.clone() else {
            self.diff_files.clear();
            self.diff_error = None;
            return;
        };
        match self.compute_diff(&root, &sel) {
            Ok(files) => {
                self.diff_files = files;
                self.diff_error = None;
            }
            Err(e) => {
                self.diff_files.clear();
                self.diff_error = Some(e);
                // If the file disappeared (e.g. right after a commit), drop the stale selection.
                if !self.selection_still_exists(&sel) {
                    self.diff_selection = None;
                    if self.tab == Tab::Changes {
                        self.diff_selection = self.first_change_selection();
                        if self.diff_selection.is_some() {
                            let sel = self.diff_selection.clone().unwrap();
                            if let Ok(files) = self.compute_diff(&root, &sel) {
                                self.diff_files = files;
                                self.diff_error = None;
                            }
                        }
                    }
                }
            }
        }
    }

    fn selection_still_exists(&self, sel: &DiffSelection) -> bool {
        match sel {
            DiffSelection::Staged(p) => self.status.staged.iter().any(|c| &c.path == p),
            DiffSelection::Unstaged(p) => self.status.unstaged.iter().any(|c| &c.path == p),
            DiffSelection::Conflict(p) => self.status.conflicts.iter().any(|c| &c.path == p),
            DiffSelection::CommitFile { oid, .. } => self.selected_commit.as_ref() == Some(oid),
            DiffSelection::Stash { selector } => {
                self.stashes.iter().any(|s| &s.selector == selector)
            }
        }
    }

    fn compute_diff(&self, root: &Path, sel: &DiffSelection) -> GResult<Vec<FileDiff>> {
        match sel {
            DiffSelection::Staged(path) => {
                let out = git::diff_for_staged(root, path)?;
                Ok(ensure_nonempty(
                    parse_unified_diff(&out),
                    path,
                    "No staged text changes",
                ))
            }
            DiffSelection::Unstaged(path) => {
                let untracked = self
                    .status
                    .unstaged
                    .iter()
                    .any(|c| &c.path == path && c.untracked);
                if untracked {
                    untracked_diff(root, path)
                } else {
                    let out = git::diff_for_unstaged(root, path)?;
                    Ok(ensure_nonempty(
                        parse_unified_diff(&out),
                        path,
                        "No unstaged text changes",
                    ))
                }
            }
            DiffSelection::Conflict(path) => {
                let full = root.join(path);
                match std::fs::read(&full) {
                    Ok(bytes) => {
                        let text = String::from_utf8_lossy(&bytes);
                        if bytes.iter().take(8192).any(|b| *b == 0) {
                            Ok(vec![FileDiff {
                                old_path: Some(path.clone()),
                                new_path: Some(path.clone()),
                                is_binary: true,
                                note: Some("Binary file with merge conflicts".into()),
                                ..Default::default()
                            }])
                        } else {
                            let capped = if text.len() > 400_000 {
                                text.chars().take(300_000).collect::<String>()
                            } else {
                                text.to_string()
                            };
                            Ok(vec![synthesize_text(
                                path,
                                &capped,
                                "Merge conflict — resolve the markers, or use Take Ours / Take Theirs above",
                            )])
                        }
                    }
                    Err(e) => Err(format!("Could not read conflicted file: {e}")),
                }
            }
            DiffSelection::CommitFile { oid, path } => {
                let out = git::diff_for_commit_file(root, oid, path)?;
                Ok(ensure_nonempty(
                    parse_unified_diff(&out),
                    path,
                    "No textual diff for this commit",
                ))
            }
            DiffSelection::Stash { selector } => {
                let out = git::diff_for_stash(root, selector)?;
                let files = parse_unified_diff(&out);
                if files.is_empty() {
                    Ok(vec![FileDiff {
                        note: Some("This stash has no textual diff to display".into()),
                        ..Default::default()
                    }])
                } else {
                    Ok(files)
                }
            }
        }
    }

    // ---------------------------------------------------------------------
    // Selection handlers
    // ---------------------------------------------------------------------

    pub(crate) fn select_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        if tab == Tab::Log && self.selected_commit.is_none() {
            if !self.log.is_empty() {
                self.select_commit_by_oid(self.log[0].oid.clone(), cx);
                return;
            }
        }
        if tab == Tab::PullRequests && self.prs.is_none() && !self.pr_loading {
            self.load_prs(cx);
        }
        self.ensure_tab_selection();
        self.reload_diff();
        cx.notify();
    }

    pub(crate) fn select_change(&mut self, sel: DiffSelection, cx: &mut Context<Self>) {
        self.diff_selection = Some(sel);
        self.reload_diff();
        cx.notify();
    }

    pub(crate) fn select_file(&mut self, path: String, cx: &mut Context<Self>) {
        if self.selected_file.as_deref() != Some(path.as_str()) {
            self.file_scroll.set_offset(Point::new(px(0.), px(0.)));
        }
        self.selected_file = Some(path);
        self.reload_open_file();
        cx.notify();
    }

    /// Jump from a diff/change row to the read-only file reader.
    pub(crate) fn open_file_in_reader(&mut self, path: String, cx: &mut Context<Self>) {
        if self.selected_file.as_deref() != Some(path.as_str()) {
            self.file_scroll.set_offset(Point::new(px(0.), px(0.)));
        }
        self.selected_file = Some(path);
        self.reload_open_file();
        self.select_tab(Tab::Files, cx);
        cx.notify();
    }

    pub(crate) fn reload_open_file(&mut self) {
        self.open_file = None;
        self.open_file_error = None;
        let Some(path) = self.selected_file.clone() else {
            return;
        };
        let Some(root) = self.active_root() else {
            return;
        };
        match reader::read_file(&root, &path) {
            Ok(file) => self.open_file = Some(file),
            Err(e) => self.open_file_error = Some(e),
        }
    }

    pub(crate) fn select_commit_by_oid(&mut self, oid: String, cx: &mut Context<Self>) {
        let Some(root) = self.active_root() else {
            return;
        };
        match git::load_commit_details(&root, &oid) {
            Ok(d) => {
                self.diff_selection = d.files.first().map(|f| DiffSelection::CommitFile {
                    oid: oid.clone(),
                    path: f.path.clone(),
                });
                self.details = Some(d);
                self.selected_commit = Some(oid);
                self.reload_diff();
            }
            Err(e) => self.show_toast(format!("Could not load commit: {e}"), true, cx),
        }
        cx.notify();
    }

    pub(crate) fn select_log_index(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(c) = self.log.get(index) {
            let oid = c.oid.clone();
            self.select_commit_by_oid(oid, cx);
        }
    }

    pub(crate) fn select_commit_file(&mut self, path: String, cx: &mut Context<Self>) {
        let Some(oid) = self.selected_commit.clone() else {
            return;
        };
        self.diff_selection = Some(DiffSelection::CommitFile { oid, path });
        self.reload_diff();
        cx.notify();
    }

    pub(crate) fn select_stash(&mut self, selector: String, cx: &mut Context<Self>) {
        self.diff_selection = Some(DiffSelection::Stash { selector });
        self.reload_diff();
        cx.notify();
    }

    // ---------------------------------------------------------------------
    // Generic background operation runner
    // ---------------------------------------------------------------------

    pub(crate) fn run_op<F>(
        &mut self,
        cx: &mut Context<Self>,
        label: impl Into<String>,
        f: F,
        post: OpPost,
    ) where
        F: FnOnce() -> GResult<String> + Send + 'static,
    {
        if self.busy.is_some() {
            self.show_toast("Please wait for the current operation to finish.", true, cx);
            return;
        }
        self.busy = Some(label.into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { f() }).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = None;
                match result {
                    Ok(msg) => {
                        this.apply_post(post, cx);
                        this.reload(cx);
                        if !msg.trim().is_empty() {
                            this.show_toast(msg, false, cx);
                        }
                    }
                    Err(err) => {
                        this.reload(cx);
                        this.show_toast(err, true, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn apply_post(&mut self, post: OpPost, cx: &mut Context<Self>) {
        match post {
            OpPost::None => {}
            OpPost::CommitDone => {
                self.amend = false;
                self.commit_summary
                    .update(cx, |input, cx| input.clear_without_window(cx));
                self.commit_description
                    .update(cx, |input, cx| input.clear_without_window(cx));
                self.diff_selection = None;
                self.diff_files.clear();
                self.selected_commit = None;
                self.details = None;
            }
            OpPost::Staged(path) => {
                self.diff_selection = Some(DiffSelection::Staged(path));
            }
            OpPost::Unstaged(path) => {
                self.diff_selection = Some(DiffSelection::Unstaged(path));
            }
        }
    }

    // ---------------------------------------------------------------------
    // Staging / commit commands
    // ---------------------------------------------------------------------

    pub(crate) fn stage_path(&mut self, path: String, cx: &mut Context<Self>) {
        let Some(root) = self.active_root() else {
            return;
        };
        let p = path.clone();
        self.run_op(
            cx,
            "Staging…",
            move || {
                git::stage_paths(&root, std::slice::from_ref(&p))?;
                Ok("Staged".into())
            },
            OpPost::Staged(path),
        );
    }

    pub(crate) fn unstage_path(&mut self, path: String, cx: &mut Context<Self>) {
        let Some(root) = self.active_root() else {
            return;
        };
        let p = path.clone();
        self.run_op(
            cx,
            "Unstaging…",
            move || {
                git::unstage_paths(&root, std::slice::from_ref(&p))?;
                Ok("Unstaged".into())
            },
            OpPost::Unstaged(path),
        );
    }

    pub(crate) fn stage_all(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.active_root() else {
            return;
        };
        self.run_op(
            cx,
            "Staging all changes…",
            move || {
                git::stage_all(&root)?;
                Ok("Staged all changes".into())
            },
            OpPost::None,
        );
    }

    pub(crate) fn unstage_all(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.active_root() else {
            return;
        };
        self.run_op(
            cx,
            "Unstaging all changes…",
            move || {
                git::unstage_all(&root)?;
                Ok("Unstaged all changes".into())
            },
            OpPost::None,
        );
    }

    pub(crate) fn toggle_stage_for_row(
        &mut self,
        path: String,
        currently_staged: bool,
        cx: &mut Context<Self>,
    ) {
        if currently_staged {
            self.unstage_path(path, cx);
        } else {
            self.stage_path(path, cx);
        }
    }

    pub(crate) fn discard_path(
        &mut self,
        path: String,
        untracked: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.active_root() else {
            return;
        };
        let message = if untracked {
            format!("Delete untracked file “{path}”? This cannot be undone.")
        } else {
            format!("Discard unstaged changes in “{path}”? This cannot be undone.")
        };
        let rx = window.prompt(
            PromptLevel::Warning,
            "Discard changes?",
            Some(&message),
            &["Discard", "Cancel"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            let Ok(0) = rx.await else { return };
            let _ = this.update(cx, |this, cx| {
                this.run_op(
                    cx,
                    "Discarding changes…",
                    move || {
                        if untracked {
                            let full = root.join(&path);
                            std::fs::remove_file(&full)
                                .map_err(|e| format!("Could not delete {}: {e}", full.display()))?;
                        } else {
                            git_stdout_discard(&root, &path)?;
                        }
                        Ok("Discarded changes".into())
                    },
                    OpPost::None,
                );
            });
        })
        .detach();
    }

    pub(crate) fn commit(&mut self, also_push: bool, cx: &mut Context<Self>) {
        let Some(root) = self.active_root() else {
            return;
        };
        let summary = self.commit_summary.read(cx).content().trim().to_string();
        let description = self
            .commit_description
            .read(cx)
            .content()
            .trim()
            .to_string();
        let amend = self.amend;
        let signoff = self.persisted.settings.signoff;
        if summary.is_empty() && !amend {
            self.show_toast("Please enter a commit message first.", true, cx);
            return;
        }
        if self.status.staged.is_empty() && !amend {
            if self.status.unstaged.is_empty() && self.status.conflicts.is_empty() {
                self.show_toast("There are no changes to commit.", true, cx);
            } else {
                self.show_toast(
                    "Stage the changes you want to commit first (or press Stage All).",
                    true,
                    cx,
                );
            }
            return;
        }
        if self.status.conflicts.len() > 0 {
            self.show_toast(
                "Resolve the remaining merge conflicts before committing.",
                true,
                cx,
            );
            return;
        }
        self.run_op(
            cx,
            if also_push {
                "Committing and pushing…"
            } else {
                "Committing…"
            },
            move || {
                let msg = git::commit(&root, &summary, &description, amend, signoff)?;
                if also_push {
                    let push_msg = git::push(&root)?;
                    Ok(format!("{msg} · {push_msg}"))
                } else {
                    Ok(msg)
                }
            },
            OpPost::CommitDone,
        );
    }

    pub(crate) fn toggle_amend(&mut self, cx: &mut Context<Self>) {
        self.amend = !self.amend;
        cx.notify();
    }

    pub(crate) fn toggle_signoff(&mut self, cx: &mut Context<Self>) {
        self.persisted.settings.signoff = !self.persisted.settings.signoff;
        self.remember_state();
        cx.notify();
    }

    // ---------------------------------------------------------------------
    // Sync commands
    // ---------------------------------------------------------------------

    pub(crate) fn fetch(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.active_root() else {
            return;
        };
        self.run_op(
            cx,
            "Fetching all remotes…",
            move || git::fetch_all(&root),
            OpPost::None,
        );
    }

    pub(crate) fn pull(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.active_root() else {
            return;
        };
        let mode = self.persisted.settings.pull_mode_enum();
        let autostash = self.persisted.settings.auto_stash;
        self.run_op(
            cx,
            "Pulling…",
            move || git::pull(&root, mode, autostash),
            OpPost::None,
        );
    }

    pub(crate) fn push(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.active_root() else {
            return;
        };
        self.run_op(cx, "Pushing…", move || git::push(&root), OpPost::None);
    }

    pub(crate) fn sync(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.active_root() else {
            return;
        };
        let mode = self.persisted.settings.pull_mode_enum();
        let autostash = self.persisted.settings.auto_stash;
        self.run_op(
            cx,
            "Syncing with remote…",
            move || git::sync(&root, mode, autostash),
            OpPost::None,
        );
    }

    // ---------------------------------------------------------------------
    // Branch / tag / history commands
    // ---------------------------------------------------------------------

    pub(crate) fn checkout_branch(&mut self, branch: BranchInfo, cx: &mut Context<Self>) {
        let Some(root) = self.active_root() else {
            return;
        };
        self.run_op(
            cx,
            format!("Checking out {}…", branch.name),
            move || git::checkout_branch(&root, &branch),
            OpPost::None,
        );
    }

    pub(crate) fn merge_branch(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(root) = self.active_root() else {
            return;
        };
        self.run_op(
            cx,
            format!("Merging {name}…"),
            move || git::merge_branch(&root, &name),
            OpPost::None,
        );
    }

    pub(crate) fn rebase_branch(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(root) = self.active_root() else {
            return;
        };
        self.run_op(
            cx,
            format!("Rebasing onto {name}…"),
            move || git::rebase_onto(&root, &name),
            OpPost::None,
        );
    }

    pub(crate) fn open_new_branch_modal(
        &mut self,
        start: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| TextInput::new("feature/my-branch", cx));
        let subtitle = match &start {
            Some(oid) => format!("Start from commit {}", &oid[..oid.len().min(7)]),
            None => format!("Start from current HEAD ({})", self.status.branch_label()),
        };
        self.modal = Some(ModalState {
            kind: ModalKind::NewBranch { start },
            title: "New Branch".into(),
            subtitle: subtitle.into(),
            confirm_label: "Create Branch".into(),
            input: input.clone(),
        });
        window.focus(&input.focus_handle(cx), cx);
        cx.notify();
    }

    pub(crate) fn open_rename_branch_modal(
        &mut self,
        old: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| TextInput::new("New branch name", cx));
        input.update(cx, |input, cx| input.set_text(old.clone(), cx));
        self.modal = Some(ModalState {
            kind: ModalKind::RenameBranch { old },
            title: "Rename Branch".into(),
            subtitle: "The branch and its reflog will be renamed.".into(),
            confirm_label: "Rename".into(),
            input: input.clone(),
        });
        window.focus(&input.focus_handle(cx), cx);
        cx.notify();
    }

    pub(crate) fn open_create_tag_modal(
        &mut self,
        target: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| TextInput::new("v1.0.0", cx));
        self.modal = Some(ModalState {
            kind: ModalKind::CreateTag {
                target: target.clone(),
            },
            title: "New Tag".into(),
            subtitle: format!(
                "Create a lightweight tag at {}",
                &target[..target.len().min(7)]
            )
            .into(),
            confirm_label: "Create Tag".into(),
            input: input.clone(),
        });
        window.focus(&input.focus_handle(cx), cx);
        cx.notify();
    }

    pub(crate) fn open_stash_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.status.is_clean() {
            self.show_toast("There are no local changes to stash.", true, cx);
            return;
        }
        let input = cx.new(|cx| TextInput::new("Optional stash message", cx));
        self.modal = Some(ModalState {
            kind: ModalKind::StashPush,
            title: "Stash Changes".into(),
            subtitle: "Saves tracked, staged and untracked changes, then cleans the working tree."
                .into(),
            confirm_label: "Stash".into(),
            input: input.clone(),
        });
        window.focus(&input.focus_handle(cx), cx);
        cx.notify();
    }

    pub(crate) fn close_modal(&mut self, cx: &mut Context<Self>) {
        self.modal = None;
        cx.notify();
    }

    // ---------------------------------------------------------------------
    // Interactive rebase plan
    // ---------------------------------------------------------------------

    pub(crate) fn open_rebase_plan(&mut self, base_oid: String, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            self.show_toast("Wait for the current operation to finish first.", true, cx);
            return;
        }
        if self.status.state.is_some() {
            self.show_toast(
                "Finish or abort the current operation before starting a rebase.",
                true,
                cx,
            );
            return;
        }
        if !self.status.is_clean() {
            self.show_toast(
                "Commit or stash your local changes before starting an interactive rebase.",
                true,
                cx,
            );
            return;
        }
        let Some(root) = self.active_root() else {
            return;
        };
        match git::commits_after(&root, &base_oid) {
            Ok(list) => {
                if list.is_empty() {
                    self.show_toast(
                        "Select an older commit as the base — there are no commits after it.",
                        true,
                        cx,
                    );
                    return;
                }
                if list.iter().any(|c| c.parents.len() > 1) {
                    self.show_toast(
                        "The range contains merge commits. Interactive rebase currently supports linear history only.",
                        true,
                        cx,
                    );
                    return;
                }
                let base_subject = self
                    .log
                    .iter()
                    .find(|c| c.oid == base_oid)
                    .map(|c| c.subject.clone())
                    .unwrap_or_default();
                let base_short: String = base_oid.chars().take(7).collect();
                self.rebase_plan = Some(RebasePlan {
                    base_oid,
                    base_short,
                    base_subject,
                    items: list
                        .into_iter()
                        .map(|c| RebaseItem {
                            oid: c.oid,
                            short: c.short,
                            subject: c.subject,
                            action: RebaseAction::Pick,
                            message: None,
                        })
                        .collect(),
                });
                cx.notify();
            }
            Err(e) => self.show_toast(e, true, cx),
        }
    }

    pub(crate) fn close_rebase_plan(&mut self, cx: &mut Context<Self>) {
        self.rebase_plan = None;
        cx.notify();
    }

    pub(crate) fn set_rebase_action(
        &mut self,
        index: usize,
        action: RebaseAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut reword_prefill: Option<String> = None;
        {
            let Some(plan) = self.rebase_plan.as_mut() else {
                return;
            };
            let Some(item) = plan.items.get_mut(index) else {
                return;
            };
            item.action = action;
            if action == RebaseAction::Reword {
                reword_prefill = Some(item.message.clone().unwrap_or_else(|| item.subject.clone()));
            }
        }
        if let Some(prefill) = reword_prefill {
            self.open_reword_modal(index, prefill, window, cx);
            return;
        }
        cx.notify();
    }

    pub(crate) fn open_reword_modal(
        &mut self,
        index: usize,
        prefill: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = self.rebase_plan.as_ref().and_then(|p| p.items.get(index)) else {
            return;
        };
        let short = item.short.clone();
        let subject = item.subject.clone();
        let input = cx.new(|cx| TextInput::new("New commit message", cx));
        input.update(cx, |input, cx| input.set_text(prefill, cx));
        self.modal = Some(ModalState {
            kind: ModalKind::Reword { index },
            title: "Reword Commit".into(),
            subtitle: format!("New message for {short} — {subject}").into(),
            confirm_label: "Set Message".into(),
            input: input.clone(),
        });
        window.focus(&input.focus_handle(cx), cx);
        cx.notify();
    }

    pub(crate) fn move_rebase_item(&mut self, index: usize, delta: isize, cx: &mut Context<Self>) {
        let Some(plan) = self.rebase_plan.as_mut() else {
            return;
        };
        let target = index as isize + delta;
        if target < 0 || target as usize >= plan.items.len() {
            return;
        }
        plan.items.swap(index, target as usize);
        cx.notify();
    }

    pub(crate) fn start_rebase_plan(&mut self, cx: &mut Context<Self>) {
        let Some(plan) = self.rebase_plan.clone() else {
            return;
        };
        let Some(root) = self.active_root() else {
            return;
        };
        if let Some(first) = plan.items.iter().find(|i| i.action != RebaseAction::Drop) {
            if matches!(first.action, RebaseAction::Squash | RebaseAction::Fixup) {
                self.show_toast(
                    format!(
                        "{} cannot be the first non-dropped commit in the plan.",
                        first.action.label()
                    ),
                    true,
                    cx,
                );
                return;
            }
        }
        if let Some(item) = plan.items.iter().find(|i| {
            i.action == RebaseAction::Reword
                && i.message
                    .as_deref()
                    .map(|m| m.trim().is_empty())
                    .unwrap_or(true)
        }) {
            self.show_toast(
                format!(
                    "Reword for {} has no new message. Click Reword to enter one.",
                    item.short
                ),
                true,
                cx,
            );
            return;
        }
        let steps: Vec<(String, git::RebaseStep)> = plan
            .items
            .iter()
            .map(|i| {
                let step = match i.action {
                    RebaseAction::Pick => git::RebaseStep::Pick,
                    RebaseAction::Edit => git::RebaseStep::Edit,
                    RebaseAction::Squash => git::RebaseStep::Squash,
                    RebaseAction::Fixup => git::RebaseStep::Fixup,
                    RebaseAction::Drop => git::RebaseStep::Drop,
                    RebaseAction::Reword => git::RebaseStep::Reword(i.message.clone()),
                };
                (i.oid.clone(), step)
            })
            .collect();
        let kept = plan
            .items
            .iter()
            .filter(|i| i.action != RebaseAction::Drop)
            .count();
        let base = plan.base_oid.clone();
        self.rebase_plan = None;
        self.run_op(
            cx,
            format!("Rebasing {kept} commit(s)…"),
            move || git::rebase_interactive(&root, &base, &steps),
            OpPost::None,
        );
    }

    // ---------------------------------------------------------------------
    // Reflog undo
    // ---------------------------------------------------------------------

    fn history_change_ready(&mut self, cx: &mut Context<Self>) -> bool {
        if self.busy.is_some() {
            self.show_toast("Wait for the current operation to finish first.", true, cx);
            return false;
        }
        if self.status.state.is_some() {
            self.show_toast(
                "Finish or abort the current operation before changing history.",
                true,
                cx,
            );
            return false;
        }
        if !self.status.is_clean() {
            self.show_toast(
                "Commit or stash your local changes before changing history.",
                true,
                cx,
            );
            return false;
        }
        true
    }

    pub(crate) fn prompt_undo_last(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.history_change_ready(cx) {
            return;
        }
        let Some(plan) = self.undo_plan.clone() else {
            self.show_toast("There is no previous operation to undo.", true, cx);
            return;
        };
        let detail = if let Some(from) = plan.previous_ref.as_deref() {
            format!("HEAD will switch back to “{from}”. Uncommitted changes are not allowed.")
        } else if plan.operation == "rebase" {
            format!(
                "The branch will return to its pre-rebase tip {} ({}). The rebased commits stay reachable from the reflog.",
                plan.target_short, plan.target_message
            )
        } else {
            format!(
                "The current branch and working tree will be reset to {} ({}). The previous tip stays reachable from the reflog.",
                plan.target_short, plan.target_message
            )
        };
        let rx = window.prompt(
            PromptLevel::Warning,
            &plan.title(),
            Some(detail.as_str()),
            &["Undo", "Cancel"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            let Ok(0) = rx.await else { return };
            let _ = this.update(cx, |this, cx| {
                let Some(root) = this.active_root() else {
                    return;
                };
                this.run_op(
                    cx,
                    "Undoing last operation…",
                    move || git::undo_last_operation(&root),
                    OpPost::None,
                );
            });
        })
        .detach();
    }

    pub(crate) fn prompt_restore_reflog(
        &mut self,
        oid: String,
        short: String,
        message: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.history_change_ready(cx) {
            return;
        }
        if self.status.head_oid == oid {
            self.show_toast("HEAD is already at that reflog entry.", false, cx);
            return;
        }
        let detail = format!(
            "The current branch and working tree will be reset with git reset --hard to {short}.\nReflog entry: {message}\nThe current tip stays reachable from the reflog."
        );
        let rx = window.prompt(
            PromptLevel::Warning,
            &format!("Restore HEAD to {short}?"),
            Some(detail.as_str()),
            &["Restore", "Cancel"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            let Ok(0) = rx.await else { return };
            let _ = this.update(cx, |this, cx| {
                let Some(root) = this.active_root() else {
                    return;
                };
                this.run_op(
                    cx,
                    format!("Restoring {short}…"),
                    move || git::restore_reflog(&root, &oid),
                    OpPost::None,
                );
            });
        })
        .detach();
    }

    pub(crate) fn confirm_modal(&mut self, cx: &mut Context<Self>) {
        let Some(modal) = self.modal.take() else {
            return;
        };
        let text = modal.input.read(cx).content().trim().to_string();
        let Some(root) = self.active_root() else {
            return;
        };
        match modal.kind.clone() {
            ModalKind::NewBranch { start } => {
                if text.is_empty() {
                    self.modal = Some(modal);
                    self.show_toast("Please enter a branch name.", true, cx);
                    return;
                }
                self.run_op(
                    cx,
                    format!("Creating branch {text}…"),
                    move || git::create_branch(&root, &text, start.as_deref()),
                    OpPost::None,
                );
            }
            ModalKind::RenameBranch { old } => {
                if text.is_empty() {
                    self.modal = Some(modal);
                    self.show_toast("Please enter a branch name.", true, cx);
                    return;
                }
                self.run_op(
                    cx,
                    "Renaming branch…",
                    move || git::rename_branch(&root, &old, &text),
                    OpPost::None,
                );
            }
            ModalKind::CreateTag { target } => {
                if text.is_empty() {
                    self.modal = Some(modal);
                    self.show_toast("Please enter a tag name.", true, cx);
                    return;
                }
                self.run_op(
                    cx,
                    "Creating tag…",
                    move || git::create_tag(&root, &text, &target),
                    OpPost::None,
                );
            }
            ModalKind::StashPush => {
                self.run_op(
                    cx,
                    "Stashing changes…",
                    move || git::stash_push(&root, &text),
                    OpPost::None,
                );
            }
            ModalKind::Reword { index } => {
                if text.is_empty() {
                    self.modal = Some(modal);
                    self.show_toast("Please enter a new commit message.", true, cx);
                    return;
                }
                if let Some(plan) = self.rebase_plan.as_mut() {
                    if let Some(item) = plan.items.get_mut(index) {
                        item.action = RebaseAction::Reword;
                        item.message = Some(text);
                    }
                }
                cx.notify();
            }
        }
    }

    pub(crate) fn prompt_delete_branch(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rx = window.prompt(
            PromptLevel::Warning,
            &format!("Delete branch “{name}”?"),
            Some("Commits which are not merged into another branch can be lost with Force Delete."),
            &["Delete", "Force Delete", "Cancel"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            let Ok(answer) = rx.await else { return };
            if answer > 1 {
                return;
            }
            let force = answer == 1;
            let _ = this.update(cx, |this, cx| {
                let Some(root) = this.active_root() else {
                    return;
                };
                this.run_op(
                    cx,
                    format!("Deleting branch {name}…"),
                    move || git::delete_branch(&root, &name, force),
                    OpPost::None,
                );
            });
        })
        .detach();
    }

    pub(crate) fn prompt_delete_tag(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rx = window.prompt(
            PromptLevel::Warning,
            &format!("Delete tag “{name}”?"),
            Some("The tag is removed locally. A pushed tag is not removed from the remote."),
            &["Delete", "Cancel"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            let Ok(0) = rx.await else { return };
            let _ = this.update(cx, |this, cx| {
                let Some(root) = this.active_root() else {
                    return;
                };
                this.run_op(
                    cx,
                    "Deleting tag…",
                    move || git::delete_tag(&root, &name),
                    OpPost::None,
                );
            });
        })
        .detach();
    }

    pub(crate) fn push_tag(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(root) = self.active_root() else {
            return;
        };
        self.run_op(
            cx,
            format!("Pushing tag {name}…"),
            move || git::push_tag(&root, &name),
            OpPost::None,
        );
    }

    pub(crate) fn cherry_pick(&mut self, oid: String, cx: &mut Context<Self>) {
        let Some(root) = self.active_root() else {
            return;
        };
        self.run_op(
            cx,
            "Cherry-picking commit…",
            move || git::cherry_pick(&root, &oid),
            OpPost::None,
        );
    }

    pub(crate) fn revert(&mut self, oid: String, cx: &mut Context<Self>) {
        let Some(root) = self.active_root() else {
            return;
        };
        self.run_op(
            cx,
            "Reverting commit…",
            move || git::revert(&root, &oid),
            OpPost::None,
        );
    }

    pub(crate) fn prompt_reset(
        &mut self,
        oid: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let short: String = oid.chars().take(7).collect();
        let rx = window.prompt(
            PromptLevel::Warning,
            &format!("Reset current branch to {short}?"),
            Some("Soft: keep changes staged. Mixed: keep changes unstaged. Hard: DISCARD all working-tree changes."),
            &["Soft", "Mixed", "Hard", "Cancel"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            let Ok(answer) = rx.await else { return };
            if answer > 2 {
                return;
            }
            let mode = ["soft", "mixed", "hard"][answer];
            let _ = this.update(cx, |this, cx| {
                let Some(root) = this.active_root() else {
                    return;
                };
                this.run_op(
                    cx,
                    format!("Resetting branch ({mode})…"),
                    move || git::reset_to(&root, &oid, mode),
                    OpPost::None,
                );
            });
        })
        .detach();
    }

    pub(crate) fn abort_operation(
        &mut self,
        state: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rx = window.prompt(
            PromptLevel::Warning,
            &format!("Abort {state}?"),
            Some("The in-progress Git operation will be aborted and its changes may be discarded."),
            &["Abort", "Cancel"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            let Ok(0) = rx.await else { return };
            let _ = this.update(cx, |this, cx| {
                let Some(root) = this.active_root() else {
                    return;
                };
                this.run_op(
                    cx,
                    "Aborting operation…",
                    move || git::abort_operation(&root, &state),
                    OpPost::None,
                );
            });
        })
        .detach();
    }

    pub(crate) fn continue_operation(&mut self, state: String, cx: &mut Context<Self>) {
        let Some(root) = self.active_root() else {
            return;
        };
        self.run_op(
            cx,
            "Continuing operation…",
            move || git::continue_operation(&root, &state),
            OpPost::None,
        );
    }

    pub(crate) fn resolve_conflict(&mut self, path: String, ours: bool, cx: &mut Context<Self>) {
        let Some(root) = self.active_root() else {
            return;
        };
        let verb = if ours { "ours" } else { "theirs" };
        self.run_op(
            cx,
            format!("Taking {verb} for {path}…"),
            move || {
                git::resolve_conflict(&root, &path, ours)?;
                Ok(format!("Took {verb} and staged {path}"))
            },
            OpPost::None,
        );
    }

    // ---------------------------------------------------------------------
    // Stash commands
    // ---------------------------------------------------------------------

    pub(crate) fn stash_pop_or_apply(
        &mut self,
        selector: String,
        pop: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.active_root() else {
            return;
        };
        let label = if pop {
            "Popping stash…"
        } else {
            "Applying stash…"
        };
        self.run_op(
            cx,
            label,
            move || git::stash_apply(&root, &selector, pop),
            OpPost::None,
        );
    }

    pub(crate) fn prompt_drop_stash(
        &mut self,
        selector: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rx = window.prompt(
            PromptLevel::Warning,
            &format!("Drop {selector}?"),
            Some("The stash entry is permanently removed. Applying it first is safer."),
            &["Drop", "Cancel"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            let Ok(0) = rx.await else { return };
            let _ = this.update(cx, |this, cx| {
                let Some(root) = this.active_root() else {
                    return;
                };
                this.run_op(
                    cx,
                    "Dropping stash…",
                    move || git::stash_drop(&root, &selector),
                    OpPost::None,
                );
            });
        })
        .detach();
    }

    // ---------------------------------------------------------------------
    // Pull requests
    // ---------------------------------------------------------------------

    pub(crate) fn load_prs(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.active_root() else {
            return;
        };
        self.pr_loading = true;
        self.pr_error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { git::list_pull_requests(&root) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.pr_loading = false;
                match res {
                    Ok(prs) => {
                        this.prs = Some(prs);
                        this.pr_error = None;
                    }
                    Err(e) => {
                        this.prs = None;
                        this.pr_error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn checkout_pr(&mut self, number: u64, cx: &mut Context<Self>) {
        let Some(root) = self.active_root() else {
            return;
        };
        self.run_op(
            cx,
            format!("Checking out PR #{number}…"),
            move || gh_pr_checkout(&root, number),
            OpPost::None,
        );
    }

    // ---------------------------------------------------------------------
    // Settings and miscellaneous
    // ---------------------------------------------------------------------

    pub(crate) fn toggle_bool_setting(&mut self, which: &'static str, cx: &mut Context<Self>) {
        let s = &mut self.persisted.settings;
        match which {
            "signoff" => s.signoff = !s.signoff,
            "auto_stash" => s.auto_stash = !s.auto_stash,
            "confirm_destructive" => s.confirm_destructive = !s.confirm_destructive,
            _ => {}
        }
        self.remember_state();
        cx.notify();
    }

    pub(crate) fn cycle_pull_mode(&mut self, cx: &mut Context<Self>) {
        self.persisted.settings.cycle_pull_mode();
        self.remember_state();
        cx.notify();
    }

    pub(crate) fn cycle_log_limit(&mut self, cx: &mut Context<Self>) {
        self.persisted.settings.cycle_log_limit();
        self.remember_state();
        self.reload(cx);
    }

    pub(crate) fn open_url(&mut self, url: &str) {
        if !url.is_empty() {
            let _ = std::process::Command::new("open").arg(url).spawn();
        }
    }

    pub(crate) fn open_with_default_app(&mut self, path: String, cx: &mut Context<Self>) {
        let Some(root) = self.active_root() else {
            return;
        };
        let full = root.join(&path);
        match std::process::Command::new("open").arg(&full).spawn() {
            Ok(_) => {}
            Err(e) => self.show_toast(format!("Could not open file: {e}"), true, cx),
        }
    }

    pub(crate) fn copy_sha(&mut self, oid: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(oid.clone()));
        self.show_toast(format!("Copied {}", &oid[..oid.len().min(12)]), false, cx);
    }

    pub(crate) fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.palette_open = true;
        self.palette_index = 0;
        self.palette_query
            .update(cx, |input, cx| input.set_text("", cx));
        window.focus(&self.palette_query.focus_handle(cx), cx);
        cx.notify();
    }

    pub(crate) fn close_command_palette(&mut self, cx: &mut Context<Self>) {
        self.palette_open = false;
        cx.notify();
    }

    pub(crate) fn all_palette_commands() -> Vec<PaletteCmd> {
        vec![
            PaletteCmd::GoTab(Tab::Changes),
            PaletteCmd::GoTab(Tab::Files),
            PaletteCmd::GoTab(Tab::Log),
            PaletteCmd::GoTab(Tab::Reflog),
            PaletteCmd::GoTab(Tab::Branches),
            PaletteCmd::GoTab(Tab::Stash),
            PaletteCmd::GoTab(Tab::PullRequests),
            PaletteCmd::GoTab(Tab::Settings),
            PaletteCmd::Refresh,
            PaletteCmd::StageAll,
            PaletteCmd::UnstageAll,
            PaletteCmd::Fetch,
            PaletteCmd::Pull,
            PaletteCmd::Push,
            PaletteCmd::Sync,
            PaletteCmd::NewBranch,
            PaletteCmd::Stash,
            PaletteCmd::UndoLast,
            PaletteCmd::OpenRepo,
            PaletteCmd::Quit,
        ]
    }

    pub(crate) fn filtered_palette_commands(&self, cx: &App) -> Vec<PaletteCmd> {
        let q = self.palette_query.read(cx).content().trim().to_lowercase();
        let mut all = Self::all_palette_commands();
        if !q.is_empty() {
            all.retain(|c| {
                let label = c.label().to_lowercase();
                q.split_whitespace().all(|part| label.contains(part))
            });
        }
        all
    }

    pub(crate) fn execute_palette_cmd(
        &mut self,
        cmd: PaletteCmd,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.palette_open = false;
        match cmd {
            PaletteCmd::GoTab(t) => self.select_tab(t, cx),
            PaletteCmd::Refresh => {
                self.reload(cx);
                self.show_toast("Repository refreshed", false, cx);
            }
            PaletteCmd::Fetch => self.fetch(cx),
            PaletteCmd::Pull => self.pull(cx),
            PaletteCmd::Push => self.push(cx),
            PaletteCmd::Sync => self.sync(cx),
            PaletteCmd::StageAll => self.stage_all(cx),
            PaletteCmd::UnstageAll => self.unstage_all(cx),
            PaletteCmd::NewBranch => self.open_new_branch_modal(None, window, cx),
            PaletteCmd::Stash => self.open_stash_modal(window, cx),
            PaletteCmd::UndoLast => self.prompt_undo_last(window, cx),
            PaletteCmd::OpenRepo => self.prompt_open_repo(cx),
            PaletteCmd::Quit => cx.quit(),
        }
        cx.notify();
    }

    pub(crate) fn prompt_open_repo(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open Git Repository".into()),
        });
        cx.spawn(async move |this, cx| match rx.await {
            Ok(Ok(Some(paths))) => {
                let _ = this.update(cx, |this, cx| {
                    for p in paths {
                        this.open_repo_path(&p, cx);
                    }
                });
            }
            Ok(Ok(None)) => {}
            Ok(Err(e)) => {
                let _ = this.update(cx, |this, cx| {
                    this.show_toast(format!("Could not open folder picker: {e}"), true, cx);
                });
            }
            Err(_) => {}
        })
        .detach();
    }

    // ---------------------------------------------------------------------
    // Keyboard actions
    // ---------------------------------------------------------------------

    pub(crate) fn on_quit_action(&mut self, _: &Quit, _w: &mut Window, cx: &mut Context<Self>) {
        cx.quit();
    }

    pub(crate) fn on_commit_action(&mut self, _: &Commit, _w: &mut Window, cx: &mut Context<Self>) {
        if self.modal.is_some() || self.palette_open || self.rebase_plan.is_some() {
            return;
        }
        self.commit(false, cx);
    }

    pub(crate) fn on_refresh_action(
        &mut self,
        _: &Refresh,
        _w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reload(cx);
    }

    pub(crate) fn on_open_repo_action(
        &mut self,
        _: &OpenRepo,
        _w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prompt_open_repo(cx);
    }

    pub(crate) fn on_palette_action(
        &mut self,
        _: &CommandPalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.modal.is_some() || self.rebase_plan.is_some() {
            return;
        }
        self.open_command_palette(window, cx);
    }

    pub(crate) fn on_focus_log_action(
        &mut self,
        _: &FocusLog,
        _w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.modal.is_some() || self.palette_open || self.rebase_plan.is_some() {
            return;
        }
        self.select_tab(Tab::Log, cx);
    }

    pub(crate) fn on_next_tab_action(
        &mut self,
        _: &NextTab,
        _w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let idx = Tab::ALL.iter().position(|t| *t == self.tab).unwrap_or(0);
        self.select_tab(Tab::ALL[(idx + 1) % Tab::ALL.len()], cx);
    }

    pub(crate) fn on_prev_tab_action(
        &mut self,
        _: &PrevTab,
        _w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let idx = Tab::ALL.iter().position(|t| *t == self.tab).unwrap_or(0);
        self.select_tab(Tab::ALL[(idx + Tab::ALL.len() - 1) % Tab::ALL.len()], cx);
    }

    pub(crate) fn on_confirm_modal_action(
        &mut self,
        _: &ConfirmModal,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.palette_open {
            let cmds = self.filtered_palette_commands(cx);
            if let Some(cmd) = cmds.first().copied() {
                self.execute_palette_cmd(cmd, window, cx);
            }
        } else if self.modal.is_some() {
            self.confirm_modal(cx);
        }
    }

    pub(crate) fn on_cancel_modal_action(
        &mut self,
        _: &CancelModal,
        _w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.palette_open {
            self.close_command_palette(cx);
        } else if self.modal.is_some() {
            self.close_modal(cx);
        } else if self.rebase_plan.is_some() {
            self.close_rebase_plan(cx);
        }
    }
}

fn ensure_nonempty(mut files: Vec<FileDiff>, path: &str, note: &str) -> Vec<FileDiff> {
    if files.is_empty() {
        files.push(FileDiff {
            old_path: Some(path.to_string()),
            new_path: Some(path.to_string()),
            note: Some(note.to_string()),
            ..Default::default()
        });
    }
    files
}

fn untracked_diff(root: &Path, path: &str) -> GResult<Vec<FileDiff>> {
    let full = root.join(path);
    let bytes = std::fs::read(&full).map_err(|e| format!("Could not read {path}: {e}"))?;
    let is_binary =
        bytes.iter().take(8192).any(|b| *b == 0) || std::str::from_utf8(&bytes).is_err();
    if is_binary {
        return Ok(vec![FileDiff {
            new_path: Some(path.to_string()),
            is_binary: true,
            is_new: true,
            note: Some("Binary file — no text preview available".into()),
            ..Default::default()
        }]);
    }
    let text = String::from_utf8_lossy(&bytes);
    let truncated = text.len() > 500_000;
    let shown: String = if truncated {
        text.chars().take(200_000).collect()
    } else {
        text.to_string()
    };
    let mut diff = synthesize_untracked(path, &shown);
    if truncated {
        diff.note = Some("This file is large — only the first part is shown".into());
    }
    Ok(vec![diff])
}

fn git_stdout_discard(root: &Path, path: &str) -> GResult<()> {
    git::git_stdout(root, &["restore", "--worktree", "--", path]).map(|_| ())
}

fn gh_pr_checkout(root: &Path, number: u64) -> GResult<String> {
    let out = std::process::Command::new("gh")
        .args(["pr", "checkout", &number.to_string()])
        .current_dir(root)
        .env("LC_ALL", "C")
        .output()
        .map_err(|e| format!("Could not run gh: {e}"))?;
    if out.status.success() {
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Ok(if !stdout.is_empty() { stdout } else { stderr })
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() {
            "gh pr checkout failed".into()
        } else {
            err
        })
    }
}

/// Assign commits to graph lanes. This is a presentation-oriented lane layout:
/// each commit gets a dot in one lane and edges connect to the lanes holding its
/// parents (merges fan out horizontally).
pub(crate) fn compute_graph(commits: &[LogCommit]) -> Vec<GraphRow> {
    let mut active: Vec<Option<String>> = Vec::new();
    let mut out = Vec::with_capacity(commits.len());
    for c in commits {
        while matches!(active.last(), Some(None)) {
            active.pop();
        }
        let top: Vec<bool> = active.iter().map(|x| x.is_some()).collect();
        let lane = if let Some(l) = active
            .iter()
            .position(|x| x.as_deref() == Some(c.oid.as_str()))
        {
            l
        } else if let Some(l) = active.iter().position(|x| x.is_none()) {
            l
        } else {
            active.push(None);
            active.len() - 1
        };
        active[lane] = None;

        let mut parents_lanes: Vec<usize> = Vec::new();
        for (pi, p) in c.parents.iter().enumerate() {
            if let Some(l) = active.iter().position(|x| x.as_deref() == Some(p.as_str())) {
                if !parents_lanes.contains(&l) {
                    parents_lanes.push(l);
                }
            } else if pi == 0 {
                active[lane] = Some(p.clone());
                if !parents_lanes.contains(&lane) {
                    parents_lanes.push(lane);
                }
            } else {
                let l = if let Some(l) = active.iter().position(|x| x.is_none()) {
                    l
                } else {
                    active.push(None);
                    active.len() - 1
                };
                active[l] = Some(p.clone());
                if !parents_lanes.contains(&l) {
                    parents_lanes.push(l);
                }
            }
        }

        let mut num_lanes = top.len().max(active.len()).max(lane + 1);
        for p in &parents_lanes {
            num_lanes = num_lanes.max(p + 1);
        }
        let mut bottom: Vec<bool> = active.iter().take(num_lanes).map(|x| x.is_some()).collect();
        while matches!(active.last(), Some(None)) {
            active.pop();
        }
        bottom.truncate(active.len());

        out.push(GraphRow {
            lane,
            top,
            bottom,
            parents: parents_lanes,
            num_lanes,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(oid: &str, parents: &[&str]) -> LogCommit {
        LogCommit {
            oid: oid.into(),
            parents: parents.iter().map(|p| p.to_string()).collect(),
            ..Default::default()
        }
    }

    #[::core::prelude::v1::test]
    fn linear_history_stays_in_one_lane() {
        let log = vec![commit("c", &["b"]), commit("b", &["a"]), commit("a", &[])];
        let g = compute_graph(&log);
        assert!(g.iter().all(|r| r.lane == 0));
        assert_eq!(g[0].parents, vec![0]);
        assert!(g[2].parents.is_empty());
        assert_eq!(g[0].num_lanes, 1);
    }

    #[::core::prelude::v1::test]
    fn a_merge_opens_a_second_lane_and_joins_it() {
        let log = vec![
            commit("m", &["a", "b"]),
            commit("a", &["c"]),
            commit("b", &["c"]),
            commit("c", &[]),
        ];
        let g = compute_graph(&log);
        assert_eq!(g[0].lane, 0);
        assert_eq!(g[0].parents, vec![0, 1]);
        assert_eq!(g[1].lane, 0);
        assert_eq!(g[2].lane, 1);
        assert_eq!(g[2].parents, vec![0]);
        assert_eq!(g[3].lane, 0);
    }
}
