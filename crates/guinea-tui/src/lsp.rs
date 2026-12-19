//! Language servers (LSP): problems, hover, go to definition and code
//! completion from the server of the file's language.
//!
//! A server starts when a file of its language opens and its program is on
//! PATH (rust-analyzer, pyright, typescript-language-server, gopls, clangd …;
//! `lsp.toml` beside the preferences changes or turns them off). It runs as
//! a child process speaking JSON-RPC on stdin/stdout; a reader thread turns
//! its messages into events the UI drains between frames, so a slow or
//! stuck server never blocks typing. Documents are sent whole (full sync),
//! at most every 300 ms while typing, and only up to 2 MiB.
use guinea_syntax::Language;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

/// Documents larger than this are not sent to a server.
pub const MAX_DOCUMENT: usize = 2 << 20;
/// Time between two full-text updates of a document being typed in.
const CHANGE_INTERVAL: Duration = Duration::from_millis(300);
/// Diagnostics kept per document.
const MAX_DIAGNOSTICS: usize = 2000;

pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// The server family of a language (one server serves JS and TS, C and C++).
pub fn family(language: Language) -> Option<&'static str> {
    use Language as L;
    Some(match language {
        L::Rust => "rust",
        L::Python => "python",
        L::JavaScript | L::TypeScript => "typescript",
        L::Go => "go",
        L::C | L::Cpp => "c",
        L::CSharp => "csharp",
        L::Java => "java",
        L::Kotlin => "kotlin",
        L::Swift => "swift",
        L::Php => "php",
        L::Ruby => "ruby",
        L::Lua => "lua",
        L::Shell => "shell",
        L::Json | L::Json5 => "json",
        L::Yaml => "yaml",
        L::Toml => "toml",
        L::Html => "html",
        L::Css => "css",
        L::Markdown => "markdown",
        L::Dockerfile => "dockerfile",
        L::Sql => "sql",
        _ => return None,
    })
}

/// Commands tried in order for a family; the first found on PATH runs.
pub fn default_commands(family: &str) -> &'static [&'static [&'static str]] {
    match family {
        "rust" => &[&["rust-analyzer"]],
        "python" => &[
            &["pyright-langserver", "--stdio"],
            &["basedpyright-langserver", "--stdio"],
            &["pylsp"],
            &["jedi-language-server"],
        ],
        "typescript" => &[&["typescript-language-server", "--stdio"]],
        "go" => &[&["gopls"]],
        "c" => &[&["clangd"]],
        "csharp" => &[&["csharp-ls"]],
        "java" => &[&["jdtls"]],
        "kotlin" => &[&["kotlin-language-server"]],
        "swift" => &[&["sourcekit-lsp"]],
        "php" => &[
            &["intelephense", "--stdio"],
            &["phpactor", "language-server"],
        ],
        "ruby" => &[&["ruby-lsp"], &["solargraph", "stdio"]],
        "lua" => &[&["lua-language-server"]],
        "shell" => &[&["bash-language-server", "start"]],
        "json" => &[&["vscode-json-language-server", "--stdio"]],
        "yaml" => &[&["yaml-language-server", "--stdio"]],
        "toml" => &[&["taplo", "lsp", "stdio"]],
        "html" => &[&["vscode-html-language-server", "--stdio"]],
        "css" => &[&["vscode-css-language-server", "--stdio"]],
        "markdown" => &[&["marksman", "server"]],
        "dockerfile" => &[&["docker-langserver", "--stdio"]],
        "sql" => &[&["sqls"]],
        _ => &[],
    }
}

/// The LSP language id of a document.
fn language_id(language: Language, path: &Path) -> &'static str {
    use Language as L;
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match language {
        L::Rust => "rust",
        L::Python => "python",
        L::JavaScript if extension == "jsx" => "javascriptreact",
        L::JavaScript => "javascript",
        L::TypeScript if extension == "tsx" => "typescriptreact",
        L::TypeScript => "typescript",
        L::Go => "go",
        L::C => "c",
        L::Cpp => "cpp",
        L::CSharp => "csharp",
        L::Java => "java",
        L::Kotlin => "kotlin",
        L::Swift => "swift",
        L::Php => "php",
        L::Ruby => "ruby",
        L::Lua => "lua",
        L::Shell => "shellscript",
        L::Json => "json",
        L::Json5 => "jsonc",
        L::Yaml => "yaml",
        L::Toml => "toml",
        L::Html => "html",
        L::Css => "css",
        L::Markdown => "markdown",
        L::Dockerfile => "dockerfile",
        L::Sql => "sql",
        _ => "plaintext",
    }
}

/// Files that mark a project's root, by family; `.git` counts for all.
fn root_markers(family: &str) -> &'static [&'static str] {
    match family {
        "rust" => &["Cargo.toml"],
        "python" => &[
            "pyproject.toml",
            "setup.py",
            "setup.cfg",
            "requirements.txt",
            "pyrightconfig.json",
        ],
        "typescript" => &["tsconfig.json", "jsconfig.json", "package.json"],
        "go" => &["go.mod"],
        "c" => &["compile_commands.json", "CMakeLists.txt", ".clangd"],
        "csharp" => &[".sln", ".csproj"],
        "java" => &["pom.xml", "build.gradle", "build.gradle.kts"],
        "kotlin" => &["build.gradle.kts", "build.gradle"],
        "php" => &["composer.json"],
        "ruby" => &["Gemfile"],
        _ => &[],
    }
}

/// The project root of `path`: the nearest folder above it with a marker
/// of its family (for Rust the outermost, a workspace), else with `.git`,
/// else the file's own folder.
pub fn root_of(path: &Path, family: &str) -> PathBuf {
    let start = path.parent().unwrap_or(path);
    let mut marked: Option<PathBuf> = None;
    let mut git: Option<PathBuf> = None;
    for dir in start.ancestors().take(40) {
        let has = |name: &str| {
            if let Some(ext) = name.strip_prefix('.')
                && matches!(family, "csharp")
            {
                return std::fs::read_dir(dir).is_ok_and(|entries| {
                    entries
                        .flatten()
                        .any(|e| e.path().extension().and_then(|x| x.to_str()) == Some(ext))
                });
            }
            dir.join(name).exists()
        };
        if root_markers(family).iter().any(|m| has(m)) && (marked.is_none() || family == "rust") {
            marked = Some(dir.to_path_buf());
        }
        if git.is_none() && dir.join(".git").exists() {
            git = Some(dir.to_path_buf());
            break;
        }
    }
    marked.or(git).unwrap_or_else(|| start.to_path_buf())
}

/// The full path of `program` on PATH (with PATHEXT on Windows), or the
/// program itself when it names a file.
pub fn find_program(program: &str) -> Option<PathBuf> {
    let direct = Path::new(program);
    if direct.components().count() > 1 {
        return direct.is_file().then(|| direct.to_path_buf());
    }
    let extensions: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into())
            .split(';')
            .filter(|e| !e.is_empty())
            .map(|e| e.to_ascii_lowercase())
            .collect()
    } else {
        vec![String::new()]
    };
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        for extension in &extensions {
            let candidate = dir.join(format!("{program}{extension}"));
            if candidate.is_file() {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if candidate
                        .metadata()
                        .is_ok_and(|m| m.permissions().mode() & 0o111 == 0)
                    {
                        continue;
                    }
                }
                return Some(candidate);
            }
        }
    }
    None
}

/// `file://` URI of an absolute path, percent-encoded.
pub fn path_to_uri(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let text = text.strip_prefix("//?/").unwrap_or(&text);
    let mut uri = String::from("file://");
    if !text.starts_with('/') {
        uri.push('/');
    }
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                uri.push(byte as char)
            }
            b':' if uri.len() <= 10 => uri.push(':'),
            _ => uri.push_str(&format!("%{byte:02X}")),
        }
    }
    uri
}

/// The path of a `file://` URI.
pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(value) =
                u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?, 16)
        {
            decoded.push(value);
            i += 3;
        } else {
            decoded.push(bytes[i]);
            i += 1;
        }
    }
    let text = String::from_utf8(decoded).ok()?;
    // `/C:/x` on Windows.
    let text = if text.len() > 2 && text.as_bytes()[2] == b':' && text.starts_with('/') {
        text[1..].to_string()
    } else {
        text
    };
    Some(PathBuf::from(text))
}

/// UTF-16 (or UTF-8 byte) column of `chars` scalars into `line`.
pub fn encode_column(line: &str, chars: usize, utf8: bool) -> usize {
    line.chars()
        .take(chars)
        .map(|c| if utf8 { c.len_utf8() } else { c.len_utf16() })
        .sum()
}

/// Scalar column of an LSP `column` (UTF-16 units or UTF-8 bytes) in
/// `line`, clamped to the line.
pub fn decode_column(line: &str, column: usize, utf8: bool) -> usize {
    let mut units = 0;
    for (index, c) in line.chars().enumerate() {
        if units >= column || c == '\n' || c == '\r' {
            return index;
        }
        units += if utf8 { c.len_utf8() } else { c.len_utf16() };
    }
    line.trim_end_matches(['\n', '\r']).chars().count()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error = 1,
    Warning = 2,
    Information = 3,
    Hint = 4,
}

/// A problem a server reported. Columns are in the server's encoding
/// (`utf8` says which), converted with the line text when shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub line: usize,
    pub column: usize,
    pub end_line: usize,
    pub end_column: usize,
    pub severity: Severity,
    pub message: String,
    pub source: Option<String>,
    pub utf8: bool,
}

impl Diagnostic {
    /// One line of text: `message (source)`.
    pub fn text(&self) -> String {
        let message = self.message.lines().next().unwrap_or("").trim();
        match &self.source {
            Some(source) if !source.is_empty() => format!("{message} ({source})"),
            _ => message.to_string(),
        }
    }
}

/// A place a server pointed to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
    pub utf8: bool,
}

/// What a finished request brought back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Hover {
        doc: u64,
        text: String,
    },
    Definition {
        doc: u64,
        locations: Vec<Location>,
    },
    Completion {
        doc: u64,
        start: usize,
        items: Vec<String>,
    },
    /// The server had nothing (or failed): say so for this request kind.
    Nothing {
        what: &'static str,
    },
}

#[derive(Debug, Clone)]
enum Pending {
    Initialize,
    Hover { doc: u64 },
    Definition { doc: u64 },
    Completion { doc: u64, start: usize },
    Shutdown,
}

enum Event {
    Message(usize, Value),
    Exited(usize),
}

struct Open {
    version: i64,
    revision: u64,
    sent: Instant,
}

/// A message for the writer thread. Whole-document messages are built
/// there, so a large text is escaped off the input thread.
enum Outgoing {
    Frame(Vec<u8>),
    Open {
        uri: String,
        language: &'static str,
        text: String,
    },
    Change {
        uri: String,
        version: i64,
        text: String,
    },
}

impl Outgoing {
    fn bytes(self) -> Vec<u8> {
        match self {
            Self::Frame(bytes) => bytes,
            Self::Open {
                uri,
                language,
                text,
            } => frame(&json!({
                "jsonrpc": "2.0",
                "method": "textDocument/didOpen",
                "params": {"textDocument": {"uri": uri, "languageId": language, "version": 1, "text": text}}
            })),
            Self::Change { uri, version, text } => frame(&json!({
                "jsonrpc": "2.0",
                "method": "textDocument/didChange",
                "params": {
                    "textDocument": {"uri": uri, "version": version},
                    "contentChanges": [{"text": text}]
                }
            })),
        }
    }
}

struct Server {
    name: String,
    family: &'static str,
    root: PathBuf,
    writer: mpsc::Sender<Outgoing>,
    child: Child,
    ready: bool,
    utf8: bool,
    capabilities: Value,
    queued: Vec<Outgoing>,
    next_id: i64,
    open: HashMap<PathBuf, Open>,
    stderr: Arc<Mutex<String>>,
    alive: bool,
}

/// What a document looks like to `sync`.
pub struct Doc<'a> {
    pub path: &'a Path,
    pub language: Language,
    pub revision: u64,
    pub bytes: usize,
    /// Called only when the text has to be sent.
    pub text: &'a dyn Fn() -> String,
}

/// The servers and their results.
pub struct Lsp {
    pub enabled: bool,
    servers: Vec<Server>,
    receiver: mpsc::Receiver<Event>,
    sender: mpsc::Sender<Event>,
    pub diagnostics: HashMap<PathBuf, Vec<Diagnostic>>,
    pending: HashMap<(usize, i64), Pending>,
    wake: Option<Wake>,
    /// `lsp.toml`: family → command (an empty command turns it off).
    overrides: HashMap<String, Vec<String>>,
    /// Families whose server is missing or stopped: not tried again.
    given_up: HashSet<&'static str>,
    /// Messages for the status line, newest last.
    pub notes: Vec<String>,
    pub answers: Vec<Answer>,
    /// Bumped whenever diagnostics change (for redraws).
    pub generation: u64,
}

impl Default for Lsp {
    fn default() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            // Turned on at launch (lib.rs) from the settings.
            enabled: false,
            servers: Vec::new(),
            receiver,
            sender,
            diagnostics: HashMap::new(),
            pending: HashMap::new(),
            wake: None,
            overrides: HashMap::new(),
            given_up: HashSet::new(),
            notes: Vec::new(),
            answers: Vec::new(),
            generation: 0,
        }
    }
}

fn frame(value: &Value) -> Vec<u8> {
    let body = value.to_string();
    let mut out = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    out.extend_from_slice(body.as_bytes());
    out
}

/// Read one framed message; None at the end of the stream.
fn read_message(reader: &mut impl BufRead) -> Option<Value> {
    let mut length = None;
    let mut header = String::new();
    loop {
        header.clear();
        if reader.read_line(&mut header).ok()? == 0 {
            return None;
        }
        let line = header.trim_end();
        if line.is_empty() {
            if length.is_some() {
                break;
            }
            continue;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse::<usize>().ok();
        }
    }
    let length = length?;
    if length > 64 << 20 {
        return None;
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

/// The plain text of hover contents (MarkupContent, MarkedString or a list).
fn hover_text(contents: &Value) -> String {
    let piece = |value: &Value| -> String {
        match value {
            Value::String(text) => text.clone(),
            Value::Object(map) => map
                .get("value")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            _ => String::new(),
        }
    };
    let text = match contents {
        Value::Array(items) => items.iter().map(piece).collect::<Vec<_>>().join("\n\n"),
        other => piece(other),
    };
    // Markdown fences and rules add nothing in a terminal popup.
    text.lines()
        .filter(|line| !line.trim_start().starts_with("```") && line.trim() != "---")
        .map(|line| line.trim_end())
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

fn locations(result: &Value, utf8: bool) -> Vec<Location> {
    let one = |value: &Value| -> Option<Location> {
        let (uri, range) = if let Some(uri) = value.get("targetUri") {
            (
                uri,
                value
                    .get("targetSelectionRange")
                    .or_else(|| value.get("targetRange"))?,
            )
        } else {
            (value.get("uri")?, value.get("range")?)
        };
        let start = range.get("start")?;
        Some(Location {
            path: uri_to_path(uri.as_str()?)?,
            line: start.get("line")?.as_u64()? as usize,
            column: start.get("character")?.as_u64()? as usize,
            utf8,
        })
    };
    match result {
        Value::Array(items) => items.iter().filter_map(one).collect(),
        Value::Null => Vec::new(),
        other => one(other).into_iter().collect(),
    }
}

fn completion_items(result: &Value) -> Vec<String> {
    let items = match result {
        Value::Array(items) => items,
        Value::Object(map) => match map.get("items") {
            Some(Value::Array(items)) => items,
            _ => return Vec::new(),
        },
        _ => return Vec::new(),
    };
    let mut ranked: Vec<(String, String)> = items
        .iter()
        .filter_map(|item| {
            // Snippets are not supported: plain text only.
            if item.get("insertTextFormat").and_then(Value::as_u64) == Some(2) {
                let label = item.get("label")?.as_str()?;
                return Some((label.to_string(), sort_key(item, label)));
            }
            let text = item
                .get("textEdit")
                .and_then(|e| e.get("newText"))
                .and_then(Value::as_str)
                .or_else(|| item.get("insertText").and_then(Value::as_str))
                .or_else(|| item.get("label").and_then(Value::as_str))?;
            Some((text.to_string(), sort_key(item, text)))
        })
        .filter(|(text, _)| !text.is_empty() && !text.contains('\n'))
        .collect();
    ranked.sort_by(|a, b| a.1.cmp(&b.1));
    let mut seen = HashSet::new();
    ranked
        .into_iter()
        .map(|(text, _)| text)
        .filter(|text| seen.insert(text.clone()))
        .take(500)
        .collect()
}

fn sort_key(item: &Value, fallback: &str) -> String {
    item.get("sortText")
        .and_then(Value::as_str)
        .unwrap_or(fallback)
        .to_string()
}

impl Lsp {
    pub fn set_wake(&mut self, wake: Option<Wake>) {
        self.wake = wake;
    }

    /// Read `lsp.toml`: `[family] command = [...]` or `enabled = false`.
    pub fn configure(&mut self, text: &str) -> Result<usize, String> {
        let table: toml::Table = toml::from_str(text).map_err(|e| e.message().to_string())?;
        let mut overrides = HashMap::new();
        for (family, value) in &table {
            let Some(section) = value.as_table() else {
                continue;
            };
            let command: Vec<String> = section
                .get("command")
                .and_then(toml_command)
                .unwrap_or_default();
            let off = section.get("enabled").and_then(toml::Value::as_bool) == Some(false);
            overrides.insert(family.clone(), if off { Vec::new() } else { command });
        }
        let count = overrides.len();
        self.overrides = overrides;
        Ok(count)
    }

    /// Whether replies are awaited (the UI then polls more often).
    pub fn waiting(&self) -> bool {
        !self.pending.is_empty()
    }

    /// The running server for `language` and `path`, if any: its name.
    pub fn server_name(&self, language: Language, path: &Path) -> Option<&str> {
        let family = family(language)?;
        self.servers
            .iter()
            .find(|s| s.alive && s.family == family && path.starts_with(&s.root))
            .map(|s| s.name.as_str())
    }

    fn server_for(&self, language: Language, path: &Path) -> Option<usize> {
        let family = family(language)?;
        self.servers
            .iter()
            .position(|s| s.alive && s.family == family && s.open.contains_key(path))
    }

    /// Whether a ready server has the document open and offers `capability`.
    pub fn can(&self, language: Language, path: &Path, capability: &str) -> bool {
        self.server_for(language, path).is_some_and(|i| {
            let server = &self.servers[i];
            server.ready
                && server
                    .capabilities
                    .get(capability)
                    .is_some_and(|c| !c.is_null() && c != &Value::Bool(false))
        })
    }

    fn command_for(&self, family: &str) -> Option<(String, Vec<String>, PathBuf)> {
        let candidates: Vec<Vec<String>> = match self.overrides.get(family) {
            Some(command) if command.is_empty() => return None,
            Some(command) => vec![command.clone()],
            None => default_commands(family)
                .iter()
                .map(|c| c.iter().map(|s| s.to_string()).collect())
                .collect(),
        };
        candidates.into_iter().find_map(|command| {
            let program = find_program(command.first()?)?;
            let name = Path::new(&command[0])
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&command[0])
                .trim_end_matches("-langserver")
                .trim_end_matches("-language-server")
                .to_string();
            Some((name, command[1..].to_vec(), program))
        })
    }

    fn start(&mut self, family: &'static str, root: &Path) -> Option<usize> {
        if !self.enabled || self.given_up.contains(family) {
            return None;
        }
        let Some((name, args, program)) = self.command_for(family) else {
            self.given_up.insert(family);
            return None;
        };
        let script = program
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
        let mut command = if script {
            let mut command = Command::new("cmd");
            command.arg("/C").arg(&program);
            command
        } else {
            Command::new(&program)
        };
        command
            .args(&args)
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // CREATE_NO_WINDOW: no console flashes up for the server.
            command.creation_flags(0x0800_0000);
        }
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                self.given_up.insert(family);
                self.notes.push(format!("{name}: {error}"));
                return None;
            }
        };
        let index = self.servers.len();
        let stdin = child.stdin.take()?;
        let stdout = child.stdout.take()?;
        let stderr = child.stderr.take()?;
        let (writer, outgoing) = mpsc::channel::<Outgoing>();
        std::thread::Builder::new()
            .name(format!("lsp-write-{name}"))
            .spawn(move || {
                let mut stdin = stdin;
                for message in outgoing {
                    let bytes = message.bytes();
                    if stdin
                        .write_all(&bytes)
                        .and_then(|()| stdin.flush())
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .ok()?;
        let sender = self.sender.clone();
        let wake = self.wake.clone();
        std::thread::Builder::new()
            .name(format!("lsp-read-{name}"))
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                while let Some(message) = read_message(&mut reader) {
                    if sender.send(Event::Message(index, message)).is_err() {
                        return;
                    }
                    if let Some(wake) = &wake {
                        wake();
                    }
                }
                let _ = sender.send(Event::Exited(index));
                if let Some(wake) = &wake {
                    wake();
                }
            })
            .ok()?;
        let last = Arc::new(Mutex::new(String::new()));
        let keep = last.clone();
        std::thread::Builder::new()
            .name(format!("lsp-err-{name}"))
            .spawn(move || {
                let reader = BufReader::new(stderr);
                for line in reader.lines().map_while(Result::ok) {
                    if !line.trim().is_empty()
                        && let Ok(mut last) = keep.lock()
                    {
                        *last = line.chars().take(200).collect();
                    }
                }
            })
            .ok()?;
        let root_uri = path_to_uri(root);
        let folder_name = root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("root")
            .to_string();
        let mut server = Server {
            name,
            family,
            root: root.to_path_buf(),
            writer,
            child,
            ready: false,
            utf8: false,
            capabilities: Value::Null,
            queued: Vec::new(),
            next_id: 1,
            open: HashMap::new(),
            stderr: last,
            alive: true,
        };
        let id = server.next_id;
        server.next_id += 1;
        let initialize = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "initialize",
            "params": {
                "processId": std::process::id(),
                "clientInfo": {"name": "Guinea Note", "version": env!("CARGO_PKG_VERSION")},
                "rootUri": root_uri,
                "rootPath": root.to_string_lossy(),
                "workspaceFolders": [{"uri": root_uri, "name": folder_name}],
                "capabilities": {
                    "general": {"positionEncodings": ["utf-8", "utf-16"]},
                    "textDocument": {
                        "synchronization": {"didSave": true, "dynamicRegistration": false},
                        "publishDiagnostics": {"relatedInformation": false},
                        "hover": {"contentFormat": ["plaintext", "markdown"]},
                        "definition": {"linkSupport": true},
                        "completion": {
                            "completionItem": {"snippetSupport": false},
                            "contextSupport": true
                        }
                    },
                    "window": {"workDoneProgress": false},
                    "workspace": {"configuration": true, "workspaceFolders": true}
                }
            }
        });
        let _ = server.writer.send(Outgoing::Frame(frame(&initialize)));
        self.pending.insert((index, id), Pending::Initialize);
        self.servers.push(server);
        Some(index)
    }

    fn send(&mut self, server: usize, value: Value) {
        self.send_outgoing(server, Outgoing::Frame(frame(&value)));
    }

    fn send_outgoing(&mut self, server: usize, message: Outgoing) {
        let server = &mut self.servers[server];
        if !server.alive {
            return;
        }
        if server.ready {
            let _ = server.writer.send(message);
        } else {
            server.queued.push(message);
        }
    }

    fn notify(&mut self, server: usize, method: &str, params: Value) {
        self.send(
            server,
            json!({"jsonrpc": "2.0", "method": method, "params": params}),
        );
    }

    fn request(&mut self, server: usize, method: &str, params: Value, pending: Pending) {
        let id = self.servers[server].next_id;
        self.servers[server].next_id += 1;
        self.pending.insert((server, id), pending);
        self.send(
            server,
            json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
        );
    }

    /// Open, update and close documents on their servers, starting servers
    /// as needed. Cheap when nothing changed.
    pub fn sync(&mut self, docs: &[Doc<'_>], now: Instant) {
        if !self.enabled {
            return;
        }
        let mut seen: HashSet<(usize, PathBuf)> = HashSet::new();
        for doc in docs {
            let Some(family) = family(doc.language) else {
                continue;
            };
            if doc.bytes > MAX_DOCUMENT || !doc.path.is_absolute() {
                continue;
            }
            let existing = self
                .servers
                .iter()
                .position(|s| s.alive && s.family == family && doc.path.starts_with(&s.root));
            let server = match existing {
                Some(server) => server,
                None => {
                    if self.given_up.contains(family) {
                        continue;
                    }
                    let root = root_of(doc.path, family);
                    match self.start(family, &root) {
                        Some(server) => server,
                        None => continue,
                    }
                }
            };
            seen.insert((server, doc.path.to_path_buf()));
            let uri = path_to_uri(doc.path);
            match self.servers[server].open.get(doc.path) {
                None => {
                    let text = (doc.text)();
                    self.send_outgoing(
                        server,
                        Outgoing::Open {
                            uri,
                            language: language_id(doc.language, doc.path),
                            text,
                        },
                    );
                    self.servers[server].open.insert(
                        doc.path.to_path_buf(),
                        Open {
                            version: 1,
                            revision: doc.revision,
                            sent: now,
                        },
                    );
                }
                Some(open)
                    if open.revision != doc.revision
                        && now.duration_since(open.sent) >= CHANGE_INTERVAL =>
                {
                    let version = open.version + 1;
                    let text = (doc.text)();
                    self.send_outgoing(server, Outgoing::Change { uri, version, text });
                    self.servers[server].open.insert(
                        doc.path.to_path_buf(),
                        Open {
                            version,
                            revision: doc.revision,
                            sent: now,
                        },
                    );
                }
                Some(_) => {}
            }
        }
        // Documents no longer open in a tab.
        for index in 0..self.servers.len() {
            let closed: Vec<PathBuf> = self.servers[index]
                .open
                .keys()
                .filter(|path| !seen.contains(&(index, (*path).clone())))
                .cloned()
                .collect();
            for path in closed {
                self.servers[index].open.remove(&path);
                self.notify(
                    index,
                    "textDocument/didClose",
                    json!({"textDocument": {"uri": path_to_uri(&path)}}),
                );
                if self.diagnostics.remove(&path).is_some() {
                    self.generation += 1;
                }
            }
        }
    }

    /// Tell the server a document was saved.
    pub fn saved(&mut self, path: &Path) {
        let servers: Vec<usize> = (0..self.servers.len())
            .filter(|&i| self.servers[i].alive && self.servers[i].open.contains_key(path))
            .collect();
        for server in servers {
            self.notify(
                server,
                "textDocument/didSave",
                json!({"textDocument": {"uri": path_to_uri(path)}}),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn position_request(
        &mut self,
        language: Language,
        path: &Path,
        line: usize,
        line_text: &str,
        column: usize,
        method: &str,
        pending: Pending,
        extra: Option<(&str, Value)>,
    ) -> bool {
        let Some(server) = self.server_for(language, path) else {
            return false;
        };
        let character = encode_column(line_text, column, self.servers[server].utf8);
        let mut params = json!({
            "textDocument": {"uri": path_to_uri(path)},
            "position": {"line": line, "character": character}
        });
        if let Some((key, value)) = extra
            && let Some(map) = params.as_object_mut()
        {
            map.insert(key.into(), value);
        }
        self.request(server, method, params, pending);
        true
    }

    /// Ask for hover text at a position (scalar column on `line_text`).
    pub fn hover(
        &mut self,
        doc: u64,
        language: Language,
        path: &Path,
        line: usize,
        text: &str,
        column: usize,
    ) -> bool {
        self.position_request(
            language,
            path,
            line,
            text,
            column,
            "textDocument/hover",
            Pending::Hover { doc },
            None,
        )
    }

    /// Ask where the symbol at a position is defined.
    pub fn definition(
        &mut self,
        doc: u64,
        language: Language,
        path: &Path,
        line: usize,
        text: &str,
        column: usize,
    ) -> bool {
        self.position_request(
            language,
            path,
            line,
            text,
            column,
            "textDocument/definition",
            Pending::Definition { doc },
            None,
        )
    }

    /// Ask for completions at a position; `start` is where the word begins.
    #[allow(clippy::too_many_arguments)]
    pub fn complete(
        &mut self,
        doc: u64,
        start: usize,
        language: Language,
        path: &Path,
        line: usize,
        text: &str,
        column: usize,
    ) -> bool {
        self.position_request(
            language,
            path,
            line,
            text,
            column,
            "textDocument/completion",
            Pending::Completion { doc, start },
            Some(("context", json!({"triggerKind": 1}))),
        )
    }

    /// Drain events; answers land in `answers`, notes in `notes`. Returns
    /// whether anything changed on screen.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        let started = Instant::now();
        while let Ok(event) = self.receiver.try_recv() {
            changed = true;
            match event {
                Event::Message(server, message) => self.handle(server, message),
                Event::Exited(server) => self.exited(server),
            }
            if started.elapsed() > Duration::from_millis(4) {
                break;
            }
        }
        changed
    }

    fn exited(&mut self, index: usize) {
        let server = &mut self.servers[index];
        if !server.alive {
            return;
        }
        server.alive = false;
        let _ = server.child.kill();
        let _ = server.child.wait();
        let reason = server.stderr.lock().map(|s| s.clone()).unwrap_or_default();
        let name = server.name.clone();
        let family = server.family;
        let paths: Vec<PathBuf> = server.open.drain().map(|(p, _)| p).collect();
        self.given_up.insert(family);
        self.pending.retain(|(s, _), _| *s != index);
        for path in paths {
            self.diagnostics.remove(&path);
        }
        self.generation += 1;
        self.notes.push(if reason.is_empty() {
            format!("{name} stopped")
        } else {
            format!("{name} stopped: {reason}")
        });
    }

    fn handle(&mut self, index: usize, message: Value) {
        let id = message.get("id").cloned();
        let method = message
            .get("method")
            .and_then(Value::as_str)
            .map(str::to_string);
        match (id, method) {
            // A request from the server.
            (Some(id), Some(method)) => {
                let result = match method.as_str() {
                    "workspace/configuration" => {
                        let items = message
                            .pointer("/params/items")
                            .and_then(Value::as_array)
                            .map_or(0, Vec::len);
                        Value::Array(vec![Value::Null; items])
                    }
                    "workspace/workspaceFolders" => {
                        let root = &self.servers[index].root;
                        json!([{"uri": path_to_uri(root), "name": root.file_name().and_then(|n| n.to_str()).unwrap_or("root")}])
                    }
                    "client/registerCapability"
                    | "client/unregisterCapability"
                    | "window/workDoneProgress/create"
                    | "window/showMessageRequest" => Value::Null,
                    _ => {
                        let reply = json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "not supported"}});
                        let _ = self.servers[index]
                            .writer
                            .send(Outgoing::Frame(frame(&reply)));
                        return;
                    }
                };
                let reply = json!({"jsonrpc": "2.0", "id": id, "result": result});
                let _ = self.servers[index]
                    .writer
                    .send(Outgoing::Frame(frame(&reply)));
            }
            // A notification.
            (None, Some(method)) => match method.as_str() {
                "textDocument/publishDiagnostics" => self.diagnostics_from(index, &message),
                "window/showMessage" => {
                    let kind = message.pointer("/params/type").and_then(Value::as_u64);
                    if let Some(text) = message.pointer("/params/message").and_then(Value::as_str)
                        && kind.is_some_and(|k| k <= 2)
                    {
                        let name = self.servers[index].name.clone();
                        self.notes
                            .push(format!("{name}: {}", text.lines().next().unwrap_or("")));
                    }
                }
                _ => {}
            },
            // A reply.
            (Some(id), None) => {
                let Some(id) = id.as_i64() else {
                    return;
                };
                let Some(pending) = self.pending.remove(&(index, id)) else {
                    return;
                };
                let result = message.get("result").cloned().unwrap_or(Value::Null);
                let failed = message.get("error").is_some();
                let utf8 = self.servers[index].utf8;
                match pending {
                    Pending::Initialize => {
                        let server = &mut self.servers[index];
                        if failed {
                            server.alive = false;
                            let _ = server.child.kill();
                            self.given_up.insert(server.family);
                            let error = message
                                .pointer("/error/message")
                                .and_then(Value::as_str)
                                .unwrap_or("initialize failed");
                            self.notes.push(format!("{}: {error}", server.name));
                            return;
                        }
                        server.capabilities =
                            result.get("capabilities").cloned().unwrap_or(Value::Null);
                        server.utf8 = server
                            .capabilities
                            .get("positionEncoding")
                            .and_then(Value::as_str)
                            == Some("utf-8");
                        server.ready = true;
                        let _ = server.writer.send(Outgoing::Frame(frame(
                            &json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
                        )));
                        for queued in server.queued.drain(..) {
                            let _ = server.writer.send(queued);
                        }
                    }
                    Pending::Hover { doc } => {
                        let text = result.get("contents").map(hover_text).unwrap_or_default();
                        self.answers.push(if text.is_empty() {
                            Answer::Nothing { what: "hover" }
                        } else {
                            Answer::Hover { doc, text }
                        });
                    }
                    Pending::Definition { doc } => {
                        let found = locations(&result, utf8);
                        self.answers.push(if found.is_empty() {
                            Answer::Nothing { what: "definition" }
                        } else {
                            Answer::Definition {
                                doc,
                                locations: found,
                            }
                        });
                    }
                    Pending::Completion { doc, start } => {
                        self.answers.push(Answer::Completion {
                            doc,
                            start,
                            items: completion_items(&result),
                        });
                    }
                    Pending::Shutdown => {}
                }
            }
            (None, None) => {}
        }
    }

    fn diagnostics_from(&mut self, index: usize, message: &Value) {
        let Some(path) = message
            .pointer("/params/uri")
            .and_then(Value::as_str)
            .and_then(uri_to_path)
        else {
            return;
        };
        let utf8 = self.servers[index].utf8;
        let mut found: Vec<Diagnostic> = message
            .pointer("/params/diagnostics")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .take(MAX_DIAGNOSTICS)
                    .filter_map(|item| {
                        let range = item.get("range")?;
                        let number = |pointer: &str| {
                            range
                                .pointer(pointer)
                                .and_then(Value::as_u64)
                                .map(|n| n as usize)
                        };
                        Some(Diagnostic {
                            line: number("/start/line")?,
                            column: number("/start/character")?,
                            end_line: number("/end/line")?,
                            end_column: number("/end/character")?,
                            severity: match item.get("severity").and_then(Value::as_u64) {
                                Some(2) => Severity::Warning,
                                Some(3) => Severity::Information,
                                Some(4) => Severity::Hint,
                                _ => Severity::Error,
                            },
                            message: item.get("message")?.as_str()?.to_string(),
                            source: item
                                .get("source")
                                .and_then(Value::as_str)
                                .map(str::to_string),
                            utf8,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        found.sort_by_key(|d| (d.line, d.column, d.severity));
        // Paths from the server may spell the same file differently.
        let key = self
            .servers
            .iter()
            .flat_map(|s| s.open.keys())
            .find(|open| crate::find_files::same_path(open, &path))
            .cloned()
            .unwrap_or(path);
        if found.is_empty() {
            self.diagnostics.remove(&key);
        } else {
            self.diagnostics.insert(key, found);
        }
        self.generation += 1;
    }

    /// Diagnostics of a document.
    pub fn diagnostics_of(&self, path: &Path) -> &[Diagnostic] {
        self.diagnostics.get(path).map_or(&[], Vec::as_slice)
    }

    /// Stop every server (they start again on the next sync).
    pub fn restart(&mut self) {
        self.shutdown();
        self.servers.clear();
        self.pending.clear();
        self.given_up.clear();
        self.diagnostics.clear();
        self.generation += 1;
    }

    /// Ask the servers to exit, then make sure they do.
    pub fn shutdown(&mut self) {
        for index in 0..self.servers.len() {
            if !self.servers[index].alive {
                continue;
            }
            if self.servers[index].ready {
                self.request(index, "shutdown", Value::Null, Pending::Shutdown);
                self.notify(index, "exit", Value::Null);
            }
            self.servers[index].alive = false;
        }
        // Give them a moment to exit on their own, then stop them.
        let deadline = Instant::now() + Duration::from_millis(300);
        for server in &mut self.servers {
            while Instant::now() < deadline {
                if matches!(server.child.try_wait(), Ok(Some(_))) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let _ = server.child.kill();
            let _ = server.child.wait();
        }
    }
}

impl Drop for Lsp {
    fn drop(&mut self) {
        if self.servers.iter().any(|s| s.alive) {
            self.shutdown();
        }
    }
}

/// `lsp.toml` beside the preferences.
pub fn config_path(preferences: Option<&Path>) -> Option<PathBuf> {
    preferences.map(|p| p.with_file_name("lsp.toml"))
}

/// A commented template listing the default servers.
pub fn template() -> String {
    let mut text = String::from(
        "# Guinea Note language servers · Máy chủ ngôn ngữ của Guinea Note\n\
         #\n\
         # A server starts when a file of its language opens and its program is\n\
         # on PATH. Change one below (remove the #) and save: servers restart.\n\
         # Máy chủ chạy khi mở file đúng ngôn ngữ và chương trình có trong PATH.\n\
         # \"enabled = false\" turns a language off; F9 Settings turns them all off.\n\n",
    );
    for family in [
        "rust",
        "python",
        "typescript",
        "go",
        "c",
        "csharp",
        "java",
        "kotlin",
        "swift",
        "php",
        "ruby",
        "lua",
        "shell",
        "json",
        "yaml",
        "toml",
        "html",
        "css",
        "markdown",
        "dockerfile",
        "sql",
    ] {
        let commands = default_commands(family);
        let first = commands.first().map_or(String::new(), |c| {
            c.iter()
                .map(|s| format!("\"{s}\""))
                .collect::<Vec<_>>()
                .join(", ")
        });
        let others: Vec<String> = commands.iter().skip(1).map(|c| c.join(" ")).collect();
        text.push_str(&format!("# [{family}]\n# command = [{first}]\n"));
        if !others.is_empty() {
            text.push_str(&format!("#   (also tried: {})\n", others.join("; ")));
        }
        text.push('\n');
    }
    text
}

/// A command written as `"prog --flag"` or `["prog", "--flag"]`.
fn toml_command(value: &toml::Value) -> Option<Vec<String>> {
    match value {
        toml::Value::String(text) => Some(text.split_whitespace().map(str::to_string).collect()),
        toml::Value::Array(items) => items
            .iter()
            .map(|i| i.as_str().map(str::to_string))
            .collect(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let value = json!({"jsonrpc": "2.0", "id": 1, "result": {"text": "Tiếng Việt 🙂"}});
        let mut bytes = frame(&value);
        bytes.extend(frame(&json!({"jsonrpc": "2.0", "method": "x"})));
        let mut reader = BufReader::new(&bytes[..]);
        assert_eq!(read_message(&mut reader), Some(value));
        assert_eq!(
            read_message(&mut reader).and_then(|v| v.get("method").cloned()),
            Some(json!("x"))
        );
        assert_eq!(read_message(&mut reader), None);
    }

    #[test]
    fn columns_convert_between_scalars_and_utf16_or_utf8() {
        let line = "let é = \"🙂\"; x\n";
        // `x` is scalar 13: before it 2 + 1 surrogate pair extra in UTF-16.
        assert_eq!(encode_column(line, 13, false), 14);
        assert_eq!(encode_column(line, 13, true), 17);
        assert_eq!(decode_column(line, 14, false), 13);
        assert_eq!(decode_column(line, 17, true), 13);
        assert_eq!(decode_column(line, 999, false), 14);
    }

    #[test]
    fn uris_round_trip_with_spaces_and_vietnamese() {
        let path = if cfg!(windows) {
            PathBuf::from(r"C:\dự án\a b.rs")
        } else {
            PathBuf::from("/home/min/dự án/a b.rs")
        };
        let uri = path_to_uri(&path);
        assert!(uri.starts_with("file:///"), "{uri}");
        assert!(!uri.contains(' '));
        let back = uri_to_path(&uri).unwrap();
        assert_eq!(
            back.to_string_lossy().replace('\\', "/"),
            path.to_string_lossy().replace('\\', "/")
        );
    }

    #[test]
    fn hover_definition_and_completion_results_are_read() {
        assert_eq!(
            hover_text(
                &json!({"kind": "markdown", "value": "```python\ndef f(x: int) -> str\n```\n---\nDocs here"})
            ),
            "def f(x: int) -> str\nDocs here"
        );
        assert_eq!(
            hover_text(&json!(["a", {"language": "rust", "value": "fn x()"}])),
            "a\n\nfn x()"
        );
        let found = locations(
            &json!([{"targetUri": "file:///tmp/a.py", "targetRange": {"start": {"line": 1, "character": 0}, "end": {"line": 3, "character": 0}}, "targetSelectionRange": {"start": {"line": 1, "character": 4}, "end": {"line": 1, "character": 5}}}]),
            false,
        );
        assert_eq!(found[0].line, 1);
        assert_eq!(found[0].column, 4);
        assert_eq!(
            completion_items(&json!({"isIncomplete": false, "items": [
                {"label": "zeta", "sortText": "2"},
                {"label": "alpha", "insertText": "alpha()", "sortText": "1"},
                {"label": "snip", "insertText": "snip($1)", "insertTextFormat": 2, "sortText": "3"},
                {"label": "zeta", "sortText": "4"}
            ]})),
            vec!["alpha()", "zeta", "snip"]
        );
    }

    #[test]
    fn roots_follow_project_markers() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("shop");
        std::fs::create_dir_all(project.join("src/app")).unwrap();
        std::fs::write(project.join("pyproject.toml"), "").unwrap();
        let file = project.join("src/app/main.py");
        assert_eq!(root_of(&file, "python"), project);
        assert_eq!(root_of(&file, "go"), project.join("src/app"));
    }

    #[test]
    fn configuration_overrides_and_turns_off() {
        let mut lsp = Lsp::default();
        assert_eq!(
            lsp.configure("[python]\ncommand = [\"pylsp\", \"-v\"]\n[rust]\nenabled = false\n"),
            Ok(2)
        );
        assert_eq!(lsp.overrides["python"], ["pylsp", "-v"]);
        assert!(lsp.command_for("rust").is_none());
        assert!(lsp.configure("[python\n").is_err());
        assert!(
            template().contains("# [python]\n# command = [\"pyright-langserver\", \"--stdio\"]")
        );
    }
}
