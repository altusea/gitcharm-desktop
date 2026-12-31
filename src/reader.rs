//! Reading repository files for the in-app reader.
//!
//! The reader is intentionally read-only. It decodes the file as UTF-8 (lossy),
//! detects binary content, caps very large files to a safe number of lines/bytes,
//! and pre-computes syntax-highlighted spans so rendering a frame stays cheap.

use std::io::Read;
use std::path::{Component, Path};

use crate::highlight::{self, Language, Span};

/// Maximum number of bytes read from a file.
pub const MAX_FILE_BYTES: usize = 512 * 1024;
/// Maximum number of lines highlighted and offered to the view.
pub const MAX_FILE_LINES: usize = 3000;

#[derive(Debug)]
pub struct OpenFile {
    pub path: String,
    pub language: Language,
    /// Highlighted lines, one inner Vec per source line.
    pub lines: Vec<Vec<Span>>,
    pub total_lines: usize,
    pub bytes: u64,
    pub truncated: bool,
    pub binary: bool,
    pub max_chars: usize,
}

impl OpenFile {
    pub fn empty(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            language: Language::PlainText,
            lines: Vec::new(),
            total_lines: 0,
            bytes: 0,
            truncated: false,
            binary: false,
            max_chars: 0,
        }
    }
}

fn is_safe_relative(path: &str) -> bool {
    let p = Path::new(path);
    !p.as_os_str().is_empty()
        && !p.is_absolute()
        && p.components().all(|c| matches!(c, Component::Normal(_)))
}

fn looks_binary(bytes: &[u8]) -> bool {
    let sample = &bytes[..bytes.len().min(8192)];
    if sample.contains(&0) {
        return true;
    }
    let controls = sample
        .iter()
        .filter(|b| **b < 0x20 && !matches!(**b, b'\n' | b'\r' | b'\t' | 0x0c))
        .count();
    !sample.is_empty() && controls * 10 > sample.len()
}

fn language_hint(text: &str) -> Option<&str> {
    text.lines().next()
}

/// Read and highlight a file relative to the repository root.
pub fn read_file(root: &Path, path: &str) -> Result<OpenFile, String> {
    if !is_safe_relative(path) {
        return Err(format!("Refusing to read outside the repository: {path}"));
    }
    let full = root.join(path);
    let meta = std::fs::metadata(&full).map_err(|e| format!("Could not read {path}: {e}"))?;
    if meta.is_dir() {
        return Err(format!("{path} is a directory, not a file"));
    }
    let bytes = meta.len();
    let mut file = std::fs::File::open(&full).map_err(|e| format!("Could not open {path}: {e}"))?;
    let mut buf = Vec::new();
    file.by_ref()
        .take(MAX_FILE_BYTES as u64 + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("Could not read {path}: {e}"))?;
    let byte_truncated = buf.len() > MAX_FILE_BYTES;
    if byte_truncated {
        buf.truncate(MAX_FILE_BYTES);
    }

    if looks_binary(&buf) {
        let mut file = OpenFile::empty(path);
        file.bytes = bytes;
        file.binary = true;
        return Ok(file);
    }

    let mut text = String::from_utf8_lossy(&buf).into_owned();
    if let Some(rest) = text.strip_prefix('\u{feff}') {
        text = rest.to_string();
    }
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    // A byte cap can cut a line in half. Drop that partial line instead of
    // displaying a mangled tail fragment.
    let mut text = if byte_truncated {
        match text.rfind('\n') {
            Some(pos) => text[..pos].to_string(),
            None => String::new(),
        }
    } else {
        text
    };
    if text.ends_with('\n') {
        text.pop();
    }
    let text = text.as_str();
    let language = highlight::detect_language(path, language_hint(text));

    if text.is_empty() {
        let mut file = OpenFile::empty(path);
        file.language = language;
        file.bytes = bytes;
        return Ok(file);
    }

    let mut lines: Vec<&str> = text.split('\n').collect();
    let total_lines = lines.len();
    let truncated = byte_truncated || total_lines > MAX_FILE_LINES;
    if lines.len() > MAX_FILE_LINES {
        lines.truncate(MAX_FILE_LINES);
    }
    let highlighted = highlight::highlight_lines(language, &lines);
    let max_chars = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);

    Ok(OpenFile {
        path: path.to_string(),
        language,
        lines: highlighted,
        total_lines,
        bytes,
        truncated,
        binary: false,
        max_chars,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::highlight::TokenKind;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "gitcharm-reader-{}-{}-{}",
            name,
            std::process::id(),
            n
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_and_highlights_rust_source() {
        let dir = temp_dir("rust");
        std::fs::write(dir.join("lib.rs"), "pub fn hi() {\n    let x = 42;\n}\n").unwrap();
        let file = read_file(&dir, "lib.rs").unwrap();
        assert_eq!(file.language, Language::Rust);
        assert_eq!(file.total_lines, 3);
        assert_eq!(file.lines.len(), 3);
        assert_eq!(file.lines[0][0].kind, TokenKind::Keyword);
        assert_eq!(file.max_chars, "    let x = 42;".chars().count());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn detects_binary_files_without_rendering_text() {
        let dir = temp_dir("binary");
        std::fs::write(dir.join("blob.bin"), [0u8, 1, 2, 3, 0, 255]).unwrap();
        let file = read_file(&dir, "blob.bin").unwrap();
        assert!(file.binary);
        assert!(file.lines.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_paths_outside_the_repository() {
        let dir = temp_dir("traversal");
        assert!(read_file(&dir, "../etc/passwd").is_err());
        assert!(read_file(&dir, "/etc/passwd").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn truncates_large_files_to_the_line_cap() {
        let dir = temp_dir("large");
        let body = "x\n".repeat(MAX_FILE_LINES + 25);
        std::fs::write(dir.join("big.txt"), body).unwrap();
        let file = read_file(&dir, "big.txt").unwrap();
        assert!(file.truncated);
        assert_eq!(file.lines.len(), MAX_FILE_LINES);
        assert_eq!(file.total_lines, MAX_FILE_LINES + 25);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_file_is_reported_as_empty() {
        let dir = temp_dir("empty");
        std::fs::write(dir.join("empty.txt"), "").unwrap();
        let file = read_file(&dir, "empty.txt").unwrap();
        assert!(!file.binary);
        assert!(file.lines.is_empty());
        assert_eq!(file.total_lines, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
