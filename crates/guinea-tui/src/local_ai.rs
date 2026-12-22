//! Local AI: send a prompt (or a quick action on the selection) to a server
//! running on this computer and stream the answer into a tab.
//!
//! One answer runs at a time, on its own thread (`guinea_llm::chat`); the
//! UI takes what arrived once per poll and appends it to the answer tab,
//! which stays read-only until the answer is complete. Esc in that tab,
//! Alt+Shift+R again or closing the tab cancels. Sending the same prompt
//! again reuses its answer tab, so Guinea Note never turns into a chat.
use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};
use std::time::{Duration, Instant};

/// The largest prompt sent (the copy rules already cap included files).
pub(crate) const MAX_PROMPT: usize = 4 * 1024 * 1024;
/// The largest selection a quick action sends.
pub(crate) const MAX_QUICK: usize = 256 * 1024;
/// The answer stops here.
pub(crate) const MAX_ANSWER: usize = 4 * 1024 * 1024;

/// What an answer tab shows.
#[derive(Debug, Clone)]
pub(crate) struct AnswerTab {
    /// The prompt tab (or the tab a quick action read) it answers.
    pub source: Option<u64>,
    pub name: String,
    pub running: bool,
    pub model: String,
}

enum Update {
    Model(String),
    Started,
    Text(String),
    Thinking(String),
    Done(Result<guinea_llm::Finish, guinea_llm::Error>),
}

pub(crate) struct Job {
    tab: u64,
    cancel: Arc<AtomicBool>,
    rx: Receiver<Update>,
    started: Instant,
    answering: Option<Instant>,
    bytes: usize,
    model: String,
    endpoint: String,
    tokens: usize,
    show_thinking: bool,
    /// Inside the quoted thinking block; at the start of one of its lines.
    in_thinking: bool,
    line_start: bool,
    last_note: Instant,
}

pub(crate) enum SettingsJob {
    Probe(Receiver<Vec<guinea_llm::Found>>),
    Test(Receiver<Result<(String, Duration), guinea_llm::Error>>),
}

/// F2 / Alt+Shift+R on a tab that is not a prompt: what to do with its text.
#[derive(Debug, Clone)]
pub struct QuickActions {
    pub selected: usize,
    /// The instruction typed for the last row.
    pub custom: String,
    /// Characters of the selection (0: the whole file).
    pub selection: usize,
}

pub const QUICK_ACTIONS: [&str; QuickActions::ROWS] = [
    "aiquick-0",
    "aiquick-1",
    "aiquick-2",
    "aiquick-3",
    "aiquick-4",
    "aiquick-5",
];

impl QuickActions {
    pub const ROWS: usize = 6;
    pub const CUSTOM: usize = 5;

    pub fn label(index: usize, vi: bool) -> &'static str {
        match (index, vi) {
            (0, true) => "Tóm tắt",
            (0, false) => "Summarize",
            (1, true) => "Trích ý chính",
            (1, false) => "Extract key points",
            (2, true) => "Dịch sang tiếng Việt",
            (2, false) => "Translate to Vietnamese",
            (3, true) => "Dịch sang tiếng Anh",
            (3, false) => "Translate to English",
            (4, true) => "Sửa JSON lỗi",
            (4, false) => "Fix broken JSON",
            (_, true) => "Tự gõ chỉ dẫn",
            (_, false) => "Your own instruction",
        }
    }

    /// The instruction sent before the text.
    pub fn instruction(&self, vi: bool) -> String {
        let text = match (self.selected, vi) {
            (0, true) => {
                "Tóm tắt nội dung dưới đây thật ngắn gọn, giữ các số liệu và tên riêng quan trọng."
            }
            (0, false) => {
                "Summarize the content below briefly, keeping important figures and names."
            }
            (1, true) => "Liệt kê các ý chính của nội dung dưới đây thành gạch đầu dòng ngắn.",
            (1, false) => "List the key points of the content below as short bullet points.",
            (2, _) => "Dịch nội dung dưới đây sang tiếng Việt tự nhiên. Chỉ trả về bản dịch.",
            (3, _) => {
                "Translate the content below into natural English. Return only the translation."
            }
            (4, true) => {
                "Sửa JSON dưới đây thành JSON hợp lệ, giữ nguyên dữ liệu. Chỉ trả về JSON đã sửa, không giải thích."
            }
            (4, false) => {
                "Fix the JSON below so it is valid, keeping the data. Return only the fixed JSON, no explanation."
            }
            _ => return self.custom.trim().to_string(),
        };
        text.to_string()
    }
}

/// `text` fenced with more backticks than any run inside it.
fn fenced(text: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for ch in text.chars() {
        if ch == '`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    let fence = "`".repeat((longest + 1).max(3));
    format!("{fence}\n{text}\n{fence}")
}

impl Job {
    pub(crate) fn answers(&self, tab: u64) -> bool {
        self.tab == tab
    }
}

impl App {
    /// Alt+Shift+R (F2 `ai-run`): cancel a running answer, send a prompt
    /// tab, or offer quick actions on any other tab.
    pub(super) fn ai_run(&mut self) {
        if self.ai_job.is_some() {
            self.cancel_ai();
            return;
        }
        if self.tabs[self.active].local_ai.is_some() {
            // From an answer tab: send its prompt again.
            let source = self.tabs[self.active]
                .local_ai
                .as_ref()
                .and_then(|a| a.source);
            if let Some(index) = source.and_then(|id| self.tabs.iter().position(|t| t.id == id))
                && self.is_prompt_tab(index)
            {
                self.active = index;
                self.send_prompt_to_ai();
                return;
            }
        }
        if self.is_prompt_tab(self.active) {
            self.send_prompt_to_ai();
        } else {
            self.open_quick_actions();
        }
    }

    fn ai_ready(&mut self) -> bool {
        if self.config.ai.enabled {
            return true;
        }
        let mut form = crate::settings_form::SettingsForm::of(self);
        form.focus = crate::settings_form::SettingsForm::AI_ENABLED;
        form.ai_note = Some((
            self.config
                .language
                .tr("Turn Local AI on, choose a server and a model, then Enter")
                .into_owned(),
            true,
        ));
        self.start_ai_probe(&form.ai.endpoint);
        form.probing = true;
        self.modal = Some(Modal::Settings(form));
        self.message = self
            .config
            .language
            .tr("Local AI is off; turn it on in Settings")
            .into_owned();
        self.redraw = true;
        false
    }

    /// Sends the active prompt tab, asking for missing values first.
    pub(super) fn send_prompt_to_ai(&mut self) {
        let index = self.active;
        if self.tabs[index].review_source.is_some() {
            self.message = self
                .config
                .language
                .tr("Review is read-only; F8 or Esc returns to source")
                .into_owned();
            return;
        }
        if !self.ai_ready() {
            return;
        }
        let prompt = self.prompt_of(index);
        if self.missing_values(index, &prompt) > 0 {
            self.open_prompt_vars(false);
            if let Some(Modal::PromptVars(vars)) = &mut self.modal {
                vars.send_ai = true;
            }
            return;
        }
        let rendered = self.finished_prompt(index, &prompt);
        if rendered.text.trim().is_empty() {
            self.message = self
                .config
                .language
                .tr("The prompt is empty; write it first")
                .into_owned();
            return;
        }
        let source = self.tabs[index].id;
        self.start_ai(rendered.text, prompt.name.clone(), Some(source));
    }

    fn open_quick_actions(&mut self) {
        if !self.ai_ready() {
            return;
        }
        let document = self.document();
        let selection = document.selection().range().len();
        if selection == 0 && document.buffer().len_chars() == 0 {
            self.message = self
                .config
                .language
                .tr("Nothing to send: this tab is empty")
                .into_owned();
            return;
        }
        self.modal = Some(Modal::AiQuick(Box::new(QuickActions {
            selected: 0,
            custom: String::new(),
            selection,
        })));
        self.redraw = true;
    }

    pub(super) fn quick_action_key(&mut self, mut quick: Box<QuickActions>, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            KeyCode::Esc => {
                self.message = "Cancelled".into();
                return;
            }
            KeyCode::Enter => {
                self.run_quick_action(&quick);
                return;
            }
            KeyCode::Up | KeyCode::BackTab => {
                quick.selected = (quick.selected + QuickActions::ROWS - 1) % QuickActions::ROWS
            }
            KeyCode::Down | KeyCode::Tab => {
                quick.selected = (quick.selected + 1) % QuickActions::ROWS
            }
            KeyCode::Backspace if quick.selected == QuickActions::CUSTOM => {
                quick.custom.pop();
            }
            KeyCode::Char(ch) if quick.selected == QuickActions::CUSTOM && !ctrl && !alt => {
                if quick.custom.len() < 4096 {
                    quick.custom.push(ch);
                }
            }
            KeyCode::Char(digit @ '1'..='6') if !ctrl && !alt => {
                quick.selected = (digit as u8 - b'1') as usize;
                if quick.selected != QuickActions::CUSTOM {
                    self.run_quick_action(&quick);
                    return;
                }
            }
            _ => {}
        }
        self.modal = Some(Modal::AiQuick(quick));
        self.redraw = true;
    }

    pub(super) fn run_quick_action(&mut self, quick: &QuickActions) {
        let vi = self.config.language == Locale::Vi;
        let instruction = quick.instruction(vi);
        if instruction.is_empty() {
            self.message = self
                .config
                .language
                .tr("Type an instruction first")
                .into_owned();
            self.modal = Some(Modal::AiQuick(Box::new(quick.clone())));
            return;
        }
        let tab = &self.tabs[self.active];
        let document = &tab.document;
        let text = if document.selection().range().is_empty() {
            if document.buffer().len_chars() > MAX_QUICK {
                self.message = self
                    .config
                    .language
                    .tr("This file is over 256 KiB; select the part to send")
                    .into_owned();
                return;
            }
            document.text()
        } else {
            document.selected_text()
        };
        if text.len() > MAX_QUICK {
            self.message = self
                .config
                .language
                .tr("The selection is over 256 KiB; select less")
                .into_owned();
            return;
        }
        let what = tab.title(self.config.language);
        let name = format!("{} · {what}", QuickActions::label(quick.selected, vi));
        let source = Some(tab.id);
        let prompt = format!("{instruction}\n\n{}", fenced(&text));
        self.start_ai(prompt, name, source);
    }

    /// Starts streaming an answer into the answer tab for `source`.
    pub(super) fn start_ai(&mut self, prompt: String, name: String, source: Option<u64>) {
        let locale = self.config.language;
        if prompt.len() > MAX_PROMPT {
            self.message = locale
                .tr("The prompt is over 4 MiB; send less text")
                .into_owned();
            return;
        }
        let endpoint = match guinea_llm::Endpoint::parse(&self.config.ai.endpoint) {
            Ok(endpoint) => endpoint,
            Err(error) => {
                self.message = error.describe(locale == Locale::Vi);
                return;
            }
        };
        let ai = self.config.ai.clone();
        let request = guinea_llm::Request {
            model: ai.model.clone(),
            system: None,
            prompt,
            temperature: ai.temperature,
            max_tokens: (ai.max_tokens > 0).then_some(ai.max_tokens),
        };
        let tokens = guinea_prompt::estimate_tokens(&request.prompt);
        // The answer tab: this source's earlier one, or a new tab.
        let mut document = Document::from_text("");
        document.readonly = true;
        let mut tab = Tab::new(document);
        tab.title_override = Some(format!("AI · {name}"));
        tab.local_ai = Some(Box::new(AnswerTab {
            source,
            name: name.clone(),
            running: true,
            model: ai.model.clone(),
        }));
        let reuse = source.and_then(|source| {
            self.tabs.iter().position(|t| {
                t.local_ai
                    .as_ref()
                    .is_some_and(|a| a.source == Some(source) && a.name == name)
            })
        });
        let id = tab.id;
        match reuse {
            Some(index) => {
                self.tabs[index] = tab;
                self.active = index;
            }
            None => {
                self.tabs.push(tab);
                self.active = self.tabs.len() - 1;
            }
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let flag = cancel.clone();
        std::thread::spawn(move || {
            let mut request = request;
            if request.model.trim().is_empty() {
                // No model chosen: the server's first one (LM Studio and
                // llama.cpp list the loaded model).
                match guinea_llm::list_models(&endpoint, Duration::from_secs(2), &flag) {
                    Ok(models) if !models.is_empty() => {
                        request.model = models[0].clone();
                        let _ = tx.send(Update::Model(request.model.clone()));
                    }
                    Ok(_) => {
                        let _ = tx.send(Update::Done(Err(guinea_llm::Error::NoModel)));
                        return;
                    }
                    Err(error) => {
                        let _ = tx.send(Update::Done(Err(error)));
                        return;
                    }
                }
            }
            let result = guinea_llm::chat(
                &endpoint,
                &request,
                guinea_llm::Timeouts::default(),
                MAX_ANSWER,
                &flag,
                &mut |event| {
                    let _ = tx.send(match event {
                        guinea_llm::Event::Started => Update::Started,
                        guinea_llm::Event::Text(text) => Update::Text(text),
                        guinea_llm::Event::Thinking(text) => Update::Thinking(text),
                    });
                },
            );
            let _ = tx.send(Update::Done(result));
        });
        self.ai_job = Some(Job {
            tab: id,
            cancel,
            rx,
            started: Instant::now(),
            answering: None,
            bytes: 0,
            model: ai.model,
            endpoint: self.config.ai.endpoint.clone(),
            tokens,
            show_thinking: ai.show_thinking,
            in_thinking: false,
            line_start: true,
            last_note: Instant::now(),
        });
        self.ai_progress_note();
        self.redraw = true;
    }

    pub(super) fn cancel_ai(&mut self) {
        if let Some(job) = &self.ai_job {
            job.cancel.store(true, Ordering::Release);
            self.message = self
                .config
                .language
                .tr("Cancelling the AI answer…")
                .into_owned();
            self.redraw = true;
        }
    }

    /// Whether the active tab is the answer streaming now.
    pub(super) fn ai_streaming_here(&self) -> bool {
        self.ai_job
            .as_ref()
            .is_some_and(|job| job.tab == self.tabs[self.active].id)
    }

    fn ai_progress_note(&mut self) {
        let Some(job) = &self.ai_job else {
            return;
        };
        let vi = self.config.language == Locale::Vi;
        let model = if job.model.is_empty() {
            "…".to_string()
        } else {
            job.model.clone()
        };
        let seconds = job.started.elapsed().as_secs();
        self.message = match (job.answering.is_some(), vi) {
            (false, true) => format!(
                "AI local · {model} · đang chờ trả lời (model có thể đang nạp) · {seconds} giây · ~{} token gửi · Esc hủy",
                group_digits(job.tokens, true)
            ),
            (false, false) => format!(
                "Local AI · {model} · waiting for the answer (the model may be loading) · {seconds} s · ~{} tokens sent · Esc cancels",
                group_digits(job.tokens, false)
            ),
            (true, true) => format!(
                "AI local · {model} · đang trả lời · {} · {seconds} giây · Esc hủy",
                size_text(job.bytes)
            ),
            (true, false) => format!(
                "Local AI · {model} · answering · {} · {seconds} s · Esc cancels",
                size_text(job.bytes)
            ),
        };
    }

    pub(super) fn poll_local_ai(&mut self) {
        self.poll_ai_settings();
        let Some(job) = &mut self.ai_job else {
            return;
        };
        let Some(index) = self.tabs.iter().position(|t| t.id == job.tab) else {
            // The answer tab was closed: stop the server.
            job.cancel.store(true, Ordering::Release);
            self.ai_job = None;
            return;
        };
        let mut text = String::new();
        let mut done = None;
        let mut changed = false;
        loop {
            match job.rx.try_recv() {
                Ok(Update::Model(model)) => {
                    job.model = model.clone();
                    if let Some(answer) = &mut self.tabs[index].local_ai {
                        answer.model = model;
                    }
                    changed = true;
                }
                Ok(Update::Started) => changed = true,
                Ok(Update::Thinking(part)) => {
                    if job.show_thinking {
                        if !job.in_thinking {
                            text.push_str(if self.config.language == Locale::Vi {
                                "> **Suy nghĩ**\n> "
                            } else {
                                "> **Thinking**\n> "
                            });
                            job.in_thinking = true;
                            job.line_start = false;
                        }
                        for ch in part.chars() {
                            if job.line_start {
                                text.push_str("> ");
                            }
                            text.push(ch);
                            job.line_start = ch == '\n';
                        }
                    }
                    changed = true;
                }
                Ok(Update::Text(part)) => {
                    if job.in_thinking {
                        text.push_str("\n\n");
                        job.in_thinking = false;
                    }
                    job.answering.get_or_insert_with(Instant::now);
                    job.bytes += part.len();
                    text.push_str(&part);
                    changed = true;
                }
                Ok(Update::Done(result)) => {
                    done = Some(result);
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    done = Some(Err(guinea_llm::Error::Io("worker stopped".into())));
                    break;
                }
            }
            if text.len() > 256 * 1024 {
                break;
            }
        }
        if !text.is_empty() {
            append(&mut self.tabs[index].document, &text);
        }
        let note_due = job.last_note.elapsed() >= Duration::from_millis(500);
        if changed && note_due {
            job.last_note = Instant::now();
            self.ai_progress_note();
            self.redraw = true;
        } else if changed {
            self.redraw = true;
        }
        if let Some(result) = done {
            self.finish_ai(index, result);
        }
    }

    fn finish_ai(&mut self, index: usize, result: Result<guinea_llm::Finish, guinea_llm::Error>) {
        let Some(job) = self.ai_job.take() else {
            return;
        };
        let vi = self.config.language == Locale::Vi;
        let tab = &mut self.tabs[index];
        // One clean, editable draft: a single undo step holds the answer.
        let text = tab.document.text();
        let caret = tab.document.cursor().min(text.chars().count());
        let mut document = Document::from_text("");
        let _ = document.insert(&text);
        let _ = document.select(caret, caret);
        let empty = text.is_empty();
        tab.document = document;
        tab.syntax = Default::default();
        tab.wrap_cache = Default::default();
        if let Some(answer) = &mut tab.local_ai {
            answer.running = false;
        }
        let seconds = job.started.elapsed().as_secs_f32();
        let model = job.model.clone();
        self.message = match result {
            Ok(finish) => {
                let cut = finish.truncated || finish.reason.as_deref() == Some("length");
                match (vi, cut) {
                    (true, false) => format!(
                        "AI local · {model} · xong sau {seconds:.1} giây · {} · Ctrl+S để lưu",
                        size_text(finish.bytes)
                    ),
                    (false, false) => format!(
                        "Local AI · {model} · done in {seconds:.1} s · {} · Ctrl+S saves",
                        size_text(finish.bytes)
                    ),
                    (true, true) => format!(
                        "AI local · {model} · câu trả lời bị cắt ở giới hạn độ dài · {}",
                        size_text(finish.bytes)
                    ),
                    (false, true) => format!(
                        "Local AI · {model} · the answer was cut at the length limit · {}",
                        size_text(finish.bytes)
                    ),
                }
            }
            Err(guinea_llm::Error::Cancelled) => {
                if vi {
                    "Đã hủy; phần đã nhận vẫn ở trong tab".into()
                } else {
                    "Cancelled; what arrived stays in the tab".into()
                }
            }
            Err(error) => {
                let message = error.describe(vi);
                if empty {
                    let tab = &mut self.tabs[index];
                    let _ = tab.document.insert(&message);
                    tab.document.mark_saved();
                }
                message
            }
        };
        let _ = job.endpoint;
        self.redraw = true;
    }

    /// A click in F9 Settings (other than Apply and MCP).
    pub(super) fn settings_click(&mut self, action: &str) {
        use crate::settings_form::{ROW_ACTIONS, SECTION_ACTIONS};
        let Some(Modal::Settings(mut form)) = self.modal.take() else {
            return;
        };
        if let Some(index) = SECTION_ACTIONS.iter().position(|a| *a == action) {
            form.editing = None;
            form.go_section(index);
        } else if let Some(row) = ROW_ACTIONS.iter().position(|a| *a == action) {
            // A compact row cycles its option.
            form.focus = row as u8;
            if row as u8 == SettingsForm::MCP {
                self.open_mcp_setup(Some(form));
                return;
            }
            form.change(true);
        } else {
            match action {
                "settings-defaults" => form.reset(),
                "settings-ai-probe" => {
                    form.probing = true;
                    form.ai_note = None;
                    self.start_ai_probe(&form.ai.endpoint);
                }
                "settings-ai-test" => {
                    form.ai_note = Some((
                        self.config
                            .language
                            .tr("Asking the model for a short answer…")
                            .into_owned(),
                        true,
                    ));
                    let ai = form.ai.clone();
                    self.start_ai_test(&ai);
                }
                "settings-ai-edit" => {
                    form.focus = SettingsForm::AI_SERVER;
                    form.editing = Some(form.ai.endpoint.clone());
                }
                other => {
                    form.click(other);
                }
            }
        }
        self.modal = Some(Modal::Settings(form));
        self.redraw = true;
    }

    /// A click in the quick actions dialog.
    pub(super) fn quick_click(&mut self, action: &str) {
        let Some(Modal::AiQuick(mut quick)) = self.modal.take() else {
            return;
        };
        if let Some(index) = QUICK_ACTIONS.iter().position(|a| *a == action) {
            quick.selected = index;
            if index != QuickActions::CUSTOM {
                self.run_quick_action(&quick);
                return;
            }
        } else if action == "aiquick-run" {
            self.run_quick_action(&quick);
            return;
        }
        self.modal = Some(Modal::AiQuick(quick));
        self.redraw = true;
    }

    /// F9 › AI local: look for servers (also when Settings opens): the
    /// known ports on this computer plus the chosen `endpoint`, which may be
    /// another computer on the local network. The network is never scanned.
    pub(crate) fn start_ai_probe(&mut self, endpoint: &str) {
        let also = guinea_llm::Endpoint::parse(endpoint).ok();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(guinea_llm::probe(Duration::from_millis(400), also.as_ref()));
        });
        self.ai_settings_job = Some(SettingsJob::Probe(rx));
    }

    /// F9 › AI local › T: one short request to the chosen server and model.
    pub(crate) fn start_ai_test(&mut self, ai: &crate::config::AiConfig) {
        let endpoint = guinea_llm::Endpoint::parse(&ai.endpoint);
        let model = ai.model.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let started = Instant::now();
            let result = endpoint.and_then(|endpoint| {
                let cancel = AtomicBool::new(false);
                let mut model = model;
                if model.is_empty() {
                    model = guinea_llm::list_models(&endpoint, Duration::from_secs(2), &cancel)?
                        .into_iter()
                        .next()
                        .ok_or(guinea_llm::Error::NoModel)?;
                }
                let request = guinea_llm::Request {
                    model,
                    system: None,
                    prompt: "Reply with exactly: OK".into(),
                    temperature: Some(0.0),
                    max_tokens: Some(64),
                };
                let mut answer = String::new();
                guinea_llm::chat(
                    &endpoint,
                    &request,
                    guinea_llm::Timeouts::default(),
                    4096,
                    &cancel,
                    &mut |event| {
                        if let guinea_llm::Event::Text(text) = event {
                            answer.push_str(&text);
                        }
                    },
                )?;
                Ok((answer, started.elapsed()))
            });
            let _ = tx.send(result);
        });
        self.ai_settings_job = Some(SettingsJob::Test(rx));
    }

    fn poll_ai_settings(&mut self) {
        let vi = self.config.language == Locale::Vi;
        let outcome = match &self.ai_settings_job {
            None => return,
            Some(SettingsJob::Probe(rx)) => match rx.try_recv() {
                Ok(found) => Some(Ok(found)),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Ok(Vec::new())),
            },
            Some(SettingsJob::Test(rx)) => match rx.try_recv() {
                Ok(result) => Some(Err(result)),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => {
                    Some(Err(Err(guinea_llm::Error::Io("worker stopped".into()))))
                }
            },
        };
        let Some(outcome) = outcome else {
            return;
        };
        self.ai_settings_job = None;
        self.redraw = true;
        let Some(Modal::Settings(form)) = &mut self.modal else {
            return;
        };
        match outcome {
            Ok(found) => form.take_probe(found, vi),
            Err(Ok((answer, took))) => {
                let answer: String = answer.split_whitespace().collect::<Vec<_>>().join(" ");
                let answer: String = answer.chars().take(40).collect();
                form.ai_note = Some((
                    if vi {
                        format!("Model trả lời sau {:.1} giây: {answer}", took.as_secs_f32())
                    } else {
                        format!(
                            "The model answered in {:.1} s: {answer}",
                            took.as_secs_f32()
                        )
                    },
                    true,
                ));
            }
            Err(Err(error)) => form.ai_note = Some((error.describe(vi), false)),
        }
    }
}

/// Appends `text` at the end of a read-only answer, keeping the caret
/// where the reader put it (or following the end when it was there).
fn append(document: &mut Document, text: &str) {
    let end = document.buffer().len_chars();
    let selection = document.selection();
    let follow = selection.anchor == selection.head && selection.head == end;
    document.readonly = false;
    let _ = document.replace_range(end..end, text);
    if follow {
        let end = document.buffer().len_chars();
        let _ = document.select(end, end);
    } else {
        let _ = document.select(selection.anchor, selection.head);
    }
    document.readonly = true;
}

fn size_text(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// A one-shot local server answering with `events` as SSE.
    fn server(events: Vec<&'static str>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 65536];
            let mut got = Vec::new();
            loop {
                let n = s.read(&mut buf).unwrap();
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got).to_string();
                if let Some(end) = text.find("\r\n\r\n") {
                    let length: usize = text
                        .lines()
                        .find_map(|l| l.strip_prefix("Content-Length: "))
                        .and_then(|v| v.trim().parse().ok())
                        .unwrap_or(0);
                    if got.len() >= end + 4 + length || n == 0 {
                        break;
                    }
                }
            }
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n")
                .unwrap();
            for event in events {
                s.write_all(format!("data: {event}\n\n").as_bytes())
                    .unwrap();
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        format!("http://127.0.0.1:{port}/v1")
    }

    fn app_with_ai(endpoint: String) -> App {
        let mut config = Config::default();
        config.ai.enabled = true;
        config.ai.endpoint = endpoint;
        config.ai.model = "tiny".into();
        App::new(Vec::new(), false, config)
    }

    fn wait(app: &mut App) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.ai_job.is_some() {
            app.poll_local_ai();
            assert!(Instant::now() < deadline, "answer never finished");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn a_quick_action_streams_into_a_read_only_tab_that_becomes_an_editable_draft() {
        let endpoint = server(vec![
            r#"{"choices":[{"delta":{"reasoning_content":"hmm"}}]}"#,
            r#"{"choices":[{"delta":{"content":"Tóm "}}]}"#,
            r#"{"choices":[{"delta":{"content":"tắt"},"finish_reason":"stop"}]}"#,
            "[DONE]",
        ]);
        let mut app = app_with_ai(endpoint);
        app.document_mut().insert("dữ liệu thô").unwrap();
        app.command("ai-run");
        assert!(matches!(app.modal, Some(Modal::AiQuick(_))));
        app.handle(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::NONE,
        )));
        assert!(app.modal.is_none());
        assert_eq!(app.tabs.len(), 2);
        assert!(app.document().readonly, "read-only while streaming");
        assert!(app.ai_streaming_here());
        wait(&mut app);
        let tab = &app.tabs[app.active];
        assert_eq!(tab.document.text(), "Tóm tắt");
        assert!(!tab.document.readonly);
        assert!(tab.document.is_dirty(), "kept as an unsaved draft");
        assert!(tab.title_override.as_deref().unwrap().starts_with("AI · "));
        assert!(!tab.local_ai.as_ref().unwrap().running);
    }

    #[test]
    fn thinking_is_quoted_above_the_answer_when_asked() {
        let endpoint = server(vec![
            r#"{"choices":[{"delta":{"content":"<think>a\nb</think>Kết quả"}}]}"#,
            "[DONE]",
        ]);
        let mut app = app_with_ai(endpoint);
        app.config.ai.show_thinking = true;
        app.start_ai("x".into(), "p".into(), None);
        wait(&mut app);
        assert_eq!(app.document().text(), "> **Thinking**\n> a\n> b\n\nKết quả");
    }

    #[test]
    fn off_means_settings_open_on_local_ai_and_errors_land_in_the_tab() {
        let mut app = App::new(Vec::new(), false, Config::default());
        app.document_mut().insert("x").unwrap();
        app.command("ai-run");
        assert!(matches!(
            &app.modal,
            Some(Modal::Settings(form)) if form.focus == crate::settings_form::SettingsForm::AI_ENABLED
        ));
        // Nothing listens on this port.
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let mut app = app_with_ai(format!("http://127.0.0.1:{port}/v1"));
        app.start_ai("x".into(), "p".into(), None);
        wait(&mut app);
        assert!(app.document().text().contains("127.0.0.1"));
        assert!(!app.document().is_dirty(), "an error note is not a draft");
    }

    #[test]
    fn closing_the_answer_tab_cancels_and_esc_cancels_in_place() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf);
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n");
            for _ in 0..500 {
                if s.write_all(b"data: {\"choices\":[{\"delta\":{\"content\":\"x\"}}]}\n\n")
                    .is_err()
                {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        });
        let mut app = app_with_ai(format!("http://127.0.0.1:{port}/v1"));
        app.start_ai("x".into(), "p".into(), None);
        std::thread::sleep(Duration::from_millis(60));
        app.poll_local_ai();
        app.handle(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
        wait(&mut app);
        assert!(app.document().text().starts_with('x'));
        assert!(!app.document().readonly);
    }

    #[test]
    fn fences_outgrow_backticks_inside_the_text() {
        assert_eq!(fenced("a"), "```\na\n```");
        assert_eq!(fenced("x ```` y"), "`````\nx ```` y\n`````");
    }
}
