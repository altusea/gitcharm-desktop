//! Unified-diff parsing and presentation data used by GitCharm's diff viewer.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Add,
    Remove,
}

#[derive(Clone, Debug)]
pub struct DiffLine {
    pub kind: LineKind,
    pub old_no: Option<usize>,
    pub new_no: Option<usize>,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct DiffHunk {
    pub header: String,
    pub old_start: usize,
    pub new_start: usize,
    pub lines: Vec<DiffLine>,
}

#[derive(Clone, Debug, Default)]
pub struct FileDiff {
    pub old_path: Option<String>,
    pub new_path: Option<String>,
    pub hunks: Vec<DiffHunk>,
    pub is_binary: bool,
    pub is_new: bool,
    pub is_deleted: bool,
    pub additions: usize,
    pub deletions: usize,
    pub raw: String,
    pub note: Option<String>,
}

impl FileDiff {
    pub fn display_path(&self) -> &str {
        self.new_path
            .as_deref()
            .or(self.old_path.as_deref())
            .unwrap_or("unknown")
    }

    pub fn is_empty(&self) -> bool {
        self.hunks.is_empty() && !self.is_binary
    }
}

struct Builder {
    diff: FileDiff,
    old_no: usize,
    new_no: usize,
    in_hunk: bool,
}

impl Builder {
    fn new() -> Self {
        Self {
            diff: FileDiff::default(),
            old_no: 0,
            new_no: 0,
            in_hunk: false,
        }
    }

    fn finish(mut self) -> FileDiff {
        if self.diff.is_binary && self.diff.note.is_none() {
            self.diff.note = Some("Binary file — no text preview available".into());
        }
        if self.diff.hunks.is_empty() && !self.diff.is_binary && self.diff.note.is_none() {
            self.diff.note = Some("No textual changes to show".into());
        }
        self.diff
    }
}

fn parse_hunk_header(header: &str) -> (usize, usize) {
    // "@@ -12,4 +12,5 @@ optional section"
    let after = header.strip_prefix("@@ -").unwrap_or("");
    let mut it = after.split(' ');
    let old = it
        .next()
        .and_then(|v| v.split(',').next())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let new = it
        .next()
        .and_then(|v| v.strip_prefix('+'))
        .and_then(|v| v.split(',').next())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    (old, new)
}

fn parse_side_path(line: &str, prefix: &str) -> Option<String> {
    let raw = line.strip_prefix(prefix)?.trim_end_matches('\r');
    if raw == "/dev/null" {
        return None;
    }
    Some(
        raw.strip_prefix("a/")
            .or_else(|| raw.strip_prefix("b/"))
            .unwrap_or(raw)
            .to_string(),
    )
}

pub fn parse_unified_diff(text: &str) -> Vec<FileDiff> {
    let mut files: Vec<FileDiff> = Vec::new();
    let mut cur: Option<Builder> = None;

    for line in text.split('\n') {
        let line = line.trim_end_matches('\r');
        // A unified diff never contains a meaningful wholly-empty line: context
        // blank lines carry a leading space. Empty lines here are artifacts of
        // the trailing newline (or of `git show` separating sections).
        if line.is_empty() {
            continue;
        }
        if line.starts_with("diff --git ")
            || line.starts_with("diff --cc ")
            || line.starts_with("diff --combined ")
        {
            if let Some(b) = cur.take() {
                files.push(b.finish());
            }
            let mut b = Builder::new();
            b.diff.raw.push_str(line);
            b.diff.raw.push('\n');
            cur = Some(b);
            continue;
        }
        let Some(b) = cur.as_mut() else {
            continue;
        };
        b.diff.raw.push_str(line);
        b.diff.raw.push('\n');

        if !b.in_hunk {
            if line.starts_with("new file mode") {
                b.diff.is_new = true;
            } else if line.starts_with("deleted file mode") {
                b.diff.is_deleted = true;
            } else if line.starts_with("Binary files ") || line.starts_with("GIT binary patch") {
                b.diff.is_binary = true;
            } else if let Some(p) = parse_side_path(line, "--- ") {
                b.diff.old_path = Some(p);
            } else if line == "--- /dev/null" {
                b.diff.old_path = None;
                b.diff.is_new = true;
            } else if let Some(p) = parse_side_path(line, "+++ ") {
                b.diff.new_path = Some(p);
            } else if line == "+++ /dev/null" {
                b.diff.new_path = None;
                b.diff.is_deleted = true;
            } else if line.starts_with("@@ ") {
                let (old_start, new_start) = parse_hunk_header(line);
                b.old_no = old_start;
                b.new_no = new_start;
                b.diff.hunks.push(DiffHunk {
                    header: line.to_string(),
                    old_start,
                    new_start,
                    lines: Vec::new(),
                });
                b.in_hunk = true;
            }
            continue;
        }

        // Inside a hunk.
        if line.starts_with("@@ ") {
            let (old_start, new_start) = parse_hunk_header(line);
            b.old_no = old_start;
            b.new_no = new_start;
            b.diff.hunks.push(DiffHunk {
                header: line.to_string(),
                old_start,
                new_start,
                lines: Vec::new(),
            });
            continue;
        }
        if line.starts_with("\\ ") {
            // "\ No newline at end of file" — informational only.
            continue;
        }
        if line.starts_with("diff --git ") {
            continue;
        }
        let hunk = match b.diff.hunks.last_mut() {
            Some(h) => h,
            None => continue,
        };
        match line.chars().next() {
            Some('+') => {
                hunk.lines.push(DiffLine {
                    kind: LineKind::Add,
                    old_no: None,
                    new_no: Some(b.new_no),
                    text: line[1..].to_string(),
                });
                b.new_no += 1;
                b.diff.additions += 1;
            }
            Some('-') => {
                hunk.lines.push(DiffLine {
                    kind: LineKind::Remove,
                    old_no: Some(b.old_no),
                    new_no: None,
                    text: line[1..].to_string(),
                });
                b.old_no += 1;
                b.diff.deletions += 1;
            }
            Some(' ') | None => {
                hunk.lines.push(DiffLine {
                    kind: LineKind::Context,
                    old_no: Some(b.old_no),
                    new_no: Some(b.new_no),
                    text: line.get(1..).unwrap_or("").to_string(),
                });
                b.old_no += 1;
                b.new_no += 1;
            }
            _ => {
                // Combined-diff markers (e.g. "++", "--") or unexpected metadata.
                hunk.lines.push(DiffLine {
                    kind: LineKind::Context,
                    old_no: None,
                    new_no: None,
                    text: line.to_string(),
                });
            }
        }
    }

    if let Some(b) = cur.take() {
        files.push(b.finish());
    }

    // Derive a path when a diff only had a header (e.g. mode-only change).
    for f in &mut files {
        if f.new_path.is_none() && f.old_path.is_none() {
            if let Some(first) = f.raw.lines().next() {
                let parts: Vec<&str> = first.split(' ').collect();
                if parts.len() >= 4 {
                    let path = parts[3].trim_start_matches("b/").to_string();
                    f.new_path = Some(path);
                }
            }
        }
    }
    files
}

/// Build a synthetic diff for an untracked file.
pub fn synthesize_untracked(path: &str, content: &str) -> FileDiff {
    let mut diff = FileDiff {
        old_path: None,
        new_path: Some(path.to_string()),
        is_new: true,
        raw: String::new(),
        ..Default::default()
    };
    let mut hunk = DiffHunk {
        header: String::new(),
        old_start: 0,
        new_start: 1,
        lines: Vec::new(),
    };
    let lines: Vec<&str> = content.split('\n').collect();
    let count = if content.ends_with('\n') || content.is_empty() {
        lines.len().saturating_sub(1)
    } else {
        lines.len()
    };
    hunk.header = format!("@@ -0,0 +1,{count} @@");
    for (i, line) in lines.iter().enumerate() {
        if i + 1 > count {
            break;
        }
        hunk.lines.push(DiffLine {
            kind: LineKind::Add,
            old_no: None,
            new_no: Some(i + 1),
            text: (*line).to_string(),
        });
        diff.additions += 1;
    }
    diff.hunks.push(hunk);
    diff
}

/// Render arbitrary text (for example conflicted file contents) as context lines.
pub fn synthesize_text(path: &str, content: &str, note: &str) -> FileDiff {
    let mut diff = FileDiff {
        old_path: Some(path.to_string()),
        new_path: Some(path.to_string()),
        note: Some(note.to_string()),
        raw: content.to_string(),
        ..Default::default()
    };
    let lines: Vec<&str> = content.split('\n').collect();
    let count = if content.ends_with('\n') {
        lines.len().saturating_sub(1)
    } else {
        lines.len()
    };
    let mut hunk = DiffHunk {
        header: format!("@@ -1,{count} +1,{count} @@"),
        old_start: 1,
        new_start: 1,
        lines: Vec::new(),
    };
    for (i, line) in lines.iter().take(count).enumerate() {
        hunk.lines.push(DiffLine {
            kind: LineKind::Context,
            old_no: Some(i + 1),
            new_no: Some(i + 1),
            text: (*line).to_string(),
        });
    }
    diff.hunks.push(hunk);
    diff
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_simple_unified_diff() {
        let text = "diff --git a/a.txt b/a.txt\nindex 1..2 100644\n--- a/a.txt\n+++ b/a.txt\n@@ -1,3 +1,4 @@\n one\n+new\n two\n-three\n\\ No newline at end of file\n";
        let files = parse_unified_diff(text);
        assert_eq!(files.len(), 1);
        let f = &files[0];
        assert_eq!(f.new_path.as_deref(), Some("a.txt"));
        assert_eq!(f.additions, 1);
        assert_eq!(f.deletions, 1);
        let lines = &f.hunks[0].lines;
        assert_eq!(lines[0].kind, LineKind::Context);
        assert_eq!(lines[0].old_no, Some(1));
        assert_eq!(lines[1].kind, LineKind::Add);
        assert_eq!(lines[1].new_no, Some(2));
        assert_eq!(lines[2].kind, LineKind::Context);
        assert_eq!(lines[2].old_no, Some(2));
        assert_eq!(lines[2].new_no, Some(3));
        assert_eq!(lines[3].kind, LineKind::Remove);
        assert_eq!(lines[3].old_no, Some(3));
    }

    #[test]
    fn untracked_files_get_a_synthetic_additive_diff() {
        let d = synthesize_untracked("notes/a.md", "one\ntwo\n");
        assert_eq!(d.additions, 2);
        assert_eq!(d.hunks[0].lines.len(), 2);
        assert!(d.hunks[0].lines.iter().all(|l| l.kind == LineKind::Add));
    }

    #[test]
    fn binary_diff_is_flagged() {
        let text = "diff --git a/a.png b/a.png\nnew file mode 100644\nBinary files /dev/null and b/a.png differ\n";
        let files = parse_unified_diff(text);
        assert_eq!(files.len(), 1);
        assert!(files[0].is_binary);
    }
}
