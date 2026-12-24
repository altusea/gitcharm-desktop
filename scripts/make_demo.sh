#!/usr/bin/env bash
# Builds a realistic demo repository ("Aurora Notes") for trying GitCharm Desktop.
# Usage: scripts/make_demo.sh
set -euo pipefail

HERE="$(cd "$(dirname "$0")/.." && pwd)"
DEMO="$HERE/demo"
REPO="$DEMO/aurora-notes"
ORIGIN="$DEMO/origin/aurora-notes.git"

rm -rf "$DEMO"
mkdir -p "$REPO" "$DEMO/origin"
cd "$REPO"
git init -q -b main
git config user.name "Alex Rivera"
git config user.email "alex@aurora.dev"
git config commit.gpgsign false
git config core.autocrlf false

commit() {
  local date="$1" message="$2"
  git add -A
  GIT_AUTHOR_DATE="$date" GIT_COMMITTER_DATE="$date" git commit -q -m "$message"
}

mkdir -p src docs tests notes

cat > .gitignore <<'EOF'
/target
.DS_Store
*.swp
EOF

cat > Cargo.toml <<'EOF'
[package]
name = "aurora-notes"
version = "0.2.0"
edition = "2021"
description = "A tiny local-first Markdown notebook"

[dependencies]
serde = { version = "1", features = ["derive"] }
serde_json = "1"
EOF

cat > README.md <<'EOF'
# Aurora Notes

A tiny local-first Markdown notebook.

Aurora keeps every note as a plain `.md` file in a folder you choose, so
your writing stays portable and greppable.

## Quick start

```sh
cargo run -- ~/notes
```

## Philosophy

- Files over databases
- Fast, boring, offline-first
- A little color where it helps
EOF

cat > src/lib.rs <<'EOF'
//! Aurora Notes — a tiny local-first Markdown notebook.

pub mod store;

pub use store::{Note, Store};

/// The name printed by the command line interface.
pub const APP_NAME: &str = "Aurora Notes";

pub fn root_title(store: &Store) -> String {
    format!("{} — {}", APP_NAME, store.root().display())
}
EOF

cat > src/store.rs <<'EOF'
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// A single Markdown note on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub title: String,
    pub body: String,
}

/// A folder of Markdown notes.
pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn open(root: impl Into<PathBuf>) -> io::Result<Self> {
        let root = root.into();
        fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn list(&self) -> io::Result<Vec<Note>> {
        let mut notes = Vec::new();
        for entry in fs::read_dir(&self.root)? {
            let path = entry?.path();
            if path.extension().and_then(|e| e.to_str()) == Some("md") {
                let body = fs::read_to_string(&path)?;
                notes.push(Note {
                    title: title_of(&body, &path),
                    body,
                });
            }
        }
        notes.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
        Ok(notes)
    }
}

fn title_of(body: &str, path: &Path) -> String {
    body.lines()
        .find_map(|line| line.strip_prefix("# "))
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            path.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        })
}
EOF

cat > src/main.rs <<'EOF'
use std::env;

use aurora_notes::store::Store;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = env::args().nth(1).unwrap_or_else(|| ".".to_string());
    let store = Store::open(root)?;

    println!("{}", aurora_notes::root_title(&store));
    for note in store.list()? {
        println!("- {}", note.title);
    }
    Ok(())
}
EOF

cat > CHANGELOG.md <<'EOF'
# Changelog

All notable changes to Aurora Notes are documented here.

## [Unreleased]

- Nothing yet.

## [0.1.0]

- Initial local Markdown store.
EOF

commit "2026-10-29T09:12:00+08:00" "chore: bootstrap Aurora Notes project"

cat > src/render.rs <<'EOF'
//! Small, dependency-free Markdown helpers used by the list view.

use crate::store::Note;

/// Returns a short one-line preview for a note.
pub fn preview(note: &Note) -> String {
    note.body
        .lines()
        .skip_while(|line| line.starts_with('#') || line.trim().is_empty())
        .take(3)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Highlights the `# ` prefixed headings of a note as plain text.
pub fn outline(note: &Note) -> Vec<String> {
    note.body
        .lines()
        .filter_map(|line| line.strip_prefix('#'))
        .map(|line| line.trim_start_matches('#').trim().to_string())
        .filter(|line| !line.is_empty())
        .collect()
}
EOF

python3 - <<'PY'
p = 'src/lib.rs'
s = open(p).read()
s = s.replace('pub mod store;', 'pub mod render;\npub mod store;')
open(p, 'w').write(s)
PY

cat > tests/store_test.rs <<'EOF'
use std::fs;

use aurora_notes::store::Store;

#[test]
fn lists_notes_sorted_by_title() {
    let dir = std::env::temp_dir().join(format!("aurora-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("b.md"), "# Zebra\nbody").unwrap();
    fs::write(dir.join("a.md"), "# Apple\nbody").unwrap();

    let store = Store::open(&dir).unwrap();
    let titles: Vec<String> = store.list().unwrap().into_iter().map(|n| n.title).collect();
    assert_eq!(titles, vec!["Apple", "Zebra"]);
    fs::remove_dir_all(&dir).unwrap();
}
EOF

commit "2026-10-30T18:40:00+08:00" "feat(store): list Markdown notes alphabetically"

git switch -q -c feature/search

cat > src/search.rs <<'EOF'
//! Simple case-insensitive full-text search.

use crate::store::Note;

#[derive(Debug, Clone)]
pub struct Hit {
    pub title: String,
    pub line: usize,
    pub snippet: String,
}

pub fn search(notes: &[Note], query: &str) -> Vec<Hit> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }

    let mut hits = Vec::new();
    for note in notes {
        for (index, line) in note.body.lines().enumerate() {
            if line.to_lowercase().contains(&needle) {
                hits.push(Hit {
                    title: note.title.clone(),
                    line: index + 1,
                    snippet: line.trim().to_string(),
                });
            }
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_ignoring_case() {
        let notes = vec![Note { title: "Ideas".into(), body: "A local-first notebook\nMore tea".into() }];
        let hits = search(&notes, "NOTEBOOK");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line, 1);
    }
}
EOF

python3 - <<'PY'
p = 'src/lib.rs'
s = open(p).read()
s = s.replace('pub mod render;\npub mod store;', 'pub mod render;\npub mod search;\npub mod store;')
open(p, 'w').write(s)
PY
commit "2026-11-03T11:05:00+08:00" "feat(search): find notes by title and body"

cat > docs/architecture.md <<'EOF'
# Architecture

Aurora Notes is deliberately small:

```
src/
  main.rs      command line entry point
  lib.rs       public surface
  store.rs     the on-disk Markdown store
  render.rs    previews and outlines
  search.rs    case-insensitive search
```

## Design rules

1. Every note is a plain file.
2. The store only touches Markdown files.
3. The UI layer never writes directly to disk.
EOF
commit "2026-11-04T15:22:00+08:00" "docs: describe the module layout"

git switch -q main

python3 - <<'PY'
p = 'src/main.rs'
s = open(p).read()
s = s.replace('use aurora_notes::store::Store;', 'use aurora_notes::store::Store;\nuse aurora_notes::render;')
s = s.replace('        println!("- {}", note.title);', '        println!("- {} — {}", note.title, render::preview(&note));')
open(p, 'w').write(s)
PY
commit "2026-11-05T10:01:00+08:00" "feat(cli): print a short preview beside each title"

mkdir -p docs
cat > docs/quick-start.md <<'EOF'
# Quick start

1. `cargo run -- ~/notes`
2. Drop a Markdown file in that folder.
3. Run again to see it listed.

Aurora never renames or rewrites your note files.
EOF
commit "2026-11-06T16:45:00+08:00" "docs: add a quick start guide"

git merge --no-ff feature/search -m "Merge branch 'feature/search'" >/dev/null
GIT_AUTHOR_DATE="2026-11-07T09:30:00+08:00" GIT_COMMITTER_DATE="2026-11-07T09:30:00+08:00" git commit --amend -q --no-edit --date="2026-11-07T09:30:00+08:00" || true
git tag -a v0.1.0 -m "Aurora Notes 0.1.0" HEAD

git switch -q -c feature/color
python3 - <<'PY'
p = 'src/render.rs'
s = open(p).read()
s += '''

/// A tiny ANSI palette for terminals that support 24-bit color.
pub mod palette {
    pub const HEADING: &str = "\\x1b[38;2;122;162;247m";
    pub const MUTED: &str = "\\x1b[38;2;140;146;156m";
    pub const RESET: &str = "\\x1b[0m";
}
'''
open(p, 'w').write(s)
PY
commit "2026-11-09T13:20:00+08:00" "feat(render): add a small 24-bit color palette"

git switch -q main

python3 - <<'PY'
p = 'src/main.rs'
s = open(p).read()
s = s.replace('    let root = env::args().nth(1).unwrap_or_else(|| ".".to_string());', '    let mut args = env::args().skip(1);\n    let root = args.next().unwrap_or_else(|| ".".to_string());\n    let query = args.next();')
s = s.replace('''    for note in store.list()? {
        println!("- {} — {}", note.title, render::preview(&note));
    }
    Ok(())''', '''    let notes = store.list()?;
    if let Some(query) = query {
        for hit in aurora_notes::search::search(&notes, &query) {
            println!("{}:{}  {}", hit.title, hit.line, hit.snippet);
        }
    } else {
        for note in &notes {
            println!("- {} — {}", note.title, render::preview(note));
        }
    }
    Ok(())''')
open(p, 'w').write(s)
PY
commit "2026-11-10T19:08:00+08:00" "feat(cli): search notes from the command line"

cat > CHANGELOG.md <<'EOF'
# Changelog

All notable changes to Aurora Notes are documented here.

## [Unreleased]

- Command-line search.
- Optional 24-bit color output.

## [0.2.0]

- Search notes by title and body.
- Preview each note in the list.
- Added a quick start guide.

## [0.1.0]

- Initial local Markdown store.
- Case-insensitive search.
EOF
commit "2026-11-12T09:54:00+08:00" "docs: update the changelog for 0.2.0"
git tag v0.2.0 HEAD

# A small unmerged branch that adds a tiny statistics module.
git switch -q -c feature/stats
cat > src/stats.rs <<'EOF'
//! Word counts and reading time estimates.

use crate::store::Note;

pub fn word_count(note: &Note) -> usize {
    note.body.split_whitespace().count()
}

pub fn reading_minutes(note: &Note) -> usize {
    word_count(note).div_ceil(200).max(1)
}
EOF
python3 - <<'PY'
p = 'src/lib.rs'
s = open(p).read()
s = s.replace('pub mod search;\npub mod store;', 'pub mod search;\npub mod stats;\npub mod store;')
open(p, 'w').write(s)
PY
commit "2026-12-01T14:30:00+08:00" "feat(stats): add word count and reading-time helpers"

# Prepare a stash on main.
git switch -q main
python3 - <<'PY'
p = 'README.md'
s = open(p).read()
s = s.replace('A tiny local-first Markdown notebook.\n', 'A tiny local-first Markdown notebook with search and previews.\n')
open(p, 'w').write(s)
PY
cat > notes/offline-sync.md <<'EOF'
# Offline sync — rough notes

- Use a plain directory as the source of truth
- Sync conflicts should be visible, never silent
- Maybe an optional remote? Keep it boring first
EOF
git stash push -q -u -m "WIP: outline offline sync ideas"

# Publish the repository to a local bare remote.
git init -q --bare "$ORIGIN"
git remote add origin "$ORIGIN"
git push -q -u origin main
git push -q origin feature/search feature/color feature/stats
git push -q origin --tags
git fetch -q origin

# One local commit ahead of origin/main.
printf '\n## Search\n\nPass a second argument to search every note:\n\n```sh\ncargo run -- ~/notes notebook\n```\n' >> README.md
commit "2026-12-18T20:14:00+08:00" "docs: explain command-line search in the README"
git fetch -q origin

# Leave a realistic working tree: one staged file, several unstaged changes.
python3 - <<'PY'
p = 'src/store.rs'
s = open(p).read()
s = s.replace('    pub fn root(&self) -> &Path {\n        &self.root\n    }\n', '''    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The number of Markdown notes in the store.
    pub fn len(&self) -> io::Result<usize> {
        Ok(self.list()?.len())
    }

    pub fn is_empty(&self) -> io::Result<bool> {
        Ok(self.len()? == 0)
    }
''')
open(p, 'w').write(s)
PY
git add src/store.rs

python3 - <<'PY'
p = 'README.md'
s = open(p).read()
s = s.replace('Aurora keeps every note as a plain `.md` file in a folder you choose, so\nyour writing stays portable and greppable.', 'Aurora keeps every note as a plain `.md` file in a folder you choose.\nYour writing stays portable, greppable and yours.')
open(p, 'w').write(s)

p = 'src/main.rs'
s = open(p).read()
s = s.replace('    println!("{}", aurora_notes::root_title(&store));', '    println!("{}", aurora_notes::root_title(&store));\n    println!();')
open(p, 'w').write(s)
PY

mkdir -p notes
cat > notes/roadmap.md <<'EOF'
# Roadmap

- [ ] Backlinks
- [ ] Saved searches
- [ ] A tiny TUI
- [ ] Optional git sync

Keep each step small and testable.
EOF

cd "$DEMO"
echo "Demo repository ready: $REPO"
echo "Bare remote:            $ORIGIN"
git -C "$REPO" status --short --branch
