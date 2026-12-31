//! Syntax highlighting for the repository reader.
//!
//! The primary highlighter is Microsoft Edit's own LSH engine. The `.lsh`
//! rules in `languages/edit/` are synced from microsoft/edit by
//! `scripts/sync_edit_highlights.py`, compiled into bytecode by `build.rs`,
//! and executed here by the `lsh` crate. This gives the reader the exact
//! upstream language associations and rules (including Markdown fenced code
//! blocks delegating to the fenced language).
//!
//! A small built-in lexer remains as a fallback for languages that Edit does
//! not ship rules for (TypeScript, CSS, Dockerfile, plain text) and for very
//! long lines, where LSH intentionally skips highlighting.

#[allow(dead_code)]
mod edit_defs {
    include!(concat!(env!("OUT_DIR"), "/edit_lsh_definitions.rs"));
}

use lsh::runtime::{Highlight, Runtime};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    PlainText,
    Rust,
    Go,
    Java,
    C,
    Cpp,
    CSharp,
    FSharp,
    Python,
    JavaScript,
    TypeScript,
    Json,
    Toml,
    Yaml,
    Markdown,
    Html,
    Xml,
    Css,
    Shell,
    Fish,
    Sql,
    Ruby,
    Lua,
    Zig,
    Odin,
    Assembly,
    Make,
    Ini,
    Diff,
    Dockerfile,
    PowerShell,
    GitCommit,
    GitRebase,
    Ignore,
    Lsh,
}

impl Language {
    /// Human-readable name shown in the reader header.
    pub fn label(self) -> &'static str {
        match self {
            Language::PlainText => "Plain Text",
            Language::Rust => "Rust",
            Language::Go => "Go",
            Language::Java => "Java",
            Language::C => "C",
            Language::Cpp => "C++",
            Language::CSharp => "C#",
            Language::FSharp => "F#",
            Language::Python => "Python",
            Language::JavaScript => "JavaScript",
            Language::TypeScript => "TypeScript",
            Language::Json => "JSON",
            Language::Toml => "TOML",
            Language::Yaml => "YAML",
            Language::Markdown => "Markdown",
            Language::Html => "HTML",
            Language::Xml => "XML",
            Language::Css => "CSS",
            Language::Shell => "Shell",
            Language::Fish => "Fish",
            Language::Sql => "SQL",
            Language::Ruby => "Ruby",
            Language::Lua => "Lua",
            Language::Zig => "Zig",
            Language::Odin => "Odin",
            Language::Assembly => "Assembly",
            Language::Make => "Make",
            Language::Ini => "INI / Properties",
            Language::Diff => "Diff",
            Language::Dockerfile => "Dockerfile",
            Language::PowerShell => "PowerShell",
            Language::GitCommit => "Git Commit",
            Language::GitRebase => "Git Rebase",
            Language::Ignore => "Ignore",
            Language::Lsh => "LSH",
        }
    }

    /// The upstream microsoft/edit definition id that provides this language's
    /// rules, if any. The four custom extras return `None`.
    fn edit_id(self) -> Option<&'static str> {
        Some(match self {
            Language::Rust => "rust",
            Language::Go => "go",
            Language::Java => "java",
            Language::C => "c",
            Language::Cpp => "cpp",
            Language::CSharp => "csharp",
            Language::FSharp => "fsharp",
            Language::Python => "python",
            Language::JavaScript => "javascript",
            Language::Json => "json",
            Language::Toml => "toml",
            Language::Yaml => "yaml",
            Language::Markdown => "markdown",
            Language::Html | Language::Xml => "xml",
            Language::Shell => "shellscript",
            Language::Fish => "fish",
            Language::Sql => "sql",
            Language::Ruby => "ruby",
            Language::Lua => "lua",
            Language::Zig => "zig",
            Language::Odin => "odin",
            Language::Assembly => "gas",
            Language::Make => "makefile",
            Language::Ini => "properties",
            Language::Diff => "diff",
            Language::PowerShell => "powershell",
            Language::GitCommit => "git-commit",
            Language::GitRebase => "git-rebase",
            Language::Ignore => "ignore",
            Language::Lsh => "lsh",
            Language::PlainText | Language::TypeScript | Language::Css | Language::Dockerfile => {
                return None;
            }
        })
    }

    fn from_edit_id(id: &str) -> Option<Language> {
        Some(match id {
            "c" => Language::C,
            "cpp" => Language::Cpp,
            "csharp" => Language::CSharp,
            "diff" => Language::Diff,
            "fish" => Language::Fish,
            "fsharp" => Language::FSharp,
            "gas" => Language::Assembly,
            "git-commit" => Language::GitCommit,
            "git-rebase" => Language::GitRebase,
            "go" => Language::Go,
            "ignore" => Language::Ignore,
            "java" => Language::Java,
            "javascript" => Language::JavaScript,
            "json" => Language::Json,
            "lsh" => Language::Lsh,
            "lua" => Language::Lua,
            "makefile" => Language::Make,
            "markdown" => Language::Markdown,
            "odin" => Language::Odin,
            "powershell" => Language::PowerShell,
            "properties" => Language::Ini,
            "python" => Language::Python,
            "ruby" => Language::Ruby,
            "rust" => Language::Rust,
            "shellscript" => Language::Shell,
            "sql" => Language::Sql,
            "toml" => Language::Toml,
            "xml" => Language::Xml,
            "yaml" => Language::Yaml,
            "zig" => Language::Zig,
            _ => return None,
        })
    }
}

/// Resolve a path (and optionally its first line for a shebang) to a language.
pub fn detect_language(path: &str, first_line: Option<&str>) -> Language {
    let name = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_ascii_lowercase();
    let ext = name.rsplit_once('.').map(|(_, e)| e);

    let by_name = match name.as_str() {
        "makefile" | "gnumakefile" | "bsdmakefile" | "justfile" => Some(Language::Make),
        "dockerfile" => Some(Language::Dockerfile),
        "rakefile" | "gemfile" | "guardfile" | "vagrantfile" => Some(Language::Ruby),
        "cmakelists.txt" => Some(Language::Make),
        "cargo.lock" => Some(Language::Toml),
        ".bashrc" | ".bash_profile" | ".zshrc" | ".profile" | ".zlogin" => Some(Language::Shell),
        ".editorconfig" | ".gitconfig" => Some(Language::Ini),
        _ => None,
    };
    if let Some(lang) = by_name {
        return lang;
    }
    if name.starts_with("dockerfile.") {
        return Language::Dockerfile;
    }
    if matches!(ext, Some("html" | "htm" | "xhtml")) {
        return Language::Html;
    }
    // Prefer the upstream edit path associations. They cover extensions,
    // special file names and multi-suffix names (e.g. **/*.csproj.user).
    if let Some(lang) = language_for_path(path) {
        return lang;
    }

    if let Some(ext) = ext {
        let lang = match ext {
            "rs" => Some(Language::Rust),
            "go" => Some(Language::Go),
            "java" => Some(Language::Java),
            "c" | "h" => Some(Language::C),
            "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" | "inl" => Some(Language::Cpp),
            "cs" => Some(Language::CSharp),
            "fs" | "fsi" | "fsx" | "fsscript" => Some(Language::FSharp),
            "py" | "pyw" | "pyi" => Some(Language::Python),
            "js" | "mjs" | "cjs" | "jsx" => Some(Language::JavaScript),
            "ts" | "mts" | "cts" | "tsx" => Some(Language::TypeScript),
            "json" | "jsonc" | "json5" | "jsonl" => Some(Language::Json),
            "toml" => Some(Language::Toml),
            "yaml" | "yml" => Some(Language::Yaml),
            "md" | "markdown" | "mdx" => Some(Language::Markdown),
            "html" | "htm" | "xhtml" => Some(Language::Html),
            "xml" | "svg" | "plist" | "xaml" | "csproj" | "fsproj" | "vbproj" | "props"
            | "targets" => Some(Language::Xml),
            "css" | "scss" | "sass" | "less" => Some(Language::Css),
            "sh" | "bash" | "zsh" | "ksh" | "dash" => Some(Language::Shell),
            "fish" => Some(Language::Fish),
            "sql" => Some(Language::Sql),
            "rb" | "rake" | "gemspec" | "ru" => Some(Language::Ruby),
            "lua" => Some(Language::Lua),
            "zig" => Some(Language::Zig),
            "odin" => Some(Language::Odin),
            "s" | "asm" | "nasm" => Some(Language::Assembly),
            "mk" | "mak" => Some(Language::Make),
            "ini" | "cfg" | "conf" | "properties" => Some(Language::Ini),
            "diff" | "patch" => Some(Language::Diff),
            "dockerfile" => Some(Language::Dockerfile),
            "txt" | "text" | "log" | "csv" => Some(Language::PlainText),
            _ => None,
        };
        if let Some(lang) = lang {
            return lang;
        }
    }

    if let Some(line) = first_line {
        if line.starts_with("#!") {
            let lower = line.to_ascii_lowercase();
            if lower.contains("python") {
                return Language::Python;
            }
            if lower.contains("node") || lower.contains("deno") || lower.contains("bun") {
                return Language::JavaScript;
            }
            if lower.contains("ruby") {
                return Language::Ruby;
            }
            if lower.contains("lua") {
                return Language::Lua;
            }
            if lower.contains("fish") {
                return Language::Fish;
            }
            if lower.contains("sh") || lower.contains("zsh") || lower.contains("ksh") {
                return Language::Shell;
            }
        }
    }
    Language::PlainText
}

fn language_for_path(path: &str) -> Option<Language> {
    for (pattern, language) in edit_defs::FILE_ASSOCIATIONS {
        if lsh::glob::glob_match(pattern.as_bytes(), path.as_bytes()) {
            if let Some(found) = Language::from_edit_id(language.id) {
                return Some(found);
            }
        }
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Text,
    Keyword,
    Type,
    Constant,
    Variable,
    String,
    Number,
    Comment,
    Function,
    Property,
    Tag,
    Attribute,
    Operator,
    Punctuation,
    Heading,
    Link,
    Emphasis,
    Marker,
    Code,
    Added,
    Removed,
    Header,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub kind: TokenKind,
}

#[derive(Clone, Debug, Default)]
pub struct HighlightState {
    in_block_comment: bool,
    in_multiline: Option<&'static str>,
    markdown_fence: Option<char>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PropertyMode {
    None,
    Yaml,
    Toml,
    Css,
}

#[derive(Clone, Copy)]
struct Syntax {
    line_comments: &'static [&'static str],
    block_comment: Option<(&'static str, &'static str)>,
    quotes: &'static [char],
    multiline_quotes: &'static [&'static str],
    keywords: &'static [&'static str],
    types: &'static [&'static str],
    constants: &'static [&'static str],
    case_insensitive: bool,
    property: PropertyMode,
    markup: bool,
    preprocessor: bool,
    rust_macros: bool,
}

impl Default for Syntax {
    fn default() -> Self {
        Self {
            line_comments: &[],
            block_comment: None,
            quotes: &[],
            multiline_quotes: &[],
            keywords: &[],
            types: &[],
            constants: &[],
            case_insensitive: false,
            property: PropertyMode::None,
            markup: false,
            preprocessor: false,
            rust_macros: false,
        }
    }
}

const C_LIKE_KEYWORDS: &[&str] = &[
    "auto",
    "break",
    "case",
    "const",
    "continue",
    "default",
    "do",
    "else",
    "enum",
    "extern",
    "for",
    "goto",
    "if",
    "inline",
    "register",
    "restrict",
    "return",
    "sizeof",
    "static",
    "struct",
    "switch",
    "typedef",
    "union",
    "volatile",
    "while",
    "using",
    "namespace",
    "class",
    "public",
    "private",
    "protected",
    "virtual",
    "override",
    "final",
    "new",
    "delete",
    "template",
    "typename",
    "constexpr",
    "consteval",
    "constinit",
    "nullptr",
    "this",
    "operator",
    "friend",
    "explicit",
    "mutable",
    "try",
    "catch",
    "throw",
    "noexcept",
    "decltype",
    "concept",
    "requires",
    "co_await",
    "co_return",
    "co_yield",
];

const C_LIKE_TYPES: &[&str] = &[
    "void",
    "char",
    "short",
    "int",
    "long",
    "float",
    "double",
    "signed",
    "unsigned",
    "bool",
    "wchar_t",
    "char8_t",
    "char16_t",
    "char32_t",
    "size_t",
    "ssize_t",
    "ptrdiff_t",
    "int8_t",
    "int16_t",
    "int32_t",
    "int64_t",
    "uint8_t",
    "uint16_t",
    "uint32_t",
    "uint64_t",
    "uintptr_t",
    "intptr_t",
    "FILE",
    "string",
    "vector",
    "map",
    "set",
    "unique_ptr",
    "shared_ptr",
    "optional",
];

const JS_KEYWORDS: &[&str] = &[
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "export",
    "extends",
    "finally",
    "for",
    "from",
    "function",
    "get",
    "if",
    "import",
    "in",
    "instanceof",
    "let",
    "new",
    "of",
    "return",
    "set",
    "static",
    "super",
    "switch",
    "this",
    "throw",
    "try",
    "typeof",
    "var",
    "void",
    "while",
    "with",
    "yield",
    "as",
    "enum",
    "implements",
    "interface",
    "namespace",
    "private",
    "protected",
    "public",
    "readonly",
    "type",
    "declare",
    "abstract",
    "keyof",
    "satisfies",
    "infer",
    "is",
    "asserts",
];

const JS_TYPES: &[&str] = &[
    "any", "boolean", "number", "string", "symbol", "unknown", "never", "object", "bigint",
    "Array", "Object", "String", "Number", "Boolean", "Promise", "Map", "Set", "Date", "Error",
    "RegExp", "JSON", "Math", "console", "window", "document", "Record", "Partial", "Required",
];

const PYTHON_KEYWORDS: &[&str] = &[
    "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif",
    "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda",
    "nonlocal", "not", "or", "pass", "raise", "return", "try", "while", "with", "yield",
];

const PYTHON_TYPES: &[&str] = &[
    "int",
    "str",
    "float",
    "bool",
    "bytes",
    "bytearray",
    "list",
    "dict",
    "set",
    "tuple",
    "frozenset",
    "object",
    "type",
    "range",
    "complex",
    "memoryview",
    "slice",
];

const PYTHON_CONSTANTS: &[&str] = &["None", "True", "False", "NotImplemented", "Ellipsis"];

const SHELL_KEYWORDS: &[&str] = &[
    "if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case", "esac",
    "in", "function", "select", "time", "coproc", "return", "exit", "break", "continue", "local",
    "export", "readonly", "declare", "typeset", "set", "unset", "shift", "source", "alias", "eval",
    "exec", "trap", "wait", "true", "false",
];

const FISH_KEYWORDS: &[&str] = &[
    "if", "else", "switch", "case", "for", "while", "begin", "end", "function", "set", "and", "or",
    "not", "in", "command", "status", "return", "break", "continue", "builtin", "test", "contains",
    "echo", "string", "argparse", "read", "source", "true", "false",
];

const SQL_KEYWORDS: &[&str] = &[
    "select",
    "from",
    "where",
    "join",
    "inner",
    "left",
    "right",
    "full",
    "outer",
    "cross",
    "on",
    "group",
    "by",
    "order",
    "having",
    "limit",
    "offset",
    "insert",
    "into",
    "values",
    "update",
    "set",
    "delete",
    "create",
    "table",
    "alter",
    "drop",
    "index",
    "view",
    "as",
    "distinct",
    "union",
    "all",
    "and",
    "or",
    "not",
    "null",
    "is",
    "in",
    "like",
    "between",
    "exists",
    "primary",
    "key",
    "foreign",
    "references",
    "unique",
    "default",
    "constraint",
    "asc",
    "desc",
    "case",
    "when",
    "then",
    "else",
    "end",
    "with",
    "recursive",
    "returning",
    "begin",
    "commit",
    "rollback",
    "transaction",
    "if",
    "replace",
    "trigger",
    "procedure",
    "function",
    "declare",
    "over",
    "partition",
    "window",
    "cast",
];

const SQL_TYPES: &[&str] = &[
    "int",
    "integer",
    "bigint",
    "smallint",
    "tinyint",
    "text",
    "varchar",
    "char",
    "boolean",
    "bool",
    "date",
    "time",
    "timestamp",
    "datetime",
    "numeric",
    "decimal",
    "real",
    "double",
    "float",
    "blob",
    "json",
    "jsonb",
    "uuid",
    "serial",
    "bigserial",
];

const RUST_KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref",
    "return", "self", "Self", "static", "struct", "super", "trait", "type", "unsafe", "use",
    "where", "while", "box", "macro", "yield", "union", "default", "try",
];

const RUST_TYPES: &[&str] = &[
    "i8",
    "i16",
    "i32",
    "i64",
    "i128",
    "isize",
    "u8",
    "u16",
    "u32",
    "u64",
    "u128",
    "usize",
    "f32",
    "f64",
    "bool",
    "char",
    "str",
    "String",
    "Vec",
    "Option",
    "Result",
    "Box",
    "Rc",
    "Arc",
    "HashMap",
    "HashSet",
    "BTreeMap",
    "BTreeSet",
    "VecDeque",
    "Cell",
    "RefCell",
    "Path",
    "PathBuf",
    "OsStr",
    "OsString",
    "Send",
    "Sync",
    "Sized",
    "Copy",
    "Clone",
    "Debug",
    "Display",
    "Iterator",
    "IntoIterator",
    "Future",
    "Pin",
    "PhantomData",
    "Cow",
];

const GO_KEYWORDS: &[&str] = &[
    "break",
    "case",
    "chan",
    "const",
    "continue",
    "default",
    "defer",
    "else",
    "fallthrough",
    "for",
    "func",
    "go",
    "goto",
    "if",
    "import",
    "interface",
    "map",
    "package",
    "range",
    "return",
    "select",
    "struct",
    "switch",
    "type",
    "var",
];

const GO_TYPES: &[&str] = &[
    "bool",
    "byte",
    "complex64",
    "complex128",
    "error",
    "float32",
    "float64",
    "int",
    "int8",
    "int16",
    "int32",
    "int64",
    "rune",
    "string",
    "uint",
    "uint8",
    "uint16",
    "uint32",
    "uint64",
    "uintptr",
    "any",
];

const JAVA_KEYWORDS: &[&str] = &[
    "abstract",
    "assert",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "else",
    "enum",
    "extends",
    "final",
    "finally",
    "for",
    "goto",
    "if",
    "implements",
    "import",
    "instanceof",
    "interface",
    "native",
    "new",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "static",
    "strictfp",
    "super",
    "switch",
    "synchronized",
    "this",
    "throw",
    "throws",
    "transient",
    "try",
    "volatile",
    "while",
    "var",
    "record",
    "sealed",
    "permits",
    "yield",
    "module",
    "requires",
    "exports",
    "opens",
    "uses",
    "provides",
    "with",
];

const JAVA_TYPES: &[&str] = &[
    "boolean",
    "byte",
    "char",
    "double",
    "float",
    "int",
    "long",
    "short",
    "void",
    "String",
    "Object",
    "Integer",
    "Long",
    "Double",
    "Float",
    "Boolean",
    "Character",
    "Byte",
    "Short",
    "List",
    "ArrayList",
    "Map",
    "HashMap",
    "Set",
    "HashSet",
    "Optional",
    "Stream",
    "Throwable",
    "Exception",
    "RuntimeException",
    "System",
    "Thread",
    "Class",
    "Math",
];

const CS_KEYWORDS: &[&str] = &[
    "abstract",
    "as",
    "async",
    "await",
    "base",
    "break",
    "case",
    "catch",
    "checked",
    "class",
    "const",
    "continue",
    "default",
    "delegate",
    "do",
    "else",
    "enum",
    "event",
    "explicit",
    "extern",
    "finally",
    "fixed",
    "for",
    "foreach",
    "get",
    "goto",
    "if",
    "implicit",
    "in",
    "init",
    "interface",
    "internal",
    "is",
    "lock",
    "namespace",
    "new",
    "operator",
    "out",
    "override",
    "params",
    "partial",
    "private",
    "protected",
    "public",
    "readonly",
    "record",
    "ref",
    "required",
    "return",
    "sealed",
    "set",
    "sizeof",
    "static",
    "struct",
    "switch",
    "this",
    "throw",
    "try",
    "typeof",
    "unchecked",
    "unsafe",
    "using",
    "virtual",
    "volatile",
    "where",
    "while",
    "with",
    "yield",
];

const CS_TYPES: &[&str] = &[
    "bool",
    "byte",
    "sbyte",
    "char",
    "decimal",
    "double",
    "float",
    "int",
    "uint",
    "long",
    "ulong",
    "short",
    "ushort",
    "object",
    "string",
    "void",
    "var",
    "dynamic",
    "Task",
    "List",
    "Dictionary",
    "IEnumerable",
    "IList",
    "Action",
    "Func",
    "Span",
    "Memory",
    "Exception",
    "String",
    "Int32",
    "Int64",
    "Boolean",
    "Object",
];

const FS_KEYWORDS: &[&str] = &[
    "let",
    "rec",
    "match",
    "with",
    "function",
    "fun",
    "type",
    "module",
    "namespace",
    "open",
    "if",
    "then",
    "else",
    "elif",
    "for",
    "in",
    "to",
    "downto",
    "do",
    "while",
    "yield",
    "return",
    "member",
    "mutable",
    "async",
    "use",
    "new",
    "class",
    "interface",
    "inherit",
    "override",
    "abstract",
    "static",
    "public",
    "private",
    "internal",
    "default",
    "null",
    "true",
    "false",
    "and",
    "or",
    "not",
    "of",
    "as",
    "when",
    "val",
    "begin",
    "end",
    "try",
    "finally",
    "raise",
];

const FS_TYPES: &[&str] = &[
    "int", "int64", "uint64", "float", "float32", "double", "decimal", "string", "bool", "char",
    "byte", "unit", "list", "array", "seq", "option", "Result", "Map", "Set", "Async", "Task",
];

const RUBY_KEYWORDS: &[&str] = &[
    "BEGIN",
    "END",
    "alias",
    "and",
    "begin",
    "break",
    "case",
    "class",
    "def",
    "defined?",
    "do",
    "else",
    "elsif",
    "end",
    "ensure",
    "false",
    "for",
    "if",
    "in",
    "module",
    "next",
    "nil",
    "not",
    "or",
    "redo",
    "rescue",
    "retry",
    "return",
    "self",
    "super",
    "then",
    "true",
    "undef",
    "unless",
    "until",
    "when",
    "while",
    "yield",
    "require",
    "require_relative",
    "include",
    "extend",
    "prepend",
    "attr_reader",
    "attr_writer",
    "attr_accessor",
    "private",
    "protected",
    "public",
    "lambda",
    "proc",
];

const RUBY_TYPES: &[&str] = &[
    "String",
    "Integer",
    "Float",
    "Array",
    "Hash",
    "Symbol",
    "Range",
    "Regexp",
    "Proc",
    "Class",
    "Module",
    "Object",
    "NilClass",
    "TrueClass",
    "FalseClass",
    "Time",
    "File",
    "Dir",
    "Set",
];

const LUA_KEYWORDS: &[&str] = &[
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in",
    "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
];

const ZIG_KEYWORDS: &[&str] = &[
    "addrspace",
    "align",
    "allowzero",
    "and",
    "anyframe",
    "anytype",
    "asm",
    "async",
    "await",
    "break",
    "callconv",
    "catch",
    "comptime",
    "const",
    "continue",
    "defer",
    "else",
    "enum",
    "errdefer",
    "error",
    "export",
    "extern",
    "fn",
    "for",
    "if",
    "inline",
    "linksection",
    "noalias",
    "noinline",
    "nosuspend",
    "opaque",
    "or",
    "orelse",
    "packed",
    "pub",
    "resume",
    "return",
    "struct",
    "suspend",
    "switch",
    "test",
    "threadlocal",
    "try",
    "union",
    "unreachable",
    "usingnamespace",
    "var",
    "volatile",
    "while",
    "and",
    "or",
];

const ZIG_TYPES: &[&str] = &[
    "bool",
    "void",
    "noreturn",
    "type",
    "anyerror",
    "anyopaque",
    "comptime_int",
    "comptime_float",
    "i8",
    "i16",
    "i32",
    "i64",
    "i128",
    "isize",
    "u8",
    "u16",
    "u32",
    "u64",
    "u128",
    "usize",
    "f16",
    "f32",
    "f64",
    "f80",
    "f128",
    "c_short",
    "c_ushort",
    "c_int",
    "c_uint",
    "c_long",
    "c_ulong",
    "c_longlong",
    "c_ulonglong",
    "c_longdouble",
    "usize",
];

const ODIN_KEYWORDS: &[&str] = &[
    "package",
    "import",
    "foreign",
    "proc",
    "struct",
    "enum",
    "union",
    "bit_set",
    "bit_field",
    "if",
    "else",
    "for",
    "switch",
    "case",
    "in",
    "return",
    "break",
    "continue",
    "defer",
    "using",
    "asm",
    "where",
    "when",
    "cast",
    "auto",
    "distinct",
    "opaque",
    "transmute",
    "context",
    "or_else",
    "or_return",
    "dyn",
    "do",
    "else if",
    "not_in",
    "map",
    "matrix",
    "not",
];

const ODIN_TYPES: &[&str] = &[
    "bool",
    "int",
    "i8",
    "i16",
    "i32",
    "i64",
    "i128",
    "uint",
    "u8",
    "u16",
    "u32",
    "u64",
    "u128",
    "uintptr",
    "f16",
    "f32",
    "f64",
    "complex32",
    "complex64",
    "complex128",
    "string",
    "cstring",
    "rune",
    "byte",
    "any",
    "rawptr",
    "typeid",
];

const ASM_KEYWORDS: &[&str] = &[
    "mov", "movq", "movl", "movw", "movb", "lea", "add", "sub", "mul", "imul", "div", "idiv",
    "inc", "dec", "and", "or", "xor", "not", "shl", "shr", "sal", "sar", "rol", "ror", "cmp",
    "test", "jmp", "je", "jne", "jz", "jnz", "jg", "jl", "jge", "jle", "ja", "jb", "jae", "jbe",
    "call", "ret", "push", "pop", "pushq", "popq", "leave", "enter", "nop", "syscall", "int",
    "hlt", "section", "global", "extern", "db", "dw", "dd", "dq", "resb", "resw", "resd", "resq",
    "equ", "align", "times", "org",
];

const ASM_TYPES: &[&str] = &[
    "rax", "rbx", "rcx", "rdx", "rsi", "rdi", "rbp", "rsp", "r8", "r9", "r10", "r11", "r12", "r13",
    "r14", "r15", "eax", "ebx", "ecx", "edx", "esi", "edi", "ebp", "esp", "ax", "bx", "cx", "dx",
    "al", "ah", "bl", "bh", "cl", "ch", "dl", "dh", "rip", "eip", "cs", "ds", "es", "fs", "gs",
    "ss", "xmm0", "xmm1", "xmm2", "xmm3", "xmm4", "xmm5", "xmm6", "xmm7",
];

const MAKE_KEYWORDS: &[&str] = &[
    "all",
    "clean",
    "install",
    "test",
    "ifeq",
    "ifneq",
    "ifdef",
    "ifndef",
    "else",
    "endif",
    "include",
    "-include",
    "sinclude",
    "define",
    "endef",
    "override",
    "export",
    "unexport",
    "private",
    "vpath",
    "wildcard",
    "patsubst",
    "subst",
    "shell",
    "foreach",
    "call",
    "eval",
    "origin",
    "flavor",
    "dir",
    "notdir",
    "basename",
    "suffix",
    "addprefix",
    "addsuffix",
    "join",
    "filter",
    "filter-out",
    "sort",
    "word",
    "words",
    "wordlist",
    "firstword",
    "lastword",
    "realpath",
    "abspath",
    "error",
    "warning",
    "info",
];

const DOCKER_KEYWORDS: &[&str] = &[
    "from",
    "run",
    "cmd",
    "label",
    "maintainer",
    "expose",
    "env",
    "add",
    "copy",
    "entrypoint",
    "volume",
    "user",
    "workdir",
    "arg",
    "onbuild",
    "stopsignal",
    "healthcheck",
    "shell",
    "as",
];

fn syntax(language: Language) -> Syntax {
    match language {
        Language::Rust => Syntax {
            line_comments: &["//"],
            block_comment: Some(("/*", "*/")),
            quotes: &['"'],
            multiline_quotes: &[],
            keywords: RUST_KEYWORDS,
            types: RUST_TYPES,
            constants: &["true", "false"],
            rust_macros: true,
            ..Syntax::default()
        },
        Language::Go => Syntax {
            line_comments: &["//"],
            block_comment: Some(("/*", "*/")),
            quotes: &['"', '\'', '`'],
            keywords: GO_KEYWORDS,
            types: GO_TYPES,
            constants: &["true", "false", "nil", "iota"],
            ..Syntax::default()
        },
        Language::Java => Syntax {
            line_comments: &["//"],
            block_comment: Some(("/*", "*/")),
            quotes: &['"', '\''],
            keywords: JAVA_KEYWORDS,
            types: JAVA_TYPES,
            constants: &["true", "false", "null"],
            ..Syntax::default()
        },
        Language::C => Syntax {
            line_comments: &["//"],
            block_comment: Some(("/*", "*/")),
            quotes: &['"', '\''],
            keywords: C_LIKE_KEYWORDS,
            types: C_LIKE_TYPES,
            constants: &["NULL", "true", "false"],
            preprocessor: true,
            ..Syntax::default()
        },
        Language::Cpp => Syntax {
            line_comments: &["//"],
            block_comment: Some(("/*", "*/")),
            quotes: &['"', '\''],
            keywords: C_LIKE_KEYWORDS,
            types: C_LIKE_TYPES,
            constants: &["NULL", "nullptr", "true", "false"],
            preprocessor: true,
            ..Syntax::default()
        },
        Language::CSharp => Syntax {
            line_comments: &["//"],
            block_comment: Some(("/*", "*/")),
            quotes: &['"', '\''],
            keywords: CS_KEYWORDS,
            types: CS_TYPES,
            constants: &["true", "false", "null", "nameof"],
            preprocessor: true,
            ..Syntax::default()
        },
        Language::FSharp => Syntax {
            line_comments: &["//"],
            block_comment: Some(("(*", "*)")),
            quotes: &['"', '\''],
            keywords: FS_KEYWORDS,
            types: FS_TYPES,
            constants: &["true", "false", "null", "None", "Some", "Ok", "Error"],
            ..Syntax::default()
        },
        Language::Python => Syntax {
            line_comments: &["#"],
            quotes: &['"', '\''],
            multiline_quotes: &["\"\"\"", "'''"],
            keywords: PYTHON_KEYWORDS,
            types: PYTHON_TYPES,
            constants: PYTHON_CONSTANTS,
            ..Syntax::default()
        },
        Language::JavaScript => Syntax {
            line_comments: &["//"],
            block_comment: Some(("/*", "*/")),
            quotes: &['"', '\''],
            multiline_quotes: &["`"],
            keywords: JS_KEYWORDS,
            types: JS_TYPES,
            constants: &["true", "false", "null", "undefined", "NaN", "Infinity"],
            ..Syntax::default()
        },
        Language::TypeScript => Syntax {
            line_comments: &["//"],
            block_comment: Some(("/*", "*/")),
            quotes: &['"', '\''],
            multiline_quotes: &["`"],
            keywords: JS_KEYWORDS,
            types: JS_TYPES,
            constants: &["true", "false", "null", "undefined", "NaN", "Infinity"],
            ..Syntax::default()
        },
        Language::Json => Syntax {
            line_comments: &["//"],
            block_comment: Some(("/*", "*/")),
            quotes: &['"'],
            keywords: &[],
            types: &[],
            constants: &["true", "false", "null"],
            property: PropertyMode::None,
            ..Syntax::default()
        },
        Language::Toml => Syntax {
            line_comments: &["#"],
            quotes: &['"', '\''],
            multiline_quotes: &["\"\"\"", "'''"],
            keywords: &[],
            types: &[],
            constants: &["true", "false", "inf", "nan"],
            property: PropertyMode::Toml,
            ..Syntax::default()
        },
        Language::Yaml => Syntax {
            line_comments: &["#"],
            quotes: &['"', '\''],
            keywords: &[],
            types: &[],
            constants: &["true", "false", "null", "yes", "no", "on", "off", "~"],
            property: PropertyMode::Yaml,
            ..Syntax::default()
        },
        Language::Css => Syntax {
            line_comments: &[],
            block_comment: Some(("/*", "*/")),
            quotes: &['"', '\''],
            keywords: &[],
            types: &[],
            constants: &["!important", "inherit", "initial", "unset", "none", "auto"],
            property: PropertyMode::Css,
            ..Syntax::default()
        },
        Language::Shell => Syntax {
            line_comments: &["#"],
            quotes: &['"', '\''],
            keywords: SHELL_KEYWORDS,
            types: &[],
            constants: &["true", "false"],
            ..Syntax::default()
        },
        Language::Fish => Syntax {
            line_comments: &["#"],
            quotes: &['"', '\''],
            keywords: FISH_KEYWORDS,
            types: &[],
            constants: &["true", "false"],
            ..Syntax::default()
        },
        Language::Sql => Syntax {
            line_comments: &["--"],
            block_comment: Some(("/*", "*/")),
            quotes: &['\'', '"'],
            keywords: SQL_KEYWORDS,
            types: SQL_TYPES,
            constants: &["null", "true", "false"],
            case_insensitive: true,
            ..Syntax::default()
        },
        Language::Ruby => Syntax {
            line_comments: &["#"],
            quotes: &['"', '\''],
            keywords: RUBY_KEYWORDS,
            types: RUBY_TYPES,
            constants: &["true", "false", "nil"],
            ..Syntax::default()
        },
        Language::Lua => Syntax {
            line_comments: &["--"],
            block_comment: Some(("--[[", "]]")),
            quotes: &['"', '\''],
            keywords: LUA_KEYWORDS,
            types: &[],
            constants: &["true", "false", "nil"],
            ..Syntax::default()
        },
        Language::Zig => Syntax {
            line_comments: &["//"],
            quotes: &['"', '\''],
            keywords: ZIG_KEYWORDS,
            types: ZIG_TYPES,
            constants: &["true", "false", "null", "undefined"],
            ..Syntax::default()
        },
        Language::Odin => Syntax {
            line_comments: &["//"],
            block_comment: Some(("/*", "*/")),
            quotes: &['"', '\'', '`'],
            keywords: ODIN_KEYWORDS,
            types: ODIN_TYPES,
            constants: &["true", "false", "nil"],
            ..Syntax::default()
        },
        Language::Assembly => Syntax {
            line_comments: &[";", "#", "//"],
            block_comment: Some(("/*", "*/")),
            quotes: &['"', '\''],
            keywords: ASM_KEYWORDS,
            types: ASM_TYPES,
            constants: &[],
            ..Syntax::default()
        },
        Language::Make => Syntax {
            line_comments: &["#"],
            quotes: &['"', '\''],
            keywords: MAKE_KEYWORDS,
            types: &[],
            constants: &[],
            property: PropertyMode::Toml,
            ..Syntax::default()
        },
        Language::Ini => Syntax {
            line_comments: &["#", ";"],
            quotes: &['"', '\''],
            keywords: &[],
            types: &[],
            constants: &["true", "false", "yes", "no"],
            property: PropertyMode::Toml,
            ..Syntax::default()
        },
        Language::Html => Syntax {
            block_comment: Some(("<!--", "-->")),
            quotes: &['"', '\''],
            keywords: &[],
            types: &[],
            constants: &[],
            markup: true,
            ..Syntax::default()
        },
        Language::Xml => Syntax {
            block_comment: Some(("<!--", "-->")),
            quotes: &['"', '\''],
            keywords: &[],
            types: &[],
            constants: &[],
            markup: true,
            ..Syntax::default()
        },
        Language::Dockerfile => Syntax {
            line_comments: &["#"],
            quotes: &['"', '\''],
            keywords: DOCKER_KEYWORDS,
            types: &[],
            constants: &["true", "false"],
            case_insensitive: true,
            ..Syntax::default()
        },
        Language::PlainText
        | Language::Markdown
        | Language::Diff
        | Language::PowerShell
        | Language::GitCommit
        | Language::GitRebase
        | Language::Ignore
        | Language::Lsh => Syntax::default(),
    }
}

fn push_span(out: &mut Vec<Span>, text: &str, kind: TokenKind) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut() {
        if last.kind == kind {
            last.text.push_str(text);
            return;
        }
    }
    out.push(Span {
        text: text.to_string(),
        kind,
    });
}

fn sanitize_line(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    for ch in line.trim_end_matches('\r').chars() {
        match ch {
            '\t' => out.push_str("    "),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// Built-in fallback lexer: highlight a single line, carrying multi-line
/// lexer state in `state`. Used for custom languages and as a safety net for
/// extremely long lines; the synced Edit rules normally go through
/// [`highlight_lines`].
pub fn highlight_line(language: Language, line: &str, state: &mut HighlightState) -> Vec<Span> {
    let clean = sanitize_line(line);
    let line = clean.as_str();
    match language {
        Language::Markdown => highlight_markdown(line, state),
        Language::Diff => highlight_diff(line),
        Language::PlainText => vec![Span {
            text: line.to_string(),
            kind: TokenKind::Text,
        }],
        _ => highlight_code(language, line, state),
    }
}

/// Highlight a whole document.
///
/// Languages covered by the synced microsoft/edit rules are highlighted by
/// LSH exactly as Edit would highlight them. The built-in lexer handles the
/// remaining custom languages and acts as a safety net for extremely long
/// lines (Edit's own highlighter deliberately skips lines above 32 KiB).
pub fn highlight_lines(language: Language, lines: &[&str]) -> Vec<Vec<Span>> {
    if let Some(edit_language) = edit_language(language) {
        const MAX_EDIT_LINE: usize = 32 * 1024;
        if lines.iter().all(|line| line.len() <= MAX_EDIT_LINE) {
            return highlight_with_edit_rules(edit_language, lines);
        }
    }
    let mut state = HighlightState::default();
    lines
        .iter()
        .map(|line| highlight_line(language, line, &mut state))
        .collect()
}

fn edit_language(language: Language) -> Option<&'static lsh::runtime::Language> {
    let id = language.edit_id()?;
    edit_defs::LANGUAGES
        .iter()
        .find(|candidate| candidate.id == id)
}

fn highlight_with_edit_rules(
    language: &'static lsh::runtime::Language,
    lines: &[&str],
) -> Vec<Vec<Span>> {
    let mut runtime = Runtime::new(
        &edit_defs::ASSEMBLY,
        &edit_defs::STRINGS,
        &edit_defs::CHARSETS,
        language.entrypoint,
    );
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        let mut highlights: Vec<Highlight<edit_defs::HighlightKind>> = Vec::new();
        runtime.parse_next_line(line.as_bytes(), &mut highlights);
        out.push(edit_spans(line, &highlights));
    }
    out
}

/// Convert LSH byte-offset spans into our character-oriented display spans.
/// Iterating the string by `char_indices` avoids ever slicing inside a
/// multi-byte UTF-8 character, and also expands tabs / sanitizes controls.
fn edit_spans(line: &str, highlights: &[Highlight<edit_defs::HighlightKind>]) -> Vec<Span> {
    if highlights.is_empty() {
        let mut spans = Vec::new();
        for ch in line.chars() {
            match ch {
                '\t' => push_span(&mut spans, "    ", TokenKind::Text),
                c if c.is_control() => push_span(&mut spans, " ", TokenKind::Text),
                c => {
                    let mut buf = [0u8; 4];
                    push_span(&mut spans, c.encode_utf8(&mut buf), TokenKind::Text);
                }
            }
        }
        return spans;
    }
    let mut spans = Vec::new();
    let mut index = 0usize;
    for (byte_index, ch) in line.char_indices() {
        while index + 1 < highlights.len() && highlights[index + 1].start <= byte_index {
            index += 1;
        }
        let kind = edit_token_kind(highlights[index].kind);
        match ch {
            '\t' => push_span(&mut spans, "    ", kind),
            c if c.is_control() => push_span(&mut spans, " ", kind),
            c => {
                let mut buf = [0u8; 4];
                push_span(&mut spans, c.encode_utf8(&mut buf), kind);
            }
        }
    }
    spans
}

fn edit_token_kind(kind: edit_defs::HighlightKind) -> TokenKind {
    use edit_defs::HighlightKind as K;
    match kind {
        K::Other => TokenKind::Text,
        K::Comment => TokenKind::Comment,
        K::Method => TokenKind::Function,
        K::String => TokenKind::String,
        K::Variable => TokenKind::Property,
        K::ConstantLanguage => TokenKind::Constant,
        K::ConstantNumeric => TokenKind::Number,
        K::KeywordControl | K::KeywordOther | K::KeywordPreprocessor => TokenKind::Keyword,
        K::MarkupBold | K::MarkupItalic | K::MarkupStrikethrough => TokenKind::Emphasis,
        K::MarkupChanged => TokenKind::Header,
        K::MarkupDeleted => TokenKind::Removed,
        K::MarkupHeading => TokenKind::Heading,
        K::MarkupInserted => TokenKind::Added,
        K::MarkupLink => TokenKind::Link,
        K::MarkupList => TokenKind::Marker,
        K::MetaHeader => TokenKind::Header,
        K::StorageAnnotation => TokenKind::Attribute,
        K::StorageType => TokenKind::Type,
    }
}

fn highlight_code(language: Language, line: &str, state: &mut HighlightState) -> Vec<Span> {
    let syntax = syntax(language);
    let mut out = Vec::new();

    if !state.in_block_comment && state.in_multiline.is_none() {
        // Section headers (TOML/INI) and YAML document markers are line-level.
        let trimmed = line.trim_start();
        if matches!(syntax.property, PropertyMode::Toml)
            && trimmed.starts_with('[')
            && trimmed.ends_with(']')
        {
            push_span(&mut out, line, TokenKind::Header);
            return out;
        }
        if matches!(syntax.property, PropertyMode::Yaml) && (trimmed == "---" || trimmed == "...") {
            push_span(&mut out, line, TokenKind::Header);
            return out;
        }
        if let Some(prefix_len) = property_prefix_len(line, syntax.property, &syntax) {
            let (key, rest) = line.split_at(prefix_len);
            push_span(&mut out, key, TokenKind::Property);
            scan_code(language, &syntax, rest, state, &mut out);
            return out;
        }
    }

    scan_code(language, &syntax, line, state, &mut out);
    out
}

fn property_prefix_len(line: &str, mode: PropertyMode, syntax: &Syntax) -> Option<usize> {
    if mode == PropertyMode::None {
        return None;
    }
    let trimmed = line.trim_start();
    if trimmed.is_empty() {
        return None;
    }
    for marker in syntax.line_comments {
        if trimmed.starts_with(marker) {
            return None;
        }
    }
    if trimmed.starts_with("//") || trimmed.starts_with("/*") {
        return None;
    }
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (i, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if quote.is_some() {
            if ch == '\\' {
                escaped = true;
            } else if Some(ch) == quote {
                quote = None;
            }
            continue;
        }
        if ch == '"' || ch == '\'' {
            quote = Some(ch);
            continue;
        }
        match mode {
            PropertyMode::Yaml => {
                if ch == ':' {
                    let after = line[i + 1..].chars().next();
                    let followed_by_space = after.map(|c| c.is_whitespace()).unwrap_or(true);
                    let key = line[..i].trim();
                    if followed_by_space && !key.is_empty() {
                        return Some(i);
                    }
                }
            }
            PropertyMode::Toml => {
                if ch == '=' {
                    let key = line[..i].trim();
                    if !key.is_empty() {
                        return Some(i);
                    }
                }
            }
            PropertyMode::Css => {
                if ch == ':' {
                    let key = line[..i].trim();
                    if !key.is_empty() {
                        return Some(i);
                    }
                }
            }
            PropertyMode::None => {}
        }
    }
    None
}

fn scan_code(
    language: Language,
    syntax: &Syntax,
    line: &str,
    state: &mut HighlightState,
    out: &mut Vec<Span>,
) {
    let mut i = 0usize;
    while i < line.len() {
        let rest = &line[i..];

        // Continue a block comment across lines.
        if state.in_block_comment {
            if let Some((_, close)) = syntax.block_comment {
                if let Some(pos) = rest.find(close) {
                    let end = i + pos + close.len();
                    push_span(out, &line[i..end], TokenKind::Comment);
                    i = end;
                    state.in_block_comment = false;
                } else {
                    push_span(out, rest, TokenKind::Comment);
                    return;
                }
            } else {
                state.in_block_comment = false;
            }
            continue;
        }

        // Continue a multi-line string.
        if let Some(delim) = state.in_multiline {
            if let Some(pos) = rest.find(delim) {
                let end = i + pos + delim.len();
                push_span(out, &line[i..end], TokenKind::String);
                i = end;
                state.in_multiline = None;
            } else {
                push_span(out, rest, TokenKind::String);
                return;
            }
            continue;
        }

        // Start a block comment.
        if let Some((open, _)) = syntax.block_comment {
            if rest.starts_with(open) {
                let after = i + open.len();
                if let Some((_, close)) = syntax.block_comment {
                    if let Some(pos) = line[after..].find(close) {
                        let end = after + pos + close.len();
                        push_span(out, &line[i..end], TokenKind::Comment);
                        i = end;
                    } else {
                        push_span(out, rest, TokenKind::Comment);
                        state.in_block_comment = true;
                        return;
                    }
                }
                continue;
            }
        }

        // Line comments.
        for marker in syntax.line_comments {
            if rest.starts_with(marker) {
                let boundary = marker.len() > 1
                    || marker.as_bytes().first() != Some(&b'#')
                    || i == 0
                    || line[..i]
                        .chars()
                        .next_back()
                        .map(|c| c.is_whitespace())
                        .unwrap_or(true);
                if boundary {
                    push_span(out, rest, TokenKind::Comment);
                    return;
                }
            }
        }

        // C/C++ preprocessor directives.
        if syntax.preprocessor && rest.starts_with('#') {
            let line_start = line[..i].chars().all(|c| c.is_whitespace());
            if line_start {
                let mut j = 1;
                for (idx, ch) in rest[1..].char_indices() {
                    if ch.is_alphanumeric() || ch == '_' {
                        j = 1 + idx + ch.len_utf8();
                    } else {
                        break;
                    }
                }
                push_span(out, &line[i..i + j], TokenKind::Keyword);
                i += j;
                continue;
            }
        }

        // Multi-line string openers (Python triple quotes, JS template literals).
        let mut matched_multiline = false;
        for delim in syntax.multiline_quotes {
            if rest.starts_with(delim) {
                let after = i + delim.len();
                if let Some(pos) = line[after..].find(delim) {
                    let end = after + pos + delim.len();
                    push_span(out, &line[i..end], TokenKind::String);
                    i = end;
                } else {
                    push_span(out, rest, TokenKind::String);
                    state.in_multiline = Some(delim);
                    return;
                }
                matched_multiline = true;
                break;
            }
        }
        if matched_multiline {
            continue;
        }

        let ch = match rest.chars().next() {
            Some(c) => c,
            None => break,
        };

        // Markup tags: <tag attr="value"> — tag names, attributes and values
        // get distinct colours while text outside tags stays plain.
        if syntax.markup && ch == '<' {
            let next = rest[1..].chars().next();
            let looks_like_tag = next
                .map(|c| c.is_alphanumeric() || c == '/' || c == '!' || c == '?')
                .unwrap_or(false);
            if looks_like_tag {
                let consumed = consume_markup_tag(rest, out);
                i += consumed;
                continue;
            }
        }

        // Quoted strings (single line; escapes are honoured).
        if syntax.quotes.contains(&ch) {
            let mut j = 1usize;
            let mut escaped = false;
            let mut closed = false;
            while j < rest.len() {
                let c = rest[j..].chars().next().unwrap();
                let len = c.len_utf8();
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == ch {
                    j += len;
                    closed = true;
                    break;
                }
                j += len;
            }
            // JSON-style object keys: `"key": ...` is a property. The whole
            // quoted key stays one token.
            let mut kind = TokenKind::String;
            if language == Language::Json && line[i + j..].trim_start().starts_with(':') {
                kind = TokenKind::Property;
            }
            push_span(out, &rest[..j], kind);
            i += j;
            if !closed {
                // An unterminated ordinary quote stays a string to end of line.
                let _ = closed;
            }
            continue;
        }

        // Shell variables.
        if matches!(language, Language::Shell | Language::Fish) && ch == '$' {
            let mut j = 1;
            let rest2 = &rest[1..];
            if rest2.starts_with('{') {
                if let Some(pos) = rest2.find('}') {
                    j = 1 + pos + 1;
                } else {
                    j = rest.len();
                }
            } else {
                for (idx, c) in rest2.char_indices() {
                    if c.is_alphanumeric() || c == '_' || c == '?' || c == '@' || c == '*' {
                        j = 1 + idx + c.len_utf8();
                    } else {
                        break;
                    }
                }
            }
            push_span(out, &rest[..j], TokenKind::Variable);
            i += j;
            continue;
        }

        // Numbers.
        if ch.is_ascii_digit() {
            let j = scan_number(rest);
            push_span(out, &rest[..j], TokenKind::Number);
            i += j;
            continue;
        }

        // Rust attributes / decorators.
        if ch == '@' {
            let after = &rest[1..];
            let mut j = 1;
            for (idx, c) in after.char_indices() {
                if c.is_alphanumeric() || c == '_' {
                    j = 1 + idx + c.len_utf8();
                } else {
                    break;
                }
            }
            if j > 1 {
                push_span(out, &rest[..j], TokenKind::Attribute);
                i += j;
                continue;
            }
        }

        // Identifiers, keywords and calls.
        if ch.is_alphabetic() || ch == '_' {
            let base = ch.len_utf8();
            let mut j = base;
            for (idx, c) in rest[base..].char_indices() {
                if c.is_alphanumeric() || c == '_' {
                    j = base + idx + c.len_utf8();
                } else {
                    break;
                }
            }
            let word = &rest[..j];
            let kind = classify_word(syntax, language, word, &rest[j..]);
            push_span(out, word, kind);
            i += j;
            continue;
        }

        // Operators and punctuation.
        if ch.is_whitespace() {
            let mut j = ch.len_utf8();
            for c in rest[j..].chars() {
                if c.is_whitespace() {
                    j += c.len_utf8();
                } else {
                    break;
                }
            }
            push_span(out, &rest[..j], TokenKind::Text);
            i += j;
            continue;
        }

        let kind = if "+-*/%=<>!&|^~?:".contains(ch) {
            TokenKind::Operator
        } else if "(){}[].,;".contains(ch) {
            TokenKind::Punctuation
        } else {
            TokenKind::Text
        };
        push_span(out, &rest[..ch.len_utf8()], kind);
        i += ch.len_utf8();
    }
}

fn classify_word(syntax: &Syntax, language: Language, word: &str, after: &str) -> TokenKind {
    let contains = |list: &[&str]| -> bool {
        if syntax.case_insensitive {
            list.iter().any(|k| k.eq_ignore_ascii_case(word))
        } else {
            list.iter().any(|k| *k == word)
        }
    };
    if contains(syntax.constants) {
        return TokenKind::Constant;
    }
    if contains(syntax.types) {
        return TokenKind::Type;
    }
    if contains(syntax.keywords) {
        return TokenKind::Keyword;
    }
    let next = after.chars().find(|c| !c.is_whitespace());
    let is_call = next == Some('(')
        || (syntax.rust_macros && next == Some('!'))
        || (matches!(language, Language::Css) && next == Some(':'));
    if is_call {
        return TokenKind::Function;
    }
    // A common convention: SCREAMING_CASE names are constants.
    let mut saw_alpha = false;
    let mut all_upper = true;
    for c in word.chars() {
        if c.is_alphabetic() {
            saw_alpha = true;
            if c.is_lowercase() {
                all_upper = false;
            }
        }
    }
    if saw_alpha && all_upper && word.len() > 1 && word.contains('_') {
        return TokenKind::Constant;
    }
    TokenKind::Text
}

/// Consume one HTML/XML tag starting at `<` and emit its spans. Returns the
/// number of bytes consumed (the whole tag, or the rest of the line if the
/// tag is not closed).
fn consume_markup_tag(rest: &str, out: &mut Vec<Span>) -> usize {
    let len = rest.len();
    let mut i = 1usize;
    push_span(out, "<", TokenKind::Operator);
    if rest[1..].starts_with('/') || rest[1..].starts_with('!') || rest[1..].starts_with('?') {
        push_span(out, &rest[1..2], TokenKind::Operator);
        i = 2;
    }
    let mut expect_name = true;
    while i < len {
        let ch = rest[i..].chars().next().unwrap();
        let clen = ch.len_utf8();
        if ch == '>' {
            push_span(out, &rest[i..i + clen], TokenKind::Operator);
            return i + clen;
        }
        if ch.is_whitespace() {
            let mut j = i + clen;
            for c in rest[j..].chars() {
                if c.is_whitespace() {
                    j += c.len_utf8();
                } else {
                    break;
                }
            }
            push_span(out, &rest[i..j], TokenKind::Text);
            i = j;
            continue;
        }
        if ch == '"' || ch == '\'' {
            let mut j = i + clen;
            while j < len {
                let c = rest[j..].chars().next().unwrap();
                j += c.len_utf8();
                if c == ch {
                    break;
                }
            }
            push_span(out, &rest[i..j], TokenKind::String);
            i = j;
            continue;
        }
        if ch == '=' {
            push_span(out, &rest[i..i + clen], TokenKind::Operator);
            i += clen;
            continue;
        }
        if ch.is_alphanumeric() || ch == '_' || ch == '-' || ch == ':' || ch == '.' {
            let mut j = i + clen;
            for (idx, c) in rest[j..].char_indices() {
                if c.is_alphanumeric() || c == '_' || c == '-' || c == ':' || c == '.' {
                    j = i + clen + idx + c.len_utf8();
                } else {
                    break;
                }
            }
            let kind = if expect_name {
                TokenKind::Tag
            } else {
                TokenKind::Attribute
            };
            expect_name = false;
            push_span(out, &rest[i..j], kind);
            i = j;
            continue;
        }
        push_span(out, &rest[i..i + clen], TokenKind::Punctuation);
        i += clen;
    }
    i
}

fn scan_number(rest: &str) -> usize {
    let b = rest.as_bytes();
    let len = b.len();
    let mut j = 0usize;
    if len >= 2 && b[0] == b'0' && matches!(b[1], b'x' | b'X' | b'b' | b'B' | b'o' | b'O') {
        j = 2;
        while j < len && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
            j += 1;
        }
        return j;
    }
    while j < len && (b[j].is_ascii_digit() || b[j] == b'_') {
        j += 1;
    }
    if j + 1 < len && b[j] == b'.' && b[j + 1].is_ascii_digit() {
        j += 1;
        while j < len && (b[j].is_ascii_digit() || b[j] == b'_') {
            j += 1;
        }
    }
    if j < len && (b[j] == b'e' || b[j] == b'E') {
        let mut k = j + 1;
        if k < len && (b[k] == b'+' || b[k] == b'-') {
            k += 1;
        }
        if k < len && b[k].is_ascii_digit() {
            j = k;
            while j < len && (b[j].is_ascii_digit() || b[j] == b'_') {
                j += 1;
            }
        }
    }
    while j < len && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
        j += 1;
    }
    j.max(1)
}

fn highlight_diff(line: &str) -> Vec<Span> {
    let mut out = Vec::new();
    if line.starts_with("diff --git")
        || line.starts_with("index ")
        || line.starts_with("new file mode")
        || line.starts_with("deleted file mode")
        || line.starts_with("similarity index")
        || line.starts_with("rename ")
    {
        push_span(&mut out, line, TokenKind::Comment);
    } else if line.starts_with("+++")
        || line.starts_with("---")
        || line.starts_with("@@")
        || line.starts_with("\\ ")
    {
        push_span(&mut out, line, TokenKind::Header);
    } else if line.starts_with('+') {
        push_span(&mut out, line, TokenKind::Added);
    } else if line.starts_with('-') {
        push_span(&mut out, line, TokenKind::Removed);
    } else {
        push_span(&mut out, line, TokenKind::Text);
    }
    out
}

fn highlight_markdown(line: &str, state: &mut HighlightState) -> Vec<Span> {
    let mut out = Vec::new();
    let trimmed = line.trim_start();
    let indent_len = line.len() - trimmed.len();

    // Inside a fenced code block: keep the lines visually distinct until the fence closes.
    if let Some(fence) = state.markdown_fence {
        let fence_run = trimmed.chars().take_while(|c| *c == fence).count();
        let is_close = fence_run >= 3 && trimmed[fence_run..].trim().is_empty();
        if is_close {
            push_span(&mut out, line, TokenKind::Comment);
            state.markdown_fence = None;
        } else {
            push_span(&mut out, line, TokenKind::Code);
        }
        return out;
    }

    if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
        let fence = trimmed.chars().next().unwrap();
        push_span(&mut out, line, TokenKind::Comment);
        state.markdown_fence = Some(fence);
        return out;
    }
    if trimmed.starts_with('#') {
        let hashes = trimmed.chars().take_while(|c| *c == '#').count();
        let next = trimmed[hashes..].chars().next();
        if hashes <= 6 && (next.is_none() || next == Some(' ')) {
            push_span(&mut out, line, TokenKind::Heading);
            return out;
        }
    }
    if trimmed.starts_with('>') {
        if indent_len > 0 {
            push_span(&mut out, &line[..indent_len], TokenKind::Text);
        }
        let marker_end = indent_len + 1;
        push_span(&mut out, &line[indent_len..marker_end], TokenKind::Marker);
        out.extend(inline_markdown(&line[marker_end..]));
        return out;
    }
    if trimmed.starts_with("---") || trimmed.starts_with("***") || trimmed.starts_with("___") {
        // Setext/underlines and horizontal rules.
        if trimmed
            .chars()
            .all(|c| c == trimmed.chars().next().unwrap() || c == ' ')
        {
            push_span(&mut out, line, TokenKind::Comment);
            return out;
        }
    }
    if let Some(rest) = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .or_else(|| trimmed.strip_prefix("+ "))
    {
        push_span(&mut out, &line[..indent_len + 1], TokenKind::Marker);
        push_span(&mut out, " ", TokenKind::Text);
        out.extend(inline_markdown(rest));
        return out;
    }
    if let Some(dot) = trimmed.find(". ") {
        if dot > 0 && trimmed[..dot].chars().all(|c| c.is_ascii_digit()) {
            push_span(&mut out, &line[..indent_len + dot + 2], TokenKind::Marker);
            out.extend(inline_markdown(&trimmed[dot + 2..]));
            return out;
        }
    }

    out.extend(inline_markdown(line));
    out
}

fn inline_markdown(text: &str) -> Vec<Span> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < text.len() {
        let rest = &text[i..];
        if rest.starts_with('`') {
            if let Some(pos) = rest[1..].find('`') {
                let end = i + 1 + pos + 1;
                push_span(&mut out, &text[i..end], TokenKind::Code);
                i = end;
                continue;
            }
        }
        if rest.starts_with("**") {
            if let Some(pos) = rest[2..].find("**") {
                let inner_end = i + 2 + pos;
                push_span(&mut out, &text[i..i + 2], TokenKind::Marker);
                push_span(&mut out, &text[i + 2..inner_end], TokenKind::Emphasis);
                push_span(&mut out, &text[inner_end..inner_end + 2], TokenKind::Marker);
                i = inner_end + 2;
                continue;
            }
        }
        if rest.starts_with('[') {
            if let Some(close) = rest.find("](") {
                if let Some(end_paren) = rest[close + 2..].find(')') {
                    let end = i + close + 2 + end_paren + 1;
                    push_span(&mut out, &text[i..end], TokenKind::Link);
                    i = end;
                    continue;
                }
            }
        }
        // Consume up to the next special marker.
        let mut j = i + rest.chars().next().unwrap().len_utf8();
        while j < text.len() {
            let r = &text[j..];
            if r.starts_with('`') || r.starts_with("**") || r.starts_with('[') {
                break;
            }
            j += r.chars().next().unwrap().len_utf8();
        }
        push_span(&mut out, &text[i..j], TokenKind::Text);
        i = j;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(line: &[Span]) -> Vec<(TokenKind, &str)> {
        line.iter().map(|s| (s.kind, s.text.as_str())).collect()
    }

    fn joined(line: &[Span]) -> String {
        line.iter().map(|s| s.text.as_str()).collect()
    }

    #[test]
    fn detects_extensions_and_special_filenames() {
        assert_eq!(detect_language("src/main.rs", None), Language::Rust);
        assert_eq!(detect_language("Cargo.toml", None), Language::Toml);
        assert_eq!(detect_language("Dockerfile", None), Language::Dockerfile);
        assert_eq!(detect_language("Makefile", None), Language::Make);
        assert_eq!(detect_language("README.md", None), Language::Markdown);
        assert_eq!(
            detect_language("notes/unknown.xyz", None),
            Language::PlainText
        );
        assert_eq!(
            detect_language("script", Some("#!/usr/bin/env python3")),
            Language::Python
        );
        assert_eq!(detect_language(".gitignore", None), Language::Ignore);
        assert_eq!(
            detect_language("tools/deploy.ps1", None),
            Language::PowerShell
        );
        assert_eq!(detect_language("rules/demo.lsh", None), Language::Lsh);
        assert_eq!(detect_language("COMMIT_EDITMSG", None), Language::GitCommit);
        assert_eq!(
            detect_language("git-rebase-todo", None),
            Language::GitRebase
        );
    }

    #[test]
    fn edit_rules_drive_rust_highlighting() {
        let line = r#"pub fn main() { let x = 42; } // hi"#;
        let spans = highlight_lines(Language::Rust, &[line]);
        let k = kinds(&spans[0]);
        assert!(k.contains(&(TokenKind::Keyword, "pub")));
        assert!(k.contains(&(TokenKind::Function, "main")));
        assert!(k.contains(&(TokenKind::Number, "42")));
        assert!(k.contains(&(TokenKind::Comment, "// hi")));
        assert_eq!(joined(&spans[0]), line);
    }

    #[test]
    fn edit_markdown_delegates_fenced_code_to_the_fence_language() {
        // Upstream's Markdown rules delegate a handful of fence languages.
        let lines = ["```json", "{\"ok\": true}", "```"];
        let spans = highlight_lines(Language::Markdown, &lines);
        assert!(kinds(&spans[1]).contains(&(TokenKind::Constant, "true")));
        for (line, spans) in lines.iter().zip(&spans) {
            assert_eq!(&joined(spans), line);
        }
    }

    #[test]
    fn every_edit_definition_highlights_without_losing_text() {
        assert!(
            edit_defs::LANGUAGES.len() >= 30,
            "expected at least the 30 v2.1.0 definitions"
        );
        let samples = [
            "pub fn main() { let x = 1; } // café",
            "<tag class=\"v\">text</tag>",
            "# heading",
            "if true then end",
            "SELECT id FROM users -- note",
        ];
        for lsh_language in edit_defs::LANGUAGES {
            let language = Language::from_edit_id(lsh_language.id)
                .unwrap_or_else(|| panic!("no Language mapping for {}", lsh_language.id));
            let spans = highlight_lines(language, &samples);
            for (line, spans) in samples.iter().zip(&spans) {
                assert_eq!(&joined(spans), line, "definition {}", lsh_language.id);
            }
        }
    }

    #[test]
    fn highlights_rust_keywords_strings_comments_and_calls() {
        let mut state = HighlightState::default();
        let spans = highlight_line(
            Language::Rust,
            r#"pub fn main() { let x = "hi"; // comment"#,
            &mut state,
        );
        let k = kinds(&spans);
        assert!(k.contains(&(TokenKind::Keyword, "pub")));
        assert!(k.contains(&(TokenKind::Function, "main")));
        assert!(k.contains(&(TokenKind::String, "\"hi\"")));
        assert!(k.contains(&(TokenKind::Comment, "// comment")));
    }

    #[test]
    fn block_comments_continue_across_lines() {
        let mut state = HighlightState::default();
        let first = highlight_line(Language::Rust, "/* start", &mut state);
        assert_eq!(first[0].kind, TokenKind::Comment);
        let second = highlight_line(Language::Rust, "still here", &mut state);
        assert_eq!(second[0].kind, TokenKind::Comment);
        let third = highlight_line(Language::Rust, "end */ let x = 1;", &mut state);
        assert_eq!(third[0].kind, TokenKind::Comment);
        assert_eq!(kinds(&third).last().unwrap().0, TokenKind::Punctuation);
    }

    #[test]
    fn json_object_keys_are_properties() {
        let mut state = HighlightState::default();
        let spans = highlight_line(Language::Json, r#"  "name": "gitcharm","#, &mut state);
        let k = kinds(&spans);
        assert!(k.contains(&(TokenKind::Property, "\"name\"")));
        assert!(k.contains(&(TokenKind::String, "\"gitcharm\"")));
    }

    #[test]
    fn toml_and_yaml_keys_are_properties() {
        let mut state = HighlightState::default();
        let toml = highlight_line(Language::Toml, "edition = \"2024\"", &mut state);
        assert_eq!(kinds(&toml)[0].0, TokenKind::Property);
        let mut state = HighlightState::default();
        let yaml = highlight_line(Language::Yaml, "name: gitcharm", &mut state);
        assert_eq!(kinds(&yaml)[0].0, TokenKind::Property);
        assert_eq!(kinds(&yaml)[1].0, TokenKind::Operator);
    }

    #[test]
    fn markup_highlights_tags_and_attributes() {
        let mut state = HighlightState::default();
        let spans = highlight_line(
            Language::Html,
            r#"<div class="card">hello</div>"#,
            &mut state,
        );
        let k = kinds(&spans);
        assert!(k.contains(&(TokenKind::Tag, "div")));
        assert!(k.contains(&(TokenKind::Attribute, "class")));
        assert!(k.contains(&(TokenKind::String, "\"card\"")));
        assert_eq!(joined(&spans), r#"<div class="card">hello</div>"#);
    }

    #[test]
    fn markdown_highlights_headings_and_fences() {
        let mut state = HighlightState::default();
        let heading = highlight_line(Language::Markdown, "# Title", &mut state);
        assert_eq!(kinds(&heading)[0].0, TokenKind::Heading);
        let fence = highlight_line(Language::Markdown, "```rust", &mut state);
        assert_eq!(fence[0].kind, TokenKind::Comment);
        let code = highlight_line(Language::Markdown, "fn main() {}", &mut state);
        assert_eq!(code[0].kind, TokenKind::Code);
        let close = highlight_line(Language::Markdown, "```", &mut state);
        assert_eq!(close[0].kind, TokenKind::Comment);
    }

    #[test]
    fn python_triple_quoted_strings_span_lines() {
        let mut state = HighlightState::default();
        let open = highlight_line(Language::Python, "doc = \"\"\"line one", &mut state);
        assert_eq!(open.last().unwrap().kind, TokenKind::String);
        let middle = highlight_line(Language::Python, "line two", &mut state);
        assert_eq!(middle[0].kind, TokenKind::String);
        let close = highlight_line(Language::Python, "line three\"\"\"", &mut state);
        assert_eq!(close[0].kind, TokenKind::String);
        let after = highlight_line(Language::Python, "x = 1", &mut state);
        assert_eq!(after[0].kind, TokenKind::Text);
    }

    #[test]
    fn highlighting_preserves_every_input_character() {
        let samples = [
            (Language::Rust, "pub fn main() { println!(\"hi\"); }"),
            (
                Language::Python,
                "def f(x: int) -> str:  # note\n    return f\"{x}\"",
            ),
            (Language::Html, "<div class=\"x\">hello</div>"),
            (Language::Sql, "SELECT id FROM users WHERE name = 'alice';"),
            (Language::Markdown, "## Heading with `code` and **bold**"),
            (Language::Markdown, "1. ordered list item"),
        ];
        for (lang, text) in samples {
            for line in text.lines() {
                let mut state = HighlightState::default();
                let spans = highlight_line(lang, line, &mut state);
                assert_eq!(joined(&spans), line, "language {lang:?}");
            }
        }
    }

    #[test]
    fn language_table_covers_official_and_extra_entries() {
        // 30 synced Edit definitions plus 5 GitCharm extras.
        let all = [
            Language::PlainText,
            Language::Rust,
            Language::Go,
            Language::Java,
            Language::C,
            Language::Cpp,
            Language::CSharp,
            Language::FSharp,
            Language::Python,
            Language::JavaScript,
            Language::TypeScript,
            Language::Json,
            Language::Toml,
            Language::Yaml,
            Language::Markdown,
            Language::Html,
            Language::Xml,
            Language::Css,
            Language::Shell,
            Language::Fish,
            Language::Sql,
            Language::Ruby,
            Language::Lua,
            Language::Zig,
            Language::Odin,
            Language::Assembly,
            Language::Make,
            Language::Ini,
            Language::Diff,
            Language::Dockerfile,
            Language::PowerShell,
            Language::GitCommit,
            Language::GitRebase,
            Language::Ignore,
            Language::Lsh,
        ];
        assert_eq!(all.len(), 35);
        for lsh_language in edit_defs::LANGUAGES {
            assert!(
                Language::from_edit_id(lsh_language.id).is_some(),
                "missing mapping for {}",
                lsh_language.id
            );
        }
    }
}
