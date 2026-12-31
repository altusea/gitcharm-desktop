//! Off-screen screenshot harness used for visual verification and README images.
//! Enabled with `--features screenshot`; it uses GPUI's real macOS renderer but
//! opens the window at an off-screen position.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{AppContext as _, HeadlessAppContext, px, size};

use crate::app::{GitCharmApp, Tab};

fn parse_tab(s: &str) -> Option<Tab> {
    match s.to_lowercase().as_str() {
        "changes" => Some(Tab::Changes),
        "files" => Some(Tab::Files),
        "log" => Some(Tab::Log),
        "reflog" => Some(Tab::Reflog),
        "branches" => Some(Tab::Branches),
        "stash" => Some(Tab::Stash),
        "prs" | "pullrequests" => Some(Tab::PullRequests),
        "settings" => Some(Tab::Settings),
        _ => None,
    }
}

pub fn capture(repo: &Path, out: &Path, tab: &str, width: f32, height: f32) -> Result<(), String> {
    let platform = gpui_platform::current_platform(false);
    let text_system = platform.text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(()), || {
        gpui_platform::current_headless_renderer()
    });
    let repo_path = repo.to_path_buf();
    let handle = cx
        .open_window(size(px(width), px(height)), move |_window, cx| {
            cx.new(|cx| GitCharmApp::new(cx, vec![repo_path]))
        })
        .map_err(|e| format!("could not open offscreen window: {e:#}"))?;

    cx.run_until_parked();
    if tab == "rebase" {
        handle
            .update(&mut cx, |app, _window, cx| {
                app.select_tab(Tab::Log, cx);
                let base = app
                    .log
                    .iter()
                    .find(|c| c.subject == "feat(render): add a small 24-bit color palette")
                    .map(|c| c.oid.clone());
                if let Some(base) = base {
                    app.open_rebase_plan(base, cx);
                }
                if let Some(plan) = app.rebase_plan.as_mut() {
                    if plan.items.len() > 2 {
                        plan.items[1].action = crate::app::RebaseAction::Reword;
                        plan.items[1].message =
                            Some("docs(render): document the ANSI palette constants".into());
                        plan.items[2].action = crate::app::RebaseAction::Squash;
                    }
                    if plan.items.len() > 3 {
                        plan.items[3].action = crate::app::RebaseAction::Drop;
                    }
                }
                cx.notify();
            })
            .map_err(|e| format!("could not open rebase plan: {e:#}"))?;
        cx.run_until_parked();
    } else if let Some(tab) = parse_tab(tab) {
        handle
            .update(&mut cx, |app, _window, cx| {
                if tab != Tab::Changes {
                    app.select_tab(tab, cx);
                }
                // File-reader screenshots should show source, not the first
                // (often dotfile/plaintext) entry in the repository.
                if tab == Tab::Files {
                    if let Some(path) = app.repo_files.iter().find(|p| p.ends_with(".rs")).cloned()
                    {
                        app.open_file_in_reader(path, cx);
                    }
                }
            })
            .map_err(|e| format!("could not select tab: {e:#}"))?;
        cx.run_until_parked();
    }

    let image = cx
        .capture_screenshot(handle.into())
        .map_err(|e| format!("screenshot capture failed: {e:#}"))?;
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    image
        .save(out)
        .map_err(|e| format!("could not save screenshot: {e}"))?;
    println!("wrote {}", out.display());
    Ok(())
}

/// Entry point used by `gitcharm-screenshot`.
pub fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--rebase-selftest") {
        let Some(repo) = args.get(1) else {
            eprintln!("usage: gitcharm-screenshot --rebase-selftest <repository>");
            std::process::exit(2);
        };
        if let Err(e) = selftest_rebase(Path::new(repo)) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        println!("rebase self-test passed");
        return;
    }
    if args.len() < 2 {
        eprintln!(
            "usage: gitcharm-screenshot <repository> <output.png> [changes|files|log|reflog|branches|stash|prs|settings|rebase] [width] [height]"
        );
        std::process::exit(2);
    }
    let repo = PathBuf::from(&args[0]);
    let out = PathBuf::from(&args[1]);
    let tab = args.get(2).map(String::as_str).unwrap_or("changes");
    let width: f32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(1440.0);
    let height: f32 = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(900.0);
    if let Err(e) = capture(&repo, &out, tab, width, height) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

/// Headless end-to-end check of the rebase-plan workflow (not just the Git
/// backend): open a plan, alter actions, run it through the app's async task
/// machinery and report the resulting HEAD.
pub fn selftest_rebase(repo: &Path) -> Result<(), String> {
    let platform = gpui_platform::current_platform(false);
    let text_system = platform.text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(()), || {
        gpui_platform::current_headless_renderer()
    });
    let repo_path = repo.to_path_buf();
    let handle = cx
        .open_window(size(px(1440.), px(900.)), move |_window, cx| {
            cx.new(|cx| GitCharmApp::new(cx, vec![repo_path]))
        })
        .map_err(|e| format!("could not open headless window: {e:#}"))?;
    cx.run_until_parked();

    handle
        .update(&mut cx, |app, _window, cx| {
            app.select_tab(Tab::Log, cx);
            let base = app
                .log
                .iter()
                .find(|c| c.subject == "feat(render): add a small 24-bit color palette")
                .map(|c| c.oid.clone())
                .expect("sandbox base commit not found");
            app.open_rebase_plan(base, cx);
            let plan = app
                .rebase_plan
                .as_mut()
                .expect("rebase plan was not created");
            plan.items[1].action = crate::app::RebaseAction::Reword;
            plan.items[1].message =
                Some("docs(render): document the ANSI palette constants".into());
            plan.items[2].action = crate::app::RebaseAction::Squash;
            plan.items[3].action = crate::app::RebaseAction::Drop;
            app.start_rebase_plan(cx);
            assert!(app.busy.is_some(), "rebase task was not scheduled");
        })
        .map_err(|e| format!("could not start the rebase plan: {e:#}"))?;

    cx.run_until_parked();

    let (busy, toast, head, count, clean) = handle
        .update(&mut cx, |app, _window, _cx| {
            (
                app.busy.clone(),
                app.toast.as_ref().map(|t| t.text.clone()),
                app.log
                    .first()
                    .map(|c| c.subject.clone())
                    .unwrap_or_default(),
                app.log.len(),
                app.status.is_clean(),
            )
        })
        .map_err(|e| format!("could not read the app after rebase: {e:#}"))?;

    println!("busy={busy:?}");
    println!("toast={toast:?}");
    println!("head={head:?}");
    println!("log_count={count} clean={clean}");
    if busy.is_some() {
        return Err("rebase task did not finish under the headless dispatcher".into());
    }
    if !head.contains("ANSI palette constants") {
        return Err(format!("unexpected HEAD subject after rebase: {head}"));
    }
    if !clean {
        return Err("working tree is not clean after the rebase self-test".into());
    }
    Ok(())
}
