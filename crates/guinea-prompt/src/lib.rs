//! AI prompt files (`*.prompt.md`): plain Markdown with an optional front
//! matter, `{{variables}}` and `{{file:path}}` includes.
//!
//! ```text
//! ---
//! name: summarize-table
//! description: Summarize a CSV export for a manager
//! arguments:
//!   - name: audience
//!     description: Who reads the summary
//!     default: my manager
//! ---
//! # Task
//! Summarize the data below for {{audience}}.
//!
//! {{file:sales.csv}}
//! ```
//!
//! Every `{{name}}` in the body is a variable, so a prompt needs no front
//! matter at all; the front matter only adds a name, a description and, per
//! variable, a description, `required` and a `default`. `\{{` writes a
//! literal `{{`. The same rules serve the editor's prompt tab, its Copy
//! prompt action and the MCP server, so a prompt renders the same
//! everywhere.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The file suffix that makes a Markdown file a prompt.
pub const SUFFIX: &str = ".prompt.md";
/// Total bytes that `{{file:…}}` includes may add to one rendered prompt.
pub const INCLUDE_LIMIT: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Argument {
    pub name: String,
    pub description: Option<String>,
    /// True unless the front matter says `required: false`; a variable
    /// with a default never needs a value.
    pub required: bool,
    pub default: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Prompt {
    /// From the front matter, else the file name without `.prompt.md`.
    pub name: String,
    pub title: Option<String>,
    pub description: Option<String>,
    /// The local AI context to send it with (`context: translate`), for
    /// Guinea Note's Alt+Shift+R; other apps ignore it.
    pub context: Option<String>,
    /// Declared arguments first (in their order), then any other variable
    /// of the body in the order it first appears.
    pub arguments: Vec<Argument>,
    /// The text after the front matter.
    pub body: String,
}

/// Whether `path` names a prompt file (`*.prompt.md`, any case).
pub fn is_prompt_path(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.len() > SUFFIX.len() && n.to_ascii_lowercase().ends_with(SUFFIX))
}

/// The prompt name a file gets when its front matter names none.
pub fn name_from_path(path: &Path) -> String {
    let file = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("prompt");
    let stem = if file.to_ascii_lowercase().ends_with(SUFFIX) {
        &file[..file.len() - SUFFIX.len()]
    } else {
        file.strip_suffix(".md").unwrap_or(file)
    };
    if stem.is_empty() {
        "prompt".into()
    } else {
        stem.into()
    }
}

fn unquote(value: &str) -> String {
    let value = value.trim();
    let bytes = value.as_bytes();
    if bytes.len() >= 2
        && (bytes[0] == b'"' && bytes[bytes.len() - 1] == b'"'
            || bytes[0] == b'\'' && bytes[bytes.len() - 1] == b'\'')
    {
        value[1..value.len() - 1].to_string()
    } else {
        value.to_string()
    }
}

fn key_value(line: &str) -> Option<(&str, &str)> {
    let colon = line.find(':')?;
    let key = line[..colon].trim();
    if key.is_empty() || key.contains(' ') {
        return None;
    }
    Some((key, line[colon + 1..].trim()))
}

/// Split `text` into (front matter lines, body). The front matter starts on
/// the first line with `---` and ends at the next `---` (or `...`) line.
fn split_front_matter(text: &str) -> (Vec<&str>, &str) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.split_inclusive('\n');
    let Some(first) = lines.next() else {
        return (Vec::new(), text);
    };
    if first.trim_end() != "---" {
        return (Vec::new(), text);
    }
    let mut offset = first.len();
    let mut front = Vec::new();
    for line in lines {
        offset += line.len();
        let trimmed = line.trim_end();
        if trimmed == "---" || trimmed == "..." {
            return (front, &text[offset..]);
        }
        front.push(trimmed);
    }
    // No closing line: not a front matter.
    (Vec::new(), text)
}

/// The edit that makes `text` name `context` in its front matter: the byte
/// range to replace and what with. Changes only the `context:` line, adding
/// it (and the front matter) when there is none; `None` when it already
/// says so.
pub fn set_context(text: &str, context: &str) -> Option<(std::ops::Range<usize>, String)> {
    let mark = usize::from(text.starts_with('\u{feff}')) * '\u{feff}'.len_utf8();
    let newline = if text.split('\n').next().is_some_and(|l| l.ends_with('\r')) {
        "\r\n"
    } else {
        "\n"
    };
    let (front, _) = split_front_matter(text);
    let closed = !front.is_empty() || parse_empty_front(&text[mark..]);
    if !closed {
        let block = format!("---{newline}context: {context}{newline}---{newline}");
        return Some((mark..mark, block));
    }
    let mut offset = mark;
    let mut lines = text[mark..].split_inclusive('\n');
    offset += lines.next().map_or(0, str::len);
    let top = offset;
    let mut found = None;
    for (line, _) in lines.zip(&front) {
        let shown = line.trim_end();
        // The last one counts, as in `parse`.
        if !line.starts_with([' ', '\t', '#'])
            && key_value(shown).is_some_and(|(key, _)| key == "context")
        {
            found = Some((offset..offset + shown.len(), shown));
        }
        offset += line.len();
    }
    match found {
        Some((_, line)) if key_value(line).is_some_and(|(_, v)| unquote(v) == context) => None,
        Some((range, _)) => Some((range, format!("context: {context}"))),
        None => Some((top..top, format!("context: {context}{newline}"))),
    }
}

/// Whether `text` starts with a front matter that holds nothing.
fn parse_empty_front(text: &str) -> bool {
    let mut lines = text.lines().map(str::trim_end);
    lines.next() == Some("---") && matches!(lines.next(), Some("---" | "..."))
}

/// Read a prompt. The front matter is a small YAML subset: top-level
/// `name`, `title`, `description`, `context` and an `arguments` list whose items have
/// `name`, `description`, `required` and `default`.
pub fn parse(text: &str, fallback_name: &str) -> Prompt {
    let (front, body) = split_front_matter(text);
    let mut prompt = Prompt {
        name: fallback_name.to_string(),
        body: body.to_string(),
        ..Prompt::default()
    };
    let mut declared: Vec<Argument> = Vec::new();
    let mut in_arguments = false;
    for line in front {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let indented = line.starts_with([' ', '\t']);
        if !indented {
            in_arguments = false;
            let Some((key, value)) = key_value(line) else {
                continue;
            };
            match key {
                "name" if !value.is_empty() => prompt.name = unquote(value),
                "title" if !value.is_empty() => prompt.title = Some(unquote(value)),
                "description" if !value.is_empty() => prompt.description = Some(unquote(value)),
                "context" if !value.is_empty() => prompt.context = Some(unquote(value)),
                "arguments" | "variables" => {
                    in_arguments = true;
                    // `arguments: [a, b]` on one line.
                    if let Some(list) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
                        for name in list.split(',').map(unquote).filter(|n| !n.is_empty()) {
                            declared.push(Argument {
                                name,
                                ..Argument::default()
                            });
                        }
                        in_arguments = false;
                    }
                }
                _ => {}
            }
            continue;
        }
        if !in_arguments {
            continue;
        }
        let item = line.trim_start();
        let (new_item, rest) = match item.strip_prefix("- ") {
            Some(rest) => (true, rest.trim_start()),
            None if item == "-" => (true, ""),
            None => (false, item),
        };
        if new_item {
            declared.push(Argument {
                required: true,
                ..Argument::default()
            });
            // `- topic` alone names the argument.
            if !rest.is_empty() && key_value(rest).is_none() {
                if let Some(last) = declared.last_mut() {
                    last.name = unquote(rest);
                }
                continue;
            }
        }
        let (Some(last), Some((key, value))) = (declared.last_mut(), key_value(rest)) else {
            continue;
        };
        let value = unquote(value);
        match key {
            "name" => last.name = value,
            "description" => last.description = Some(value).filter(|v| !v.is_empty()),
            "required" => last.required = !matches!(value.as_str(), "false" | "no" | "False"),
            "default" => last.default = Some(value),
            _ => {}
        }
    }
    declared.retain(|a| valid_name(&a.name));
    let mut seen: Vec<String> = Vec::new();
    for argument in declared {
        if !seen.contains(&argument.name) {
            seen.push(argument.name.clone());
            prompt.arguments.push(argument);
        }
    }
    for name in variables(&prompt.body) {
        if !seen.contains(&name) {
            seen.push(name.clone());
            prompt.arguments.push(Argument {
                name,
                required: true,
                ..Argument::default()
            });
        }
    }
    prompt.name = normalize_name(&prompt.name);
    prompt
}

/// A prompt name that works as an MCP prompt name, in a resource URI and as
/// a client slash command (`/mcp__guinea-note__NAME`): letters, digits, `_`,
/// `-` and `.`; any other run of characters (spaces, slashes …) becomes one
/// `-`; at most 64 characters; `prompt` when nothing is left. File names
/// such as `tóm tắt.prompt.md` gave names with spaces.
pub fn normalize_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        if c.is_alphanumeric() || matches!(c, '_' | '-' | '.') {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out: String = out.trim_matches('-').chars().take(64).collect();
    let out = out.trim_end_matches('-');
    if out.is_empty() {
        "prompt".into()
    } else {
        out.into()
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= 64
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// One piece of a prompt body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece<'a> {
    Text(&'a str),
    /// `\{{`: a literal `{{`.
    Braces,
    Variable(&'a str),
    Include(&'a str),
}

/// The pieces of `body`, with the byte range of each in `body`.
pub fn pieces(body: &str) -> Vec<(std::ops::Range<usize>, Piece<'_>)> {
    let mut out = Vec::new();
    let mut text_start = 0;
    let mut i = 0;
    let bytes = body.as_bytes();
    while i + 1 < bytes.len() {
        if bytes[i] == b'\\' && bytes[i + 1] == b'{' && bytes.get(i + 2) == Some(&b'{') {
            if text_start < i {
                out.push((text_start..i, Piece::Text(&body[text_start..i])));
            }
            out.push((i..i + 3, Piece::Braces));
            i += 3;
            text_start = i;
            continue;
        }
        if bytes[i] == b'{' && bytes[i + 1] == b'{' {
            let inner_start = i + 2;
            // A tag stays on one line and closes within 1 KiB.
            let mut end = body.len().min(inner_start + 1024);
            while !body.is_char_boundary(end) {
                end -= 1;
            }
            let window = &body[inner_start..end];
            let close = window.find("}}").filter(|&c| !window[..c].contains('\n'));
            if let Some(close) = close {
                let inner = window[..close].trim();
                let end = inner_start + close + 2;
                let piece = if let Some(path) = inner.strip_prefix("file:") {
                    let path = path.trim();
                    (!path.is_empty()).then_some(Piece::Include(path))
                } else {
                    valid_name(inner).then_some(Piece::Variable(inner))
                };
                if let Some(piece) = piece {
                    if text_start < i {
                        out.push((text_start..i, Piece::Text(&body[text_start..i])));
                    }
                    out.push((i..end, piece));
                    i = end;
                    text_start = i;
                    continue;
                }
            }
        }
        i += 1;
    }
    if text_start < body.len() {
        out.push((text_start..body.len(), Piece::Text(&body[text_start..])));
    }
    out
}

/// The variables of `body` in the order they first appear.
pub fn variables(body: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (_, piece) in pieces(body) {
        if let Piece::Variable(name) = piece
            && !out.iter().any(|n| n == name)
        {
            out.push(name.to_string());
        }
    }
    out
}

/// The included paths of `body`, in order, without duplicates.
pub fn includes(body: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (_, piece) in pieces(body) {
        if let Piece::Include(path) = piece
            && !out.iter().any(|p| p == path)
        {
            out.push(path.to_string());
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Rendered {
    pub text: String,
    /// Variables with no value and no default, left as `{{name}}`.
    pub missing: Vec<String>,
    /// Includes that could not be read, with the reason; each leaves a
    /// visible note in the text.
    pub failed_includes: Vec<(String, String)>,
}

/// Render `prompt`: each variable gets its value from `values`, else its
/// default; `include` reads a `{{file:…}}` path (relative paths are the
/// caller's business) and its result is inserted as is.
pub fn render(
    prompt: &Prompt,
    values: &BTreeMap<String, String>,
    mut include: impl FnMut(&str) -> Result<String, String>,
) -> Rendered {
    let mut out = Rendered::default();
    let mut included = 0usize;
    for (_, piece) in pieces(&prompt.body) {
        match piece {
            Piece::Text(text) => out.text.push_str(text),
            Piece::Braces => out.text.push_str("{{"),
            Piece::Variable(name) => {
                let default = prompt
                    .arguments
                    .iter()
                    .find(|a| a.name == name)
                    .and_then(|a| a.default.as_deref());
                match values
                    .get(name)
                    .map(String::as_str)
                    .filter(|v| !v.is_empty())
                    .or(default)
                {
                    Some(value) => out.text.push_str(value),
                    None => {
                        out.text.push_str("{{");
                        out.text.push_str(name);
                        out.text.push_str("}}");
                        if !out.missing.iter().any(|m| m == name) {
                            out.missing.push(name.to_string());
                        }
                    }
                }
            }
            Piece::Include(path) => {
                let result = if included >= INCLUDE_LIMIT {
                    Err("include limit reached".to_string())
                } else {
                    include(path).and_then(|text| {
                        if included + text.len() > INCLUDE_LIMIT {
                            Err(format!("larger than {} MiB in total", INCLUDE_LIMIT >> 20))
                        } else {
                            Ok(text)
                        }
                    })
                };
                match result {
                    Ok(text) => {
                        included += text.len();
                        out.text.push_str(&text);
                    }
                    Err(reason) => {
                        out.text.push_str(&format!("[{path}: {reason}]"));
                        out.failed_includes.push((path.to_string(), reason));
                    }
                }
            }
        }
    }
    out
}

/// Where a path lives, judged from its text alone (no filesystem access).
#[derive(Debug, PartialEq, Eq)]
// Only Windows paths name shares and devices.
#[cfg_attr(not(windows), allow(dead_code))]
enum Place {
    Local,
    /// A Windows network share: server and share, lowercased.
    Share(String, String),
    /// A Windows device or other verbatim path (`\\.\pipe\…`, `\\?\Volume{…}`).
    Device,
}

fn place(path: &Path) -> Place {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if let Some(Component::Prefix(prefix)) = path.components().next() {
            return match prefix.kind() {
                Prefix::Disk(_) | Prefix::VerbatimDisk(_) => Place::Local,
                Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => Place::Share(
                    server.to_string_lossy().to_lowercase(),
                    share.to_string_lossy().to_lowercase(),
                ),
                _ => Place::Device,
            };
        }
    }
    let _ = path;
    Place::Local
}

/// Whether `target` may be read, from its text alone: local paths, and a
/// network share only when one of `roots` is on that share.
fn allowed_place(target: &Path, roots: &[PathBuf]) -> bool {
    match place(target) {
        Place::Local => true,
        share @ Place::Share(..) => roots.iter().any(|root| place(root) == share),
        Place::Device => false,
    }
}

/// Refuses network and device paths before anything touches the filesystem:
/// on Windows even resolving `\\host\share\…` connects to the host over SMB
/// and sends the user's credentials, so a prompt from a cloned repository
/// (or an AI client calling `get_prompt`) could leak them. A share is
/// allowed only when one of `roots` is on that same share (the prompt was
/// opened from it). Symbolic links on the way to the file must not point to
/// a network or device path either.
fn check_local(path: &Path, roots: &[PathBuf]) -> Result<(), String> {
    let allowed = |target: &Path| allowed_place(target, roots);
    if !allowed(path) {
        return Err("network or device path, not read".into());
    }
    if cfg!(windows) {
        for ancestor in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
            let Ok(meta) = std::fs::symlink_metadata(ancestor) else {
                break;
            };
            if meta.file_type().is_symlink() {
                let target = std::fs::read_link(ancestor).map_err(|e| e.to_string())?;
                let target = ancestor
                    .parent()
                    .map_or(target.clone(), |p| p.join(&target));
                if !allowed(&target) {
                    return Err("link to a network or device path, not read".into());
                }
            }
        }
    }
    Ok(())
}

/// Read an included file for a prompt stored at `prompt_path`: relative
/// paths start at the prompt's folder, and the file must stay inside one of
/// `roots` (so a prompt cannot pull in arbitrary files). Network and device
/// paths are refused without being touched (see `check_local`). Text only,
/// up to [`INCLUDE_LIMIT`]; a UTF-8 BOM is dropped.
pub fn read_include(
    prompt_path: Option<&Path>,
    path: &str,
    roots: &[PathBuf],
) -> Result<String, String> {
    let raw = Path::new(path);
    let joined = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        let base = prompt_path
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(|| std::env::current_dir().ok())
            .ok_or("no folder to resolve the path")?;
        base.join(raw)
    };
    check_local(&joined, roots)?;
    let real = joined
        .canonicalize()
        .map_err(|_| "file not found".to_string())?;
    let inside = roots
        .iter()
        .filter_map(|root| root.canonicalize().ok())
        .any(|root| real.starts_with(&root));
    if !inside {
        return Err("outside the allowed folders".into());
    }
    if is_secret(&real) {
        return Err("sensitive file, not included".into());
    }
    let meta = std::fs::metadata(&real).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("not a file".into());
    }
    if meta.len() > INCLUDE_LIMIT as u64 {
        return Err(format!("larger than {} MiB", INCLUDE_LIMIT >> 20));
    }
    let bytes = std::fs::read(&real).map_err(|e| e.to_string())?;
    if bytes.contains(&0) {
        return Err("binary file".into());
    }
    let text = String::from_utf8(bytes).map_err(|_| "not UTF-8 text".to_string())?;
    Ok(text.strip_prefix('\u{feff}').unwrap_or(&text).to_string())
}

/// Files that commonly hold secrets; never included.
fn is_secret(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    name == ".env"
        || name.starts_with(".env.")
        || name.ends_with(".pem")
        || name.ends_with(".key")
        || name.ends_with(".pfx")
        || name.ends_with(".p12")
        || name.ends_with(".kdbx")
        || name.starts_with("id_rsa")
        || name.starts_with("id_ed25519")
        || name.starts_with("id_ecdsa")
        || name.starts_with("id_dsa")
        || name == ".npmrc"
        || name == ".pypirc"
        || name == "credentials"
        || name == ".git-credentials"
        || name == ".netrc"
        || name == "_netrc"
        || name == ".pgpass"
        || in_secret_folder(path)
}

/// Files in folders that hold logins: `~/.ssh`, `~/.aws`, `~/.kube`,
/// `~/.docker`, `~/.gnupg`.
fn in_secret_folder(path: &Path) -> bool {
    path.parent()
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
        .is_some_and(|folder| {
            matches!(
                folder.to_ascii_lowercase().as_str(),
                ".ssh" | ".aws" | ".kube" | ".docker" | ".gnupg"
            )
        })
}

/// A rough token count for planning prompt length. Real tokenizers differ
/// by model; this errs a little high for Vietnamese and other accented
/// text: plain ASCII words count about four characters per token, words
/// with other letters about two, CJK characters one each, and punctuation
/// one per mark.
pub fn estimate_tokens(text: &str) -> usize {
    let mut tokens = 0usize;
    let mut ascii_run = 0usize;
    let mut other_run = 0usize;
    let flush = |ascii: &mut usize, other: &mut usize, tokens: &mut usize| {
        if *other > 0 {
            *tokens += (*ascii + *other).div_ceil(2);
        } else if *ascii > 0 {
            *tokens += (*ascii).div_ceil(4);
        }
        *ascii = 0;
        *other = 0;
    };
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            ascii_run += 1;
        } else if is_cjk(c) {
            flush(&mut ascii_run, &mut other_run, &mut tokens);
            tokens += 1;
        } else if c.is_alphanumeric() || is_mark(c) {
            other_run += 1;
        } else {
            flush(&mut ascii_run, &mut other_run, &mut tokens);
            if !c.is_whitespace() {
                tokens += 1;
            }
        }
    }
    flush(&mut ascii_run, &mut other_run, &mut tokens);
    tokens
}

fn is_mark(c: char) -> bool {
    matches!(c, '\u{0300}'..='\u{036f}')
}

fn is_cjk(c: char) -> bool {
    matches!(c,
        '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}'
        | '\u{ac00}'..='\u{d7af}' | '\u{f900}'..='\u{faff}')
}

/// The prompt library: `prompts/` beside Guinea Note's preferences
/// (`GUINEANOTE_PROMPTS` overrides it).
pub fn library_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("GUINEANOTE_PROMPTS") {
        return Some(dir.into());
    }
    let preferences = if let Some(path) = std::env::var_os("GUINEANOTE_PREFERENCES") {
        PathBuf::from(path)
    } else if cfg!(windows) {
        PathBuf::from(std::env::var_os("APPDATA")?).join("GuineaNote/preferences.toml")
    } else if let Some(path) = std::env::var_os("XDG_CONFIG_HOME") {
        PathBuf::from(path).join("guineanote/preferences.toml")
    } else {
        PathBuf::from(std::env::var_os("HOME")?).join(".config/guineanote/preferences.toml")
    };
    Some(preferences.with_file_name("prompts"))
}

/// A prompt file found on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub path: PathBuf,
    pub prompt: Prompt,
}

/// Folders a prompt search skips.
fn skipped(name: &str) -> bool {
    name.starts_with('.') && name != ".prompts"
        || matches!(
            name,
            "node_modules" | "target" | "dist" | "build" | "vendor" | "__pycache__"
        )
}

/// Prompt files under `roots` (four levels deep at most, 1,000 files at
/// most, hidden and build folders skipped), sorted by name. Names are made
/// unique by adding `-2`, `-3` … in path order.
pub fn discover(roots: &[PathBuf]) -> Vec<Found> {
    const DEPTH: usize = 4;
    const LIMIT: usize = 1000;
    let mut paths: Vec<PathBuf> = Vec::new();
    for root in roots {
        let mut stack = vec![(root.clone(), 0usize)];
        while let Some((dir, depth)) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            let mut entries: Vec<_> = entries.flatten().collect();
            entries.sort_by_key(|e| e.file_name());
            for entry in entries {
                let path = entry.path();
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_dir() {
                    let name = entry.file_name();
                    if depth + 1 < DEPTH && !skipped(&name.to_string_lossy()) {
                        stack.push((path, depth + 1));
                    }
                } else if kind.is_file() && is_prompt_path(&path) && !paths.contains(&path) {
                    paths.push(path);
                }
                if paths.len() >= LIMIT {
                    break;
                }
            }
        }
    }
    paths.sort();
    let mut out: Vec<Found> = Vec::new();
    for path in paths {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let mut prompt = parse(&text, &name_from_path(&path));
        let base = prompt.name.clone();
        let mut n = 2;
        while out.iter().any(|f| f.prompt.name == prompt.name) {
            prompt.name = format!("{base}-{n}");
            n += 1;
        }
        out.push(Found { path, prompt });
    }
    out.sort_by(|a, b| a.prompt.name.cmp(&b.prompt.name));
    out
}

/// A new prompt for the editor's New prompt command.
pub fn template(vietnamese: bool) -> &'static str {
    if vietnamese {
        "---\nname: prompt-moi\ndescription: Mô tả ngắn prompt này dùng để làm gì\n---\n\
# Vai trò\nBạn là {{vai_tro}}.\n\n\
# Bối cảnh\n\n\n\
# Nhiệm vụ\n{{nhiem_vu}}\n\n\
# Định dạng kết quả\n- \n\n\
# Ví dụ\n\n"
    } else {
        "---\nname: new-prompt\ndescription: What this prompt is for, in one line\n---\n\
# Role\nYou are {{role}}.\n\n\
# Context\n\n\n\
# Task\n{{task}}\n\n\
# Output format\n- \n\n\
# Examples\n\n"
    }
}

/// A built-in starting point for a new prompt.
#[derive(Debug, Clone, Copy)]
pub struct Template {
    pub title: &'static str,
    pub description: &'static str,
    pub body: &'static str,
}

/// The built-in templates, in the user's language. The first is the
/// structured one [`template`] returns.
pub fn templates(vietnamese: bool) -> [Template; 4] {
    if vietnamese {
        [
            Template {
                title: "Có cấu trúc",
                description: "Vai trò, bối cảnh, nhiệm vụ, định dạng, ví dụ",
                body: template(true),
            },
            Template {
                title: "Review code",
                description: "Tìm lỗi, rủi ro và đề xuất sửa cho một đoạn code",
                body: "---\nname: review-code\ndescription: Review một đoạn code\n---\n\
# Nhiệm vụ\nReview đoạn code {{ngon_ngu}} dưới đây. Chỉ ra lỗi, rủi ro bảo mật \
và chỗ khó đọc; với mỗi điểm, nêu dòng, lý do và cách sửa.\n\n\
# Code\n```\n\n```\n\n\
# Định dạng kết quả\n- Mức độ (cao/trung bình/thấp) · dòng · vấn đề · cách sửa\n",
            },
            Template {
                title: "Tóm tắt",
                description: "Tóm tắt một tài liệu cho một người đọc cụ thể",
                body: "---\nname: tom-tat\ndescription: Tóm tắt tài liệu\ncontext: summarize\narguments:\n  - name: do_dai\n    default: 5 gạch đầu dòng\n---\n\
# Nhiệm vụ\nTóm tắt tài liệu dưới đây cho {{nguoi_doc}}, dài {{do_dai}}. \
Giữ số liệu và kết luận chính; không thêm thông tin ngoài tài liệu.\n\n\
# Tài liệu\n\n",
            },
            Template {
                title: "Viết lại hoặc dịch",
                description: "Viết lại văn bản theo giọng văn, hoặc dịch sang ngôn ngữ khác",
                body: "---\nname: viet-lai\ndescription: Viết lại hoặc dịch văn bản\narguments:\n  - name: giong_van\n    default: rõ ràng, thân thiện\n---\n\
# Nhiệm vụ\nViết lại văn bản dưới đây bằng {{ngon_ngu}}, giọng văn {{giong_van}}. \
Giữ nguyên ý, tên riêng và định dạng Markdown.\n\n\
# Văn bản\n\n",
            },
        ]
    } else {
        [
            Template {
                title: "Structured",
                description: "Role, context, task, output format, examples",
                body: template(false),
            },
            Template {
                title: "Code review",
                description: "Find bugs, risks and fixes in a piece of code",
                body: "---\nname: code-review\ndescription: Review a piece of code\n---\n\
# Task\nReview the {{language}} code below. Point out bugs, security risks and \
hard-to-read parts; for each, give the line, the reason and a fix.\n\n\
# Code\n```\n\n```\n\n\
# Output format\n- Severity (high/medium/low) · line · issue · fix\n",
            },
            Template {
                title: "Summary",
                description: "Summarize a document for a given reader",
                body: "---\nname: summary\ndescription: Summarize a document\ncontext: summarize\narguments:\n  - name: length\n    default: 5 bullet points\n---\n\
# Task\nSummarize the document below for {{reader}} in {{length}}. Keep the key \
figures and conclusions; add nothing that is not in the document.\n\n\
# Document\n\n",
            },
            Template {
                title: "Rewrite or translate",
                description: "Rewrite text in a tone, or translate it",
                body: "---\nname: rewrite\ndescription: Rewrite or translate text\narguments:\n  - name: tone\n    default: clear and friendly\n---\n\
# Task\nRewrite the text below in {{language}}, in a {{tone}} tone. Keep the \
meaning, names and Markdown formatting.\n\n\
# Text\n\n",
            },
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_context_is_written_into_the_front_matter_and_nothing_else_changes() {
        let set = |text: &str, context: &str| {
            let Some((range, with)) = set_context(text, context) else {
                return text.to_string();
            };
            let mut text = text.to_string();
            text.replace_range(range, &with);
            assert_eq!(
                parse(&text, "x").context.as_deref(),
                Some(context),
                "{text}"
            );
            assert!(set_context(&text, context).is_none(), "once is enough");
            text
        };
        assert_eq!(set("", "data"), "---\ncontext: data\n---\n");
        assert_eq!(
            set("Xin chào\n", "data"),
            "---\ncontext: data\n---\nXin chào\n"
        );
        assert_eq!(
            set("Hi\r\n", "data"),
            "---\r\ncontext: data\r\n---\r\nHi\r\n"
        );
        assert_eq!(
            set("---\nname: a\ncontext: dich  \n---\nHi", "data"),
            "---\nname: a\ncontext: data  \n---\nHi"
        );
        assert_eq!(
            set(
                "---\nname: a\narguments:\n  - name: context\n---\nHi",
                "data"
            ),
            "---\ncontext: data\nname: a\narguments:\n  - name: context\n---\nHi"
        );
        assert_eq!(set("---\n---\nHi", "data"), "---\ncontext: data\n---\nHi");
        // Never closed: that is the prompt's own text.
        assert_eq!(
            set("---\ncontext: x\nHi", "data"),
            "---\ncontext: data\n---\n---\ncontext: x\nHi"
        );
        assert_eq!(
            set("\u{feff}Hi", "data"),
            "\u{feff}---\ncontext: data\n---\nHi"
        );
    }

    #[test]
    fn built_in_templates_parse_with_their_variables() {
        for vi in [true, false] {
            for t in templates(vi) {
                let p = parse(t.body, "x");
                assert!(!p.arguments.is_empty(), "{}", t.title);
                assert!(t.body.ends_with('\n'), "{}", t.title);
            }
        }
        let summary = parse(templates(false)[2].body, "x");
        let names: Vec<_> = summary.arguments.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["length", "reader"]);
    }

    #[test]
    fn front_matter_and_variables() {
        let text = "---\nname: \"sum\"\ndescription: Tóm tắt dữ liệu\ncontext: translate\narguments:\n  - name: audience\n    description: Who reads it\n    default: my manager\n  - name: tone\n    required: true\n---\nWrite for {{audience}} in a {{ tone }} tone about {{topic}}. {{audience}} again.\n";
        let p = parse(text, "fallback");
        assert_eq!(p.name, "sum");
        assert_eq!(p.description.as_deref(), Some("Tóm tắt dữ liệu"));
        assert_eq!(p.context.as_deref(), Some("translate"));
        let names: Vec<_> = p.arguments.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["audience", "tone", "topic"]);
        assert_eq!(p.arguments[0].default.as_deref(), Some("my manager"));
        // Every variable is required unless it has a default or says
        // `required: false`.
        assert!(p.arguments.iter().all(|a| a.required));
        assert!(p.body.starts_with("Write for"));
    }

    #[test]
    fn no_front_matter_and_short_lists() {
        let p = parse("Hi {{tên_khách}}\n---\nnot front matter\n", "greet");
        assert_eq!(p.name, "greet");
        assert_eq!(p.arguments[0].name, "tên_khách");
        let p = parse("---\narguments: [a, \"b\"]\n---\n{{c}}", "x");
        let names: Vec<_> = p.arguments.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["a", "b", "c"]);
        let p = parse("---\narguments:\n  - topic\n---\n", "x");
        assert_eq!(p.arguments[0].name, "topic");
        // An unclosed front matter is body text.
        let p = parse("---\nname: x\n", "y");
        assert_eq!(p.name, "y");
        assert_eq!(p.body, "---\nname: x\n");
    }

    #[test]
    fn render_fills_values_defaults_escapes_and_includes() {
        let p = parse(
            "---\narguments:\n  - name: who\n    default: team\n---\nHi {{who}}, {{what}}. \\{{literal}} {{ not a var }} {{file:a.txt}}{{file:missing}}",
            "x",
        );
        let mut values = BTreeMap::new();
        let r = render(&p, &values, |path| {
            if path == "a.txt" {
                Ok("DATA".into())
            } else {
                Err("file not found".into())
            }
        });
        assert_eq!(
            r.text,
            "Hi team, {{what}}. {{literal}} {{ not a var }} DATA[missing: file not found]"
        );
        assert_eq!(r.missing, ["what"]);
        assert_eq!(r.failed_includes.len(), 1);
        values.insert("what".into(), "xin chào".into());
        values.insert("who".into(), "Min".into());
        let r = render(&p, &values, |_| Ok(String::new()));
        assert!(r.text.starts_with("Hi Min, xin chào."), "{}", r.text);
        assert!(r.missing.is_empty());
    }

    #[test]
    fn long_accented_text_after_braces_is_safe() {
        let body = format!("{{{{{}", "dữ liệu ".repeat(400));
        assert!(variables(&body).is_empty());
        let body = format!("{{{{x}}}} {}", "ữ".repeat(2000));
        assert_eq!(variables(&body), ["x"]);
    }

    #[test]
    fn tags_do_not_span_lines() {
        assert!(variables("{{a\n}}").is_empty());
        assert_eq!(includes("{{file: data/x.csv }}"), ["data/x.csv"]);
    }

    #[test]
    fn token_estimate_is_plausible() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("hello world"), 4);
        // Accented words count more per character than ASCII ones.
        assert!(
            estimate_tokens("Tóm tắt dữ liệu bán hàng")
                > estimate_tokens("Tom tat du lieu ban hang")
        );
        assert_eq!(estimate_tokens("日本語"), 3);
        let long = "word ".repeat(1000);
        assert_eq!(estimate_tokens(&long), 1000);
    }

    #[test]
    fn prompt_paths_and_names() {
        assert!(is_prompt_path(Path::new("a/Report.PROMPT.md")));
        assert!(!is_prompt_path(Path::new(".prompt.md")));
        assert!(!is_prompt_path(Path::new("notes.md")));
        assert_eq!(
            name_from_path(Path::new("x/review-data.prompt.md")),
            "review-data"
        );
    }

    #[cfg(windows)]
    #[test]
    fn network_and_device_includes_are_refused_without_connecting() {
        // TEST-NET-1 hosts: resolving them would try SMB for ~20 s.
        let dir = std::env::temp_dir().join(format!("gn-prompt-net-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let prompt = dir.join("p.prompt.md");
        let roots = vec![dir.clone()];
        let started = std::time::Instant::now();
        for path in [
            r"\\192.0.2.31\share\a.txt",
            "//192.0.2.32/share/b.txt",
            r"\\?\UNC\192.0.2.33\share\c.txt",
            r"\\.\pipe\guinea",
            r"\\?\Volume{00000000-0000-0000-0000-000000000000}\d.txt",
        ] {
            let error = read_include(Some(&prompt), path, &roots).unwrap_err();
            assert!(error.contains("network or device"), "{path}: {error}");
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        // A prompt opened from a share may include files beside it.
        let share = vec![PathBuf::from(r"\\192.0.2.34\Team\prompts")];
        assert!(allowed_place(
            Path::new(r"\\192.0.2.34\team\data.csv"),
            &share
        ));
        assert!(!allowed_place(
            Path::new(r"\\192.0.2.34\other\data.csv"),
            &share
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn local_paths_are_local() {
        assert_eq!(place(Path::new("notes/data.csv")), Place::Local);
        assert_eq!(
            check_local(&std::env::temp_dir().join("x.csv"), &[]),
            Ok(())
        );
    }

    #[test]
    fn names_from_files_and_front_matter_are_usable_everywhere() {
        assert_eq!(normalize_name("tóm tắt"), "tóm-tắt");
        assert_eq!(normalize_name("  a / b  c "), "a-b-c");
        assert_eq!(normalize_name("review_v2.1"), "review_v2.1");
        assert_eq!(normalize_name(" / "), "prompt");
        assert_eq!(normalize_name(&"x".repeat(80)).chars().count(), 64);
        let p = parse("---\nname: Tóm tắt doanh thu\n---\nx", "f");
        assert_eq!(p.name, "Tóm-tắt-doanh-thu");
        let p = parse("x", &name_from_path(Path::new("tóm tắt.prompt.md")));
        assert_eq!(p.name, "tóm-tắt");
    }

    #[test]
    fn login_files_and_folders_are_secret() {
        for path in [
            ".git-credentials",
            "home/.kube/config",
            "home/.ssh/config",
            "home/.aws/config",
            "home/.docker/config.json",
            "cert.PFX",
            "id_ecdsa.pub",
            "_netrc",
            ".pgpass",
        ] {
            assert!(is_secret(Path::new(path)), "{path}");
        }
        for path in ["notes/config", "data.csv", "docs/ssh.md"] {
            assert!(!is_secret(Path::new(path)), "{path}");
        }
    }

    #[test]
    fn includes_stay_inside_roots_and_skip_secrets() {
        let dir = std::env::temp_dir().join(format!("guinea-prompt-{}", std::process::id()));
        let inner = dir.join("inner");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::write(inner.join("data.csv"), "\u{feff}a,b\n1,2\n").unwrap();
        std::fs::write(inner.join(".env"), "KEY=1").unwrap();
        std::fs::write(dir.join("outside.txt"), "no").unwrap();
        let prompt = inner.join("p.prompt.md");
        let roots = vec![inner.clone()];
        assert_eq!(
            read_include(Some(&prompt), "data.csv", &roots).unwrap(),
            "a,b\n1,2\n"
        );
        assert!(
            read_include(Some(&prompt), "../outside.txt", &roots)
                .unwrap_err()
                .contains("outside")
        );
        assert!(
            read_include(Some(&prompt), ".env", &roots)
                .unwrap_err()
                .contains("sensitive")
        );
        assert!(read_include(Some(&prompt), "nope.txt", &roots).is_err());
        std::fs::write(&prompt, "---\nname: dup\n---\n{{x}}").unwrap();
        std::fs::create_dir_all(inner.join("node_modules")).unwrap();
        std::fs::write(inner.join("node_modules/skip.prompt.md"), "x").unwrap();
        std::fs::write(inner.join("b.prompt.md"), "---\nname: dup\n---\n").unwrap();
        let found = discover(&roots);
        let names: Vec<_> = found.iter().map(|f| f.prompt.name.as_str()).collect();
        assert_eq!(names, ["dup", "dup-2"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
