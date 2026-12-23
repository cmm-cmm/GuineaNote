//! AI prompt tabs: any `*.prompt.md` file. The tab shows a prompt bar
//! (variables, a token estimate and a Copy prompt button); F2 `new-prompt`
//! starts one from a template in the prompt library, Alt+Shift+V fills its
//! `{{variables}}`, Alt+Shift+I inserts another tab's text, and
//! Alt+Shift+C copies the finished prompt for pasting into any AI chat.
//! `guinea --mcp` serves the same files to AI clients.
use super::*;
use std::collections::BTreeMap;
use std::path::Path;

/// The variables dialog (Alt+Shift+V, or Copy prompt with values missing).
#[derive(Debug, Clone)]
pub struct PromptVars {
    pub tab: u64,
    pub rows: Vec<VarRow>,
    pub selected: usize,
    /// Copy the prompt when the dialog is confirmed.
    pub copy: bool,
    /// Send the prompt to the local AI server when confirmed.
    pub send_ai: bool,
    /// The context chosen for that send (F2 `ai-run-with`).
    pub send_context: Option<String>,
}

#[derive(Debug, Clone)]
pub struct VarRow {
    pub name: String,
    pub hint: Option<String>,
    pub required: bool,
    pub value: String,
}

/// Insert another tab's text into the prompt (Alt+Shift+I).
#[derive(Debug, Clone)]
pub struct PromptInsert {
    pub target: u64,
    /// (tab id, title, characters to insert, selection only)
    pub rows: Vec<(u64, String, usize, bool)>,
    pub selected: usize,
}

/// Choose how a prompt starts: blank, a built-in template or one of yours
/// (`templates/*.prompt.md` in the prompt library).
#[derive(Debug, Clone)]
pub struct PromptTemplates {
    /// None: a new prompt tab; Some(tab): insert at that tab's caret.
    pub into: Option<u64>,
    pub rows: Vec<TemplateRow>,
    pub selected: usize,
    /// Where your own templates live.
    pub folder: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct TemplateRow {
    pub title: String,
    pub description: String,
    pub body: String,
}

/// Your templates: up to 40 `*.prompt.md` files of at most 256 KiB, by name.
fn user_templates(folder: &Path) -> Vec<TemplateRow> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| guinea_prompt::is_prompt_path(p))
        .collect();
    paths.sort();
    paths
        .into_iter()
        .filter(|p| std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() <= 256 * 1024))
        .filter_map(|p| {
            let body = std::fs::read_to_string(&p).ok()?;
            let prompt = guinea_prompt::parse(&body, &guinea_prompt::name_from_path(&p));
            Some(TemplateRow {
                title: prompt.name,
                description: prompt.description.unwrap_or_default(),
                body,
            })
        })
        .take(40)
        .collect()
}

/// Send the rows the data grid shows (filtered and sorted) to a prompt
/// (`p` in the grid).
#[derive(Debug, Clone)]
pub struct SendRows {
    pub source: u64,
    pub format: crate::review::grid::Export,
    /// (prompt tab id, or None for a new prompt / copy only, label)
    pub targets: Vec<(SendTarget, String)>,
    pub selected: usize,
    pub rows: usize,
    pub cols: usize,
    /// The rows go in capped at [`SEND_ROWS`].
    pub capped: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendTarget {
    Tab(u64),
    NewPrompt,
    Clipboard,
}

/// Rows sent to a prompt at most; a prompt of more rows rarely helps an AI.
pub const SEND_ROWS: usize = 5_000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PromptStats {
    pub variables: usize,
    pub missing: usize,
    pub includes: usize,
    pub tokens: usize,
    pub chars: usize,
}

/// Prompts larger than this get no live token count (it is still shown
/// when copying).
const STATS_LIMIT: usize = 4 * 1024 * 1024;

/// Prompts up to this size are counted on the input thread (well under a
/// millisecond); longer ones on a worker.
const SYNC_STATS_LIMIT: usize = 64 * 1024;

/// The counts the bar above a prompt tab shows.
fn prompt_stats_of(
    text: &str,
    name: &str,
    values: &std::collections::BTreeMap<String, String>,
) -> PromptStats {
    let prompt = guinea_prompt::parse(text, name);
    let missing = prompt
        .arguments
        .iter()
        .filter(|a| a.required && a.default.is_none())
        .filter(|a| values.get(&a.name).is_none_or(|v| v.is_empty()))
        .count();
    PromptStats {
        variables: prompt.arguments.len(),
        missing,
        includes: guinea_prompt::includes(&prompt.body).len(),
        tokens: if prompt.body.len() <= STATS_LIMIT {
            guinea_prompt::estimate_tokens(&prompt.body)
        } else {
            0
        },
        chars: prompt.body.chars().count(),
    }
}

/// The longest run of backticks in `text`.
fn longest_backticks(text: &str) -> usize {
    let (mut longest, mut run) = (0, 0);
    for byte in text.bytes() {
        run = if byte == b'`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    longest
}

/// Why an include was left out, in the user's language.
fn include_reason(reason: &str, vi: bool) -> String {
    if !vi {
        return reason.to_string();
    }
    match reason {
        "file not found" => "không tìm thấy",
        "outside the allowed folders" => "ngoài thư mục được phép",
        "sensitive file, not included" => "file bí mật",
        "network or device path, not read" => "đường dẫn mạng hoặc thiết bị",
        "link to a network or device path, not read" => "liên kết tới đường dẫn mạng",
        "not a file" => "không phải file",
        "binary file" => "file nhị phân",
        "not UTF-8 text" => "không phải văn bản UTF-8",
        "include limit reached" => "vượt giới hạn 4 MiB",
        "larger than 4 MiB" => "lớn hơn 4 MiB",
        other => other,
    }
    .to_string()
}

pub fn group(n: usize, vi: bool) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(if vi { '.' } else { ',' });
        }
        out.push(c);
    }
    out
}

/// "1 row", "2,500 rows": an English count with its noun.
pub fn plural(n: usize, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{} {one}s", group(n, false))
    }
}

/// The file that makes a document a prompt: its own, or the one a recovered
/// draft was made from (which it is never saved to without asking).
fn prompt_file(document: &Document) -> Option<&Path> {
    document
        .path
        .as_deref()
        .or(document.recovery_source.as_deref())
}

impl App {
    pub(crate) fn is_prompt_tab(&self, index: usize) -> bool {
        self.tabs.get(index).is_some_and(|tab| {
            tab.review_source.is_none()
                && prompt_file(&tab.document).is_some_and(guinea_prompt::is_prompt_path)
        })
    }

    pub(super) fn prompt_of(&self, index: usize) -> guinea_prompt::Prompt {
        let document = &self.tabs[index].document;
        let name = prompt_file(document)
            .map(guinea_prompt::name_from_path)
            .unwrap_or_else(|| "prompt".into());
        guinea_prompt::parse(&document.text(), &name)
    }

    pub(super) fn missing_values(&self, index: usize, prompt: &guinea_prompt::Prompt) -> usize {
        let values = self.prompt_values.get(&self.tabs[index].id);
        prompt
            .arguments
            .iter()
            .filter(|a| a.required && a.default.is_none())
            .filter(|a| {
                values
                    .and_then(|v| v.get(&a.name))
                    .is_none_or(|v| v.is_empty())
            })
            .count()
    }

    /// Variables, missing values and a token estimate of the active prompt
    /// tab, cached by revision. A long prompt is counted on a worker so a
    /// keystroke never waits for a scan of the whole prompt; its last counts
    /// stay on screen meanwhile.
    pub(crate) fn prompt_stats(&mut self) -> Option<PromptStats> {
        let index = self.active;
        if !self.is_prompt_tab(index) {
            return None;
        }
        let tab = &self.tabs[index];
        let key = (tab.id, tab.document.revision(), self.prompt_values_revision);
        let previous = self
            .prompt_stats_cache
            .filter(|(cached, _)| cached.0 == tab.id)
            .map(|(_, stats)| stats);
        if let Some((cached, stats)) = self.prompt_stats_cache
            && cached == key
        {
            return Some(stats);
        }
        let name = prompt_file(&tab.document)
            .map(guinea_prompt::name_from_path)
            .unwrap_or_else(|| "prompt".into());
        let values = self.prompt_values.get(&tab.id).cloned().unwrap_or_default();
        if tab.document.buffer().len_bytes() <= SYNC_STATS_LIMIT {
            let stats = prompt_stats_of(&tab.document.text(), &name, &values);
            self.prompt_stats_cache = Some((key, stats));
            return Some(stats);
        }
        // One count at a time: a burst of typing is counted once it lands.
        if self.prompt_stats_job.is_none() {
            let snapshot = tab.document.snapshot_buffer();
            let (send, receive) = std::sync::mpsc::channel();
            std::thread::Builder::new()
                .name("guineanote-prompt-stats".into())
                .spawn(move || {
                    let _ = send.send(prompt_stats_of(&snapshot.text(), &name, &values));
                })
                .ok();
            self.prompt_stats_job = Some((key, receive));
        }
        previous
    }

    /// Takes a finished background count; the next frame shows it.
    pub(crate) fn poll_prompt_stats(&mut self) {
        let Some((key, receive)) = &self.prompt_stats_job else {
            return;
        };
        match receive.try_recv() {
            Ok(stats) => {
                self.prompt_stats_cache = Some((*key, stats));
                self.prompt_stats_job = None;
                self.redraw = true;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => self.prompt_stats_job = None,
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }

    /// The prompt library: `GUINEANOTE_PROMPTS`, else `prompts` beside the
    /// preferences (the folder `guinea --mcp` reads).
    pub(crate) fn prompt_library(&self) -> Option<PathBuf> {
        std::env::var_os("GUINEANOTE_PROMPTS")
            .filter(|dir| !dir.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                self.preferences
                    .path
                    .as_deref()
                    .and_then(Path::parent)
                    .map(|p| p.join("prompts"))
            })
    }

    /// Alt+Shift+P (F2 `new-prompt`): choose how a new prompt starts, blank
    /// (the default) or from a template.
    pub(super) fn new_prompt(&mut self) {
        self.open_prompt_templates(None);
    }

    /// Alt+Shift+T in a prompt tab: put a template in at the caret.
    pub(super) fn insert_prompt_template(&mut self) {
        let id = self.tabs[self.active].id;
        self.open_prompt_templates(Some(id));
    }

    fn open_prompt_templates(&mut self, into: Option<u64>) {
        let vi = self.config.language == Locale::Vi;
        let mut rows = Vec::new();
        if into.is_none() {
            rows.push(TemplateRow {
                title: if vi { "Trống" } else { "Blank" }.into(),
                description: if vi {
                    "Một trang trắng: tự viết prompt của bạn"
                } else {
                    "An empty page: write your own prompt"
                }
                .into(),
                body: String::new(),
            });
        }
        rows.extend(guinea_prompt::templates(vi).iter().map(|t| TemplateRow {
            title: t.title.into(),
            description: t.description.into(),
            body: t.body.into(),
        }));
        let folder = self.prompt_library().map(|l| l.join("templates"));
        if let Some(folder) = &folder {
            rows.extend(user_templates(folder));
        }
        self.modal = Some(Modal::PromptTemplates(Box::new(PromptTemplates {
            into,
            rows,
            selected: 0,
            folder,
        })));
        self.redraw = true;
    }

    pub(super) fn prompt_templates_key(&mut self, mut list: Box<PromptTemplates>, key: KeyEvent) {
        let count = list.rows.len().max(1);
        match key.code {
            KeyCode::Esc => return,
            KeyCode::Up | KeyCode::BackTab => list.selected = (list.selected + count - 1) % count,
            KeyCode::Down | KeyCode::Tab => list.selected = (list.selected + 1) % count,
            KeyCode::Home => list.selected = 0,
            KeyCode::End => list.selected = count - 1,
            KeyCode::Char(c @ '1'..='9') if (c as usize - '1' as usize) < list.rows.len() => {
                list.selected = c as usize - '1' as usize;
                self.use_prompt_template(&list);
                return;
            }
            KeyCode::Enter => {
                self.use_prompt_template(&list);
                return;
            }
            _ => {}
        }
        self.modal = Some(Modal::PromptTemplates(list));
        self.redraw = true;
    }

    fn use_prompt_template(&mut self, list: &PromptTemplates) {
        let Some(row) = list.rows.get(list.selected) else {
            return;
        };
        let body = row.body.clone();
        match list.into {
            None => self.create_prompt(&body),
            Some(id) => {
                let Some(index) = self.tabs.iter().position(|t| t.id == id) else {
                    return;
                };
                self.active = index;
                // Front matter belongs at the top: into a prompt that already
                // has text, only the template's sections go in.
                let text = if self.document().buffer().len_chars() == 0 {
                    body
                } else {
                    let name = guinea_prompt::parse(&body, "prompt");
                    name.body.clone()
                };
                self.insert_text(&text);
                self.tabs[self.active].follow_cursor = true;
                self.redraw = true;
            }
        }
    }

    /// A new, unsaved prompt tab in the prompt library holding `body`
    /// (empty for a blank prompt).
    pub(super) fn create_prompt(&mut self, body: &str) {
        let vi = self.config.language == Locale::Vi;
        let Some(folder) = self.prompt_library() else {
            self.message = self
                .config
                .language
                .tr("No settings folder; set APPDATA, XDG_CONFIG_HOME or HOME")
                .into_owned();
            return;
        };
        if let Err(error) = std::fs::create_dir_all(&folder) {
            self.fail(format!("{}: {error}", folder.display()));
            return;
        }
        let open: Vec<PathBuf> = self
            .tabs
            .iter()
            .filter_map(|t| prompt_file(&t.document).map(crate::session::key))
            .collect();
        let path = (1..10_000)
            .map(|n| folder.join(format!("prompt-{n}{}", guinea_prompt::SUFFIX)))
            .find(|p| !p.exists() && !open.contains(&crate::session::key(p)))
            .unwrap_or_else(|| folder.join(format!("prompt{}", guinea_prompt::SUFFIX)));
        let mut document = Document::default();
        document.path = Some(path);
        if !body.is_empty() && document.insert(body).is_err() {
            return;
        }
        // The caret starts on the first section's text.
        let start = body
            .find("\n# ")
            .and_then(|heading| {
                body[heading + 1..]
                    .find('\n')
                    .map(|end| heading + 1 + end + 1)
            })
            .map_or(0, |byte| body[..byte].chars().count());
        let _ = document.select(start, start);
        let mut tab = Tab::new(document);
        tab.follow_cursor = true;
        // The empty welcome tab gives way to the prompt.
        if self.welcome() {
            self.tabs[self.active] = tab;
        } else {
            self.tabs.push(tab);
            self.active = self.tabs.len() - 1;
        }
        self.message = match (body.is_empty(), vi) {
            (true, true) => {
                "Prompt trống. Alt+Shift+T chèn mẫu · {{tên}} tạo biến · Ctrl+S lưu".into()
            }
            (true, false) => {
                "Blank prompt. Alt+Shift+T inserts a template · {{name}} makes a variable".into()
            }
            (false, true) => "Prompt mới từ mẫu. Ctrl+S lưu · Alt+Shift+C chép prompt".into(),
            (false, false) => {
                "New prompt from a template. Ctrl+S saves · Alt+Shift+C copies the prompt".into()
            }
        };
        self.redraw = true;
    }

    /// The finished prompt text of tab `index`: variables filled in and
    /// included files read, under the same rules for Copy and for sending
    /// to a local AI server.
    pub(super) fn finished_prompt(
        &self,
        index: usize,
        prompt: &guinea_prompt::Prompt,
    ) -> guinea_prompt::Rendered {
        let tab = &self.tabs[index];
        let values = self.prompt_values.get(&tab.id).cloned().unwrap_or_default();
        let path = prompt_file(&tab.document).map(Path::to_path_buf);
        let mut roots: Vec<PathBuf> = Vec::new();
        if let Some(folder) = path.as_deref().and_then(Path::parent) {
            roots.push(folder.to_path_buf());
        }
        roots.extend(self.prompt_library());
        // The working folder only for a prompt that is not saved yet: for a
        // saved one it could be the home folder, and a prompt from a cloned
        // repository could then pull in `~/.kube/config` and the like.
        if path.is_none()
            && let Ok(cwd) = std::env::current_dir()
        {
            roots.push(cwd);
        }
        guinea_prompt::render(prompt, &values, |include| {
            guinea_prompt::read_include(path.as_deref(), include, &roots)
        })
    }

    /// Alt+Shift+C: copy the finished prompt (variables filled in, included
    /// files read) for pasting into an AI chat. Missing values open the
    /// variables dialog first.
    pub(super) fn copy_prompt(&mut self) {
        let index = self.active;
        let vi = self.config.language == Locale::Vi;
        if self.tabs[index].review_source.is_some() {
            self.message = self
                .config
                .language
                .tr("Review is read-only; F8 or Esc returns to source")
                .into_owned();
            return;
        }
        let prompt = self.prompt_of(index);
        if self.missing_values(index, &prompt) > 0 {
            self.open_prompt_vars(true);
            return;
        }
        let rendered = self.finished_prompt(index, &prompt);
        let tokens = guinea_prompt::estimate_tokens(&rendered.text);
        let chars = rendered.text.chars().count();
        let how = match self.clipboard.copy_out(rendered.text) {
            crate::clipboard::Copied::System => {
                if vi {
                    "bộ nhớ tạm"
                } else {
                    "clipboard"
                }
            }
            crate::clipboard::Copied::Osc52 => "terminal (OSC 52)",
            crate::clipboard::Copied::Internal => {
                if vi {
                    "bộ nhớ nội bộ"
                } else {
                    "internal clipboard"
                }
            }
            crate::clipboard::Copied::TooLargeForOsc52 => {
                if vi {
                    "bộ nhớ nội bộ (quá lớn cho OSC 52)"
                } else {
                    "internal clipboard (too large for OSC 52)"
                }
            }
        };
        // The first file left out is named with its reason, so the user
        // need not search the copied text for the "[path: reason]" mark.
        let failed = match rendered.failed_includes.as_slice() {
            [] => String::new(),
            [(path, reason), rest @ ..] => {
                let reason = include_reason(reason, vi);
                let more = if rest.is_empty() {
                    String::new()
                } else if vi {
                    format!(" và {} file khác", rest.len())
                } else {
                    format!(" and {} more", rest.len())
                };
                if vi {
                    format!(" · không chèn {path} ({reason}){more}")
                } else {
                    format!(" · not included: {path} ({reason}){more}")
                }
            }
        };
        self.message = if vi {
            format!(
                "Đã chép prompt vào {how}: ≈{} token, {} ký tự{failed}",
                group(tokens, true),
                group(chars, true),
            )
        } else {
            format!(
                "Prompt copied to {how}: ≈{} tokens, {} characters{failed}",
                group(tokens, false),
                group(chars, false),
            )
        };
        self.redraw = true;
    }

    /// Alt+Shift+V: fill in the prompt's variables.
    pub(super) fn open_prompt_vars(&mut self, copy: bool) {
        let index = self.active;
        let vi = self.config.language == Locale::Vi;
        let prompt = self.prompt_of(index);
        if prompt.arguments.is_empty() {
            self.message = if vi {
                "Prompt chưa có biến. Viết {{ten_bien}} trong prompt để thêm".into()
            } else {
                "This prompt has no variables. Write {{name}} in it to add one".into()
            };
            if copy {
                // Nothing to fill: copy straight away.
                self.copy_prompt();
            }
            return;
        }
        let id = self.tabs[index].id;
        let values = self.prompt_values.get(&id).cloned().unwrap_or_default();
        let rows: Vec<VarRow> = prompt
            .arguments
            .iter()
            .map(|a| VarRow {
                name: a.name.clone(),
                hint: match (&a.description, &a.default) {
                    (Some(d), Some(def)) => Some(format!("{d} · {def}")),
                    (Some(d), None) => Some(d.clone()),
                    (None, Some(def)) => Some(def.clone()),
                    (None, None) => None,
                },
                required: a.required && a.default.is_none(),
                value: values.get(&a.name).cloned().unwrap_or_default(),
            })
            .collect();
        let selected = rows
            .iter()
            .position(|r| r.required && r.value.is_empty())
            .unwrap_or(0);
        self.modal = Some(Modal::PromptVars(Box::new(PromptVars {
            tab: id,
            rows,
            selected,
            copy,
            send_ai: false,
            send_context: None,
        })));
        self.redraw = true;
    }

    fn store_vars(&mut self, vars: &PromptVars) {
        let mut values = BTreeMap::new();
        for row in &vars.rows {
            if !row.value.is_empty() {
                values.insert(row.name.clone(), row.value.clone());
            }
        }
        self.prompt_values.insert(vars.tab, values);
        self.prompt_values_revision += 1;
    }

    pub(super) fn prompt_vars_key(&mut self, mut vars: Box<PromptVars>, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let count = vars.rows.len();
        match key.code {
            KeyCode::Esc => return,
            KeyCode::Enter => {
                self.store_vars(&vars);
                let copy = vars.copy || key.modifiers.contains(KeyModifiers::ALT);
                let here = self.tabs.get(self.active).is_some_and(|t| t.id == vars.tab);
                if vars.send_ai && here {
                    self.send_prompt_to_ai(vars.send_context.clone());
                } else if copy && here {
                    self.copy_prompt();
                } else {
                    self.message = if self.config.language == Locale::Vi {
                        "Đã lưu giá trị biến. Alt+Shift+C chép prompt".into()
                    } else {
                        "Values saved. Alt+Shift+C copies the prompt".into()
                    };
                }
                self.redraw = true;
                return;
            }
            KeyCode::Char('c' | 'C') if alt && key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.store_vars(&vars);
                self.copy_prompt();
                return;
            }
            KeyCode::Up | KeyCode::BackTab => {
                vars.selected = (vars.selected + count - 1) % count.max(1);
            }
            KeyCode::Down | KeyCode::Tab => vars.selected = (vars.selected + 1) % count.max(1),
            KeyCode::Backspace => {
                // A whole grapheme ("é" typed as e + accent) at a time.
                if let Some(row) = vars.rows.get_mut(vars.selected)
                    && let Some((at, _)) = row.value.grapheme_indices(true).next_back()
                {
                    row.value.truncate(at);
                }
            }
            KeyCode::Char('u') if ctrl => {
                if let Some(row) = vars.rows.get_mut(vars.selected) {
                    row.value.clear();
                }
            }
            KeyCode::Char(ch) if !ctrl && !alt => {
                if let Some(row) = vars.rows.get_mut(vars.selected)
                    && row.value.len() < 64 * 1024
                {
                    row.value.push(ch);
                }
            }
            _ => {}
        }
        self.modal = Some(Modal::PromptVars(vars));
        self.redraw = true;
    }

    /// Pasted text goes into the focused value; line breaks are kept.
    pub(super) fn prompt_vars_paste(vars: &mut PromptVars, text: &str) {
        if let Some(row) = vars.rows.get_mut(vars.selected)
            && row.value.len() + text.len() <= 1024 * 1024
        {
            row.value.push_str(&text.replace("\r\n", "\n"));
        }
    }

    /// Alt+Shift+I: pick another open tab; its selection (or its whole text)
    /// goes into the prompt at the caret, fenced and labelled with its name.
    pub(super) fn open_prompt_insert(&mut self) {
        let vi = self.config.language == Locale::Vi;
        let target = self.tabs[self.active].id;
        let locale = self.config.language;
        let rows: Vec<(u64, String, usize, bool)> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(i, t)| {
                *i != self.active
                    && t.review_source.is_none()
                    && t.find.is_none()
                    && t.compare.is_none()
                    && t.large.is_none()
            })
            .map(|(_, t)| {
                let selection = !t.document.selection().is_empty();
                let chars = if selection {
                    t.document.selected_text().chars().count()
                } else {
                    t.document.buffer().len_chars()
                };
                (t.id, t.title(locale), chars, selection)
            })
            .collect();
        if rows.is_empty() {
            self.message = if vi {
                "Mở thêm một tab (Ctrl+O) để chèn nội dung của nó vào prompt".into()
            } else {
                "Open another tab (Ctrl+O) to insert its text into the prompt".into()
            };
            return;
        }
        self.modal = Some(Modal::PromptInsert(Box::new(PromptInsert {
            target,
            rows,
            selected: 0,
        })));
        self.redraw = true;
    }

    pub(super) fn prompt_insert_key(&mut self, mut insert: Box<PromptInsert>, key: KeyEvent) {
        let count = insert.rows.len().max(1);
        match key.code {
            KeyCode::Esc => return,
            KeyCode::Up | KeyCode::BackTab => {
                insert.selected = (insert.selected + count - 1) % count
            }
            KeyCode::Down | KeyCode::Tab => insert.selected = (insert.selected + 1) % count,
            KeyCode::Home => insert.selected = 0,
            KeyCode::End => insert.selected = count - 1,
            KeyCode::Enter => {
                self.insert_tab_into_prompt(&insert);
                return;
            }
            _ => {}
        }
        self.modal = Some(Modal::PromptInsert(insert));
        self.redraw = true;
    }

    fn insert_tab_into_prompt(&mut self, insert: &PromptInsert) {
        let Some(&(source, ref title, _, selection)) = insert.rows.get(insert.selected) else {
            return;
        };
        let Some(source) = self.tabs.iter().find(|t| t.id == source) else {
            return;
        };
        let size = if selection {
            source.document.selected_text().len()
        } else {
            source.document.buffer().len_bytes()
        };
        // The same cap as included files: a whole large file in a prompt
        // would also be copied (and pasted) whole.
        if size > guinea_prompt::INCLUDE_LIMIT {
            self.message = if self.config.language == Locale::Vi {
                "Tab quá lớn để chèn vào prompt (tối đa 4 MiB); chọn một phần rồi Alt+Shift+I"
                    .into()
            } else {
                "That tab is too large for a prompt (4 MiB at most); select a part, then Alt+Shift+I"
                    .into()
            };
            self.redraw = true;
            return;
        }
        let mut text = if selection {
            source.document.selected_text()
        } else {
            source.document.text()
        };
        // The file extension names the fence's language (csv, json, md …).
        let fence_lang: String = source
            .document
            .path
            .as_deref()
            .and_then(Path::extension)
            .and_then(|e| e.to_str())
            .filter(|e| e.len() <= 12 && e.chars().all(|c| c.is_ascii_alphanumeric()))
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if !text.ends_with('\n') {
            text.push('\n');
        }
        // A fence longer than any backtick run inside the text.
        let fence = "`".repeat(longest_backticks(&text).max(2) + 1);
        let block = format!("\n{title}:\n{fence}{fence_lang}\n{text}{fence}\n");
        if let Some(index) = self.tabs.iter().position(|t| t.id == insert.target) {
            self.active = index;
        }
        self.insert_text(&block);
        self.tabs[self.active].follow_cursor = true;
        self.redraw = true;
    }
}

impl App {
    /// `p` in the data grid: choose a format and a prompt for its rows.
    pub(crate) fn open_send_rows(&mut self) {
        let vi = self.config.language == Locale::Vi;
        let index = self.active;
        let review = &self.tabs[index].review;
        let Some(grid) = review.grid() else {
            return;
        };
        let rows = review.view_rows();
        if rows == 0 {
            self.message = if vi {
                "Không có dòng nào để gửi".into()
            } else {
                "No rows to send".into()
            };
            return;
        }
        let cols = grid.cols();
        let locale = self.config.language;
        let mut targets: Vec<(SendTarget, String)> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != index && self.is_prompt_tab(*i))
            .map(|(_, t)| (SendTarget::Tab(t.id), t.title(locale)))
            .collect();
        targets.push((
            SendTarget::NewPrompt,
            if vi { "Prompt mới" } else { "New prompt" }.into(),
        ));
        targets.push((
            SendTarget::Clipboard,
            if vi {
                "Chỉ chép vào bộ nhớ tạm"
            } else {
                "Copy to the clipboard only"
            }
            .into(),
        ));
        self.modal = Some(Modal::SendRows(Box::new(SendRows {
            source: self.tabs[index].id,
            format: crate::review::grid::Export::Markdown,
            targets,
            selected: 0,
            rows: rows.min(SEND_ROWS),
            cols,
            capped: rows > SEND_ROWS,
        })));
        self.redraw = true;
    }

    pub(super) fn send_rows_key(&mut self, mut send: Box<SendRows>, key: KeyEvent) {
        use crate::review::grid::Export;
        let count = send.targets.len().max(1);
        let step = |format: Export, by: isize| {
            let at = Export::ALL.iter().position(|&f| f == format).unwrap_or(0) as isize;
            Export::ALL[(at + by).rem_euclid(Export::ALL.len() as isize) as usize]
        };
        match key.code {
            KeyCode::Esc => return,
            KeyCode::Left => send.format = step(send.format, -1),
            KeyCode::Right | KeyCode::Tab => send.format = step(send.format, 1),
            KeyCode::BackTab => send.format = step(send.format, -1),
            KeyCode::Char('m' | 'M') => send.format = Export::Markdown,
            KeyCode::Char('c' | 'C') => send.format = Export::Csv,
            KeyCode::Char('j' | 'J') => send.format = Export::Json,
            KeyCode::Up => send.selected = (send.selected + count - 1) % count,
            KeyCode::Down => send.selected = (send.selected + 1) % count,
            KeyCode::Enter => {
                self.send_rows(&send);
                return;
            }
            _ => {}
        }
        self.modal = Some(Modal::SendRows(send));
        self.redraw = true;
    }

    fn send_rows(&mut self, send: &SendRows) {
        let vi = self.config.language == Locale::Vi;
        let Some(source) = self.tabs.iter().position(|t| t.id == send.source) else {
            return;
        };
        let review = &self.tabs[source].review;
        let Some(grid) = review.grid() else {
            return;
        };
        let rows = review.view_row_list(SEND_ROWS);
        let data = grid.export(&rows, send.format);
        let filter = review.query.filter.clone();
        let name = self.tabs[source]
            .document
            .path
            .as_deref()
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.tabs[source].title(self.config.language));
        let tokens = guinea_prompt::estimate_tokens(&data);
        let target = send.targets.get(send.selected).map(|t| t.0);
        if target == Some(SendTarget::Clipboard) {
            let how = match self.clipboard.copy_out(data) {
                crate::clipboard::Copied::System => {
                    if vi {
                        "bộ nhớ tạm"
                    } else {
                        "clipboard"
                    }
                }
                crate::clipboard::Copied::Osc52 => "terminal (OSC 52)",
                crate::clipboard::Copied::Internal | crate::clipboard::Copied::TooLargeForOsc52 => {
                    if vi {
                        "bộ nhớ nội bộ"
                    } else {
                        "internal clipboard"
                    }
                }
            };
            self.message = if vi {
                format!(
                    "Đã chép {} dòng ({}) vào {how}: ≈{} token",
                    group(rows.len(), true),
                    send.format.label(),
                    group(tokens, true)
                )
            } else {
                format!(
                    "Copied {} ({}) to {how}: ≈{} tokens",
                    plural(rows.len(), "row"),
                    send.format.label(),
                    group(tokens, false)
                )
            };
            self.redraw = true;
            return;
        }
        // A labelled block: where the rows come from, then the data.
        let mut label = if vi {
            format!(
                "Dữ liệu từ {name}: {} dòng, {} cột",
                group(rows.len(), true),
                send.cols
            )
        } else {
            format!(
                "Data from {name}: {}, {}",
                plural(rows.len(), "row"),
                plural(send.cols, "column")
            )
        };
        if !filter.is_empty() {
            label.push_str(&if vi {
                format!(", lọc “{filter}”")
            } else {
                format!(", filter “{filter}”")
            });
        }
        if send.capped {
            label.push_str(&if vi {
                format!(" (chỉ {} dòng đầu)", group(SEND_ROWS, true))
            } else {
                format!(" (first {} rows only)", group(SEND_ROWS, false))
            });
        }
        let mut data = data;
        if !data.ends_with('\n') {
            data.push('\n');
        }
        let mut block = match send.format.fence() {
            Some(lang) => {
                // Longer than any backtick run in the cells.
                let fence = "`".repeat(longest_backticks(&data).max(2) + 1);
                format!("\n{label}:\n{fence}{lang}\n{data}{fence}\n")
            }
            None => format!("\n{label}:\n\n{data}"),
        };
        match target {
            Some(SendTarget::Tab(id)) => {
                if let Some(index) = self.tabs.iter().position(|t| t.id == id) {
                    self.active = index;
                }
            }
            _ => {
                self.create_prompt("");
                if !self.is_prompt_tab(self.active) {
                    return;
                }
                // A new (blank) prompt gets the data under its own heading.
                let end = self.document().buffer().len_chars();
                let _ = self.document_mut().select(end, end);
                block = format!("{}{block}", if vi { "# Dữ liệu\n" } else { "# Data\n" });
            }
        }
        if !self.is_prompt_tab(self.active) {
            return;
        }
        self.insert_text(&block);
        self.tabs[self.active].follow_cursor = true;
        self.message = if vi {
            format!(
                "Đã gửi {} dòng ({}) vào prompt: ≈{} token",
                group(rows.len(), true),
                send.format.label(),
                group(tokens, true)
            )
        } else {
            format!(
                "Sent {} ({}) to the prompt: ≈{} tokens",
                plural(rows.len(), "row"),
                send.format.label(),
                group(tokens, false)
            )
        };
        self.redraw = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn app_with_prompt(text: &str) -> (App, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let mut a = App::new(Vec::new(), false, Config::default());
        a.preferences.path = Some(dir.path().join("preferences.toml"));
        a.document_mut().path = Some(dir.path().join("ask.prompt.md"));
        a.handle(Event::Paste(text.into()));
        (a, dir)
    }

    #[test]
    fn a_long_prompt_is_counted_on_a_worker_and_keeps_its_last_counts() {
        let mut text = String::from("Tóm tắt {{tài_liệu}} cho {{người_đọc}}.\n");
        text.push_str(&"một dòng tiếng Việt dài để đếm token\n".repeat(8_000));
        let (mut a, _dir) = app_with_prompt(&text);
        assert!(a.document().buffer().len_bytes() > SYNC_STATS_LIMIT);
        let wait = |a: &mut App| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            loop {
                a.poll_jobs();
                if let Some(stats) = a.prompt_stats()
                    && a.prompt_stats_job.is_none()
                {
                    return stats;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "prompt counts never came"
                );
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        };
        let first = wait(&mut a);
        assert_eq!(first.variables, 2);
        // Typing asks for a new count; the old one stays on screen.
        a.handle(Event::Paste(" {{thêm}}".into()));
        assert_eq!(a.prompt_stats(), Some(first));
        assert!(a.prompt_stats_job.is_some());
        let second = wait(&mut a);
        assert_eq!(second.variables, 3);
        assert_eq!(second.chars, first.chars + " {{thêm}}".chars().count());
    }

    #[test]
    fn copy_prompt_asks_for_missing_values_then_copies_the_finished_text() {
        let (mut a, _dir) = app_with_prompt(
            "---\narguments:\n  - name: tone\n    default: short\n---\nSummarize {{topic}} in a {{tone}} way.",
        );
        let stats = a.prompt_stats().unwrap();
        assert_eq!((stats.variables, stats.missing), (2, 1));
        a.command("copy-prompt");
        let Some(Modal::PromptVars(vars)) = &a.modal else {
            panic!("variables dialog");
        };
        assert!(vars.copy);
        assert_eq!(vars.rows[vars.selected].name, "topic");
        a.handle(Event::Paste("doanh thu quý 4".into()));
        a.handle(key(KeyCode::Enter));
        assert!(a.modal.is_none());
        assert!(a.message.contains("Prompt copied"), "{}", a.message);
        assert_eq!(
            a.clipboard.internal_text(),
            "Summarize doanh thu quý 4 in a short way."
        );
        assert_eq!(a.prompt_stats().unwrap().missing, 0);
        // The values stay for the next copy, with no dialog.
        a.command("copy-prompt");
        assert!(a.modal.is_none());
    }

    #[test]
    fn the_variables_dialog_keeps_its_input_on_a_small_screen() {
        use ratatui::{Terminal, backend::TestBackend};
        let (mut a, _dir) = app_with_prompt("Summarize {{topic}} for {{reader}}.");
        a.command("prompt-variables");
        a.handle(Event::Paste("doanh thu".into()));
        for (width, height) in [(30, 9), (40, 12), (80, 24)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal
                .draw(|f| crate::workspace_render::draw(f, &mut a))
                .unwrap();
            let screen = format!("{:?}", terminal.backend().buffer());
            assert!(screen.contains("› doanh thu"), "{width}x{height}: {screen}");
        }
    }

    #[test]
    fn prompt_commands_work_only_in_prompt_tabs() {
        let mut a = App::new(Vec::new(), false, Config::default());
        a.document_mut().path = Some("page.html".into());
        a.handle(Event::Paste("<p>{{title}}</p>".into()));
        for command in ["copy-prompt", "prompt-variables", "prompt-insert"] {
            a.message.clear();
            a.command(command);
            assert!(a.modal.is_none(), "{command}");
            assert!(
                a.message.starts_with("Not a prompt tab"),
                "{command}: {}",
                a.message
            );
        }
        assert_eq!(a.clipboard.internal_text(), "");
    }

    #[test]
    fn copy_names_the_include_it_left_out_and_why() {
        let (mut a, dir) = app_with_prompt("Data:\n{{file:missing.csv}}\n{{file:.env}}");
        std::fs::write(dir.path().join(".env"), "KEY=1").unwrap();
        a.command("copy-prompt");
        assert!(
            a.message
                .contains("not included: missing.csv (file not found) and 1 more"),
            "{}",
            a.message
        );
        a.config.language = Locale::Vi;
        a.command("copy-prompt");
        assert!(
            a.message
                .contains("không chèn missing.csv (không tìm thấy) và 1 file khác"),
            "{}",
            a.message
        );
    }

    #[test]
    fn backspace_in_a_variable_removes_a_whole_grapheme() {
        let (mut a, _dir) = app_with_prompt("Viết cho {{nguoi_doc}}.");
        a.command("prompt-variables");
        a.handle(Event::Paste("Le\u{301}".into()));
        a.handle(key(KeyCode::Backspace));
        let Some(Modal::PromptVars(vars)) = &a.modal else {
            panic!("variables dialog");
        };
        assert_eq!(vars.rows[0].value, "L");
    }

    #[test]
    fn inserted_text_gets_a_fence_longer_than_its_backticks_and_a_size_cap() {
        assert_eq!(longest_backticks("a ``` b ```` c"), 4);
        let (mut a, _dir) = app_with_prompt("Review:\n");
        a.command("new");
        a.handle(Event::Paste("code ```` here".into()));
        a.active = 0;
        a.command("prompt-insert");
        a.handle(key(KeyCode::Enter));
        let text = a.document().text();
        assert!(
            text.contains("\n`````\ncode ```` here\n`````\n"),
            "{text:?}"
        );
        // A tab over 4 MiB is refused whole.
        a.command("new");
        a.handle(Event::Paste("x".repeat(guinea_prompt::INCLUDE_LIMIT + 1)));
        a.active = 0;
        let before = a.document().text();
        a.command("prompt-insert");
        a.handle(key(KeyCode::End));
        a.handle(key(KeyCode::Enter));
        assert_eq!(a.document().text(), before);
        assert!(a.message.contains("too large"), "{}", a.message);
    }

    #[test]
    fn new_prompt_starts_blank_or_from_a_chosen_template() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = App::new(Vec::new(), false, Config::default());
        a.preferences.path = Some(dir.path().join("preferences.toml"));
        // Your own template sits after the built-in ones.
        let mine = dir.path().join("prompts").join("templates");
        std::fs::create_dir_all(&mine).unwrap();
        std::fs::write(
            mine.join("weekly.prompt.md"),
            "---\nname: weekly\ndescription: Weekly report\n---\nReport for {{week}}\n",
        )
        .unwrap();
        // Alt+Shift+P opens the chooser; Enter takes the first row, Blank,
        // and the empty welcome tab gives way to it.
        a.handle(Event::Key(KeyEvent::new(
            KeyCode::Char('P'),
            KeyModifiers::ALT | KeyModifiers::SHIFT,
        )));
        let Some(Modal::PromptTemplates(list)) = &a.modal else {
            panic!("template chooser");
        };
        assert_eq!(list.rows[0].title, "Blank");
        assert_eq!(list.rows.last().unwrap().title, "weekly");
        a.handle(key(KeyCode::Enter));
        let path = a.document().path.clone().unwrap();
        assert_eq!(path, dir.path().join("prompts").join("prompt-1.prompt.md"));
        assert!(a.is_prompt_tab(a.active));
        assert_eq!(a.document().text(), "");
        assert_eq!(a.tabs.len(), 1);
        // A template by number; then Alt+Shift+T adds sections, not a
        // second front matter.
        a.command("new-prompt");
        a.handle(key(KeyCode::Char('2')));
        assert!(a.document().text().contains("{{task}}"));
        assert_eq!(a.tabs.len(), 2);
        a.command("prompt-template");
        a.handle(key(KeyCode::Char('3')));
        assert_eq!(a.document().text().matches("---\nname:").count(), 1);
        assert!(a.document().text().contains("{{reader}}"));
        a.command("new-prompt");
        a.handle(key(KeyCode::Enter));
        assert!(
            a.document()
                .path
                .as_ref()
                .unwrap()
                .ends_with("prompt-3.prompt.md")
        );
    }

    #[test]
    fn insert_puts_another_tab_in_a_labelled_fence() {
        let (mut a, _dir) = app_with_prompt("Review this:\n");
        a.command("new");
        a.handle(Event::Paste("a,b\n1,```2\n".into()));
        a.active = 0;
        a.command("prompt-insert");
        assert!(matches!(a.modal, Some(Modal::PromptInsert(_))));
        a.handle(key(KeyCode::Enter));
        let text = a.document().text();
        assert!(text.contains("````\na,b\n1,```2\n````\n"), "{text}");
        assert!(a.message.is_empty() || !a.message.contains("Unknown"));
    }

    #[test]
    fn grouping_digits_follows_the_language() {
        assert_eq!(group(1234567, true), "1.234.567");
        assert_eq!(group(1234, false), "1,234");
        assert_eq!(group(12, false), "12");
    }
}
