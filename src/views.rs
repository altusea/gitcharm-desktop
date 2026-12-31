//! Rendering for GitCharm Desktop. Uses GPUI's declarative element tree,
//! Tailwind-style styling and a uniform-list-backed log for large histories.

use chrono::{DateTime, Local};

use gpui::prelude::*;
use gpui::*;

use crate::diff::{DiffLine, FileDiff, LineKind};
use crate::git;
use crate::git::{BranchInfo, FileChange, PullRequestInfo};
use crate::highlight::{Span, TokenKind};
use crate::state;
use crate::theme;

use crate::app::{DiffSelection, GitCharmApp, GraphRow, RebaseAction, Tab};

impl Render for GitCharmApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.render_root(window, cx)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BtnKind {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

fn btn_kind_colors(kind: BtnKind) -> (u32, u32, u32, u32) {
    // background, foreground, border, hover-background
    match kind {
        BtnKind::Primary => (theme::ACCENT, 0xFFFFFF, theme::ACCENT, 0x4A80F2),
        BtnKind::Secondary => (
            theme::BG_PANEL_ALT,
            theme::TEXT,
            theme::BORDER,
            theme::BG_HOVER,
        ),
        BtnKind::Ghost => (
            theme::BG_PANEL,
            theme::TEXT_MUTED,
            theme::BG_PANEL,
            theme::BG_HOVER,
        ),
        BtnKind::Danger => (theme::BG_PANEL, theme::RED, theme::BG_PANEL, theme::RED_BG),
    }
}

fn btn_kind_colors_alt(kind: BtnKind, surface: u32) -> (u32, u32, u32, u32) {
    if kind == BtnKind::Ghost {
        (surface, theme::TEXT_MUTED, surface, theme::BG_HOVER)
    } else if kind == BtnKind::Danger {
        (surface, theme::RED, surface, theme::RED_BG)
    } else {
        btn_kind_colors(kind)
    }
}

/// A compact JetBrains-style button. The returned element is stateful so the
/// caller can attach an `on_click` listener.
fn btn(id: impl Into<ElementId>, label: impl Into<SharedString>, kind: BtnKind) -> Stateful<Div> {
    btn_on(id, label, kind, theme::BG_PANEL, 26.0, 12.0, 10.0)
}

fn btn_on(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    kind: BtnKind,
    surface: u32,
    height: f32,
    font_size: f32,
    pad_x: f32,
) -> Stateful<Div> {
    let (bg, fg, border, hover) = btn_kind_colors_alt(kind, surface);
    let label: String = label.into().to_string();
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .h(px(height))
        .px(px(pad_x))
        .rounded(px(5.))
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .text_size(px(font_size))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(move |s| s.bg(rgb(hover)))
        .child(label)
}

fn btn_small(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    kind: BtnKind,
) -> Stateful<Div> {
    btn_on(id, label, kind, theme::BG_PANEL, 22.0, 11.0, 7.0)
}

fn btn_small_on(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    kind: BtnKind,
    surface: u32,
) -> Stateful<Div> {
    btn_on(id, label, kind, surface, 22.0, 11.0, 7.0)
}

fn icon_btn(id: impl Into<ElementId>, glyph: impl Into<SharedString>) -> Stateful<Div> {
    let glyph: String = glyph.into().to_string();
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .w(px(26.))
        .h(px(26.))
        .rounded(px(5.))
        .text_color(rgb(theme::TEXT_MUTED))
        .text_size(px(14.))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(theme::BG_HOVER)).text_color(rgb(theme::TEXT)))
        .child(glyph)
}

fn chip(label: impl Into<SharedString>, bg: u32, fg: u32) -> Div {
    let label: String = label.into().to_string();
    div()
        .flex()
        .items_center()
        .gap(px(2.))
        .px(px(5.))
        .py(px(1.))
        .rounded(px(3.))
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .text_size(px(10.))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .child(label)
}

fn section_label(text: impl Into<SharedString>, color: u32) -> Div {
    let text: String = text.into().to_string();
    div()
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(color))
        .child(text)
}

fn muted(text: impl Into<SharedString>) -> Div {
    let text: String = text.into().to_string();
    div()
        .text_size(px(11.))
        .text_color(rgb(theme::TEXT_MUTED))
        .child(text)
}

fn divider_h() -> Div {
    div()
        .w_full()
        .h(px(1.))
        .bg(rgb(theme::BORDER_SOFT))
        .flex_shrink_0()
}

fn checkbox(checked: bool) -> Div {
    let base = div()
        .flex()
        .items_center()
        .justify_center()
        .w(px(15.))
        .h(px(15.))
        .flex_shrink_0()
        .rounded(px(3.))
        .border_1()
        .border_color(rgb(if checked {
            theme::ACCENT
        } else {
            theme::BORDER
        }))
        .bg(rgb(if checked {
            theme::ACCENT
        } else {
            theme::BG_INPUT
        }));
    if checked {
        base.text_color(rgb(0xFFFFFF))
            .text_size(px(10.))
            .font_weight(FontWeight::BOLD)
            .child("✓")
    } else {
        base
    }
}

fn status_color(status: char) -> u32 {
    match status {
        'M' => theme::YELLOW,
        'A' | '?' => theme::GREEN,
        'D' => theme::RED,
        'R' => theme::BLUE,
        'C' => theme::CYAN,
        'U' | '!' => theme::ORANGE,
        'T' => theme::PURPLE,
        _ => theme::TEXT_MUTED,
    }
}

fn status_text(change: &FileChange) -> &'static str {
    if change.untracked {
        return "U";
    }
    match change.status {
        'M' => "M",
        'A' => "A",
        'D' => "D",
        'R' => "R",
        'C' => "C",
        'U' => "!",
        'T' => "T",
        _ => "·",
    }
}

fn conflict_status_text() -> &'static str {
    "!"
}

fn split_path(path: &str) -> (String, String) {
    match path.rsplit_once('/') {
        Some((dir, name)) => (name.to_string(), format!("{dir}/")),
        None => (path.to_string(), String::new()),
    }
}

fn clip_chars(s: &str, max: usize) -> String {
    if s.chars().count() > max {
        let mut t: String = s.chars().take(max).collect();
        t.push('…');
        t
    } else {
        s.to_string()
    }
}

fn pretty_date(iso: &str) -> String {
    if iso.is_empty() {
        return String::new();
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(iso) {
        return dt
            .with_timezone(&Local)
            .format("%Y-%m-%d %H:%M")
            .to_string();
    }
    iso.chars().take(16).collect()
}

fn short_date(iso: &str) -> String {
    if iso.is_empty() {
        return String::new();
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(iso) {
        return dt.with_timezone(&Local).format("%Y-%m-%d").to_string();
    }
    iso.chars().take(10).collect()
}

impl GitCharmApp {
    fn render_root(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let body: AnyElement = if self.repos.is_empty() {
            self.render_welcome(cx).into_any_element()
        } else {
            self.render_workspace(cx).into_any_element()
        };

        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(rgb(theme::BG_APP))
            .text_color(rgb(theme::TEXT))
            .key_context("GitCharm")
            .on_action(cx.listener(Self::on_quit_action))
            .on_action(cx.listener(Self::on_commit_action))
            .on_action(cx.listener(Self::on_refresh_action))
            .on_action(cx.listener(Self::on_open_repo_action))
            .on_action(cx.listener(Self::on_palette_action))
            .on_action(cx.listener(Self::on_focus_log_action))
            .on_action(cx.listener(Self::on_next_tab_action))
            .on_action(cx.listener(Self::on_prev_tab_action))
            .on_action(cx.listener(Self::on_confirm_modal_action))
            .on_action(cx.listener(Self::on_cancel_modal_action))
            .child(self.render_header(cx))
            .children(self.render_state_banner(cx))
            .child(body)
            .children(self.render_toast(cx))
            .children(self.render_rebase_plan(cx))
            .children(self.render_modal(window, cx))
            .children(self.render_palette(window, cx))
            .into_any_element()
    }

    fn render_workspace(&mut self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(self.render_commit_panel(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(self.render_tab_bar(cx))
                    .child(self.render_current_tab(cx)),
            )
            .into_any_element()
    }

    fn render_header(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let mut header = div()
            .h(px(50.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(7.))
            .px(px(12.))
            .bg(rgb(theme::BG_HEADER))
            .border_b_1()
            .border_color(rgb(theme::BORDER));

        header = header.child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .mr(px(2.))
                .child(
                    div()
                        .text_color(rgb(theme::ACCENT))
                        .text_size(px(17.))
                        .font_weight(FontWeight::BOLD)
                        .child("◆"),
                )
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::BOLD)
                        .child("GitCharm"),
                ),
        );

        if self.repos.is_empty() {
            header = header.child(div().flex_1()).child(
                btn("header-open-empty", "Open Repository…", BtnKind::Primary).on_click(
                    cx.listener(|this, _: &ClickEvent, _w, cx| this.prompt_open_repo(cx)),
                ),
            );
            return header.into_any_element();
        }

        let repos = self.repos.clone();
        let active = self.active_repo;
        for (i, path) in repos.iter().enumerate() {
            let name = git::repo_name(path);
            let is_active = i == active;
            let el = div()
                .id(format!("repo-pill-{i}"))
                .flex()
                .items_center()
                .gap(px(5.))
                .h(px(28.))
                .px(px(9.))
                .rounded(px(5.))
                .border_1()
                .border_color(rgb(if is_active {
                    theme::ACCENT_SOFT
                } else {
                    theme::BORDER_SOFT
                }))
                .bg(rgb(if is_active {
                    theme::BG_SELECTED_SOFT
                } else {
                    theme::BG_PANEL
                }))
                .text_size(px(12.))
                .text_color(rgb(if is_active {
                    theme::TEXT
                } else {
                    theme::TEXT_MUTED
                }))
                .font_weight(if is_active {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .cursor_pointer()
                .hover(|s| s.bg(rgb(theme::BG_HOVER)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| this.switch_repo(i, cx)))
                .child(div().text_color(rgb(theme::YELLOW)).child("▣"))
                .child(clip_chars(&name, 22));
            header = header.child(el);
        }

        // Current branch pill.
        let branch_label = self.status.branch_label();
        let detached = self.status.detached;
        header = header.child(
            div()
                .id("header-branch")
                .flex()
                .items_center()
                .gap(px(5.))
                .h(px(28.))
                .px(px(9.))
                .rounded(px(5.))
                .text_color(rgb(if detached {
                    theme::YELLOW
                } else {
                    theme::GREEN
                }))
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .hover(|s| s.bg(rgb(theme::BG_HOVER)))
                .on_click(
                    cx.listener(|this, _: &ClickEvent, _w, cx| this.select_tab(Tab::Branches, cx)),
                )
                .child("⑂")
                .child(clip_chars(&branch_label, 32)),
        );

        if self.status.ahead > 0 || self.status.behind > 0 {
            header = header.child(chip(
                format!("↑{} ↓{}", self.status.ahead, self.status.behind),
                theme::BG_PANEL,
                theme::TEXT_MUTED,
            ));
        }
        if self.status.state.is_some() {
            header = header.child(chip(
                self.status.state.clone().unwrap_or_default(),
                theme::YELLOW_BG,
                theme::YELLOW,
            ));
        }

        if let Some(busy) = self.busy.clone() {
            header = header.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .ml(px(4.))
                    .text_size(px(11.))
                    .text_color(rgb(theme::ACCENT))
                    .child("◌")
                    .child(clip_chars(&busy, 28)),
            );
        }

        let undo_available = self.busy.is_none()
            && self.status.state.is_none()
            && self.status.is_clean()
            && self.undo_plan.is_some();

        header = header.child(div().flex_1());
        header =
            header
                .child(
                    btn("header-undo", "Undo", BtnKind::Secondary)
                        .when(undo_available, |b| {
                            b.on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.prompt_undo_last(window, cx)
                            }))
                        })
                        .when(!undo_available, |b| b.opacity(0.45)),
                )
                .child(
                    btn("header-fetch", "Fetch", BtnKind::Secondary)
                        .when(self.busy.is_none(), |b| {
                            b.on_click(cx.listener(|this, _: &ClickEvent, _w, cx| this.fetch(cx)))
                        })
                        .when(self.busy.is_some(), |b| b.opacity(0.5)),
                )
                .child(
                    btn("header-pull", "Pull", BtnKind::Secondary)
                        .when(self.busy.is_none(), |b| {
                            b.on_click(cx.listener(|this, _: &ClickEvent, _w, cx| this.pull(cx)))
                        })
                        .when(self.busy.is_some(), |b| b.opacity(0.5)),
                )
                .child(
                    btn("header-push", "Push", BtnKind::Secondary)
                        .when(self.busy.is_none(), |b| {
                            b.on_click(cx.listener(|this, _: &ClickEvent, _w, cx| this.push(cx)))
                        })
                        .when(self.busy.is_some(), |b| b.opacity(0.5)),
                )
                .child(
                    btn("header-sync", "Sync", BtnKind::Primary)
                        .when(self.busy.is_none(), |b| {
                            b.on_click(cx.listener(|this, _: &ClickEvent, _w, cx| this.sync(cx)))
                        })
                        .when(self.busy.is_some(), |b| b.opacity(0.5)),
                )
                .child(
                    icon_btn("header-refresh", "↻")
                        .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| this.reload(cx))),
                )
                .child(icon_btn("header-palette", "⌘K").on_click(cx.listener(
                    |this, _: &ClickEvent, window, cx| this.open_command_palette(window, cx),
                )))
                .child(btn("header-open", "Open…", BtnKind::Secondary).on_click(
                    cx.listener(|this, _: &ClickEvent, _w, cx| this.prompt_open_repo(cx)),
                ));

        header.into_any_element()
    }

    fn render_state_banner(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let state = self.status.state.clone()?;
        let conflicts = self.status.conflicts.len();
        let message = if conflicts > 0 {
            format!(
                "{state} IN PROGRESS — {conflicts} conflicted file{} · resolve them, then stage and continue",
                if conflicts == 1 { "" } else { "s" }
            )
        } else if state == "MERGING" {
            format!("{state} IN PROGRESS — all conflicts resolved. Commit to conclude the merge.")
        } else {
            format!("{state} IN PROGRESS — no conflicts remaining. Continue or abort.")
        };
        let mut banner = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .h(px(34.))
            .flex_shrink_0()
            .px(px(14.))
            .bg(rgb(theme::YELLOW_BG))
            .border_b_1()
            .border_color(rgb(theme::BORDER))
            .text_size(px(12.))
            .text_color(rgb(theme::YELLOW))
            .child("⚠")
            .child(message)
            .child(div().flex_1());

        if conflicts == 0 && state != "MERGING" {
            let s = state.clone();
            banner = banner.child(
                btn_small("banner-continue", "Continue", BtnKind::Primary).on_click(cx.listener(
                    move |this, _: &ClickEvent, _w, cx| this.continue_operation(s.clone(), cx),
                )),
            );
        }
        let s = state.clone();
        banner = banner.child(
            btn_small("banner-abort", "Abort", BtnKind::Danger).on_click(cx.listener(
                move |this, _: &ClickEvent, window, cx| this.abort_operation(s.clone(), window, cx),
            )),
        );
        Some(banner.into_any_element())
    }

    fn render_toast(&mut self, _cx: &mut Context<Self>) -> Option<AnyElement> {
        let toast = self.toast.as_ref()?;
        let (border, bg, glyph) = if toast.error {
            (theme::RED, theme::RED_BG, "✕")
        } else {
            (theme::GREEN, theme::GREEN_BG, "✓")
        };
        Some(
            div()
                .absolute()
                .bottom(px(40.))
                .right(px(18.))
                .max_w(px(620.))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .py(px(8.))
                .rounded(px(6.))
                .border_1()
                .border_color(rgb(border))
                .bg(rgb(bg))
                .text_color(rgb(theme::TEXT))
                .text_size(px(12.))
                .child(div().text_color(rgb(border)).child(glyph))
                .child(clip_chars(&toast.text, 700))
                .into_any_element(),
        )
    }

    fn render_tab_bar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let mut bar = div()
            .h(px(38.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(2.))
            .px(px(8.))
            .bg(rgb(theme::BG_PANEL))
            .border_b_1()
            .border_color(rgb(theme::BORDER_SOFT));

        for tab in Tab::ALL {
            let active = self.tab == tab;
            let count = match tab {
                Tab::Changes => self.status.change_count(),
                Tab::Files => self.repo_files.len(),
                Tab::Stash => self.stashes.len(),
                Tab::PullRequests => self.prs.as_ref().map(|p| p.len()).unwrap_or(0),
                _ => 0,
            };
            let mut item = div()
                .id(format!("tab-{tab:?}"))
                .flex()
                .items_center()
                .gap(px(5.))
                .h(px(38.))
                .px(px(11.))
                .bg(rgb(if active {
                    theme::BG_PANEL_ALT
                } else {
                    theme::BG_PANEL
                }))
                .border_b_1()
                .border_color(rgb(if active {
                    theme::ACCENT
                } else {
                    theme::BG_PANEL
                }))
                .text_size(px(12.))
                .font_weight(if active {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .text_color(rgb(if active {
                    theme::TEXT
                } else {
                    theme::TEXT_MUTED
                }))
                .cursor_pointer()
                .hover(|s| s.text_color(rgb(theme::TEXT)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| this.select_tab(tab, cx)))
                .child(
                    div()
                        .text_color(rgb(if active {
                            theme::ACCENT
                        } else {
                            theme::TEXT_DIM
                        }))
                        .child(tab.glyph()),
                )
                .child(tab.label());
            if count > 0 {
                item = item.child(chip(count.to_string(), theme::BG_HOVER, theme::TEXT_MUTED));
            }
            bar = bar.child(item);
        }
        bar.into_any_element()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChangeGroup {
    Conflict,
    Staged,
    Unstaged,
}

fn flag_toggle(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on: bool,
) -> Stateful<Div> {
    let label: String = label.into().to_string();
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(5.))
        .h(px(22.))
        .cursor_pointer()
        .text_size(px(11.))
        .text_color(rgb(if on { theme::TEXT } else { theme::TEXT_MUTED }))
        .child(checkbox(on))
        .child(label)
}

fn group_header(label: &str, count: usize, color: u32, right: Option<AnyElement>) -> AnyElement {
    let mut row = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .h(px(28.))
        .px(px(6.))
        .mt(px(5.))
        .child(section_label(label, color))
        .child(
            div()
                .text_size(px(10.))
                .text_color(rgb(theme::TEXT_DIM))
                .child(count.to_string()),
        );
    if let Some(action) = right {
        row = row.child(div().flex_1()).child(action);
    }
    row.into_any_element()
}

impl GitCharmApp {
    fn render_commit_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let status = self.status.clone();
        let amend = self.amend;
        let signoff = self.persisted.settings.signoff;
        let busy = self.busy.is_some();
        let staged_count = status.staged.len();
        let unstaged_count = status.unstaged.len();
        let conflict_count = status.conflicts.len();
        let can_commit = !busy && (staged_count > 0 || amend);

        let mut panel = div()
            .w(px(392.))
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(theme::BG_PANEL))
            .border_r_1()
            .border_color(rgb(theme::BORDER));

        // ----- Header -----
        let changed_text = if status.change_count() == 0 {
            "clean".to_string()
        } else {
            format!(
                "{} file{}",
                status.change_count(),
                if status.change_count() == 1 { "" } else { "s" }
            )
        };
        panel = panel.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(14.))
                .pt(px(12.))
                .pb(px(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Commit"),
                        )
                        .child(chip(changed_text, theme::BG_HOVER, theme::TEXT_MUTED)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .text_size(px(10.))
                        .text_color(rgb(theme::TEXT_DIM))
                        .child("⌘↵"),
                ),
        );

        // ----- Inputs -----
        panel = panel.child(
            div()
                .px(px(12.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(self.commit_summary.clone())
                .child(self.commit_description.clone()),
        );

        // ----- Amend / sign-off toggles -----
        panel =
            panel.child(
                div()
                    .px(px(12.))
                    .pt(px(7.))
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(flag_toggle("toggle-amend", "Amend", amend).on_click(
                        cx.listener(|this, _: &ClickEvent, _w, cx| this.toggle_amend(cx)),
                    ))
                    .child(flag_toggle("toggle-signoff", "Sign-off", signoff).on_click(
                        cx.listener(|this, _: &ClickEvent, _w, cx| this.toggle_signoff(cx)),
                    ))
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(rgb(theme::TEXT_DIM))
                            .child(if amend { "replaces HEAD" } else { "" }),
                    ),
            );

        // ----- Main action buttons -----
        let commit_label = if amend { "Amend Commit" } else { "Commit" };
        panel = panel.child(
            div()
                .px(px(12.))
                .pt(px(8.))
                .flex()
                .items_center()
                .gap(px(6.))
                .child(
                    btn("btn-commit", commit_label, BtnKind::Primary)
                        .flex_1()
                        .opacity(if can_commit { 1.0 } else { 0.45 })
                        .on_click(
                            cx.listener(|this, _: &ClickEvent, _w, cx| this.commit(false, cx)),
                        ),
                )
                .child(
                    btn("btn-commit-push", "Commit & Push", BtnKind::Secondary)
                        .flex_shrink_0()
                        .opacity(if can_commit { 1.0 } else { 0.45 })
                        .on_click(
                            cx.listener(|this, _: &ClickEvent, _w, cx| this.commit(true, cx)),
                        ),
                ),
        );

        if staged_count == 0 && (unstaged_count > 0 || conflict_count > 0) {
            panel = panel.child(
                div()
                    .px(px(12.))
                    .pt(px(7.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(theme::YELLOW))
                            .child("No staged changes."),
                    )
                    .child(
                        btn_small("hint-stage-all", "Stage All", BtnKind::Ghost).on_click(
                            cx.listener(|this, _: &ClickEvent, _w, cx| this.stage_all(cx)),
                        ),
                    ),
            );
        }

        // ----- Quick stash row -----
        if !status.is_clean() && !busy {
            panel = panel.child(
                div()
                    .px(px(12.))
                    .pt(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        btn_small("commit-panel-stash", "Stash changes…", BtnKind::Ghost).on_click(
                            cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.open_stash_modal(window, cx)
                            }),
                        ),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(rgb(theme::TEXT_DIM))
                            .child("incl. untracked"),
                    ),
            );
        }

        panel = panel.child(
            div()
                .h(px(1.))
                .flex_shrink_0()
                .w_full()
                .bg(rgb(theme::BORDER_SOFT)),
        );

        // ----- File lists -----
        let mut rows: Vec<AnyElement> = Vec::new();

        if conflict_count > 0 {
            rows.push(group_header(
                "CONFLICTS",
                conflict_count,
                theme::ORANGE,
                None,
            ));
            let conflicts = status.conflicts.clone();
            for (idx, change) in conflicts.iter().enumerate() {
                let selected = matches!(
                    &self.diff_selection,
                    Some(DiffSelection::Conflict(p)) if p == &change.path
                );
                rows.push(self.render_change_row(ChangeGroup::Conflict, idx, change, selected, cx));
            }
        }

        if staged_count > 0 {
            rows.push(group_header(
                "STAGED CHANGES",
                staged_count,
                theme::GREEN,
                Some(
                    btn_small_on(
                        "unstage-all",
                        "Unstage All",
                        BtnKind::Ghost,
                        theme::BG_PANEL,
                    )
                    .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| this.unstage_all(cx)))
                    .into_any_element(),
                ),
            ));
            let staged = status.staged.clone();
            for (idx, change) in staged.iter().enumerate() {
                let selected = matches!(
                    &self.diff_selection,
                    Some(DiffSelection::Staged(p)) if p == &change.path
                );
                rows.push(self.render_change_row(ChangeGroup::Staged, idx, change, selected, cx));
            }
        }

        if unstaged_count > 0 {
            rows.push(group_header(
                "CHANGES",
                unstaged_count,
                theme::YELLOW,
                Some(
                    btn_small_on("stage-all", "Stage All", BtnKind::Ghost, theme::BG_PANEL)
                        .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| this.stage_all(cx)))
                        .into_any_element(),
                ),
            ));
            let unstaged = status.unstaged.clone();
            for (idx, change) in unstaged.iter().enumerate() {
                let selected = matches!(
                    &self.diff_selection,
                    Some(DiffSelection::Unstaged(p)) if p == &change.path
                );
                rows.push(self.render_change_row(ChangeGroup::Unstaged, idx, change, selected, cx));
            }
        }

        if rows.is_empty() {
            let mut empty = div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.))
                .pt(px(38.))
                .px(px(18.))
                .text_center();
            if status.initial {
                empty = empty
                    .child(
                        div()
                            .text_size(px(26.))
                            .text_color(rgb(theme::TEXT_DIM))
                            .child("◇"),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .child("No commits yet"),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(theme::TEXT_MUTED))
                            .child("Stage some files to create the first commit."),
                    );
            } else {
                empty = empty
                    .child(
                        div()
                            .text_size(px(26.))
                            .text_color(rgb(theme::GREEN))
                            .child("✓"),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .child("Working tree clean"),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(theme::TEXT_MUTED))
                            .child("You have no local changes."),
                    )
                    .child(div().h(px(4.)));
                if status.ahead > 0 {
                    empty = empty.child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(theme::ACCENT))
                            .child(format!("{} commit(s) ready to push", status.ahead)),
                    );
                } else if status.upstream.is_none() {
                    empty = empty.child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(theme::TEXT_MUTED))
                            .child("This branch is not published yet."),
                    );
                }
                if status.upstream.is_none() && !busy {
                    empty = empty.child(
                        btn_small("empty-publish", "Publish Branch", BtnKind::Primary)
                            .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| this.push(cx))),
                    );
                }
            }
            rows.push(empty.into_any_element());
        }

        panel = panel.child(
            div()
                .id("commit-files-scroll")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .px(px(6.))
                .pb(px(10.))
                .children(rows),
        );

        // Footer status hint.
        panel = panel.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .flex_shrink_0()
                .h(px(25.))
                .px(px(12.))
                .border_t_1()
                .border_color(rgb(theme::BORDER_SOFT))
                .text_size(px(10.))
                .text_color(rgb(theme::TEXT_DIM))
                .child(format!(
                    "{} staged · {} unstaged",
                    staged_count, unstaged_count
                ))
                .child(if let Some(up) = &status.upstream {
                    clip_chars(up, 32)
                } else {
                    "no upstream".into()
                }),
        );

        panel.into_any_element()
    }

    fn render_change_row(
        &self,
        group: ChangeGroup,
        idx: usize,
        change: &FileChange,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let path = change.path.clone();
        let (file_name, dir) = split_path(&path);
        let id = format!("change-{group:?}-{idx}");
        let bg = if selected {
            theme::BG_SELECTED_SOFT
        } else {
            theme::BG_PANEL
        };

        let select_path = path.clone();
        let select_group = group;
        let mut row = div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(27.))
            .px(px(5.))
            .rounded(px(4.))
            .bg(rgb(bg))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(theme::BG_HOVER)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                let sel = match select_group {
                    ChangeGroup::Conflict => DiffSelection::Conflict(select_path.clone()),
                    ChangeGroup::Staged => DiffSelection::Staged(select_path.clone()),
                    ChangeGroup::Unstaged => DiffSelection::Unstaged(select_path.clone()),
                };
                this.select_change(sel, cx);
            }));

        match group {
            ChangeGroup::Conflict => {
                row = row.child(
                    div()
                        .w(px(15.))
                        .flex_shrink_0()
                        .flex()
                        .justify_center()
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(theme::ORANGE))
                        .child(conflict_status_text()),
                );
            }
            _ => {
                let is_staged = group == ChangeGroup::Staged;
                let cb_path = path.clone();
                let cb_id = format!("change-cb-{group:?}-{idx}");
                row = row.child(
                    div()
                        .id(cb_id)
                        .flex()
                        .flex_shrink_0()
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                            this.toggle_stage_for_row(cb_path.clone(), is_staged, cx);
                            cx.stop_propagation();
                        }))
                        .child(checkbox(is_staged)),
                );
            }
        }

        row = row.child(
            div()
                .w(px(14.))
                .flex_shrink_0()
                .text_center()
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(status_color(change.display_status())))
                .child(if group == ChangeGroup::Conflict {
                    "!"
                } else {
                    status_text(change)
                }),
        );

        let dir_short = clip_chars(&dir, 30);
        let orig = change.orig_path.clone();
        row = row.child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(theme::TEXT))
                        .whitespace_nowrap()
                        .child(file_name),
                )
                .when(!dir_short.is_empty(), |s| {
                    s.child(
                        div()
                            .text_size(px(10.5))
                            .text_color(rgb(theme::TEXT_DIM))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .child(dir_short),
                    )
                })
                .when(orig.is_some(), |s| {
                    s.child(
                        div()
                            .text_size(px(10.))
                            .text_color(rgb(theme::TEXT_DIM))
                            .whitespace_nowrap()
                            .child(format!("← {}", orig.clone().unwrap_or_default())),
                    )
                }),
        );

        row.into_any_element()
    }
}

fn diff_stats(files: &[FileDiff]) -> (usize, usize) {
    let mut add = 0;
    let mut del = 0;
    for f in files {
        add += f.additions;
        del += f.deletions;
    }
    (add, del)
}

fn stat_card(label: &str, value: String, sub: String) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .w(px(210.))
        .p(px(12.))
        .rounded(px(7.))
        .bg(rgb(theme::BG_PANEL))
        .border_1()
        .border_color(rgb(theme::BORDER_SOFT))
        .child(section_label(label, theme::TEXT_DIM))
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(theme::TEXT))
                .child(clip_chars(&value, 30)),
        )
        .child(
            div()
                .text_size(px(11.))
                .text_color(rgb(theme::TEXT_MUTED))
                .child(clip_chars(&sub, 48)),
        )
        .into_any_element()
}

fn token_color(kind: TokenKind) -> u32 {
    match kind {
        TokenKind::Text => theme::TEXT,
        TokenKind::Keyword => theme::SYN_KEYWORD,
        TokenKind::Type => theme::SYN_TYPE,
        TokenKind::Constant => theme::SYN_CONSTANT,
        TokenKind::Variable => theme::SYN_VARIABLE,
        TokenKind::String => theme::SYN_STRING,
        TokenKind::Number => theme::SYN_NUMBER,
        TokenKind::Comment => theme::SYN_COMMENT,
        TokenKind::Function => theme::SYN_FUNCTION,
        TokenKind::Property => theme::SYN_PROPERTY,
        TokenKind::Tag => theme::SYN_TAG,
        TokenKind::Attribute => theme::SYN_ATTRIBUTE,
        TokenKind::Operator => theme::SYN_OPERATOR,
        TokenKind::Punctuation => theme::SYN_PUNCTUATION,
        TokenKind::Heading => theme::SYN_HEADING,
        TokenKind::Link => theme::SYN_LINK,
        TokenKind::Emphasis => theme::SYN_EMPHASIS,
        TokenKind::Marker => theme::SYN_MARKER,
        TokenKind::Code => theme::SYN_CODE,
        TokenKind::Added => theme::GREEN,
        TokenKind::Removed => theme::RED,
        TokenKind::Header => theme::SYN_HEADING,
    }
}

fn token_is_bold(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Heading | TokenKind::Emphasis | TokenKind::Keyword | TokenKind::Header
    )
}

fn token_is_italic(kind: TokenKind) -> bool {
    matches!(kind, TokenKind::Comment | TokenKind::Emphasis)
}

fn format_file_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn reader_line_row(line_no: usize, spans: &[Span], gutter_w: f32, content_w: f32) -> AnyElement {
    let mut code = div()
        .flex()
        .items_start()
        .flex_1()
        .min_w_0()
        .whitespace_nowrap()
        .font_family("Menlo")
        .text_size(px(12.));
    for span in spans {
        let mut el = div()
            .flex_shrink_0()
            .text_color(rgb(token_color(span.kind)))
            .child(span.text.clone());
        if token_is_bold(span.kind) {
            el = el.font_weight(FontWeight::BOLD);
        }
        if token_is_italic(span.kind) {
            el = el.italic();
        }
        code = code.child(el);
    }
    div()
        .flex()
        .items_start()
        .w_full()
        .min_w(px(content_w))
        .min_h(px(20.))
        .font_family("Menlo")
        .text_size(px(12.))
        .child(
            div()
                .w(px(gutter_w))
                .flex_shrink_0()
                .pr(px(10.))
                .text_right()
                .text_size(px(10.5))
                .text_color(rgb(theme::DIFF_CONTEXT_NO))
                .child(line_no.to_string()),
        )
        .child(code)
        .into_any_element()
}

fn diff_line_row(line: &DiffLine) -> AnyElement {
    let (bg, marker, marker_color) = match line.kind {
        LineKind::Add => (theme::DIFF_ADD_BG, "+", theme::GREEN),
        LineKind::Remove => (theme::DIFF_DEL_BG, "-", theme::RED),
        LineKind::Context => (theme::BG_APP, " ", theme::TEXT_DIM),
    };
    let old = line.old_no.map(|n| n.to_string()).unwrap_or_default();
    let new = line.new_no.map(|n| n.to_string()).unwrap_or_default();
    let text = line.text.replace('\t', "    ");
    div()
        .flex()
        .items_center()
        .w_full()
        .min_h(px(19.))
        .bg(rgb(bg))
        .font_family("Menlo")
        .text_size(px(11.5))
        .child(
            div()
                .w(px(42.))
                .flex_shrink_0()
                .pr(px(7.))
                .text_right()
                .text_size(px(10.5))
                .text_color(rgb(theme::DIFF_CONTEXT_NO))
                .child(old),
        )
        .child(
            div()
                .w(px(42.))
                .flex_shrink_0()
                .pr(px(7.))
                .text_right()
                .text_size(px(10.5))
                .text_color(rgb(theme::DIFF_CONTEXT_NO))
                .child(new),
        )
        .child(
            div()
                .w(px(14.))
                .flex_shrink_0()
                .text_color(rgb(marker_color))
                .font_weight(FontWeight::BOLD)
                .child(marker),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_color(rgb(if line.kind == LineKind::Context {
                    theme::TEXT
                } else {
                    theme::TEXT
                }))
                .child(text),
        )
        .into_any_element()
}

impl GitCharmApp {
    fn render_diff_header(&self, sel: &DiffSelection, cx: &mut Context<Self>) -> AnyElement {
        let (title, subtitle, status_chip, path_for_open) = match sel {
            DiffSelection::Staged(p) => {
                let change = self.status.staged.iter().find(|c| &c.path == p);
                (
                    p.clone(),
                    "Staged changes in the index".to_string(),
                    change.map(status_text).unwrap_or("M"),
                    Some((p.clone(), false)),
                )
            }
            DiffSelection::Unstaged(p) => {
                let change = self.status.unstaged.iter().find(|c| &c.path == p);
                (
                    p.clone(),
                    if change.map(|c| c.untracked).unwrap_or(false) {
                        "Untracked file".to_string()
                    } else {
                        "Unstaged changes in the working tree".to_string()
                    },
                    change.map(status_text).unwrap_or("M"),
                    Some((p.clone(), true)),
                )
            }
            DiffSelection::Conflict(p) => (
                p.clone(),
                "Merge conflict — resolve the markers on both sides, then stage the file".into(),
                "!",
                Some((p.clone(), false)),
            ),
            DiffSelection::CommitFile { oid, path } => (
                path.clone(),
                format!("Changes in commit {}", &oid[..oid.len().min(7)]),
                self.details
                    .as_ref()
                    .and_then(|d| d.files.iter().find(|f| &f.path == path))
                    .map(status_text)
                    .unwrap_or("M"),
                None,
            ),
            DiffSelection::Stash { selector } => {
                (selector.clone(), "Stash contents".into(), "S", None)
            }
        };
        let (add, del) = diff_stats(&self.diff_files);
        let (file_name, dir) = split_path(&title);
        let chip_color = status_color(status_chip.chars().next().unwrap_or('M'));

        let mut head = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(16.))
            .pt(px(11.))
            .pb(px(10.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(theme::BORDER_SOFT))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(22.))
                    .h(px(22.))
                    .rounded(px(4.))
                    .bg(rgb(theme::BG_HOVER))
                    .text_color(rgb(chip_color))
                    .text_size(px(11.))
                    .font_weight(FontWeight::BOLD)
                    .child(status_chip.to_string()),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .whitespace_nowrap()
                                    .child(file_name),
                            )
                            .when(!dir.is_empty(), |s| {
                                s.child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(rgb(theme::TEXT_DIM))
                                        .whitespace_nowrap()
                                        .overflow_hidden()
                                        .child(dir),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(11.))
                            .text_color(rgb(theme::TEXT_MUTED))
                            .child(subtitle)
                            .child(div().text_color(rgb(theme::GREEN)).child(format!("+{add}")))
                            .child(div().text_color(rgb(theme::RED)).child(format!("−{del}"))),
                    ),
            );

        // Contextual actions.
        match sel {
            DiffSelection::Staged(p) => {
                let p2 = p.clone();
                head = head.child(
                    btn_small("diff-unstage", "Unstage", BtnKind::Secondary).on_click(cx.listener(
                        move |this, _: &ClickEvent, _w, cx| this.unstage_path(p2.clone(), cx),
                    )),
                );
            }
            DiffSelection::Unstaged(p) => {
                let p2 = p.clone();
                head = head.child(btn_small("diff-stage", "Stage", BtnKind::Primary).on_click(
                    cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        this.stage_path(p2.clone(), cx)
                    }),
                ));
                let untracked = self
                    .status
                    .unstaged
                    .iter()
                    .any(|c| &c.path == p && c.untracked);
                let p3 = p.clone();
                head = head.child(
                    btn_small("diff-discard", "Discard", BtnKind::Danger).on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| {
                            this.discard_path(p3.clone(), untracked, window, cx)
                        },
                    )),
                );
            }
            DiffSelection::Conflict(p) => {
                let p_ours = p.clone();
                let p_theirs = p.clone();
                head = head
                    .child(
                        btn_small("diff-take-ours", "Take Ours", BtnKind::Secondary).on_click(
                            cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                this.resolve_conflict(p_ours.clone(), true, cx)
                            }),
                        ),
                    )
                    .child(
                        btn_small("diff-take-theirs", "Take Theirs", BtnKind::Secondary).on_click(
                            cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                this.resolve_conflict(p_theirs.clone(), false, cx)
                            }),
                        ),
                    );
            }
            _ => {}
        }

        if let Some((path, _untracked)) = &path_for_open {
            let read_path = path.clone();
            let open_path = path.clone();
            head = head
                .child(
                    btn_small("diff-read", "Read", BtnKind::Ghost).on_click(cx.listener(
                        move |this, _: &ClickEvent, _w, cx| {
                            this.open_file_in_reader(read_path.clone(), cx)
                        },
                    )),
                )
                .child(
                    btn_small("diff-open", "Open", BtnKind::Ghost).on_click(cx.listener(
                        move |this, _: &ClickEvent, _w, cx| {
                            this.open_with_default_app(open_path.clone(), cx)
                        },
                    )),
                );
        }

        head.into_any_element()
    }

    fn render_diff_content(&self) -> AnyElement {
        let mut children: Vec<AnyElement> = Vec::new();

        if let Some(err) = &self.diff_error {
            children.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .m(px(16.))
                    .p(px(12.))
                    .rounded(px(6.))
                    .bg(rgb(theme::RED_BG))
                    .text_color(rgb(theme::RED))
                    .text_size(px(12.))
                    .child("✕")
                    .child(clip_chars(err, 1200))
                    .into_any_element(),
            );
        }

        if self.diff_files.is_empty() && self.diff_error.is_none() {
            children.push(
                div()
                    .flex()
                    .flex_1()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(6.))
                    .pt(px(80.))
                    .text_size(px(12.))
                    .text_color(rgb(theme::TEXT_MUTED))
                    .child(
                        div()
                            .text_size(px(22.))
                            .text_color(rgb(theme::TEXT_DIM))
                            .child("∇"),
                    )
                    .child("Select a file to view its diff")
                    .into_any_element(),
            );
        }

        let multi = self.diff_files.len() > 1;
        let max_lines: usize = 2600;
        let total_lines: usize = self
            .diff_files
            .iter()
            .map(|f| f.hunks.iter().map(|h| h.lines.len()).sum::<usize>())
            .sum();
        let mut rendered = 0usize;
        let mut stop = false;

        'outer: for (fi, f) in self.diff_files.iter().enumerate() {
            if multi {
                children.push(diff_file_header(f, fi));
            }
            if f.is_binary {
                children.push(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(14.))
                        .py(px(14.))
                        .text_size(px(12.))
                        .text_color(rgb(theme::TEXT_MUTED))
                        .child("▣")
                        .child(f.note.clone().unwrap_or_else(|| "Binary file".to_string()))
                        .into_any_element(),
                );
            } else if f.hunks.is_empty() {
                children.push(
                    div()
                        .px(px(14.))
                        .py(px(14.))
                        .text_size(px(12.))
                        .text_color(rgb(theme::TEXT_MUTED))
                        .child(
                            f.note
                                .clone()
                                .unwrap_or_else(|| "No textual changes".to_string()),
                        )
                        .into_any_element(),
                );
            }

            if let Some(note) = &f.note {
                if !f.hunks.is_empty() && !f.is_binary {
                    children.push(
                        div()
                            .px(px(14.))
                            .py(px(6.))
                            .text_size(px(11.))
                            .text_color(rgb(theme::YELLOW))
                            .child(note.clone())
                            .into_any_element(),
                    );
                }
            }

            for hunk in &f.hunks {
                if rendered >= max_lines {
                    stop = true;
                    break 'outer;
                }
                children.push(
                    div()
                        .flex()
                        .items_center()
                        .w_full()
                        .h(px(22.))
                        .px(px(8.))
                        .bg(rgb(theme::DIFF_HUNK_BG))
                        .font_family("Menlo")
                        .text_size(px(10.5))
                        .text_color(rgb(theme::TEXT_MUTED))
                        .child(clip_chars(&hunk.header, 200))
                        .into_any_element(),
                );
                for line in &hunk.lines {
                    if rendered >= max_lines {
                        stop = true;
                        break 'outer;
                    }
                    children.push(diff_line_row(line));
                    rendered += 1;
                }
            }
            children.push(div().h(px(8.)).flex_shrink_0().w_full().into_any_element());
        }

        if stop || total_lines > max_lines {
            children.push(
                div()
                    .px(px(14.))
                    .py(px(10.))
                    .mx(px(12.))
                    .my(px(8.))
                    .rounded(px(5.))
                    .bg(rgb(theme::BG_PANEL))
                    .text_size(px(11.))
                    .text_color(rgb(theme::TEXT_MUTED))
                    .child(format!(
                        "Diff truncated: showing {rendered} of {total_lines} lines. Open the file in your editor for the full diff."
                    ))
                    .into_any_element(),
            );
        }

        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .id("diff-scroll")
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .pb(px(40.))
                    .children(children),
            )
            .into_any_element()
    }

    fn render_changes_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let mut root = div().size_full().flex().flex_col().min_h_0().w_full();
        if let Some(sel) = self.diff_selection.clone() {
            root = root
                .child(self.render_diff_header(&sel, cx))
                .child(self.render_diff_content());
        } else {
            root = root.child(self.render_changes_empty(cx));
        }
        root.into_any_element()
    }

    fn render_changes_empty(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let status = self.status.clone();
        let initial = status.initial;
        let clean = status.is_clean();
        let title = if initial {
            "No commits yet"
        } else if clean {
            "Working tree clean"
        } else {
            "Select a changed file"
        };
        let subtitle = if initial {
            "Stage files from the commit panel on the left to create the first commit."
        } else if clean {
            "Everything is committed. Browse the Log, create a branch, or sync with your remote."
        } else {
            "Pick a file in the commit panel to see its diff. Use Stage / Unstage to control what the next commit contains."
        };
        let glyph = if initial {
            "◇"
        } else if clean {
            "✓"
        } else {
            "±"
        };
        let glyph_color = if clean { theme::GREEN } else { theme::ACCENT };
        let upstream = status
            .upstream
            .clone()
            .unwrap_or_else(|| "Not published".into());

        let actions = div()
            .flex()
            .items_center()
            .gap(px(7.))
            .child(
                btn("empty-view-log", "View Log", BtnKind::Primary).on_click(
                    cx.listener(|this, _: &ClickEvent, _w, cx| this.select_tab(Tab::Log, cx)),
                ),
            )
            .when(!self.remotes.is_empty(), |s| {
                s.child(
                    btn("empty-fetch", "Fetch", BtnKind::Secondary)
                        .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| this.fetch(cx))),
                )
            })
            .child(
                btn("empty-new-branch", "New Branch…", BtnKind::Secondary).on_click(cx.listener(
                    |this, _: &ClickEvent, window, cx| this.open_new_branch_modal(None, window, cx),
                )),
            )
            .when(!initial, |s| {
                s.child(
                    btn("empty-new-tag", "New Tag…", BtnKind::Secondary).on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| {
                            let target = this.status.head_oid.clone();
                            if !target.is_empty() {
                                this.open_create_tag_modal(target, window, cx)
                            }
                        },
                    )),
                )
            });

        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(13.))
                    .max_w(px(860.))
                    .px(px(24.))
                    .child(
                        div()
                            .text_size(px(34.))
                            .text_color(rgb(glyph_color))
                            .child(glyph),
                    )
                    .child(
                        div()
                            .text_size(px(19.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(theme::TEXT_MUTED))
                            .text_center()
                            .child(subtitle),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(10.))
                            .mt(px(4.))
                            .child(stat_card(
                                "CURRENT BRANCH",
                                status.branch_label(),
                                upstream.clone(),
                            ))
                            .child(stat_card(
                                "UPSTREAM",
                                upstream,
                                format!("↑{} ahead · ↓{} behind", status.ahead, status.behind),
                            ))
                            .child(stat_card(
                                "HISTORY",
                                format!("{} commits loaded", self.log.len()),
                                format!(
                                    "{} local · {} remote branches · {} tags",
                                    self.local_branches.len(),
                                    self.remote_branches.len(),
                                    self.tags.len()
                                ),
                            ))
                            .child(stat_card(
                                "STASH",
                                format!("{} stashed", self.stashes.len()),
                                "Apply or drop them from the Stash tab".into(),
                            )),
                    )
                    .child(div().h(px(2.)))
                    .child(actions)
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(theme::TEXT_DIM))
                            .child("Tip: ⌘⇧P or ⌘K opens the command palette · ⌘↵ commits"),
                    ),
            )
            .into_any_element()
    }
}

fn diff_file_header(f: &FileDiff, index: usize) -> AnyElement {
    div()
        .id(format!("diff-file-header-{index}"))
        .flex()
        .items_center()
        .gap(px(8.))
        .h(px(30.))
        .px(px(12.))
        .mt(px(8.))
        .bg(rgb(theme::BG_PANEL_ALT))
        .border_t_1()
        .border_b_1()
        .border_color(rgb(theme::BORDER_SOFT))
        .text_size(px(11.5))
        .child(
            div()
                .text_color(rgb(if f.is_deleted {
                    theme::RED
                } else if f.is_new {
                    theme::GREEN
                } else {
                    theme::YELLOW
                }))
                .font_weight(FontWeight::BOLD)
                .child(if f.is_new {
                    "A"
                } else if f.is_deleted {
                    "D"
                } else {
                    "M"
                }),
        )
        .child(
            div()
                .font_family("Menlo")
                .text_size(px(11.))
                .text_color(rgb(theme::TEXT))
                .whitespace_nowrap()
                .child(f.display_path().to_string()),
        )
        .when(
            f.old_path.is_some() && f.new_path.is_some() && f.old_path != f.new_path,
            |s| {
                s.child(
                    div()
                        .text_size(px(10.))
                        .text_color(rgb(theme::TEXT_DIM))
                        .child(format!("from {}", f.old_path.clone().unwrap_or_default())),
                )
            },
        )
        .child(div().flex_1())
        .child(
            div()
                .text_color(rgb(theme::GREEN))
                .child(format!("+{}", f.additions)),
        )
        .child(
            div()
                .text_color(rgb(theme::RED))
                .child(format!("−{}", f.deletions)),
        )
        .into_any_element()
}

fn reflog_action_colors(action: &str) -> (u32, u32) {
    match action {
        "commit" => (theme::GREEN_BG, theme::GREEN),
        "rebase" => (theme::BLUE_BG, theme::BLUE),
        "reset" => (theme::YELLOW_BG, theme::YELLOW),
        "checkout" => (0x1D3B40, theme::CYAN),
        "merge" => (0x332744, theme::PURPLE),
        "cherry-pick" | "revert" => (0x332744, theme::ORANGE),
        _ => (theme::BG_HOVER, theme::TEXT_MUTED),
    }
}

fn ref_chip(label: &str, remote: bool, tag: bool) -> AnyElement {
    let (bg, fg) = if tag {
        (theme::YELLOW_BG, theme::YELLOW)
    } else if remote {
        (theme::BLUE_BG, theme::BLUE)
    } else {
        (theme::GREEN_BG, theme::GREEN)
    };
    chip(label.to_string(), bg, fg).into_any_element()
}

fn graph_rail(row: &GraphRow, row_h: f32) -> AnyElement {
    let col = 11.0f32;
    let num = row.num_lanes.max(1);
    let mut g = div()
        .relative()
        .w(px(num as f32 * col + 2.0))
        .h(px(row_h))
        .flex_shrink_0();

    for (ci, on) in row.top.iter().enumerate() {
        if *on {
            g = g.child(
                div()
                    .absolute()
                    .left(px(ci as f32 * col + col / 2.0 - 1.0))
                    .top(px(0.))
                    .w(px(2.))
                    .h(px(row_h / 2.0 + 1.0))
                    .bg(rgb(theme::lane_color(ci))),
            );
        }
    }
    for (ci, on) in row.bottom.iter().enumerate() {
        if *on {
            g = g.child(
                div()
                    .absolute()
                    .left(px(ci as f32 * col + col / 2.0 - 1.0))
                    .top(px(row_h / 2.0))
                    .w(px(2.))
                    .h(px(row_h / 2.0))
                    .bg(rgb(theme::lane_color(ci))),
            );
        }
    }
    for pl in &row.parents {
        if *pl != row.lane {
            let a = row.lane.min(*pl) as f32;
            let b = row.lane.max(*pl) as f32;
            g = g.child(
                div()
                    .absolute()
                    .left(px(a * col + col / 2.0 - 1.0))
                    .top(px(row_h / 2.0 - 1.0))
                    .w(px((b - a) * col + 2.0))
                    .h(px(2.))
                    .bg(rgb(theme::lane_color(row.lane))),
            );
        }
    }
    g.child(
        div()
            .absolute()
            .left(px(row.lane as f32 * col + col / 2.0 - 4.0))
            .top(px(row_h / 2.0 - 4.0))
            .w(px(8.))
            .h(px(8.))
            .rounded_full()
            .bg(rgb(theme::lane_color(row.lane))),
    )
    .into_any_element()
}

impl GitCharmApp {
    fn render_files_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let query = self.file_filter.read(cx).content().trim().to_lowercase();
        let indices: Vec<usize> = self
            .repo_files
            .iter()
            .enumerate()
            .filter(|(_, path)| query.is_empty() || path.to_lowercase().contains(&query))
            .map(|(i, _)| i)
            .collect();
        let count = indices.len();
        let total = self.repo_files.len();
        let list_entity = cx.entity();
        let list_indices = indices.clone();
        let list = uniform_list("file-list", count, move |range, _window, cx| {
            let app = list_entity.read(cx);
            range
                .map(|i| app.render_file_row(&list_entity, list_indices[i], i))
                .collect::<Vec<_>>()
        })
        .flex_1()
        .min_h_0();

        let left = div()
            .w(px(310.))
            .flex_shrink_0()
            .min_h_0()
            .h_full()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(rgb(theme::BORDER_SOFT))
            .child(
                div()
                    .px(px(12.))
                    .pt(px(10.))
                    .pb(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .flex_shrink_0()
                    .child(div().flex_1().child(self.file_filter.clone()))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(rgb(theme::TEXT_DIM))
                            .whitespace_nowrap()
                            .child(if count == total {
                                format!("{total} files")
                            } else {
                                format!("{count} / {total}")
                            }),
                    ),
            )
            .child(list);

        div()
            .flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(left)
            .child(self.render_file_content(cx))
            .into_any_element()
    }

    fn render_file_row(
        &self,
        entity: &Entity<Self>,
        global_index: usize,
        display_index: usize,
    ) -> AnyElement {
        let Some(path) = self.repo_files.get(global_index) else {
            return div().into_any_element();
        };
        let selected = self.selected_file.as_deref() == Some(path.as_str());
        let (name, dir) = split_path(path);
        let status = self
            .status
            .conflicts
            .iter()
            .find(|c| &c.path == path)
            .or_else(|| self.status.staged.iter().find(|c| &c.path == path))
            .or_else(|| self.status.unstaged.iter().find(|c| &c.path == path));
        let entity_clone = entity.clone();
        let path_for_click = path.clone();
        let mut row = div()
            .id(format!("file-row-{global_index}-{display_index}"))
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(40.))
            .flex_shrink_0()
            .w_full()
            .px(px(10.))
            .bg(rgb(if selected {
                theme::BG_SELECTED_SOFT
            } else {
                theme::BG_APP
            }))
            .border_b_1()
            .border_color(rgb(theme::BORDER_SOFT))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(theme::BG_HOVER)))
            .on_click(move |_: &ClickEvent, _window, cx: &mut App| {
                entity_clone.update(cx, |this, cx| {
                    this.select_file(path_for_click.clone(), cx);
                });
            })
            .child(
                div()
                    .w(px(12.))
                    .flex_shrink_0()
                    .text_size(px(10.))
                    .text_color(rgb(theme::TEXT_DIM))
                    .child(if selected { "▸" } else { "·" }),
            );
        if let Some(change) = status {
            let ch = change.display_status();
            row = row.child(
                div()
                    .w(px(10.))
                    .flex_shrink_0()
                    .text_size(px(10.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(status_color(ch)))
                    .child(ch.to_string()),
            );
        }
        row.child(
            div()
                .flex()
                .flex_col()
                .justify_center()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(rgb(theme::TEXT))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(name),
                )
                .when(!dir.is_empty(), |s| {
                    s.child(
                        div()
                            .text_size(px(9.5))
                            .text_color(rgb(theme::TEXT_DIM))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(dir),
                    )
                }),
        )
        .into_any_element()
    }

    fn render_file_content(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if let Some(err) = self.open_file_error.clone() {
            return div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .p(px(24.))
                .text_size(px(12.))
                .text_color(rgb(theme::RED))
                .child(div().text_size(px(22.)).child("✕"))
                .child(clip_chars(&err, 800))
                .into_any_element();
        }
        let Some(file) = self.open_file.as_ref() else {
            return div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .text_size(px(12.))
                .text_color(rgb(theme::TEXT_MUTED))
                .child(
                    div()
                        .text_size(px(24.))
                        .text_color(rgb(theme::TEXT_DIM))
                        .child("▤"),
                )
                .child(if self.repo_files.is_empty() {
                    "No files in this repository"
                } else {
                    "Select a file to read it"
                })
                .into_any_element();
        };

        let path = file.path.clone();
        let (name, dir) = split_path(&path);
        let language = file.language.label();
        let open_path = path.clone();
        let head = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(16.))
            .pt(px(11.))
            .pb(px(10.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(theme::BORDER_SOFT))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(22.))
                    .h(px(22.))
                    .rounded(px(4.))
                    .bg(rgb(theme::BG_HOVER))
                    .text_color(rgb(theme::ACCENT))
                    .text_size(px(11.))
                    .child("▤"),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .whitespace_nowrap()
                                    .child(name),
                            )
                            .when(!dir.is_empty(), |s| {
                                s.child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(rgb(theme::TEXT_DIM))
                                        .whitespace_nowrap()
                                        .overflow_hidden()
                                        .child(dir),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(11.))
                            .text_color(rgb(theme::TEXT_MUTED))
                            .child(chip(language, theme::BG_HOVER, theme::TEXT_MUTED))
                            .child(format!("{} lines", file.total_lines))
                            .child(format_file_size(file.bytes))
                            .when(file.truncated, |s| {
                                s.child(chip("truncated", theme::YELLOW_BG, theme::YELLOW))
                            })
                            .when(file.binary, |s| {
                                s.child(chip("binary", theme::RED_BG, theme::RED))
                            }),
                    ),
            )
            .child(
                btn_small("reader-reload", "Reload", BtnKind::Ghost).on_click(cx.listener(
                    move |this, _: &ClickEvent, _w, cx| {
                        this.reload_open_file();
                        cx.notify();
                    },
                )),
            )
            .child(
                btn_small("reader-open-external", "Open", BtnKind::Ghost).on_click(cx.listener(
                    move |this, _: &ClickEvent, _w, cx| {
                        this.open_with_default_app(open_path.clone(), cx)
                    },
                )),
            );

        let body = if file.binary {
            div()
                .flex()
                .flex_1()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .text_size(px(12.))
                .text_color(rgb(theme::TEXT_MUTED))
                .child(
                    div()
                        .text_size(px(24.))
                        .text_color(rgb(theme::TEXT_DIM))
                        .child("▣"),
                )
                .child("Binary file — no text preview available")
                .into_any_element()
        } else if file.lines.is_empty() {
            div()
                .flex()
                .flex_1()
                .flex_col()
                .items_center()
                .justify_center()
                .text_size(px(12.))
                .text_color(rgb(theme::TEXT_MUTED))
                .child("Empty file")
                .into_any_element()
        } else {
            let digits = file.lines.len().to_string().len().max(3);
            let gutter_w = 16.0 + digits as f32 * 7.6;
            let content_w = ((file.max_chars as f32 + 4.0) * 7.25 + gutter_w).max(200.0);
            let mut rows: Vec<AnyElement> = Vec::with_capacity(file.lines.len() + 2);
            for (i, spans) in file.lines.iter().enumerate() {
                rows.push(reader_line_row(i + 1, spans, gutter_w, content_w));
            }
            if file.truncated {
                let msg = if file.lines.len() < file.total_lines {
                    format!(
                        "Showing the first {} of {} lines — open the file externally for the rest.",
                        file.lines.len(),
                        file.total_lines
                    )
                } else {
                    format!(
                        "File is larger than the reader limit — showing the first {} lines.",
                        file.lines.len()
                    )
                };
                rows.push(
                    div()
                        .px(px(14.))
                        .py(px(10.))
                        .mx(px(12.))
                        .my(px(8.))
                        .rounded(px(5.))
                        .bg(rgb(theme::BG_PANEL))
                        .text_size(px(11.))
                        .text_color(rgb(theme::TEXT_MUTED))
                        .child(msg)
                        .into_any_element(),
                );
            }
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .id("reader-scroll")
                .overflow_scroll()
                .child(div().flex().flex_col().pb(px(40.)).children(rows))
                .into_any_element()
        };

        div()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .w_full()
            .flex()
            .flex_col()
            .child(head)
            .child(body)
            .into_any_element()
    }

    fn render_log_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let query = self.filter.read(cx).content().trim().to_lowercase();
        let indices: Vec<usize> = self
            .log
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                if query.is_empty() {
                    true
                } else {
                    c.subject.to_lowercase().contains(&query)
                        || c.author.to_lowercase().contains(&query)
                        || c.short.contains(&query)
                        || c.refs.iter().any(|r| r.to_lowercase().contains(&query))
                }
            })
            .map(|(i, _)| i)
            .collect();
        let count = indices.len();
        let total = self.log.len();
        let entity = cx.entity();
        let list_entity = entity.clone();
        let list_indices = indices.clone();
        let list = uniform_list("log-list", count, move |range, _window, cx| {
            let app = list_entity.read(cx);
            range
                .map(|i| app.render_log_row(&list_entity, list_indices[i], i))
                .collect::<Vec<_>>()
        })
        .track_scroll(&self.log_scroll)
        .flex_1()
        .min_h_0();

        let left = div()
            .w(px(490.))
            .flex_shrink_0()
            .min_h_0()
            .h_full()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(rgb(theme::BORDER_SOFT))
            .child(
                div()
                    .px(px(12.))
                    .pt(px(10.))
                    .pb(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .flex_shrink_0()
                    .child(div().flex_1().child(self.filter.clone()))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(rgb(theme::TEXT_DIM))
                            .whitespace_nowrap()
                            .child(if count == total {
                                format!("{total} commits")
                            } else {
                                format!("{count} / {total}")
                            }),
                    ),
            )
            .child(list);

        let right = if self.details.is_some() {
            self.render_commit_details_pane(cx)
        } else {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .text_color(rgb(theme::TEXT_MUTED))
                .text_size(px(12.))
                .child(
                    div()
                        .text_size(px(24.))
                        .text_color(rgb(theme::TEXT_DIM))
                        .child("≡"),
                )
                .child(if self.log.is_empty() {
                    "No commits yet"
                } else {
                    "Select a commit to inspect it"
                })
                .into_any_element()
        };

        div()
            .flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(left)
            .child(right)
            .into_any_element()
    }

    fn render_log_row(
        &self,
        entity: &Entity<Self>,
        global_index: usize,
        display_index: usize,
    ) -> AnyElement {
        let Some(commit) = self.log.get(global_index) else {
            return div().into_any_element();
        };
        let Some(graph) = self.graph.get(global_index) else {
            return div().into_any_element();
        };
        let row_h = 42.0f32;
        let selected = self.selected_commit.as_deref() == Some(commit.oid.as_str());

        let mut ref_els: Vec<AnyElement> = Vec::new();
        let mut more = 0usize;
        for (ri, r) in commit.refs.iter().enumerate() {
            if ri >= 3 {
                more += 1;
                continue;
            }
            if let Some(name) = r.strip_prefix("HEAD -> ") {
                ref_els.push(ref_chip(&format!("HEAD → {name}"), false, false));
            } else if let Some(tag) = r.strip_prefix("tag: ") {
                ref_els.push(ref_chip(&format!("⚑ {tag}"), false, true));
            } else if r == "HEAD" {
                ref_els.push(ref_chip("HEAD", false, false));
            } else if r.contains('/') {
                ref_els.push(ref_chip(r, true, false));
            } else {
                ref_els.push(ref_chip(r, false, false));
            }
        }
        if more > 0 {
            ref_els.push(
                chip(format!("+{more}"), theme::BG_HOVER, theme::TEXT_MUTED).into_any_element(),
            );
        }

        let entity_clone = entity.clone();
        let mut row = div()
            .id(format!("log-row-{global_index}-{display_index}"))
            .flex()
            .items_center()
            .gap(px(7.))
            .h(px(row_h))
            .flex_shrink_0()
            .w_full()
            .px(px(7.))
            .bg(rgb(if selected {
                theme::BG_SELECTED_SOFT
            } else {
                theme::BG_APP
            }))
            .border_b_1()
            .border_color(rgb(theme::BORDER_SOFT))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(theme::BG_HOVER)))
            .on_click(move |_: &ClickEvent, _window, cx: &mut App| {
                entity_clone.update(cx, |this, cx| {
                    this.select_log_index(global_index, cx);
                });
            })
            .child(graph_rail(graph, row_h))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(2.))
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .overflow_hidden()
                            .children(ref_els)
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(theme::TEXT))
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(commit.subject.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .text_size(px(10.))
                            .text_color(rgb(theme::TEXT_DIM))
                            .child(
                                div()
                                    .font_family("Menlo")
                                    .text_size(px(10.))
                                    .child(commit.short.clone()),
                            )
                            .child("·")
                            .child(clip_chars(&commit.author, 22))
                            .child("·")
                            .child(pretty_date(&commit.date)),
                    ),
            );

        if selected {
            row = row.child(
                div()
                    .w(px(3.))
                    .h(px(22.))
                    .rounded(px(2.))
                    .flex_shrink_0()
                    .bg(rgb(theme::ACCENT)),
            );
        }
        row.into_any_element()
    }

    fn render_commit_details_pane(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(d) = self.details.clone() else {
            return div().into_any_element();
        };
        let oid = d.oid.clone();
        let parents_text = if d.parents.len() > 1 {
            format!("merge · {} parents", d.parents.len())
        } else if d.parents.is_empty() {
            "root commit".to_string()
        } else {
            "1 parent".to_string()
        };
        let body = clip_chars(&d.body, 1200);

        let cherry_oid = oid.clone();
        let revert_oid = oid.clone();
        let reset_oid = oid.clone();
        let tag_oid = oid.clone();
        let branch_oid = oid.clone();
        let copy_oid = oid.clone();
        let rebase_oid = oid.clone();

        let actions = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .child(
                btn_small("commit-cherry-pick", "Cherry-pick", BtnKind::Secondary).on_click(
                    cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        this.cherry_pick(cherry_oid.clone(), cx)
                    }),
                ),
            )
            .child(
                btn_small("commit-revert", "Revert", BtnKind::Secondary).on_click(cx.listener(
                    move |this, _: &ClickEvent, _w, cx| this.revert(revert_oid.clone(), cx),
                )),
            )
            .child(
                btn_small("commit-reset", "Reset…", BtnKind::Secondary).on_click(cx.listener(
                    move |this, _: &ClickEvent, window, cx| {
                        this.prompt_reset(reset_oid.clone(), window, cx)
                    },
                )),
            )
            .child(
                btn_small("commit-tag", "Tag…", BtnKind::Secondary).on_click(cx.listener(
                    move |this, _: &ClickEvent, window, cx| {
                        this.open_create_tag_modal(tag_oid.clone(), window, cx)
                    },
                )),
            )
            .child(
                btn_small("commit-branch", "Branch…", BtnKind::Secondary).on_click(cx.listener(
                    move |this, _: &ClickEvent, window, cx| {
                        this.open_new_branch_modal(Some(branch_oid.clone()), window, cx)
                    },
                )),
            )
            .child(
                btn_small("commit-rebase", "Rebase…", BtnKind::Secondary).on_click(cx.listener(
                    move |this, _: &ClickEvent, _w, cx| {
                        this.open_rebase_plan(rebase_oid.clone(), cx)
                    },
                )),
            )
            .child(
                btn_small("commit-copy-sha", "Copy SHA", BtnKind::Ghost).on_click(cx.listener(
                    move |this, _: &ClickEvent, _w, cx| this.copy_sha(copy_oid.clone(), cx),
                )),
            );

        let mut chips: Vec<AnyElement> = Vec::new();
        let max_chips = 120usize;
        for (i, f) in d.files.iter().take(max_chips).enumerate() {
            let path = f.path.clone();
            let selected = matches!(
                &self.diff_selection,
                Some(DiffSelection::CommitFile { path: p, .. }) if p == &path
            );
            let (name, _dir) = split_path(&path);
            let label = clip_chars(&name, 26);
            let st = status_text(f);
            let col = status_color(f.display_status());
            chips.push(
                div()
                    .id(format!("commit-file-chip-{i}"))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .h(px(24.))
                    .px(px(6.))
                    .rounded(px(4.))
                    .border_1()
                    .border_color(rgb(if selected {
                        theme::ACCENT_SOFT
                    } else {
                        theme::BORDER_SOFT
                    }))
                    .bg(rgb(if selected {
                        theme::BG_SELECTED_SOFT
                    } else {
                        theme::BG_PANEL
                    }))
                    .text_size(px(11.))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(theme::BG_HOVER)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        this.select_commit_file(path.clone(), cx)
                    }))
                    .child(
                        div()
                            .text_color(rgb(col))
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(10.))
                            .child(st),
                    )
                    .child(label)
                    .into_any_element(),
            );
        }
        if d.files.len() > max_chips {
            chips.push(
                chip(
                    format!("+{} more", d.files.len() - max_chips),
                    theme::BG_HOVER,
                    theme::TEXT_MUTED,
                )
                .into_any_element(),
            );
        }

        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(7.))
                    .px(px(16.))
                    .pt(px(13.))
                    .pb(px(11.))
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(rgb(theme::BORDER_SOFT))
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .whitespace_normal()
                            .child(d.subject.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(11.5))
                            .text_color(rgb(theme::TEXT_MUTED))
                            .child(div().text_color(rgb(theme::TEXT)).child(clip_chars(&d.author, 30)))
                            .child(format!("<{}>", clip_chars(&d.email, 36)))
                            .child("·")
                            .child(pretty_date(&d.author_date)),
                    )
                    .when(!body.is_empty(), |s| {
                        s.child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(theme::TEXT))
                                .whitespace_normal()
                                .child(body.clone()),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(6.))
                            .text_size(px(10.5))
                            .text_color(rgb(theme::TEXT_DIM))
                            .child(div().font_family("Menlo").child(oid.clone()))
                            .child("·")
                            .child(parents_text)
                            .child("·")
                            .child(format!(
                                "{} file{}",
                                d.files.len(),
                                if d.files.len() == 1 { "" } else { "s" }
                            )),
                    )
                    .child(actions),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(5.))
                    .px(px(12.))
                    .py(px(8.))
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(rgb(theme::BORDER_SOFT))
                    .when(chips.is_empty(), |s| {
                        s.child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(theme::TEXT_MUTED))
                                .child("No files changed in this commit (merge commit or empty commit)."),
                        )
                    })
                    .children(chips),
            )
            .child(self.render_diff_content())
            .into_any_element()
    }
}

impl GitCharmApp {
    fn render_branches_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let status = self.status.clone();
        let locals = self.local_branches.clone();
        let remotes = self.remote_branches.clone();
        let tags = self.tags.clone();
        let remote_infos = self.remotes.clone();
        let head_oid = status.head_oid.clone();

        let new_tag_oid = head_oid.clone();
        let mut page = div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .px(px(18.))
            .py(px(14.))
            .w_full()
            .pb(px(60.));

        let upstream_desc = match (&status.upstream, status.detached) {
            (Some(u), _) => format!("Tracking {u} · ↑{} ↓{}", status.ahead, status.behind),
            (None, true) => "Detached HEAD — create a branch to keep your work".to_string(),
            (None, _) => "No upstream configured — push to publish this branch".to_string(),
        };
        page = page.child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(section_label("CURRENT BRANCH", theme::TEXT_DIM))
                        .child(
                            div()
                                .text_size(px(18.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(if status.detached {
                                    theme::YELLOW
                                } else {
                                    theme::GREEN
                                }))
                                .child(status.branch_label()),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(theme::TEXT_MUTED))
                                .child(upstream_desc),
                        ),
                )
                .child(div().flex_1())
                .child(
                    btn("branches-new", "New Branch…", BtnKind::Primary).on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| {
                            this.open_new_branch_modal(None, window, cx)
                        },
                    )),
                )
                .when(!status.initial, |s| {
                    let oid = new_tag_oid.clone();
                    s.child(
                        btn("branches-new-tag", "New Tag…", BtnKind::Secondary).on_click(
                            cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.open_create_tag_modal(oid.clone(), window, cx)
                            }),
                        ),
                    )
                }),
        );

        page = page.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(section_label("LOCAL BRANCHES", theme::TEXT_MUTED))
                .child(muted(format!("{}", locals.len())))
                .child(div().flex_1())
                .child(muted("Checkout, merge, rebase, rename or delete a branch")),
        );

        for (i, b) in locals.iter().enumerate() {
            page = page.child(self.render_local_branch_row(i, b, cx));
        }

        page = page.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .mt(px(6.))
                .child(section_label("REMOTE BRANCHES", theme::TEXT_MUTED))
                .child(muted(format!("{}", remotes.len()))),
        );
        if remotes.is_empty() {
            page = page.child(
                div()
                    .px(px(12.))
                    .py(px(12.))
                    .rounded(px(6.))
                    .bg(rgb(theme::BG_PANEL))
                    .text_size(px(12.))
                    .text_color(rgb(theme::TEXT_MUTED))
                    .child(
                        "No remote-tracking branches yet. Fetch to see branches from your remotes.",
                    ),
            );
        }
        for (i, b) in remotes.iter().enumerate() {
            page = page.child(self.render_remote_branch_row(i, b, cx));
        }

        page = page.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .mt(px(6.))
                .child(section_label("TAGS", theme::TEXT_MUTED))
                .child(muted(format!("{}", tags.len()))),
        );
        if tags.is_empty() {
            page = page.child(
                div()
                    .px(px(12.))
                    .py(px(12.))
                    .rounded(px(6.))
                    .bg(rgb(theme::BG_PANEL))
                    .text_size(px(12.))
                    .text_color(rgb(theme::TEXT_MUTED))
                    .child("No tags yet. Create a lightweight tag at HEAD or at a commit from the Log."),
            );
        }
        for (i, t) in tags.iter().enumerate() {
            let name = t.name.clone();
            let push_name = t.name.clone();
            page = page.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(5.))
                    .bg(rgb(theme::BG_PANEL_ALT))
                    .border_1()
                    .border_color(rgb(theme::BORDER_SOFT))
                    .child(div().text_color(rgb(theme::YELLOW)).child("⚑"))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(t.name.clone()),
                    )
                    .child(
                        div()
                            .font_family("Menlo")
                            .text_size(px(10.))
                            .text_color(rgb(theme::TEXT_DIM))
                            .child(t.oid.clone()),
                    )
                    .child(muted(short_date(&t.date)))
                    .child(div().flex_1())
                    .child(
                        btn_small(format!("tag-push-{i}"), "Push", BtnKind::Ghost).on_click(
                            cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                this.push_tag(push_name.clone(), cx)
                            }),
                        ),
                    )
                    .child(
                        btn_small(format!("tag-delete-{i}"), "Delete", BtnKind::Danger).on_click(
                            cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.prompt_delete_tag(name.clone(), window, cx)
                            }),
                        ),
                    ),
            );
        }

        page = page.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .mt(px(6.))
                .child(section_label("REMOTES", theme::TEXT_MUTED)),
        );
        if remote_infos.is_empty() {
            page = page.child(
                div()
                    .px(px(12.))
                    .py(px(12.))
                    .rounded(px(6.))
                    .bg(rgb(theme::BG_PANEL))
                    .text_size(px(12.))
                    .text_color(rgb(theme::TEXT_MUTED))
                    .child("No remotes configured. Add one with: git remote add origin <url>"),
            );
        }
        for r in &remote_infos {
            page = page.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(5.))
                    .bg(rgb(theme::BG_PANEL))
                    .border_1()
                    .border_color(rgb(theme::BORDER_SOFT))
                    .child(chip(r.name.clone(), theme::BLUE_BG, theme::BLUE))
                    .child(
                        div()
                            .font_family("Menlo")
                            .text_size(px(10.5))
                            .text_color(rgb(theme::TEXT_MUTED))
                            .child(r.url.clone()),
                    ),
            );
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .child(
                div()
                    .id("branches-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(page),
            )
            .into_any_element()
    }

    fn render_local_branch_row(
        &self,
        idx: usize,
        b: &BranchInfo,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = b.name.clone();
        let info = div()
            .flex()
            .flex_col()
            .gap(px(1.))
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(if b.is_head {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .child(name.clone()),
                    )
                    .when(b.is_head, |s| {
                        s.child(chip("HEAD", theme::ACCENT_SOFT, theme::TEXT))
                    })
                    .when(b.gone, |s| {
                        s.child(chip("upstream gone", theme::YELLOW_BG, theme::YELLOW))
                    })
                    .when(b.ahead > 0, |s| {
                        s.child(chip(
                            format!("↑{}", b.ahead),
                            theme::BG_HOVER,
                            theme::TEXT_MUTED,
                        ))
                    })
                    .when(b.behind > 0, |s| {
                        s.child(chip(
                            format!("↓{}", b.behind),
                            theme::BG_HOVER,
                            theme::TEXT_MUTED,
                        ))
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .text_size(px(10.5))
                    .text_color(rgb(theme::TEXT_DIM))
                    .child(div().font_family("Menlo").child(b.oid.clone()))
                    .when(!b.upstream.is_empty(), |s| {
                        s.child("·").child(format!("→ {}", b.upstream))
                    })
                    .when(!b.subject.is_empty(), |s| {
                        s.child("·").child(clip_chars(&b.subject, 70))
                    }),
            );

        let row = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .py(px(7.))
            .rounded(px(5.))
            .bg(rgb(if b.is_head {
                theme::BG_SELECTED_SOFT
            } else {
                theme::BG_PANEL_ALT
            }))
            .border_1()
            .border_color(rgb(if b.is_head {
                theme::ACCENT_SOFT
            } else {
                theme::BORDER_SOFT
            }))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(rgb(if b.is_head {
                        theme::GREEN
                    } else {
                        theme::TEXT_DIM
                    }))
                    .child(if b.is_head { "●" } else { "○" }),
            )
            .child(info)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .flex_shrink_0()
                    .children({
                        let mut acts: Vec<AnyElement> = Vec::new();
                        if !b.is_head {
                            let cb = b.clone();
                            acts.push(
                                btn_small(
                                    format!("branch-checkout-{idx}"),
                                    "Checkout",
                                    BtnKind::Secondary,
                                )
                                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                    this.checkout_branch(cb.clone(), cx)
                                }))
                                .into_any_element(),
                            );
                            let mn = name.clone();
                            acts.push(
                                btn_small(format!("branch-merge-{idx}"), "Merge", BtnKind::Ghost)
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                        this.merge_branch(mn.clone(), cx)
                                    }))
                                    .into_any_element(),
                            );
                            let rn = name.clone();
                            acts.push(
                                btn_small(format!("branch-rebase-{idx}"), "Rebase", BtnKind::Ghost)
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                        this.rebase_branch(rn.clone(), cx)
                                    }))
                                    .into_any_element(),
                            );
                        }
                        let old = name.clone();
                        acts.push(
                            btn_small(format!("branch-rename-{idx}"), "Rename", BtnKind::Ghost)
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.open_rename_branch_modal(old.clone(), window, cx)
                                }))
                                .into_any_element(),
                        );
                        if !b.is_head {
                            let dn = name.clone();
                            acts.push(
                                btn_small(
                                    format!("branch-delete-{idx}"),
                                    "Delete",
                                    BtnKind::Danger,
                                )
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.prompt_delete_branch(dn.clone(), window, cx)
                                }))
                                .into_any_element(),
                            );
                        }
                        acts
                    }),
            );

        row.into_any_element()
    }

    fn render_remote_branch_row(
        &self,
        idx: usize,
        b: &BranchInfo,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let checkout_b = b.clone();
        let merge_name = b.name.clone();
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .py(px(7.))
            .rounded(px(5.))
            .bg(rgb(theme::BG_PANEL))
            .border_1()
            .border_color(rgb(theme::BORDER_SOFT))
            .child(div().text_color(rgb(theme::BLUE)).child("◇"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(theme::TEXT))
                            .child(b.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(rgb(theme::TEXT_DIM))
                            .child(format!("{} · {}", b.oid, clip_chars(&b.subject, 70))),
                    ),
            )
            .child(
                btn_small(
                    format!("remote-checkout-{idx}"),
                    "Checkout",
                    BtnKind::Secondary,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                    this.checkout_branch(checkout_b.clone(), cx)
                })),
            )
            .child(
                btn_small(format!("remote-merge-{idx}"), "Merge", BtnKind::Ghost).on_click(
                    cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        this.merge_branch(merge_name.clone(), cx)
                    }),
                ),
            )
            .into_any_element()
    }
}

impl GitCharmApp {
    fn render_stash_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let stashes = self.stashes.clone();
        let selection = self.diff_selection.clone();

        let header = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(18.))
            .py(px(12.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(theme::BORDER_SOFT))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(section_label("STASH", theme::TEXT_DIM))
                    .child(
                        div()
                            .text_size(px(17.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Stash changes"),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(theme::TEXT_MUTED))
                            .child("Park uncommitted work — including untracked files — and bring it back later."),
                    ),
            )
            .child(div().flex_1())
            .child(
                btn("stash-push", "Stash Changes…", BtnKind::Primary).on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.open_stash_modal(window, cx)
                    }),
                ),
            );

        if stashes.is_empty() {
            return div()
                .size_full()
                .flex()
                .flex_col()
                .min_h_0()
                .child(header)
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(8.))
                        .text_size(px(12.))
                        .text_color(rgb(theme::TEXT_MUTED))
                        .child(
                            div()
                                .text_size(px(28.))
                                .text_color(rgb(theme::TEXT_DIM))
                                .child("▣"),
                        )
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(theme::TEXT))
                                .child("No stashes"),
                        )
                        .child(
                            "Stash your local changes to keep them safe while you switch context.",
                        ),
                )
                .into_any_element();
        }

        let mut rows: Vec<AnyElement> = Vec::new();
        for (i, s) in stashes.iter().enumerate() {
            let selected = matches!(
                &self.diff_selection,
                Some(DiffSelection::Stash { selector }) if selector == &s.selector
            );
            let sel = s.selector.clone();
            let apply_sel = s.selector.clone();
            let pop_sel = s.selector.clone();
            let drop_sel = s.selector.clone();
            let mut row = div()
                .id(format!("stash-row-{i}"))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .py(px(7.))
                .rounded(px(5.))
                .bg(rgb(if selected {
                    theme::BG_SELECTED_SOFT
                } else {
                    theme::BG_PANEL_ALT
                }))
                .border_1()
                .border_color(rgb(if selected {
                    theme::ACCENT_SOFT
                } else {
                    theme::BORDER_SOFT
                }))
                .cursor_pointer()
                .hover(|st| st.bg(rgb(theme::BG_HOVER)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                    this.select_stash(sel.clone(), cx)
                }))
                .child(chip(s.selector.clone(), theme::BG_HOVER, theme::TEXT_MUTED))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::MEDIUM)
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .child(clip_chars(&s.message, 100)),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(rgb(theme::TEXT_DIM))
                                .child(format!(
                                    "{} · {}",
                                    s.oid.chars().take(8).collect::<String>(),
                                    pretty_date(&s.date)
                                )),
                        ),
                )
                .child(
                    btn_small(format!("stash-apply-{i}"), "Apply", BtnKind::Ghost).on_click(
                        cx.listener(move |this, _: &ClickEvent, _w, cx| {
                            this.stash_pop_or_apply(apply_sel.clone(), false, cx)
                        }),
                    ),
                )
                .child(
                    btn_small(format!("stash-pop-{i}"), "Pop", BtnKind::Secondary).on_click(
                        cx.listener(move |this, _: &ClickEvent, _w, cx| {
                            this.stash_pop_or_apply(pop_sel.clone(), true, cx)
                        }),
                    ),
                )
                .child(
                    btn_small(format!("stash-drop-{i}"), "Drop", BtnKind::Danger).on_click(
                        cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.prompt_drop_stash(drop_sel.clone(), window, cx)
                        }),
                    ),
                );
            row = row.child(div());
            rows.push(row.into_any_element());
        }

        let list_h = (stashes.len() as f32 * 56.0 + 14.0).clamp(70.0, 270.0);

        let mut root = div()
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .child(header)
            .child(
                div()
                    .id("stash-list")
                    .h(px(list_h))
                    .flex_shrink_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .px(px(10.))
                    .py(px(7.))
                    .children(rows),
            )
            .child(divider_h());

        if let Some(DiffSelection::Stash { selector }) = &selection {
            if let Some(s) = stashes.iter().find(|s| &s.selector == selector) {
                let (add, del) = diff_stats(&self.diff_files);
                root = root.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(16.))
                        .py(px(9.))
                        .flex_shrink_0()
                        .text_size(px(12.))
                        .child(div().text_color(rgb(theme::PURPLE)).child("◆"))
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .child(clip_chars(&s.message, 90)),
                        )
                        .child(div().flex_1())
                        .child(div().text_color(rgb(theme::GREEN)).child(format!("+{add}")))
                        .child(div().text_color(rgb(theme::RED)).child(format!("−{del}"))),
                );
                root = root.child(self.render_diff_content());
            }
        }

        root.into_any_element()
    }

    fn render_pr_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let header = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(18.))
            .py(px(12.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(theme::BORDER_SOFT))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(section_label("PULL REQUESTS", theme::TEXT_DIM))
                    .child(
                        div()
                            .text_size(px(17.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Pull requests"),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(theme::TEXT_MUTED))
                            .child("GitHub pull requests for this repository, via the GitHub CLI (gh)."),
                    ),
            )
            .child(div().flex_1())
            .child(
                btn("pr-refresh", "Refresh", BtnKind::Secondary).on_click(cx.listener(
                    |this, _: &ClickEvent, _w, cx| this.load_prs(cx),
                )),
            );

        let mut body = div().flex().flex_1().min_h_0().flex_col().w_full();

        if self.pr_loading {
            body = body.child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .text_color(rgb(theme::TEXT_MUTED))
                    .child("Loading pull requests…"),
            );
        } else if let Some(err) = self.pr_error.clone() {
            body = body.child(
                div()
                    .flex()
                    .flex_1()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .px(px(30.))
                    .child(div().text_size(px(26.)).text_color(rgb(theme::YELLOW)).child("⚠"))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::MEDIUM)
                            .child("Could not load pull requests"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(rgb(theme::TEXT_MUTED))
                            .text_center()
                            .child(clip_chars(&err, 800)),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(theme::TEXT_DIM))
                            .text_center()
                            .child("Tip: install GitHub CLI (`brew install gh`) and sign in with `gh auth login`."),
                    ),
            );
        } else if let Some(prs) = self.prs.clone() {
            if prs.is_empty() {
                body = body.child(
                    div()
                        .flex()
                        .flex_1()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .text_color(rgb(theme::TEXT_MUTED))
                        .child(
                            div()
                                .text_size(px(26.))
                                .text_color(rgb(theme::TEXT_DIM))
                                .child("⇄"),
                        )
                        .child("No pull requests found for this repository."),
                );
            } else {
                let mut cards: Vec<AnyElement> = Vec::new();
                for (i, pr) in prs.iter().enumerate() {
                    cards.push(self.render_pr_card(i, pr, cx));
                }
                body = body.child(
                    div()
                        .id("pr-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .px(px(16.))
                        .py(px(12.))
                        .children(cards),
                );
            }
        } else {
            body = body.child(
                div()
                    .flex()
                    .flex_1()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .text_color(rgb(theme::TEXT_MUTED))
                    .child("Press Refresh to load pull requests for this repository."),
            );
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .child(header)
            .child(body)
            .into_any_element()
    }

    fn render_pr_card(
        &self,
        idx: usize,
        pr: &PullRequestInfo,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let url = pr.url.clone();
        let number = pr.number;
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(6.))
            .bg(rgb(theme::BG_PANEL_ALT))
            .border_1()
            .border_color(rgb(theme::BORDER_SOFT))
            .child(
                div()
                    .text_size(px(16.))
                    .text_color(rgb(if pr.state == "OPEN" {
                        theme::GREEN
                    } else {
                        theme::PURPLE
                    }))
                    .child(if pr.state == "OPEN" { "●" } else { "○" }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_color(rgb(theme::ACCENT))
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(format!("#{number}")),
                            )
                            .when(pr.draft, |s| {
                                s.child(chip("Draft", theme::BG_HOVER, theme::TEXT_MUTED))
                            })
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(theme::TEXT))
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(clip_chars(&pr.title, 110)),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(rgb(theme::TEXT_MUTED))
                            .child(format!(
                                "{} wants to merge {} → {} · {}",
                                if pr.author.is_empty() {
                                    "someone"
                                } else {
                                    &pr.author
                                },
                                pr.head,
                                pr.base,
                                short_date(&pr.updated)
                            )),
                    ),
            )
            .child(
                btn_small(format!("pr-open-{idx}"), "Open", BtnKind::Secondary).on_click(
                    cx.listener(move |this, _: &ClickEvent, _w, cx| {
                        this.open_url(&url.clone());
                        cx.notify();
                    }),
                ),
            )
            .child(
                btn_small(format!("pr-checkout-{idx}"), "Checkout", BtnKind::Ghost).on_click(
                    cx.listener(move |this, _: &ClickEvent, _w, cx| this.checkout_pr(number, cx)),
                ),
            )
            .into_any_element()
    }
}

fn setting_card(title: &str, children: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .w_full()
        .rounded(px(7.))
        .border_1()
        .border_color(rgb(theme::BORDER_SOFT))
        .bg(rgb(theme::BG_PANEL))
        .overflow_hidden()
        .child(
            div()
                .px(px(14.))
                .py(px(8.))
                .bg(rgb(theme::BG_PANEL_ALT))
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(theme::TEXT_MUTED))
                .child(title.to_string()),
        )
        .children(children)
        .into_any_element()
}

fn setting_text_row(title: &str, desc: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .flex_1()
        .min_w_0()
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(theme::TEXT))
                .child(title.to_string()),
        )
        .child(
            div()
                .text_size(px(11.))
                .text_color(rgb(theme::TEXT_MUTED))
                .whitespace_normal()
                .child(desc.to_string()),
        )
}

fn info_row(label: &str, value: String) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(14.))
        .py(px(8.))
        .child(
            div()
                .w(px(100.))
                .flex_shrink_0()
                .text_size(px(11.))
                .text_color(rgb(theme::TEXT_DIM))
                .child(label.to_string()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .font_family("Menlo")
                .text_size(px(11.))
                .text_color(rgb(theme::TEXT))
                .whitespace_normal()
                .child(value),
        )
        .into_any_element()
}

fn feature_item(icon: &str, title: &str, desc: &str) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .w(px(188.))
        .p(px(12.))
        .rounded(px(7.))
        .bg(rgb(theme::BG_PANEL))
        .border_1()
        .border_color(rgb(theme::BORDER_SOFT))
        .child(
            div()
                .text_size(px(16.))
                .text_color(rgb(theme::ACCENT))
                .child(icon.to_string()),
        )
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(theme::TEXT))
                .child(title.to_string()),
        )
        .child(
            div()
                .text_size(px(10.5))
                .text_color(rgb(theme::TEXT_MUTED))
                .child(desc.to_string()),
        )
        .into_any_element()
}

impl GitCharmApp {
    fn render_settings_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let settings = self.persisted.settings.clone();
        let root = self.active_root().unwrap_or_default();
        let remotes = self.remotes.clone();
        let git_dir = git::git_dir(&root)
            .map(|p| p.display().to_string())
            .unwrap_or_default();

        let mut cards: Vec<AnyElement> = Vec::new();

        // Commit card.
        cards.push(setting_card(
            "COMMIT",
            vec![self.settings_toggle_row(
                "setting-signoff",
                "Sign off commits",
                "Add a Signed-off-by trailer (git commit --signoff) to every commit.",
                settings.signoff,
                "signoff",
                cx,
            )],
        ));

        // Sync card.
        let mode_label = settings.pull_mode_enum().label();
        let pull_oid = "setting-pull-mode";
        let pull_row = div()
            .id(pull_oid)
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(14.))
            .py(px(10.))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(theme::BG_HOVER)))
            .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| this.cycle_pull_mode(cx)))
            .child(setting_text_row(
                "Pull strategy",
                "How Pull and Sync integrate commits from the upstream branch.",
            ))
            .child(chip(mode_label.to_string(), theme::BG_HOVER, theme::TEXT))
            .child(div().text_color(rgb(theme::TEXT_DIM)).child("↻"))
            .into_any_element();
        let autostash_row = self.settings_toggle_row(
            "setting-autostash",
            "Auto-stash before pulling",
            "Pass --autostash to git pull so local edits are restored after the update.",
            settings.auto_stash,
            "auto_stash",
            cx,
        );
        cards.push(setting_card(
            "SYNCHRONIZATION",
            vec![pull_row, autostash_row],
        ));

        // History card.
        let limit_row = div()
            .id("setting-log-limit")
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(14.))
            .py(px(10.))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(theme::BG_HOVER)))
            .on_click(cx.listener(|this, _: &ClickEvent, _w, cx| this.cycle_log_limit(cx)))
            .child(setting_text_row(
                "Log graph size",
                "Number of commits loaded into the Log graph and search.",
            ))
            .child(chip(
                format!("{} commits", settings.log_limit),
                theme::BG_HOVER,
                theme::TEXT,
            ))
            .child(div().text_color(rgb(theme::TEXT_DIM)).child("↻"))
            .into_any_element();
        cards.push(setting_card("HISTORY", vec![limit_row]));

        // Repository card.
        let mut repo_rows: Vec<AnyElement> = Vec::new();
        repo_rows.push(info_row("Root", root.display().to_string()));
        repo_rows.push(info_row("Git dir", git_dir));
        if remotes.is_empty() {
            repo_rows.push(info_row("Remotes", "none configured".into()));
        } else {
            for r in &remotes {
                repo_rows.push(info_row(&format!("Remote {}", r.name), r.url.clone()));
            }
        }
        cards.push(setting_card("REPOSITORY", repo_rows));

        // Shortcuts card.
        let shortcuts = [
            ("⌘↵", "Commit staged changes"),
            ("⌘⇧P / ⌘K", "Command palette"),
            ("⌘R", "Refresh repository"),
            ("⌘O", "Open repository…"),
            ("⌘⌥L", "Open the Log"),
            ("⌘⌥← / →", "Previous / next tab"),
            ("⌘Q", "Quit"),
        ];
        let mut shortcut_rows: Vec<AnyElement> = Vec::new();
        for (key, desc) in shortcuts {
            shortcut_rows.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(14.))
                    .py(px(6.))
                    .child(chip(key, theme::BG_HOVER, theme::TEXT))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(rgb(theme::TEXT_MUTED))
                            .child(desc),
                    )
                    .into_any_element(),
            );
        }
        cards.push(setting_card("KEYBOARD SHORTCUTS", shortcut_rows));

        // About card.
        cards.push(setting_card(
            "ABOUT",
            vec![
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .px(px(14.))
                    .py(px(12.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .child("GitCharm Desktop 0.1.0"),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(theme::TEXT_MUTED))
                            .whitespace_normal()
                            .child("A standalone, JetBrains-inspired Git client built with GPUI. It drives your real git binary, so hooks, credential helpers, signing configuration and aliases work as usual. A clean-room GPUI reimagining of the GitCharm workflow."),
                    )
                    .into_any_element(),
                div()
                    .px(px(14.))
                    .pb(px(12.))
                    .text_size(px(10.5))
                    .text_color(rgb(theme::TEXT_DIM))
                    .child(format!("State file: {}", state::state_path().display()))
                    .into_any_element(),
            ],
        ));

        let page = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .px(px(20.))
            .py(px(16.))
            .w_full()
            .max_w(px(920.))
            .child(
                div()
                    .text_size(px(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Settings"),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(theme::TEXT_MUTED))
                    .child("Changes are saved automatically. Synchronization settings apply to the active repository."),
            )
            .children(cards);

        div()
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .child(
                div()
                    .id("settings-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(page),
            )
            .into_any_element()
    }

    fn settings_toggle_row(
        &self,
        id: &'static str,
        title: &'static str,
        desc: &'static str,
        on: bool,
        which: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(14.))
            .py(px(10.))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(theme::BG_HOVER)))
            .on_click(
                cx.listener(move |this, _: &ClickEvent, _w, cx| {
                    this.toggle_bool_setting(which, cx)
                }),
            )
            .child(setting_text_row(title, desc))
            .child(checkbox(on))
            .into_any_element()
    }

    fn render_welcome(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let recents = self.persisted.recent_repos.clone();
        let mut content = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .text_size(px(46.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(theme::ACCENT))
                    .child("◆"),
            )
            .child(
                div()
                    .text_size(px(30.))
                    .font_weight(FontWeight::BOLD)
                    .child("GitCharm Desktop"),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(rgb(theme::TEXT_MUTED))
                    .child("Your whole Git workflow in one place. Standalone — no IDE required."),
            )
            .child(
                btn("welcome-open", "Open Git Repository…", BtnKind::Primary)
                    .h(px(34.))
                    .px(px(16.))
                    .text_size(px(13.))
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _w, cx| this.prompt_open_repo(cx)),
                    ),
            )
            .child(div().h(px(4.)))
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .child(feature_item(
                        "±",
                        "Commit & review",
                        "Stage files, inspect rich diffs, commit, amend and push.",
                    ))
                    .child(feature_item(
                        "≡",
                        "Graph log",
                        "Follow branches at a glance, inspect commits and cherry-pick changes.",
                    ))
                    .child(feature_item(
                        "⑂",
                        "Branches & tags",
                        "Create, checkout, merge, rebase, rename, delete and push.",
                    ))
                    .child(feature_item(
                        "▣",
                        "Stash & sync",
                        "Stash work, apply or pop, fetch, pull and push with auto-stash.",
                    )),
            );

        if !recents.is_empty() {
            content = content.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .w(px(760.))
                    .mt(px(10.))
                    .child(section_label("RECENT REPOSITORIES", theme::TEXT_DIM))
                    .children(recents.iter().take(6).enumerate().map(|(i, p)| {
                        let path = p.clone();
                        let name = std::path::Path::new(p)
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| p.clone());
                        let parent = std::path::Path::new(p)
                            .parent()
                            .map(|d| d.display().to_string())
                            .unwrap_or_default();
                        div()
                            .id(format!("welcome-recent-{i}"))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .h(px(30.))
                            .px(px(10.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(theme::BG_HOVER)))
                            .text_size(px(12.))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                this.open_repo_path(&std::path::PathBuf::from(path.clone()), cx);
                            }))
                            .child(div().text_color(rgb(theme::YELLOW)).child("▣"))
                            .child(div().font_weight(FontWeight::MEDIUM).child(name))
                            .child(
                                div()
                                    .text_color(rgb(theme::TEXT_DIM))
                                    .text_size(px(10.5))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(parent),
                            )
                            .into_any_element()
                    })),
            );
        }

        content = content.child(
            div()
                .text_size(px(10.5))
                .text_color(rgb(theme::TEXT_DIM))
                .mt(px(8.))
                .child(
                    "GitCharm Desktop reads and writes your real repositories using the git CLI.",
                ),
        );

        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .child(content)
            .into_any_element()
    }
}

impl GitCharmApp {
    fn render_rebase_plan(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let plan = self.rebase_plan.clone()?;
        let list_h = (plan.items.len() as f32 * 38.0 + 8.0).clamp(80.0, 430.0);
        let count = plan.items.len();
        let kept = plan
            .items
            .iter()
            .filter(|i| i.action != RebaseAction::Drop)
            .count();

        let mut rows: Vec<AnyElement> = Vec::new();
        for (i, item) in plan.items.iter().enumerate() {
            let mut action_buttons: Vec<AnyElement> = Vec::new();
            for action in RebaseAction::ALL {
                let selected = item.action == action;
                let (accent_bg, accent_fg) = match action {
                    RebaseAction::Pick => (theme::GREEN_BG, theme::GREEN),
                    RebaseAction::Reword => (theme::BLUE_BG, theme::BLUE),
                    RebaseAction::Edit => (theme::YELLOW_BG, theme::YELLOW),
                    RebaseAction::Squash => (0x332744, theme::PURPLE),
                    RebaseAction::Fixup => (0x1D3B40, theme::CYAN),
                    RebaseAction::Drop => (theme::RED_BG, theme::RED),
                };
                action_buttons.push(
                    div()
                        .id(format!("rebase-action-{i}-{action:?}"))
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(47.))
                        .h(px(22.))
                        .rounded(px(4.))
                        .border_1()
                        .border_color(rgb(if selected { accent_fg } else { theme::BG_PANEL }))
                        .bg(rgb(if selected { accent_bg } else { theme::BG_HOVER }))
                        .text_color(rgb(if selected { accent_fg } else { theme::TEXT_DIM }))
                        .text_size(px(10.5))
                        .font_weight(if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(theme::BG_SELECTED_SOFT)))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.set_rebase_action(i, action, window, cx)
                        }))
                        .child(action.label())
                        .into_any_element(),
                );
            }

            let subject_text = if item.action == RebaseAction::Reword {
                match &item.message {
                    Some(msg) => {
                        format!("{}  →  {}", item.subject, msg.lines().next().unwrap_or(""))
                    }
                    None => format!("{}  →  (click Reword to set a new message)", item.subject),
                }
            } else {
                item.subject.clone()
            };

            rows.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(5.))
                    .bg(rgb(theme::BG_PANEL))
                    .border_1()
                    .border_color(rgb(theme::BORDER_SOFT))
                    .child(
                        div()
                            .w(px(18.))
                            .text_size(px(10.))
                            .text_color(rgb(theme::TEXT_DIM))
                            .child((i + 1).to_string()),
                    )
                    .child(
                        div()
                            .w(px(58.))
                            .flex_shrink_0()
                            .font_family("Menlo")
                            .text_size(px(10.))
                            .text_color(rgb(theme::TEXT_MUTED))
                            .child(item.short.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(11.5))
                            .text_color(rgb(theme::TEXT))
                            .child(subject_text),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap(px(3.))
                            .children(action_buttons),
                    )
                    .child(
                        btn_small(format!("rebase-up-{i}"), "↑", BtnKind::Ghost)
                            .opacity(if i == 0 { 0.3 } else { 1.0 })
                            .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                this.move_rebase_item(i, -1, cx)
                            })),
                    )
                    .child(
                        btn_small(format!("rebase-down-{i}"), "↓", BtnKind::Ghost)
                            .opacity(if i + 1 == count { 0.3 } else { 1.0 })
                            .on_click(cx.listener(move |this, _: &ClickEvent, _w, cx| {
                                this.move_rebase_item(i, 1, cx)
                            })),
                    )
                    .into_any_element(),
            );
        }

        let panel = div()
            .w(px(960.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(18.))
            .rounded(px(10.))
            .bg(rgb(theme::BG_PANEL_ALT))
            .border_1()
            .border_color(rgb(theme::BORDER))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &MouseDownEvent, _w, cx| cx.stop_propagation()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Interactive Rebase Plan"),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(rgb(theme::TEXT_DIM))
                            .child("Esc cancels"),
                    ),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(rgb(theme::TEXT_MUTED))
                    .whitespace_normal()
                    .child(format!(
                        "Base {} — {} · commits are listed oldest → newest (top is applied first). Use ↑ ↓ to reorder.",
                        plan.base_short, plan.base_subject
                    )),
            )
            .child(
                div()
                    .id("rebase-list")
                    .h(px(list_h))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .overflow_y_scroll()
                    .children(rows),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(theme::TEXT_DIM))
                            .child(format!("{kept} of {count} commits will be replayed")),
                    )
                    .child(div().flex_1())
                    .child(
                        btn("rebase-cancel", "Cancel", BtnKind::Secondary).on_click(
                            cx.listener(|this, _: &ClickEvent, _w, cx| this.close_rebase_plan(cx)),
                        ),
                    )
                    .child(
                        btn("rebase-start", "Start Rebase", BtnKind::Primary).on_click(
                            cx.listener(|this, _: &ClickEvent, _w, cx| this.start_rebase_plan(cx)),
                        ),
                    ),
            )
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(rgb(theme::TEXT_DIM))
                    .whitespace_normal()
                    .child("If Git stops on a conflict, resolve it, then use Continue in the yellow banner above. Edit stops so you can amend the commit before continuing."),
            );

        let overlay = div()
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x000000b8))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _w, cx| this.close_rebase_plan(cx)),
            )
            .child(panel);

        Some(overlay.into_any_element())
    }

    fn render_reflog_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let entries = self.reflog.clone();
        let busy = self.busy.is_some();
        let state_active = self.status.state.is_some();
        let clean = self.status.is_clean();
        let head_oid = self.status.head_oid.clone();
        let plan = self.undo_plan.clone();
        let can_history = !busy && !state_active && clean;
        let can_undo = can_history && plan.is_some();
        let undo_label = plan
            .as_ref()
            .map(|p| p.title())
            .unwrap_or_else(|| "Undo last operation".into());

        let mut rows: Vec<AnyElement> = Vec::new();
        for (i, entry) in entries.iter().enumerate() {
            let is_current = i == 0;
            let (action_bg, action_fg) = reflog_action_colors(&entry.action);
            let can_restore = can_history && !is_current && entry.oid != head_oid;
            let oid = entry.oid.clone();
            let short = entry.short.clone();
            let message = entry.message.clone();
            let mut restore =
                btn_small(format!("reflog-restore-{i}"), "Restore", BtnKind::Secondary);
            if can_restore {
                restore = restore.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.prompt_restore_reflog(
                        oid.clone(),
                        short.clone(),
                        message.clone(),
                        window,
                        cx,
                    )
                }));
            } else {
                restore = restore.opacity(0.35);
            }

            let mut row = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(34.))
                .flex_shrink_0()
                .px(px(12.))
                .bg(rgb(if is_current {
                    theme::BG_SELECTED_SOFT
                } else {
                    theme::BG_PANEL
                }))
                .border_b_1()
                .border_color(rgb(theme::BORDER_SOFT))
                .child(
                    div()
                        .w(px(58.))
                        .font_family("Menlo")
                        .text_size(px(10.))
                        .text_color(rgb(if is_current {
                            theme::ACCENT
                        } else {
                            theme::TEXT_DIM
                        }))
                        .child(entry.selector.clone()),
                )
                .child(chip(entry.action.clone(), action_bg, action_fg))
                .child(
                    div()
                        .w(px(62.))
                        .font_family("Menlo")
                        .text_size(px(10.5))
                        .text_color(rgb(theme::TEXT_MUTED))
                        .child(entry.short.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(11.5))
                        .text_color(rgb(theme::TEXT))
                        .child(entry.message.clone()),
                )
                .child(
                    div()
                        .text_size(px(10.))
                        .text_color(rgb(theme::TEXT_DIM))
                        .whitespace_nowrap()
                        .child(pretty_date(&entry.date)),
                );
            if is_current {
                row = row.child(chip("current", theme::ACCENT_SOFT, 0xFFFFFF));
            }
            rows.push(row.child(restore).into_any_element());
        }

        let mut content = div()
            .flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .bg(rgb(theme::BG_APP))
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(14.))
                    .pt(px(12.))
                    .pb(px(10.))
                    .border_b_1()
                    .border_color(rgb(theme::BORDER_SOFT))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Reflog"),
                            )
                            .child(chip(
                                format!("{} entries", entries.len()),
                                theme::BG_HOVER,
                                theme::TEXT_MUTED,
                            ))
                            .child(div().flex_1())
                            .child(
                                btn("reflog-undo", undo_label, BtnKind::Primary)
                                    .when(can_undo, |b| {
                                        b.on_click(cx.listener(
                                            |this, _: &ClickEvent, window, cx| {
                                                this.prompt_undo_last(window, cx)
                                            },
                                        ))
                                    })
                                    .when(!can_undo, |b| b.opacity(0.45)),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(theme::TEXT_MUTED))
                            .whitespace_normal()
                            .child("Every move of HEAD is recorded here. Undo returns to the tip before the last operation — for a rebase, the commit before the whole rebase started, never an intermediate commit. Restore uses git reset --hard and requires a clean working tree."),
                    )
                    .when(!can_history && !entries.is_empty(), |s| {
                        s.child(
                            div()
                                .text_size(px(10.5))
                                .text_color(rgb(theme::YELLOW))
                                .child(if busy {
                                    "Wait for the running operation to finish to undo or restore."
                                } else if state_active {
                                    "Finish or abort the in-progress operation to undo or restore."
                                } else {
                                    "Commit or stash local changes to undo or restore."
                                }),
                        )
                    }),
            );
        if entries.is_empty() {
            content = content.child(
                div()
                    .flex()
                    .flex_1()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .text_color(rgb(theme::TEXT_MUTED))
                    .text_size(px(12.))
                    .child(div().text_size(px(22.)).child("↺"))
                    .child("No reflog entries yet — make a commit or switch branches."),
            );
        } else {
            content = content.child(
                div()
                    .id("reflog-list")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows),
            );
        }
        content.into_any_element()
    }

    fn render_current_tab(&mut self, cx: &mut Context<Self>) -> AnyElement {
        match self.tab {
            Tab::Changes => self.render_changes_view(cx),
            Tab::Files => self.render_files_view(cx),
            Tab::Log => self.render_log_view(cx),
            Tab::Reflog => self.render_reflog_view(cx),
            Tab::Branches => self.render_branches_view(cx),
            Tab::Stash => self.render_stash_view(cx),
            Tab::PullRequests => self.render_pr_view(cx),
            Tab::Settings => self.render_settings_view(cx),
        }
    }

    fn render_modal(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (title, subtitle, input, confirm_label) = {
            let m = self.modal.as_ref()?;
            (
                m.title.clone(),
                m.subtitle.clone(),
                m.input.clone(),
                m.confirm_label.clone(),
            )
        };

        let overlay = div()
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x000000a8))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _w, cx| this.close_modal(cx)),
            )
            .child(
                div()
                    .w(px(540.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .p(px(20.))
                    .rounded(px(10.))
                    .bg(rgb(theme::BG_PANEL_ALT))
                    .border_1()
                    .border_color(rgb(theme::BORDER))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _: &MouseDownEvent, _w, cx| cx.stop_propagation()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .child(div().flex_1())
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(rgb(theme::TEXT_DIM))
                                    .child("Enter ↵"),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(rgb(theme::TEXT_MUTED))
                            .whitespace_normal()
                            .child(subtitle),
                    )
                    .child(input)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .mt(px(4.))
                            .child(div().flex_1())
                            .child(btn("modal-cancel", "Cancel", BtnKind::Secondary).on_click(
                                cx.listener(|this, _: &ClickEvent, _w, cx| this.close_modal(cx)),
                            ))
                            .child(
                                btn("modal-confirm", confirm_label, BtnKind::Primary).on_click(
                                    cx.listener(|this, _: &ClickEvent, _w, cx| {
                                        this.confirm_modal(cx)
                                    }),
                                ),
                            ),
                    ),
            );

        Some(overlay.into_any_element())
    }

    fn render_palette(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.palette_open {
            return None;
        }
        let cmds = self.filtered_palette_commands(cx);
        let shown = cmds.len().min(10);
        let mut items: Vec<AnyElement> = Vec::new();
        for (i, cmd) in cmds.iter().take(shown).enumerate() {
            let cmd = *cmd;
            items.push(
                div()
                    .id(format!("palette-item-{i}"))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(30.))
                    .px(px(12.))
                    .rounded(px(4.))
                    .bg(rgb(if i == 0 {
                        theme::BG_SELECTED_SOFT
                    } else {
                        theme::BG_PANEL_ALT
                    }))
                    .text_size(px(12.))
                    .text_color(rgb(theme::TEXT))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(theme::BG_HOVER)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.execute_palette_cmd(cmd, window, cx)
                    }))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(theme::TEXT_DIM))
                            .child("›"),
                    )
                    .child(cmd.label())
                    .into_any_element(),
            );
        }
        if items.is_empty() {
            items.push(
                div()
                    .px(px(14.))
                    .py(px(14.))
                    .text_size(px(12.))
                    .text_color(rgb(theme::TEXT_MUTED))
                    .child("No commands match your search.")
                    .into_any_element(),
            );
        }

        let remaining = cmds.len().saturating_sub(shown);

        let overlay = div()
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .pt(px(96.))
            .bg(rgba(0x00000090))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _w, cx| this.close_command_palette(cx)),
            )
            .child(
                div()
                    .w(px(620.))
                    .flex()
                    .flex_col()
                    .gap(px(7.))
                    .p(px(12.))
                    .rounded(px(10.))
                    .bg(rgb(theme::BG_PANEL_ALT))
                    .border_1()
                    .border_color(rgb(theme::BORDER))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _: &MouseDownEvent, _w, cx| cx.stop_propagation()),
                    )
                    .child(self.palette_query.clone())
                    .child(div().flex().flex_col().gap(px(2.)).children(items).when(
                        remaining > 0,
                        |s| {
                            s.child(
                                div()
                                    .px(px(12.))
                                    .pt(px(4.))
                                    .text_size(px(10.5))
                                    .text_color(rgb(theme::TEXT_DIM))
                                    .child(format!("{remaining} more — keep typing to filter")),
                            )
                        },
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .px(px(4.))
                            .text_size(px(10.))
                            .text_color(rgb(theme::TEXT_DIM))
                            .child("Enter ↵ run first command · Esc close"),
                    ),
            );

        Some(overlay.into_any_element())
    }
}
