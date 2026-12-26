//! Local AI: send a prompt (or a quick action on the selection) to a server
//! running on this computer or the local network and stream the answer
//! into a tab.
//!
//! One answer runs at a time, on its own thread (`guinea_llm::chat`); the
//! UI takes what arrived once per poll and appends it to the answer tab,
//! which stays read-only until the answer is complete and opens in the
//! Markdown review (F8 shows the source). Esc in that tab, Alt+Shift+R
//! again or closing the tab cancels. Sending the same prompt again reuses
//! its answer tab, so Guinea Note never turns into a chat.
//!
//! Every request carries a context (`ai_context.rs`): a short system prompt
//! for the job. The model's thinking never goes into the answer tab; with
//! F9 › Model thinking › Keep, F2 `ai-thinking` opens it in its own tab.
use super::*;
use crate::ai_context::{self, AiContext};
pub(crate) use crate::ai_progress::AiPhase;
use crate::ai_progress::{Activity, FRAME};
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
/// Thinking kept (or held until the stream shows it was the answer).
pub(crate) const MAX_THINKING: usize = 4 * 1024 * 1024;
/// The file name that makes an answer tab Markdown (never saved there).
const ANSWER_HINT: &str = "answer.md";

/// What an answer tab shows.
#[derive(Debug, Clone)]
pub(crate) struct AnswerTab {
    /// The prompt tab (or the tab a quick action read) it answers.
    pub source: Option<u64>,
    pub name: String,
    pub running: bool,
    pub model: String,
    /// The model's thinking, kept when F9 says Keep.
    pub thinking: Option<String>,
    /// Where a quick action's answer can go back (Alt+Shift+A).
    pub apply: Option<ApplyTarget>,
    /// The answer's revision when it finished: a later one means you
    /// edited it, so sending again opens a new tab instead of overwriting.
    pub finished: Option<u64>,
    /// The id of the context it was asked with (empty: not known).
    pub context: String,
    /// How long the whole answer took, in seconds.
    pub took: Option<f32>,
    /// No answer came: the tab says why instead.
    pub failed: bool,
    /// Something is missing from it.
    pub partial: Option<Partial>,
}

/// What is missing from an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Partial {
    /// It was cut at the length limit.
    Length,
    /// It was cancelled, or the server stopped in the middle.
    Stopped,
    /// The model was given only `read` of about `sent` tokens: the prompt is
    /// longer than its context, and the server cut it without a word.
    PromptCut { read: u64, sent: u64 },
}

impl Partial {
    /// `sent` is an estimate (a little high), so only a wide gap counts.
    fn of(finish: &guinea_llm::Finish, sent: usize) -> Option<Self> {
        let sent = sent as u64;
        if finish.truncated || finish.reason.as_deref() == Some("length") {
            Some(Self::Length)
        } else if finish.broken {
            Some(Self::Stopped)
        } else {
            finish
                .prompt_tokens
                .filter(|read| sent >= 1000 && read * 10 < sent * 6)
                .map(|read| Self::PromptCut { read, sent })
        }
    }

    /// The answer's header.
    pub(crate) fn title(self, vi: bool) -> String {
        match (self, vi) {
            (Self::PromptCut { read, sent }, true) => format!(
                "MODEL CHỈ ĐỌC {}/{} TOKEN",
                group_digits(read as usize, true),
                group_digits(sent as usize, true)
            ),
            (Self::PromptCut { read, sent }, false) => format!(
                "THE MODEL READ ONLY {}/{} TOKENS",
                group_digits(read as usize, false),
                group_digits(sent as usize, false)
            ),
            (_, true) => "TRẢ LỜI CHƯA TRỌN".into(),
            (_, false) => "ANSWER NOT COMPLETE".into(),
        }
    }

    /// The status bar's words when it ends.
    fn note(self, vi: bool) -> &'static str {
        match (self, vi) {
            (Self::Length, true) => "câu trả lời bị cắt ở giới hạn độ dài",
            (Self::Length, false) => "the answer was cut at the length limit",
            (Self::Stopped, true) => "server dừng giữa chừng, câu trả lời chưa trọn",
            (Self::Stopped, false) => "the server stopped in the middle of the answer",
            (Self::PromptCut { .. }, true) => {
                "prompt dài hơn ngữ cảnh của model: tăng context length của server hoặc gửi ít hơn"
            }
            (Self::PromptCut { .. }, false) => {
                "the prompt is longer than the model's context: raise the server's context length or send less"
            }
        }
    }
}

/// The text a quick action read: the answer replaces it on Alt+Shift+A,
/// only while that tab is still at the revision it was read at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ApplyTarget {
    pub tab: u64,
    pub revision: u64,
    /// Characters it read (the selection, or the whole file).
    pub range: std::ops::Range<usize>,
}

enum Update {
    Model(String),
    Started,
    /// Tokens of the prompt read, and all of them.
    Reading(u64, u64),
    Text(String),
    Thinking(String),
    AnswerWasThinking,
    ThinkingWasAnswer,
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
    /// What it answers, for the card shown until the first word comes.
    name: String,
    server: String,
    context: AiContext,
    /// Estimated tokens of the prompt and of the context's instructions.
    tokens: (usize, usize),
    /// The share of the prompt read, when the server says, and the share
    /// the bar shows on its way there.
    read: Option<f32>,
    read_shown: f32,
    keep_thinking: bool,
    /// Thinking so far (always held while streaming: a block may turn out
    /// to be the answer); dropped at the end unless kept.
    thinking: String,
    thinking_bytes: usize,
    last_note: Instant,
    /// The amounts the view shows: they follow twice a second, so the
    /// figures can be read while the text pours in.
    counted: (usize, usize),
    /// When the bar was last drawn.
    last_frame: Instant,
    /// This model's thinking came as plain text before: what arrives stays
    /// out of the view until its thinking ends or the answer is done.
    guarded: bool,
}

pub(crate) enum SettingsJob {
    Probe(Receiver<Vec<guinea_llm::Found>>),
    Test(Receiver<Result<(String, Duration), guinea_llm::Error>>),
}

/// One row of the quick actions dialog.
#[derive(Debug, Clone)]
pub struct QuickRow {
    pub label: String,
    /// The context it sends with.
    pub context: String,
    /// The instruction put before the text; `None`: typed in the row.
    pub instruction: Option<String>,
    /// A short line shown beside the label.
    pub about: String,
    /// The context asks the model not to think first (faster).
    pub fast: bool,
    /// The context this prompt is sent with now.
    pub current: bool,
}

/// Alt+Shift+R on a tab that is not a prompt (what to do with its text),
/// or F2 `ai-run-with` on a prompt tab (which context to send it with).
#[derive(Debug, Clone)]
pub struct QuickActions {
    pub selected: usize,
    /// The instruction typed for the custom row.
    pub custom: String,
    /// Characters of the selection (0: the whole file).
    pub selection: usize,
    /// Choosing a context for this prompt tab.
    pub prompt: Option<u64>,
    /// The name on its `context:` line that no context has.
    pub unknown: Option<String>,
    pub rows: Vec<QuickRow>,
}

/// Mouse ids of the rows.
pub const QUICK_ACTIONS: [&str; ai_context::MAX_CONTEXTS] = [
    "aiquick-0",
    "aiquick-1",
    "aiquick-2",
    "aiquick-3",
    "aiquick-4",
    "aiquick-5",
    "aiquick-6",
    "aiquick-7",
    "aiquick-8",
    "aiquick-9",
    "aiquick-10",
    "aiquick-11",
    "aiquick-12",
    "aiquick-13",
    "aiquick-14",
    "aiquick-15",
];

impl QuickActions {
    /// The quick actions on text: label, context, instruction (VI, EN).
    const TEXT: [(
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static str,
    ); 8] = [
        (
            "Tóm tắt",
            "Summarize",
            "summarize",
            "Tóm tắt nội dung dưới đây thật ngắn gọn, giữ các số liệu và tên riêng quan trọng.",
            "Summarize the content below briefly, keeping important figures and names.",
        ),
        (
            "Trích ý chính",
            "Extract key points",
            "summarize",
            "Liệt kê các ý chính của nội dung dưới đây thành gạch đầu dòng ngắn.",
            "List the key points of the content below as short bullet points.",
        ),
        (
            "Dịch sang tiếng Việt",
            "Translate to Vietnamese",
            "translate",
            "Dịch nội dung dưới đây sang tiếng Việt tự nhiên. Chỉ trả về bản dịch.",
            "Translate the content below into natural Vietnamese. Return only the translation.",
        ),
        (
            "Dịch sang tiếng Anh",
            "Translate to English",
            "translate",
            "Dịch nội dung dưới đây sang tiếng Anh tự nhiên. Chỉ trả về bản dịch.",
            "Translate the content below into natural English. Return only the translation.",
        ),
        (
            "Sửa câu chữ",
            "Proofread",
            "proofread",
            "Sửa chính tả, ngữ pháp và câu chữ của nội dung dưới đây, giữ nguyên ý. Chỉ trả về văn bản đã sửa.",
            "Correct the spelling, grammar and wording of the content below, keeping the meaning. Return only the corrected text.",
        ),
        (
            "Viết thành prompt",
            "Turn into a prompt",
            "prompt",
            "Viết nội dung dưới đây thành một prompt rõ ràng, đầy đủ cho AI.",
            "Turn the content below into a clear, complete prompt for an AI model.",
        ),
        (
            "Giải thích",
            "Explain",
            "explain",
            "Giải thích nội dung dưới đây bằng lời dễ hiểu.",
            "Explain the content below in plain words.",
        ),
        (
            "Sửa JSON lỗi",
            "Fix broken JSON",
            "data",
            "Sửa JSON dưới đây thành JSON hợp lệ, giữ nguyên dữ liệu. Chỉ trả về JSON đã sửa, không giải thích.",
            "Fix the JSON below so it is valid, keeping the data. Return only the fixed JSON, no explanation.",
        ),
    ];

    /// The rows on a tab's text: the quick actions, then a typed one.
    pub fn for_text(selection: usize, contexts: &[AiContext], locale: Locale) -> Self {
        let vi = locale == Locale::Vi;
        let context = |id: &str| ai_context::pick(contexts, id);
        let mut rows: Vec<QuickRow> = Self::TEXT
            .iter()
            .map(|(lvi, len, id, ivi, ien)| {
                let c = context(id);
                let label: String = (if vi { *lvi } else { *len }).into();
                let about = if vi {
                    format!("ngữ cảnh {}", c.name(locale))
                } else {
                    format!("context {}", c.name(locale))
                };
                QuickRow {
                    label,
                    context: (*id).into(),
                    instruction: Some((if vi { *ivi } else { *ien }).into()),
                    about,
                    fast: c.no_thinking,
                    current: false,
                }
            })
            .collect();
        rows.push(QuickRow {
            label: (if vi {
                "Tự gõ chỉ dẫn"
            } else {
                "Your own instruction"
            })
            .into(),
            context: ai_context::DEFAULT.into(),
            instruction: None,
            about: if vi {
                format!("ngữ cảnh {}", context(ai_context::DEFAULT).name(locale))
            } else {
                format!("context {}", context(ai_context::DEFAULT).name(locale))
            },
            fast: false,
            current: false,
        });
        Self {
            selected: 0,
            custom: String::new(),
            selection,
            prompt: None,
            unknown: None,
            rows,
        }
    }

    /// The rows for a prompt tab: every context, the current one first
    /// selected.
    pub fn for_prompt(tab: u64, contexts: &[AiContext], current: &str, locale: Locale) -> Self {
        let rows: Vec<QuickRow> = contexts
            .iter()
            .take(QUICK_ACTIONS.len())
            .map(|c| QuickRow {
                label: c.name(locale).to_string(),
                context: c.id.clone(),
                instruction: Some(String::new()),
                about: c.about(locale).to_string(),
                fast: c.no_thinking,
                current: c.id == current,
            })
            .collect();
        let selected = rows.iter().position(|r| r.context == current).unwrap_or(0);
        Self {
            selected,
            custom: String::new(),
            selection: 0,
            prompt: Some(tab),
            unknown: None,
            rows,
        }
    }

    pub fn is_custom(&self, index: usize) -> bool {
        self.rows
            .get(index)
            .is_some_and(|r| r.instruction.is_none())
    }

    /// The instruction sent before the text.
    pub fn instruction(&self) -> String {
        match self.rows.get(self.selected) {
            Some(QuickRow {
                instruction: Some(text),
                ..
            }) => text.clone(),
            _ => self.custom.trim().to_string(),
        }
    }
}

/// The answer as it goes back in place of `original`: without a code fence
/// wrapped around all of it, in the document's line breaks, and ending the
/// way `original` ended (with or without its line break).
fn applied_text(answer: &str, original: &str, ending: guinea_core::LineEnding) -> String {
    let answer = answer.replace("\r\n", "\n");
    let mut body = answer.trim_matches(|c: char| c == '\n' || c == ' ' || c == '\t');
    // A model often wraps the whole result in ```lang … ``` .
    let lines: Vec<&str> = body.lines().collect();
    if lines.len() >= 2 {
        let first = lines[0].trim_start();
        let fence: String = first
            .chars()
            .take_while(|&c| c == '`' || c == '~')
            .collect();
        let last = lines[lines.len() - 1].trim();
        let marks = fence.chars().all(|c| c == '`') || fence.chars().all(|c| c == '~');
        if fence.len() >= 3
            && marks
            && last.len() >= fence.len()
            && last
                .chars()
                .all(|c| c == fence.chars().next().unwrap_or('`'))
            && !lines[1..lines.len() - 1]
                .iter()
                .any(|l| l.trim_start().starts_with(fence.as_str()))
        {
            let start = body.find('\n').map_or(body.len(), |i| i + 1);
            let end = body.rfind('\n').unwrap_or(start).max(start);
            body = &body[start..end];
        }
    }
    let mut text = body.trim_end_matches(['\n', ' ', '\t']).to_string();
    // Keep the original's leading and trailing line breaks.
    let lead: String = original
        .chars()
        .take_while(|&c| c == '\n' || c == '\r')
        .collect();
    let tail: String = {
        let rest = &original[lead.len()..];
        let kept = rest.trim_end_matches(['\n', '\r']);
        rest[kept.len()..].to_string()
    };
    let newline = ending.newline();
    if newline != "\n" {
        text = text.replace('\n', newline);
    }
    format!("{lead}{text}{tail}")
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
    /// Built-in contexts with yours from `ai-contexts.toml`.
    pub(crate) fn contexts(&self) -> Vec<AiContext> {
        ai_context::all(&self.ai_contexts)
    }

    /// The context prompt tab `index` is sent with: its `context:` line,
    /// else F9's default context. `Err(name)` when it names one that does
    /// not exist (a typo, or one removed from `ai-contexts.toml`).
    pub(crate) fn named_context(&self, index: usize) -> Result<AiContext, String> {
        let list = self.contexts();
        // Only the front matter matters, and it is at the top: read the
        // first 8 KiB rather than the whole prompt (this runs per frame).
        let document = &self.tabs[index].document;
        let mut head = String::new();
        let _ = document.buffer().visit_chunks(
            0..document.buffer().len_chars().min(8 * 1024),
            &mut |chunk| {
                head.push_str(chunk);
                true
            },
        );
        let named = guinea_prompt::parse(&head, "").context;
        match named {
            Some(key) => ai_context::find(&list, &key).cloned().ok_or(key),
            None => Ok(ai_context::pick(&list, &self.config.ai.context)),
        }
    }

    /// Writes `context` into prompt tab `index` as its `context:` line, one
    /// Undo step: the choice is the prompt's own, so the bar, the next send
    /// and the saved file all agree. A read-only prompt keeps its text.
    fn set_prompt_context(&mut self, index: usize, context: &str) {
        let same = self
            .named_context(index)
            .is_ok_and(|current| current.id == context);
        if same || self.tabs[index].ai_action.is_some() {
            return;
        }
        let document = &mut self.tabs[index].document;
        if document.readonly {
            return;
        }
        let text = document.text();
        let Some((range, with)) = guinea_prompt::set_context(&text, context) else {
            return;
        };
        let chars = |bytes: usize| text[..bytes].chars().count();
        let (start, end) = (chars(range.start), chars(range.end));
        let added = with.chars().count();
        // The caret stays with the words it was at.
        let moved = |at: usize| {
            if at >= end {
                at + added - (end - start)
            } else {
                at.min(start)
            }
        };
        let selection = document.selection();
        document.break_typing();
        if document.replace_range(start..end, &with).is_ok() {
            let _ = document.select(moved(selection.anchor), moved(selection.head));
        }
        document.break_typing();
        self.tabs[index].follow_cursor = true;
        self.redraw = true;
    }

    /// The tab at the other end of the active one's AI link: an answer's
    /// prompt (or the text a quick action read), or the newest answer to the
    /// active tab.
    pub(crate) fn ai_link_target(&self) -> Option<usize> {
        let tab = &self.tabs[self.active];
        if let Some(answer) = tab.local_ai.as_deref() {
            let source = answer.source?;
            return self.tabs.iter().position(|t| t.id == source);
        }
        self.tabs.iter().rposition(|t| {
            t.local_ai
                .as_deref()
                .is_some_and(|a| a.source == Some(tab.id))
        })
    }

    /// F2 `ai-link` (Alt+Shift+G): go to the prompt from its answer and back.
    pub(super) fn ai_link(&mut self) {
        match self.ai_link_target() {
            Some(index) => self.active = index,
            None => {
                self.message = self
                    .config
                    .language
                    .tr("No AI answer is linked to this tab; Alt+Shift+R asks for one")
                    .into_owned();
            }
        }
        self.redraw = true;
    }

    /// Alt+Shift+R (F2 `ai-run`): cancel a running answer, send a prompt
    /// tab, or offer quick actions on any other tab.
    pub(super) fn ai_run(&mut self) {
        if self.ai_job.is_some() {
            self.cancel_ai();
            return;
        }
        if self.answer_source_prompt() {
            self.send_prompt_to_ai(None);
            return;
        }
        // A quick action that got no answer: back to its text, not to the
        // words that say why.
        if self.tabs[self.active]
            .local_ai
            .as_deref()
            .is_some_and(|answer| answer.failed)
            && let Some(source) = self.ai_link_target()
        {
            self.active = source;
        }
        if self.is_prompt_tab(self.active) {
            self.send_prompt_to_ai(None);
        } else {
            self.open_quick_actions();
        }
    }

    /// From an answer tab: go to the prompt it answers, if still open.
    fn answer_source_prompt(&mut self) -> bool {
        let source = self.tabs[self.active]
            .local_ai
            .as_ref()
            .and_then(|a| a.source);
        if let Some(index) = source.and_then(|id| self.tabs.iter().position(|t| t.id == id))
            && self.is_prompt_tab(index)
        {
            self.active = index;
            return true;
        }
        false
    }

    /// F2 `ai-run-with`: choose the context, then send this prompt (on
    /// other tabs, the quick actions).
    pub(super) fn ai_run_with(&mut self) {
        if self.ai_job.is_some() {
            self.cancel_ai();
            return;
        }
        self.answer_source_prompt();
        if !self.is_prompt_tab(self.active) {
            self.open_quick_actions();
            return;
        }
        if !self.ai_ready() {
            return;
        }
        self.choose_prompt_context();
    }

    /// Opens the context picker for the active prompt tab.
    fn choose_prompt_context(&mut self) {
        let named = self.named_context(self.active);
        let current = match &named {
            Ok(context) => context.id.as_str(),
            Err(_) => "",
        };
        let mut quick = QuickActions::for_prompt(
            self.tabs[self.active].id,
            &self.contexts(),
            current,
            self.config.language,
        );
        quick.unknown = named.err();
        self.modal = Some(Modal::AiQuick(Box::new(quick)));
        self.redraw = true;
    }

    /// F2 `ai-thinking`: the kept thinking of this answer in its own tab.
    pub(super) fn show_ai_thinking(&mut self) {
        let vi = self.config.language == Locale::Vi;
        let Some(answer) = self.tabs[self.active].local_ai.as_ref() else {
            self.message = if vi {
                "Hãy mở một tab câu trả lời AI trước".into()
            } else {
                "Open an AI answer tab first".into()
            };
            return;
        };
        let Some(thinking) = answer.thinking.clone() else {
            self.message = if self.config.ai.show_thinking {
                if vi {
                    "Câu trả lời này không có phần suy nghĩ".into()
                } else {
                    "This answer has no thinking".into()
                }
            } else if vi {
                "Phần suy nghĩ không được giữ; chọn Giữ trong F9 › AI local".into()
            } else {
                "Thinking is not kept; choose Keep in F9 › Local AI".into()
            };
            return;
        };
        let title = format!(
            "{} · {}",
            if vi { "Suy nghĩ" } else { "Thinking" },
            answer.name
        );
        let mut document = Document::from_text("");
        let _ = document.insert(&thinking);
        let _ = document.select(0, 0);
        document.mark_saved();
        document.readonly = true;
        document.name_hint = Some(ANSWER_HINT.into());
        let mut tab = Tab::new(document);
        tab.title_override = Some(title);
        self.tabs.push(tab);
        self.active = self.tabs.len() - 1;
        self.redraw = true;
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

    /// Sends the active prompt tab with `context` (else its own), asking
    /// for missing values first.
    pub(super) fn send_prompt_to_ai(&mut self, context: Option<String>) {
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
                vars.send_context = context;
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
        let list = self.contexts();
        let context = match context {
            Some(key) => ai_context::pick(&list, &key),
            None => match self.named_context(index) {
                Ok(context) => context,
                // Its `context:` line names none there is: ask, rather than
                // answer with another one unsaid.
                Err(_) => {
                    self.choose_prompt_context();
                    return;
                }
            },
        };
        let source = self.tabs[index].id;
        self.start_ai(rendered.text, prompt.name.clone(), Some(source), &context);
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
        let quick = QuickActions::for_text(selection, &self.contexts(), self.config.language);
        self.modal = Some(Modal::AiQuick(Box::new(quick)));
        self.redraw = true;
    }

    pub(super) fn quick_action_key(&mut self, mut quick: Box<QuickActions>, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let rows = quick.rows.len().max(1);
        let typing = quick.is_custom(quick.selected);
        match key.code {
            KeyCode::Esc => {
                self.message = "Cancelled".into();
                return;
            }
            KeyCode::Enter => {
                self.run_quick_action(&quick);
                return;
            }
            // Only choose; Alt+Shift+R sends it later.
            KeyCode::Char(' ') if quick.prompt.is_some() => {
                self.run_quick_action_with(&quick, false);
                return;
            }
            KeyCode::Up | KeyCode::BackTab => quick.selected = (quick.selected + rows - 1) % rows,
            KeyCode::Down | KeyCode::Tab => quick.selected = (quick.selected + 1) % rows,
            KeyCode::Home if !typing => quick.selected = 0,
            KeyCode::End if !typing => quick.selected = rows - 1,
            KeyCode::Backspace if typing => {
                quick.custom.pop();
            }
            KeyCode::Char(ch) if typing && !ctrl && !alt => {
                if quick.custom.len() < 4096 {
                    quick.custom.push(ch);
                }
            }
            KeyCode::Char(digit @ '1'..='9') if !ctrl && !alt => {
                let index = (digit as u8 - b'1') as usize;
                if index < quick.rows.len() {
                    quick.selected = index;
                    if !quick.is_custom(index) {
                        self.run_quick_action(&quick);
                        return;
                    }
                }
            }
            _ => {}
        }
        self.modal = Some(Modal::AiQuick(quick));
        self.redraw = true;
    }

    pub(super) fn run_quick_action(&mut self, quick: &QuickActions) {
        self.run_quick_action_with(quick, true);
    }

    /// Runs the chosen row; for a prompt, `send: false` only makes the
    /// context the prompt's.
    fn run_quick_action_with(&mut self, quick: &QuickActions, send: bool) {
        let Some(row) = quick.rows.get(quick.selected).cloned() else {
            return;
        };
        if let Some(tab) = quick.prompt {
            if let Some(index) = self.tabs.iter().position(|t| t.id == tab) {
                self.active = index;
                self.set_prompt_context(index, &row.context);
                if send {
                    self.send_prompt_to_ai(Some(row.context));
                } else {
                    self.message = if self.config.language == Locale::Vi {
                        format!("Prompt này dùng ngữ cảnh {} · Alt+Shift+R chạy", row.label)
                    } else {
                        format!(
                            "This prompt uses the {} context · Alt+Shift+R runs it",
                            row.label
                        )
                    };
                }
            }
            return;
        }
        let instruction = quick.instruction();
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
        let name = format!("{} · {what}", row.label);
        let source = Some(tab.id);
        let target = ApplyTarget {
            tab: tab.id,
            revision: document.revision(),
            range: if document.selection().range().is_empty() {
                0..document.buffer().len_chars()
            } else {
                document.selection().range()
            },
        };
        let prompt = format!("{instruction}\n\n{}", fenced(&text));
        let context = ai_context::pick(&self.contexts(), &row.context);
        self.start_ai(prompt, name, source, &context);
        // Started (not refused): its answer can replace what it read.
        let started = self.tabs[self.active].id;
        if self.ai_job.as_ref().is_some_and(|job| job.tab == started)
            && let Some(answer) = self.tabs[self.active].local_ai.as_mut()
        {
            answer.apply = Some(target);
        }
    }

    /// Whether Alt+Shift+A can put the active tab's answer back now: the
    /// answer is done and the text it read is still there, unchanged.
    pub(crate) fn ai_apply_ready(&self) -> bool {
        self.ai_apply_refusal().is_none()
    }

    fn ai_apply_refusal(&self) -> Option<&'static str> {
        let tab = &self.tabs[self.active];
        let Some(answer) = tab.local_ai.as_deref() else {
            return Some("Not an AI answer tab; Alt+Shift+R on a selection starts one");
        };
        let Some(target) = &answer.apply else {
            // A quick action's answer after it was put back, or reopened
            // from the previous session.
            let prompt = answer.source.is_none_or(|id| {
                self.tabs
                    .iter()
                    .position(|t| t.id == id)
                    .is_none_or(|index| self.is_prompt_tab(index))
            });
            return Some(if prompt {
                "This answer came from a prompt tab; there is no text to replace"
            } else {
                "This answer has no text to replace any more; send it again"
            });
        };
        if answer.running {
            return Some("The local AI is still answering; Esc cancels");
        }
        if tab.document.buffer().len_chars() == 0 {
            return Some("The answer is empty");
        }
        if matches!(answer.partial, Some(Partial::Length | Partial::Stopped)) {
            return Some("The answer is not complete; send it again");
        }
        let Some(source) = self.tabs.iter().find(|t| t.id == target.tab) else {
            return Some("The tab this answer was made from is closed");
        };
        if source.document.revision() != target.revision {
            return Some("The original text changed after it was sent; send it again");
        }
        if source.ai_action.is_some() || source.document.readonly || source.large.is_some() {
            return Some("The original tab is read-only now");
        }
        None
    }

    /// F2 `ai-apply` (Alt+Shift+A) in an answer tab: the answer replaces
    /// the text the quick action read, as one Undo step in that tab.
    pub(super) fn ai_apply(&mut self) {
        if let Some(reason) = self.ai_apply_refusal() {
            self.message = self.config.language.tr(reason).into_owned();
            self.redraw = true;
            return;
        }
        let answer_tab = &self.tabs[self.active];
        let target = answer_tab
            .local_ai
            .as_ref()
            .and_then(|a| a.apply.clone())
            .expect("checked above");
        let answer = answer_tab.document.text();
        let Some(index) = self.tabs.iter().position(|t| t.id == target.tab) else {
            return;
        };
        let document = &mut self.tabs[index].document;
        let original = document
            .buffer()
            .slice(target.range.clone())
            .unwrap_or_default();
        let text = applied_text(&answer, &original, document.line_ending());
        let start = target.range.start;
        document.break_typing();
        let result = document.replace_range(target.range, &text);
        document.break_typing();
        if let Err(error) = result {
            self.fail(error.to_string());
            return;
        }
        let end = start + text.chars().count();
        let _ = document.select(start, end);
        // The answer stays, but it no longer matches what is there now.
        if let Some(answer) = self.tabs[self.active].local_ai.as_mut() {
            answer.apply = None;
        }
        self.active = index;
        if self.tabs[index].review.mode == crate::review::ViewMode::Review {
            self.tabs[index].review.mode = crate::review::ViewMode::Source;
        }
        self.tabs[index].follow_cursor = true;
        self.message = self
            .config
            .language
            .tr("Replaced with the AI answer · Ctrl+Z undoes it")
            .into_owned();
        self.redraw = true;
    }

    /// Starts streaming an answer into the answer tab for `source`.
    pub(super) fn start_ai(
        &mut self,
        prompt: String,
        name: String,
        source: Option<u64>,
        context: &AiContext,
    ) {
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
            system: Some(context.system.clone()),
            prompt,
            temperature: context.temperature.or(ai.temperature),
            max_tokens: (ai.max_tokens > 0).then_some(ai.max_tokens),
            no_thinking: context.no_thinking,
            progress: true,
            merge_system: false,
            usage: true,
        };
        let tokens = (
            guinea_prompt::estimate_tokens(&request.prompt),
            guinea_prompt::estimate_tokens(&context.system),
        );
        let server = endpoint.to_string();
        let server = server.trim_start_matches("http://");
        let server = server.split('/').next().unwrap_or(server).to_string();
        // The answer tab: this source's earlier one, or a new tab.
        let mut tab = Tab::new(answer_document());
        tab.title_override = Some(format!("AI · {name}"));
        tab.review.mode = crate::review::ViewMode::Review;
        tab.review.start_growing();
        tab.local_ai = Some(Box::new(AnswerTab {
            source,
            name: name.clone(),
            running: true,
            model: ai.model.clone(),
            thinking: None,
            apply: None,
            finished: None,
            context: context.id.clone(),
            took: None,
            failed: false,
            partial: None,
        }));
        // Only an answer left as it came: one you edited or saved stays.
        let reuse = source.and_then(|source| {
            self.tabs.iter().position(|t| {
                t.local_ai.as_ref().is_some_and(|a| {
                    a.source == Some(source)
                        && a.name == name
                        && a.finished == Some(t.document.revision())
                        && t.document.path.is_none()
                })
            })
        });
        let id = tab.id;
        match reuse {
            Some(index) => {
                // Keep the view the reader chose for this answer last time.
                tab.review.mode = self.tabs[index].review.mode;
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
                        guinea_llm::Event::Reading { read, total } => Update::Reading(read, total),
                        guinea_llm::Event::Text(text) => Update::Text(text),
                        guinea_llm::Event::Thinking(text) => Update::Thinking(text),
                        guinea_llm::Event::AnswerWasThinking => Update::AnswerWasThinking,
                        guinea_llm::Event::ThinkingWasAnswer => Update::ThinkingWasAnswer,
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
            name,
            server,
            context: context.clone(),
            tokens,
            read: None,
            read_shown: 0.0,
            keep_thinking: ai.show_thinking,
            thinking: String::new(),
            thinking_bytes: 0,
            last_note: Instant::now(),
            counted: (0, 0),
            last_frame: Instant::now(),
            guarded: !context.no_thinking && self.ai_plain_thinkers.contains(&self.config.ai.model),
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

    /// Whether the text arriving in tab `id` stays out of its view for now.
    pub(super) fn ai_guarded(&self, id: u64) -> bool {
        self.ai_job
            .as_ref()
            .is_some_and(|job| job.tab == id && job.guarded)
    }

    /// What the answer streaming into the active tab is doing: its view
    /// shows it over the text, with a loading bar.
    pub(crate) fn ai_activity(&self) -> Option<Activity> {
        let job = self.ai_job.as_ref()?;
        if job.tab != self.tabs[self.active].id {
            return None;
        }
        let phase = match (job.answering.is_some(), job.thinking_bytes > 0) {
            (true, _) if job.guarded => AiPhase::Thinking,
            (true, _) => AiPhase::Answering,
            (false, true) => AiPhase::Thinking,
            (false, false) => AiPhase::Waiting,
        };
        Some(Activity {
            phase,
            elapsed: job.started.elapsed(),
            read: job.read.map(|_| job.read_shown),
            thinking: job.counted.0,
            bytes: job.counted.1,
            thought: job.thinking_bytes > 0,
            name: job.name.clone(),
            model: job.model.clone(),
            server: job.server.clone(),
            context: job.context.name(self.config.language).to_string(),
            about: job.context.about(self.config.language).to_string(),
            tokens: job.tokens,
        })
    }

    /// Whether the view (not the raw text) of the running answer is on
    /// screen, in the active pane or beside it.
    fn ai_view_shown(&self) -> bool {
        let Some(job) = &self.ai_job else {
            return false;
        };
        let beside = self.hits.other_pane.width > 0
            && self
                .split
                .as_ref()
                .is_some_and(|split| split.other == job.tab);
        self.tabs.iter().enumerate().any(|(index, tab)| {
            tab.id == job.tab
                && (index == self.active || beside)
                && tab.review.mode != crate::review::ViewMode::Source
        })
    }

    /// How long the event loop may wait while an answer streams or F9 checks
    /// a server: exactly until the loading bar's next frame when it shows,
    /// so frames come evenly; otherwise often enough for the text.
    pub fn ai_pause(&self) -> Duration {
        match &self.ai_job {
            Some(job) if self.ai_view_shown() => FRAME
                .saturating_sub(job.last_frame.elapsed())
                .max(Duration::from_millis(1)),
            _ => Duration::from_millis(40),
        }
    }

    fn ai_progress_note(&mut self) {
        let shown = self.ai_view_shown();
        let Some(job) = &self.ai_job else {
            return;
        };
        let vi = self.config.language == Locale::Vi;
        if shown {
            // The view over the answer says the rest.
            self.message = if vi {
                "AI local đang chạy · Esc hủy · Alt+Shift+G về prompt".into()
            } else {
                "The local AI is at work · Esc cancels · Alt+Shift+G to the prompt".into()
            };
            return;
        }
        let model = if job.model.is_empty() {
            "…".to_string()
        } else {
            job.model.clone()
        };
        let context = job.context.name(self.config.language);
        let tokens = job.tokens.0 + job.tokens.1;
        let seconds = job.started.elapsed().as_secs();
        let thinking = job.thinking_bytes > 0;
        self.message = match (job.answering.is_some(), thinking, vi) {
            (false, false, true) => format!(
                "AI local · {model} · {context} · đang chờ trả lời (model có thể đang nạp) · {seconds} giây · ~{} token gửi · Esc hủy",
                group_digits(tokens, true)
            ),
            (false, false, false) => format!(
                "Local AI · {model} · {context} · waiting for the answer (the model may be loading) · {seconds} s · ~{} tokens sent · Esc cancels",
                group_digits(tokens, false)
            ),
            (false, true, true) => format!(
                "AI local · {model} · {context} · model đang suy nghĩ (ẩn) · {} · {seconds} giây · Esc hủy",
                size_text(job.thinking_bytes)
            ),
            (false, true, false) => format!(
                "Local AI · {model} · {context} · the model is thinking (hidden) · {} · {seconds} s · Esc cancels",
                size_text(job.thinking_bytes)
            ),
            (true, _, true) => format!(
                "AI local · {model} · {context} · đang trả lời · {} · {seconds} giây · Esc hủy",
                size_text(job.bytes)
            ),
            (true, _, false) => format!(
                "Local AI · {model} · {context} · answering · {} · {seconds} s · Esc cancels",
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
        let beside = self.hits.other_pane.width > 0
            && self
                .split
                .as_ref()
                .is_some_and(|split| split.other == job.tab);
        let phase = |job: &Job| {
            (
                job.answering.is_some(),
                job.thinking_bytes > 0,
                job.model.len(),
            )
        };
        let phase_before = phase(job);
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
                Ok(Update::Reading(read, total)) => {
                    job.read = Some(read as f32 / total.max(1) as f32);
                }
                Ok(Update::Thinking(part)) => {
                    job.thinking_bytes += part.len();
                    if job.thinking.len() + part.len() <= MAX_THINKING {
                        job.thinking.push_str(&part);
                    }
                    changed = true;
                }
                Ok(Update::Text(part)) => {
                    job.answering.get_or_insert_with(Instant::now);
                    job.bytes += part.len();
                    text.push_str(&part);
                    changed = true;
                }
                Ok(Update::AnswerWasThinking) => {
                    // What streamed as the answer was thinking: take it out.
                    let document = &mut self.tabs[index].document;
                    let mut shown = document.text();
                    shown.push_str(&std::mem::take(&mut text));
                    job.thinking_bytes += shown.len();
                    if job.thinking.len() + shown.len() <= MAX_THINKING {
                        job.thinking.push_str(&shown);
                    }
                    *document = answer_document();
                    self.tabs[index].review.start_growing();
                    job.bytes = 0;
                    job.answering = None;
                    // Its next answers keep this out of the view from the
                    // start (at most one entry per model used).
                    if !self.ai_plain_thinkers.contains(&self.config.ai.model) {
                        self.ai_plain_thinkers.push(self.config.ai.model.clone());
                    }
                    job.guarded = false;
                    changed = true;
                }
                Ok(Update::ThinkingWasAnswer) => {
                    // A block that looked like thinking never closed: it
                    // was the answer.
                    let held = std::mem::take(&mut job.thinking);
                    job.thinking_bytes = 0;
                    job.answering.get_or_insert_with(Instant::now);
                    job.bytes += held.len();
                    text.push_str(&held);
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
        let phase_changed = phase(job) != phase_before;
        let grew = !text.is_empty();
        if grew {
            append(&mut self.tabs[index].document, &text);
        }
        // Redraw only what is on screen: the raw text when the editor shows
        // this tab, the loading bar when its view does. An answer in another
        // tab costs the tab being typed in nothing but the status note.
        let here = index == self.active || beside;
        let mode = self.tabs[index].review.mode;
        let editor_shown = here && mode != crate::review::ViewMode::Review;
        let view_shown = here && mode != crate::review::ViewMode::Source;
        let since = job.last_frame.elapsed();
        if view_shown && since >= FRAME {
            job.last_frame = Instant::now();
            if let Some(read) = job.read {
                // Batches of the prompt come in leaps; the bar walks there.
                let part = 1.0 - (-since.as_secs_f32() / 0.15).exp();
                job.read_shown += (read - job.read_shown) * part;
            }
            self.redraw = true;
        }
        if (grew && editor_shown) || (phase_changed && here) {
            self.redraw = true;
        }
        // The status note follows the title over the view at once when the
        // model starts answering; otherwise twice a second is enough, and
        // once a second when nothing comes: the time shows it is not stuck.
        let quiet = job.last_note.elapsed();
        if (changed && (phase_changed || quiet >= Duration::from_millis(500)))
            || quiet >= Duration::from_secs(1)
        {
            job.last_note = Instant::now();
            job.counted = (job.thinking_bytes, job.bytes);
            self.ai_progress_note();
            self.redraw = true;
        }
        if let Some(result) = done {
            self.finish_ai(index, result);
        }
    }

    /// Says in answer tab `index` why there is no answer and what to do.
    fn no_answer(&mut self, index: usize, why: &str) {
        let next = if self.config.language == Locale::Vi {
            "- **Alt+Shift+R** gửi lại\n- **Alt+Shift+G** về prompt để sửa\n- **F9 › 4 AI local** chọn server hoặc model khác\n"
        } else {
            "- **Alt+Shift+R** sends it again\n- **Alt+Shift+G** goes to the prompt to edit it\n- **F9 › 4 Local AI** has the server and the model\n"
        };
        let tab = &mut self.tabs[index];
        let _ = tab.document.insert(&format!("{why}\n\n{next}"));
        let _ = tab.document.select(0, 0);
        tab.document.mark_saved();
        if let Some(answer) = &mut tab.local_ai {
            answer.failed = true;
            answer.apply = None;
        }
    }

    fn finish_ai(&mut self, index: usize, result: Result<guinea_llm::Finish, guinea_llm::Error>) {
        let Some(job) = self.ai_job.take() else {
            return;
        };
        if job.guarded {
            // It did not think in plain text this time.
            let model = &self.config.ai.model;
            self.ai_plain_thinkers.retain(|m| m != model);
        }
        let vi = self.config.language == Locale::Vi;
        let tab = &mut self.tabs[index];
        // One clean, editable draft: a single undo step holds the answer
        // (without the blank lines a model leaves after its thinking).
        let text = tab.document.text();
        let text = text.trim_start_matches(['\r', '\n']).to_string();
        let caret = tab.document.cursor().min(text.chars().count());
        let mut document = Document::from_text("");
        let _ = document.insert(&text);
        let _ = document.select(caret, caret);
        document.name_hint = Some(ANSWER_HINT.into());
        let empty = text.is_empty();
        tab.document = document;
        tab.review.stop_growing();
        tab.syntax = Default::default();
        tab.wrap_cache = Default::default();
        let hidden = job.thinking_bytes;
        if let Some(answer) = &mut tab.local_ai {
            answer.running = false;
            answer.took = Some(job.started.elapsed().as_secs_f32());
            answer.thinking =
                (job.keep_thinking && !job.thinking.is_empty()).then(|| job.thinking.clone());
        }
        let partial = match &result {
            Ok(finish) if !empty => Partial::of(finish, job.tokens.0 + job.tokens.1),
            Err(_) if !empty => Some(Partial::Stopped),
            _ => None,
        };
        if let Some(answer) = &mut self.tabs[index].local_ai {
            answer.partial = partial;
        }
        let seconds = job.started.elapsed().as_secs_f32();
        let model = format!("{} · {}", job.model, job.context.name(self.config.language));
        let apply = self.tabs[index]
            .local_ai
            .as_ref()
            .is_some_and(|a| a.apply.is_some());
        // A word about the thinking that was left out of the tab.
        let thinking_note = match (hidden > 0, job.keep_thinking, vi) {
            (false, _, _) => String::new(),
            (true, true, true) => format!(
                " · đã ẩn {} suy nghĩ (F2 ai-thinking để xem)",
                size_text(hidden)
            ),
            (true, true, false) => format!(
                " · {} of thinking hidden (F2 ai-thinking shows it)",
                size_text(hidden)
            ),
            (true, false, true) => format!(" · đã bỏ {} suy nghĩ", size_text(hidden)),
            (true, false, false) => format!(" · {} of thinking left out", size_text(hidden)),
        };
        self.message = match result {
            Ok(finish) if empty => {
                let limit = finish.truncated || finish.reason.as_deref() == Some("length");
                let message = match (limit && hidden > 0, vi) {
                    (true, true) => "Model dùng hết giới hạn độ dài để suy nghĩ, chưa kịp trả lời",
                    (true, false) => {
                        "The model used up its length limit thinking, before an answer"
                    }
                    (false, true) => "Model không trả lời chữ nào",
                    (false, false) => "The model gave no answer",
                };
                self.no_answer(index, message);
                self.error_message = Some(message.into());
                message.into()
            }
            Ok(finish) => {
                let cut = partial.map(|partial| partial.note(vi));
                match (vi, cut) {
                    // The key to put it back comes early: a narrow status
                    // line cuts the end.
                    (true, None) if apply => format!(
                        "AI local · xong · Alt+Shift+A thay vào bản gốc · {model} · {seconds:.1} giây · {}{thinking_note}",
                        size_text(finish.bytes)
                    ),
                    (false, None) if apply => format!(
                        "Local AI · done · Alt+Shift+A puts it back in place · {model} · {seconds:.1} s · {}{thinking_note}",
                        size_text(finish.bytes)
                    ),
                    (true, None) => format!(
                        "AI local · {model} · xong sau {seconds:.1} giây · {}{thinking_note} · Ctrl+S để lưu",
                        size_text(finish.bytes)
                    ),
                    (false, None) => format!(
                        "Local AI · {model} · done in {seconds:.1} s · {}{thinking_note} · Ctrl+S saves",
                        size_text(finish.bytes)
                    ),
                    (true, Some(note)) => format!(
                        "AI local · {note} · {model} · {}{thinking_note}",
                        size_text(finish.bytes)
                    ),
                    (false, Some(note)) => format!(
                        "Local AI · {note} · {model} · {}{thinking_note}",
                        size_text(finish.bytes)
                    ),
                }
            }
            Err(guinea_llm::Error::Cancelled) if empty => {
                let message = if vi {
                    "Đã hủy trước khi có câu trả lời"
                } else {
                    "Cancelled before an answer came"
                };
                self.no_answer(index, message);
                message.into()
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
                    self.no_answer(index, &message);
                }
                // Red on the status bar, wherever you are by now.
                self.error_message = Some(message.clone());
                message
            }
        };
        let tab = &mut self.tabs[index];
        let revision = tab.document.revision();
        if let Some(answer) = &mut tab.local_ai {
            answer.finished = Some(revision);
        }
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
            if row as u8 == SettingsForm::ABOUT {
                self.open_update(Some(form));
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
            if index >= quick.rows.len() {
                self.modal = Some(Modal::AiQuick(quick));
                return;
            }
            quick.selected = index;
            if !quick.is_custom(index) {
                self.run_quick_action(&quick);
                return;
            }
        } else if action == "aiquick-choose" {
            self.run_quick_action_with(&quick, false);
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
                    no_thinking: true,
                    ..Default::default()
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

/// An empty, read-only Markdown answer. It keeps one Undo step: the text
/// streams in hundreds of small pieces and becomes one clean draft at the end.
fn answer_document() -> Document {
    let mut document = Document::from_text("");
    document.readonly = true;
    document.name_hint = Some(ANSWER_HINT.into());
    document.set_history_limits(guinea_core::HistoryLimits {
        max_transactions: 1,
        max_edit_bytes: 0,
    });
    document
}

/// Makes a tab the previous session kept an AI answer again: Markdown, and
/// overwritten by the next send only while it is as it came. The text a quick
/// action read may have changed since, so its answer is no longer put back.
pub(super) fn restore_answer(tab: &mut Tab, answer: crate::session::Answer) {
    tab.document.name_hint = Some(ANSWER_HINT.into());
    let revision = tab.document.revision();
    tab.local_ai = Some(Box::new(AnswerTab {
        source: None,
        name: answer.name,
        running: false,
        model: answer.model,
        thinking: None,
        apply: None,
        finished: answer.untouched.then_some(revision),
        context: answer.context,
        took: answer.took,
        failed: false,
        partial: None,
    }));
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

pub(crate) fn size_text(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// Layout audit: makes `tab` a finished answer, of a quick action that can
/// go back in place of `target` when there is one.
#[cfg(test)]
pub(crate) fn fake_answer(tab: &mut Tab, target: Option<ApplyTarget>) {
    tab.local_ai = Some(Box::new(AnswerTab {
        source: target.as_ref().map(|t| t.tab),
        name: "Sửa câu chữ".into(),
        running: false,
        model: "qwen3-4b".into(),
        thinking: None,
        apply: target,
        finished: None,
        context: "proofread".into(),
        took: Some(12.4),
        failed: false,
        partial: None,
    }));
}

/// Layout audit and tests: makes the active tab an answer that is still
/// streaming (`phase`), with the loading bar `elapsed` into its run.
#[cfg(test)]
pub(crate) fn fake_streaming(app: &mut App, phase: AiPhase, elapsed: Duration) {
    let (tx, rx) = mpsc::channel();
    // No worker: the answer never ends (a dropped sender would end it).
    std::mem::forget(tx);
    let tab = &mut app.tabs[app.active];
    tab.review.start_growing();
    tab.local_ai = Some(Box::new(AnswerTab {
        source: None,
        name: "p".into(),
        running: true,
        model: "qwen3-4b".into(),
        thinking: None,
        apply: None,
        finished: None,
        context: ai_context::DEFAULT.into(),
        took: None,
        failed: false,
        partial: None,
    }));
    app.ai_job = Some(Job {
        tab: tab.id,
        cancel: Arc::new(AtomicBool::new(false)),
        rx,
        started: Instant::now() - elapsed,
        answering: (phase == AiPhase::Answering).then(Instant::now),
        bytes: 2400,
        model: "qwen3-4b".into(),
        name: "Hỏi đáp".into(),
        server: "127.0.0.1:1234".into(),
        context: ai_context::builtins().remove(0),
        tokens: (12, 42),
        read: None,
        read_shown: 0.0,
        keep_thinking: false,
        thinking: String::new(),
        thinking_bytes: usize::from(phase == AiPhase::Thinking) * 800,
        last_note: Instant::now(),
        counted: (
            usize::from(phase == AiPhase::Thinking) * 800,
            usize::from(phase == AiPhase::Answering) * 2400,
        ),
        last_frame: Instant::now(),
        guarded: false,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// A one-shot local server answering with `events` as SSE.
    fn server(events: Vec<&'static str>) -> String {
        server_seeing(events).0
    }

    /// The same, also handing over the request it read.
    fn server_seeing(events: Vec<&'static str>) -> (String, mpsc::Receiver<String>) {
        let (tx, rx) = mpsc::channel();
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
            let _ = tx.send(String::from_utf8_lossy(&got).to_string());
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n")
                .unwrap();
            for event in events {
                s.write_all(format!("data: {event}\n\n").as_bytes())
                    .unwrap();
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        (format!("http://127.0.0.1:{port}/v1"), rx)
    }

    fn default_context() -> AiContext {
        ai_context::builtins().remove(0)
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

    fn alt_shift(app: &mut App, ch: char) {
        app.handle(Event::Key(KeyEvent::new(
            KeyCode::Char(ch),
            KeyModifiers::ALT | KeyModifiers::SHIFT,
        )));
    }

    #[test]
    fn a_quick_action_answer_replaces_the_selection_as_one_undo_step() {
        let endpoint = server(vec![
            r#"{"choices":[{"delta":{"content":"```text\nXin chào thế giới\n```"}}]}"#,
            r#"{"choices":[{"delta":{"content":""},"finish_reason":"stop"}]}"#,
            "[DONE]",
        ]);
        let mut app = app_with_ai(endpoint);
        app.document_mut()
            .insert("đầu\nxin chao the gioi\ncuối\n")
            .unwrap();
        // Select the middle line with its line break.
        app.document_mut().select(4, 22).unwrap();
        let source = app.tabs[app.active].id;
        app.command("ai-run");
        app.handle(Event::Key(KeyEvent::new(
            KeyCode::Char('5'),
            KeyModifiers::NONE,
        )));
        assert!(!app.ai_apply_ready(), "not while it streams");
        wait(&mut app);
        assert!(app.ai_apply_ready());
        alt_shift(&mut app, 'A');
        assert_eq!(
            app.tabs[app.active].id, source,
            "back on the original: {}",
            app.message
        );
        assert_eq!(
            app.document().text(),
            "đầu\nXin chào thế giới\ncuối\n",
            "fence dropped, line break kept"
        );
        assert_eq!(app.document().selected_text(), "Xin chào thế giới\n");
        assert_eq!(
            app.tabs[app.active].review.mode,
            crate::review::ViewMode::Source
        );
        app.document_mut().undo().unwrap();
        assert_eq!(app.document().text(), "đầu\nxin chao the gioi\ncuối\n");
        // Used once: the answer no longer matches what is there.
        let answer = app.tabs.iter().position(|t| t.local_ai.is_some()).unwrap();
        app.active = answer;
        assert!(!app.ai_apply_ready());
    }

    /// The screen, once the view over the active tab is ready.
    fn shown(app: &mut App) -> String {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 24)).unwrap();
        for _ in 0..100 {
            app.poll_jobs();
            terminal.draw(|f| crate::render::draw(f, app)).unwrap();
            app.start_workers();
            if app.tabs[app.active].review.ready() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        terminal.draw(|f| crate::render::draw(f, app)).unwrap();
        screen(&terminal)
    }

    /// Runs the first quick action on `text` against `events`.
    fn answered(events: Vec<&'static str>, text: &str) -> App {
        let mut app = app_with_ai(server(events));
        app.document_mut().insert(text).unwrap();
        app.command("ai-run");
        app.handle(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::NONE,
        )));
        wait(&mut app);
        app
    }

    #[test]
    fn half_an_answer_says_so_and_never_replaces_the_whole_text() {
        let part = r#"{"choices":[{"delta":{"content":"Nửa đầu"}}]}"#;
        let length = r#"{"choices":[{"delta":{},"finish_reason":"length"}]}"#;
        for (events, partial) in [
            (vec![part, length, "[DONE]"], Partial::Length),
            // The server went away: no reason and no [DONE].
            (vec![part], Partial::Stopped),
            (
                vec![part, r#"{"error":{"message":"out of memory"}}"#],
                Partial::Stopped,
            ),
        ] {
            let mut app = answered(events, "cả bài dài");
            let answer = app.active;
            assert_eq!(
                app.tabs[answer].local_ai.as_ref().unwrap().partial,
                Some(partial)
            );
            assert!(!app.ai_apply_ready());
            app.command("ai-apply");
            assert_eq!(app.active, answer);
            assert_eq!(app.tabs[0].document.text(), "cả bài dài");
            assert!(app.message.contains("not complete"), "{}", app.message);
            assert!(shown(&mut app).contains("ANSWER NOT COMPLETE"));
        }
    }

    #[test]
    fn an_answer_without_a_word_says_why_instead_of_done() {
        let thought = r#"{"choices":[{"delta":{"reasoning_content":"hmm"}}]}"#;
        let length = r#"{"choices":[{"delta":{},"finish_reason":"length"}]}"#;
        let stop = r#"{"choices":[{"delta":{},"finish_reason":"stop"}]}"#;
        for (events, why) in [
            (vec![thought, length, "[DONE]"], "used up its length limit"),
            (vec![stop, "[DONE]"], "gave no answer"),
        ] {
            let app = answered(events, "văn bản");
            assert!(app.tabs[app.active].local_ai.as_ref().unwrap().failed);
            assert!(app.document().text().contains(why), "{why}");
            assert!(app.document().text().contains("Alt+Shift+R"));
        }
    }

    #[test]
    fn a_prompt_the_server_cut_to_its_context_is_told() {
        let answer = r#"{"choices":[{"delta":{"content":"Xong"},"finish_reason":"stop"}]}"#;
        let few = r#"{"choices":[],"usage":{"prompt_tokens":4096,"completion_tokens":1}}"#;
        let long = "một câu dài hơn ngữ cảnh. ".repeat(3000);
        let mut app = answered(vec![answer, few, "[DONE]"], &long);
        assert!(matches!(
            app.tabs[app.active].local_ai.as_ref().unwrap().partial,
            Some(Partial::PromptCut { read: 4096, .. })
        ));
        assert!(app.message.contains("context length"), "{}", app.message);
        assert!(shown(&mut app).contains("THE MODEL READ ONLY 4,096/"));
        // A short prompt read whole says nothing.
        let app = answered(vec![answer, few, "[DONE]"], "ngắn");
        assert_eq!(
            app.tabs[app.active].local_ai.as_ref().unwrap().partial,
            None
        );
    }

    #[test]
    fn an_answer_is_not_put_back_over_text_that_changed_or_from_a_prompt() {
        let endpoint = server(vec![
            r#"{"choices":[{"delta":{"content":"Bản sửa"},"finish_reason":"stop"}]}"#,
            "[DONE]",
        ]);
        let mut app = app_with_ai(endpoint);
        app.document_mut().insert("bản gốc").unwrap();
        app.command("ai-run");
        app.handle(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::NONE,
        )));
        wait(&mut app);
        let answer = app.active;
        app.active = 0;
        app.document_mut().insert("!").unwrap();
        app.active = answer;
        assert!(!app.ai_apply_ready());
        app.command("ai-apply");
        assert_eq!(app.active, answer, "stays on the answer");
        assert_eq!(app.tabs[0].document.text(), "bản gốc!");
        assert!(app.message.contains("changed"), "{}", app.message);
        // An answer tab with nothing to replace says so.
        app.tabs[answer].local_ai.as_mut().unwrap().apply = None;
        app.command("ai-apply");
        assert!(app.message.contains("send it again"), "{}", app.message);
    }

    #[test]
    fn sending_again_overwrites_only_an_answer_left_as_it_came() {
        let answer = || {
            server(vec![
                r#"{"choices":[{"delta":{"content":"Đáp"},"finish_reason":"stop"}]}"#,
                "[DONE]",
            ])
        };
        let mut app = app_with_ai(answer());
        app.document_mut().insert("nguồn").unwrap();
        let run = |app: &mut App| {
            app.active = 0;
            app.command("ai-run");
            app.handle(Event::Key(KeyEvent::new(
                KeyCode::Char('1'),
                KeyModifiers::NONE,
            )));
            wait(app);
        };
        run(&mut app);
        assert_eq!(app.tabs.len(), 2);
        app.config.ai.endpoint = answer();
        run(&mut app);
        assert_eq!(app.tabs.len(), 2, "an untouched answer is overwritten");
        // Edit the answer: the next run opens a new tab and keeps it.
        app.tabs[1].document.insert(" của tôi").unwrap();
        app.config.ai.endpoint = answer();
        run(&mut app);
        assert_eq!(app.tabs.len(), 3, "an edited answer stays");
        assert_eq!(app.tabs[1].document.text(), "Đáp của tôi");
        assert_eq!(app.tabs[2].document.text(), "Đáp");
    }

    #[test]
    fn the_put_back_text_follows_the_original_ending_and_line_breaks() {
        use guinea_core::LineEnding;
        assert_eq!(applied_text("Hi\n\n", "a", LineEnding::Lf), "Hi");
        assert_eq!(applied_text("Hi", "a\n", LineEnding::Lf), "Hi\n");
        assert_eq!(
            applied_text("```json\n{\"a\": 1}\n```\n", "{a:1}", LineEnding::Lf),
            "{\"a\": 1}"
        );
        assert_eq!(
            applied_text("a\nb", "x\r\ny\r\n", LineEnding::CrLf),
            "a\r\nb\r\n"
        );
        // Fences inside the text are kept: only one wrapped around it all
        // is dropped.
        let inner = "Text\n```\ncode\n```\nmore";
        assert_eq!(applied_text(inner, "x", LineEnding::Lf), inner);
        let two = "```\na\n```\n```\nb\n```";
        assert_eq!(applied_text(two, "x", LineEnding::Lf), two);
    }

    #[test]
    fn thinking_never_reaches_the_answer_tab_and_can_be_kept_to_view() {
        for keep in [false, true] {
            let endpoint = server(vec![
                r#"{"choices":[{"delta":{"content":"<think>a\nb</think>Kết quả"}}]}"#,
                "[DONE]",
            ]);
            let mut app = app_with_ai(endpoint);
            app.config.ai.show_thinking = keep;
            app.start_ai("x".into(), "p".into(), None, &default_context());
            wait(&mut app);
            assert_eq!(app.document().text(), "Kết quả");
            let kept = app.tabs[app.active]
                .local_ai
                .as_ref()
                .unwrap()
                .thinking
                .clone();
            assert_eq!(kept.as_deref(), keep.then_some("a\nb"));
            assert!(app.message.contains("thinking"), "{}", app.message);
            let tabs = app.tabs.len();
            app.command("ai-thinking");
            if keep {
                assert_eq!(app.tabs.len(), tabs + 1);
                assert_eq!(app.document().text(), "a\nb");
                assert!(app.document().readonly);
            } else {
                assert_eq!(app.tabs.len(), tabs);
            }
        }
    }

    #[test]
    fn thinking_without_tags_is_taken_out_even_after_it_was_shown() {
        // Qwen and Gemma style: the template opens the block, the model
        // writes "Thinking Process:" and closes it with a lone tag.
        let endpoint = server(vec![
            r#"{"choices":[{"delta":{"content":"Thinking Process:\n1. Dịch."}}]}"#,
            r#"{"choices":[{"delta":{"content":"\n</think>\n\nXin chào"}}]}"#,
            "[DONE]",
        ]);
        let mut app = app_with_ai(endpoint);
        app.start_ai("x".into(), "p".into(), None, &default_context());
        wait(&mut app);
        assert_eq!(app.document().text(), "Xin chào");
        // No heading: shown as answer first, then moved out.
        let endpoint = server(vec![
            r#"{"choices":[{"delta":{"content":"Người dùng muốn dịch."}}]}"#,
            r#"{"choices":[{"delta":{"content":"</think>Hello"}}]}"#,
            "[DONE]",
        ]);
        let mut app = app_with_ai(endpoint);
        app.start_ai("x".into(), "p".into(), None, &default_context());
        wait(&mut app);
        assert_eq!(app.document().text(), "Hello");
    }

    #[test]
    fn the_answer_opens_in_the_markdown_review() {
        let endpoint = server(vec![
            r##"{"choices":[{"delta":{"content":"# Tiêu đề"}}]}"##,
            "[DONE]",
        ]);
        let mut app = app_with_ai(endpoint);
        app.start_ai("x".into(), "p".into(), None, &default_context());
        assert_eq!(
            app.tabs[app.active].review.mode,
            crate::review::ViewMode::Review
        );
        wait(&mut app);
        assert_eq!(
            crate::app::document_language(app.document()),
            guinea_syntax::Language::Markdown
        );
        assert!(app.document().path.is_none(), "never saved over a file");
        assert_eq!(
            app.tabs[app.active].review.mode,
            crate::review::ViewMode::Review
        );
    }

    fn screen(terminal: &ratatui::Terminal<ratatui::backend::TestBackend>) -> String {
        let buffer = terminal.backend().buffer();
        (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Frames drawn while an answer streams in, as the event loop draws
    /// them, and what changed between them.
    struct Film {
        frames: Vec<ratatui::buffer::Buffer>,
        /// The frame at which the answer was complete.
        done: usize,
        /// Where the last frame drew the text of the view.
        text: ratatui::layout::Rect,
    }

    /// Streams `text` in pieces of `piece` characters every `gap`, with the
    /// answer tab on screen, until it is done and rendered.
    fn film(
        app: &mut App,
        size: (u16, u16),
        text: &str,
        piece: usize,
        gap: Duration,
        mut at: impl FnMut(&mut App, usize),
    ) -> Film {
        use ratatui::{Terminal, backend::TestBackend};
        let (tx, rx) = mpsc::channel();
        app.ai_job.as_mut().unwrap().rx = rx;
        let mut terminal = Terminal::new(TestBackend::new(size.0, size.1)).unwrap();
        let chars: Vec<char> = text.chars().collect();
        let mut pieces = chars.chunks(piece).map(|c| c.iter().collect::<String>());
        let mut film = Film {
            frames: Vec::new(),
            done: 0,
            text: Default::default(),
        };
        let started = Instant::now();
        let mut next = started;
        let (mut sent, mut finished) = (0, None::<Instant>);
        app.redraw = true;
        loop {
            // From the last piece on, so a slow machine draws as many frames.
            if finished.is_none() && Instant::now() >= next {
                next = Instant::now() + gap;
                at(app, sent);
                match pieces.next() {
                    Some(part) => drop(tx.send(Update::Text(part))),
                    None => {
                        let _ = tx.send(Update::Done(Ok(guinea_llm::Finish::default())));
                        finished = Some(Instant::now());
                    }
                }
                sent += 1;
            }
            app.poll_jobs();
            if app.ai_job.is_none() && film.done == 0 {
                film.done = film.frames.len();
            }
            if app.redraw {
                app.redraw = false;
                terminal
                    .draw(|frame| crate::render::draw(frame, app))
                    .unwrap();
                film.frames.push(terminal.backend().buffer().clone());
                film.text = app.hits.review;
            } else if finished.is_some_and(|at| at.elapsed() > Duration::from_millis(300))
                && !app.tabs[app.active].review.busy()
            {
                return film;
            }
            assert!(started.elapsed() < Duration::from_secs(60));
            std::thread::sleep(Duration::from_millis(4));
        }
    }

    #[derive(Debug, Default)]
    struct Change {
        /// Cells whose text or colour was replaced (blank cells filled in
        /// and moving frame lines do not count).
        rewritten: usize,
        /// Of those, cells that went back to what they showed before.
        flashed: usize,
        /// Frames that rewrote more than a third of the text on screen.
        repaints: usize,
    }

    /// What changed inside `area` between the frames of `film`.
    fn changes(frames: &[ratatui::buffer::Buffer], area: ratatui::layout::Rect) -> Change {
        let ink = |cell: &ratatui::buffer::Cell| {
            let ch = cell.symbol().chars().next().unwrap_or(' ');
            !ch.is_whitespace() && !('\u{2500}'..='\u{257f}').contains(&ch)
        };
        let mut change = Change::default();
        let mut before = std::collections::HashMap::new();
        for pair in frames.windows(2) {
            let (mut inked, mut rewritten) = (0, 0);
            for y in area.top()..area.bottom() {
                for x in area.left()..area.right() {
                    let (old, new) = (&pair[0][(x, y)], &pair[1][(x, y)]);
                    inked += usize::from(ink(old));
                    if old == new {
                        continue;
                    }
                    if ink(old) {
                        rewritten += 1;
                    }
                    if before.insert((x, y), old.clone()).as_ref() == Some(new) && ink(new) {
                        change.flashed += 1;
                    }
                }
            }
            change.rewritten += rewritten;
            change.repaints += usize::from(rewritten * 3 > inked.max(30));
        }
        change
    }

    /// An answer that fits one page: headings, marks, a link, lists, code.
    const SHORT: &str = "## Kế hoạch\n\nĐây là **đoạn mở đầu** của câu trả lời, có `mã lệnh` và một \
        [liên kết](https://example.com/trang) trong câu.\n\n- **Bước một:** chuẩn bị dữ liệu.\n\
        - *Bước hai:* chạy thử với mẫu nhỏ.\n- Bước ba: xem lại kết quả.\n\n\
        ```rust\nfn main() {}\n```\n\nCâu kết thúc ngắn gọn.\n";

    fn answering_app(language: Locale) -> App {
        // Nothing listens there; `film` feeds the answer in itself.
        let mut app = app_with_ai("http://127.0.0.1:9/v1".into());
        app.config.language = language;
        app.start_ai("x".into(), "p".into(), None, &default_context());
        app
    }

    fn press(app: &mut App, code: KeyCode) {
        app.handle(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)));
    }

    fn rows(buffer: &ratatui::buffer::Buffer, area: ratatui::layout::Rect) -> String {
        (area.top()..area.bottom())
            .map(|y| {
                let row: String = (area.left()..area.right())
                    .map(|x| buffer[(x, y)].symbol())
                    .collect();
                row.trim_end().to_string() + "\n"
            })
            .collect()
    }

    #[test]
    fn an_answer_streams_formatted_into_its_view_without_rewriting_what_is_shown() {
        use ratatui::layout::Rect;
        for (width, height, language) in [
            (100, 32, Locale::Vi),
            (80, 30, Locale::En),
            (44, 40, Locale::Vi),
        ] {
            let size = format!("{width}x{height}");
            let mut app = answering_app(language);
            let film = film(
                &mut app,
                (width, height),
                SHORT,
                8,
                Duration::from_millis(12),
                |_, _| {},
            );
            // The text, under the title, the bar and the key hints.
            let text = film.text;
            let streaming = &film.frames[..film.done];
            // It grows on screen, formatted, long before it is done.
            let lengths: std::collections::BTreeSet<usize> = streaming
                .iter()
                .map(|f| rows(f, text).split_whitespace().count())
                .collect();
            assert!(lengths.len() >= 4, "{size}: grows in steps: {lengths:?}");
            let some = streaming
                .iter()
                .map(|f| rows(f, text))
                .find(|t| t.contains("mở đầu"))
                .unwrap_or_else(|| panic!("{size}: no text while streaming"));
            assert!(!some.contains("kết thúc"), "{size}: before it is done");
            for frame in streaming {
                let shown = rows(frame, text);
                assert!(!shown.contains("**"), "{size}: raw marks\n{shown}");
                assert!(!shown.contains("```"), "{size}: raw fence\n{shown}");
                assert!(!shown.contains("]("), "{size}: raw link\n{shown}");
            }
            // Not one character on screen is replaced while it grows …
            let row = |up: u16| Rect::new(1, text.y - up, width - 2, 1);
            let (head, bar, hints) = (row(4), row(3), row(2));
            let answering = streaming
                .iter()
                .position(|f| {
                    rows(f, head).contains(if language == Locale::Vi {
                        "TRẢ LỜI"
                    } else {
                        "ANSWERING"
                    })
                })
                .expect("the title says it is answering");
            // (The time and the amount at the right end of the title count.)
            let title = Rect::new(head.x, head.y, head.width / 2, 1);
            for area in [title, hints] {
                assert_eq!(
                    changes(&streaming[answering..], area).rewritten,
                    0,
                    "{size}: {area:?}"
                );
            }
            // (The card about the request gives way to the first words.)
            let first = streaming
                .iter()
                .position(|f| rows(f, text).contains("Kế hoạch"))
                .expect("the heading shows");
            assert!(rows(&streaming[0], text).contains("tiny"), "{size}: card");
            assert_eq!(changes(&streaming[first..], text).rewritten, 0, "{size}");
            // … nor when it is complete: only the code block's title gets
            // its line count.
            let end = &film.frames[film.done.saturating_sub(1)..];
            assert_eq!(changes(end, text).rewritten, 0, "{size}: at the end");
            let last = rows(film.frames.last().unwrap(), text);
            assert!(last.contains("kết thúc"), "{size}: whole\n{last}");
            assert!(
                streaming.iter().any(|f| rows(f, bar).contains('━')),
                "{size}: the loading bar runs"
            );
        }
    }

    #[test]
    fn a_long_answer_turns_the_page_by_halves_and_leaves_a_reader_who_scrolled_up() {
        let long: String = (1..=60)
            .map(|n| format!("Đoạn văn số {n} nhé.\n\n"))
            .collect();
        let mut app = answering_app(Locale::Vi);
        let followed = film(
            &mut app,
            (80, 24),
            &long,
            16,
            Duration::from_millis(12),
            |_, _| {},
        );
        let text = followed.text;
        assert!(text.height >= 10, "{text:?}");
        let change = changes(&followed.frames[..followed.done], text);
        // 120 rows: a page turn for every half page, not a repaint for
        // every line.
        let turns = 120 / (text.height as usize / 2) + 1;
        assert!(change.repaints <= turns, "{change:?} for {turns} turns");
        let last = rows(followed.frames.last().unwrap(), text);
        assert!(last.contains("số 60 "), "follows the end\n{last}");
        // Up, once the text is past the first page: the view stays there,
        // through the rest of the answer and its end.
        let mut app = answering_app(Locale::Vi);
        let mut stayed = 0;
        let read = film(
            &mut app,
            (80, 24),
            &long,
            16,
            Duration::from_millis(12),
            |app, sent| {
                if sent == 45 {
                    press(app, KeyCode::Up);
                    stayed = app.tabs[app.active].review.top;
                }
            },
        );
        assert!(stayed > 0);
        assert_eq!(app.tabs[app.active].review.top, stayed);
        assert!(!rows(read.frames.last().unwrap(), text).contains("số 60 "));
        // End goes to the end again.
        press(&mut app, KeyCode::End);
        assert!(app.tabs[app.active].review.top > stayed);
    }

    #[test]
    fn the_split_view_streams_too_and_a_stopped_answer_keeps_what_came() {
        let mut app = answering_app(Locale::Vi);
        let active = app.active;
        app.tabs[active].review.mode = crate::review::ViewMode::Split;
        let mut tx = None;
        let film = film(
            &mut app,
            (140, 36),
            SHORT,
            8,
            Duration::from_millis(12),
            |app, sent| {
                if sent == 20 {
                    // Stopped (Esc) or cut off half way.
                    let (stop, rx) = mpsc::channel();
                    stop.send(Update::Done(Err(guinea_llm::Error::Cancelled)))
                        .unwrap();
                    app.ai_job.as_mut().unwrap().rx = rx;
                    tx = Some(stop);
                }
            },
        );
        let review = film.text;
        assert!(
            film.frames[..film.done]
                .iter()
                .any(|f| rows(f, review).contains("đoạn mở đầu")),
            "streams beside the source"
        );
        // From the first text on (it takes the place of a note).
        let first = film
            .frames
            .iter()
            .position(|f| rows(f, review).contains("Kế hoạch"))
            .unwrap();
        assert_eq!(changes(&film.frames[first..], review).rewritten, 0);
        let last = rows(film.frames.last().unwrap(), review);
        assert!(last.contains("đoạn mở đầu"), "kept\n{last}");
        assert!(!last.contains("kết thúc"), "{last}");
        assert!(!app.document().readonly);
    }

    #[test]
    fn an_answer_beside_the_tab_being_typed_in_streams_on() {
        use ratatui::layout::Rect;
        let mut app = answering_app(Locale::Vi);
        let answer = app.tabs[app.active].id;
        app.active = 0;
        app.document_mut().insert("prompt").unwrap();
        app.split = Some(SplitPanes {
            other: answer,
            other_left: false,
            last_active: app.tabs[0].id,
        });
        let film = film(
            &mut app,
            (160, 36),
            SHORT,
            8,
            Duration::from_millis(12),
            |_, _| {},
        );
        let beside = Rect::new(81, 2, 78, 30);
        assert!(
            film.frames[..film.done]
                .iter()
                .any(|f| rows(f, beside).contains("đoạn mở đầu")),
            "streams in the other pane"
        );
        assert!(
            film.frames
                .last()
                .is_some_and(|f| rows(f, beside).contains("kết thúc")),
            "and is whole at the end"
        );
        assert_eq!(app.active, 0);
    }

    #[test]
    fn f8_and_the_switch_show_the_raw_text_in_the_same_tab_while_it_streams_and_after() {
        use crate::review::ViewMode;
        use ratatui::layout::Rect;
        let click = |app: &mut App, action: &str| {
            let (rect, _) = *app
                .hits
                .actions
                .iter()
                .find(|(_, a)| *a == action)
                .unwrap_or_else(|| panic!("no {action} on the tab"));
            app.handle(Event::Mouse(MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: rect.x + 1,
                row: rect.y,
                modifiers: KeyModifiers::NONE,
            }));
        };
        let mut app = answering_app(Locale::Vi);
        let tabs = app.tabs.len();
        let film = film(
            &mut app,
            (100, 32),
            SHORT,
            8,
            Duration::from_millis(12),
            |app, sent| {
                if sent == 15 {
                    press(app, KeyCode::F(8));
                    assert_eq!(app.tabs[app.active].review.mode, ViewMode::Source);
                } else if sent == 25 {
                    press(app, KeyCode::F(8));
                    assert_eq!(app.tabs[app.active].review.mode, ViewMode::Review);
                }
                assert!(app.modal.is_none(), "no dialog");
            },
        );
        let whole = Rect::new(0, 0, 100, 32);
        assert!(
            film.frames[..film.done]
                .iter()
                .any(|f| rows(f, whole).contains("**đoạn mở đầu**")),
            "the raw text shows while it streams"
        );
        let last = rows(film.frames.last().unwrap(), whole);
        assert!(last.contains(" Xem  Thô  F8 "), "the switch shows\n{last}");
        // After: the switch on the border, both ways, at the same place.
        click(&mut app, "answer-raw");
        assert_eq!(app.tabs[app.active].review.mode, ViewMode::Source);
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 32)).unwrap();
        terminal
            .draw(|frame| crate::render::draw(frame, &mut app))
            .unwrap();
        let raw = screen(&terminal);
        assert!(raw.contains("**đoạn mở đầu**"), "{raw}");
        assert!(raw.contains(" Xem  Thô  F8 "), "{raw}");
        click(&mut app, "answer-view");
        assert_eq!(app.tabs[app.active].review.mode, ViewMode::Review);
        // The review commands of other tabs open no second tab here either.
        app.command("source");
        app.command("review-tab");
        assert_eq!(app.tabs[app.active].review.mode, ViewMode::Review);
        assert_eq!(app.tabs.len(), tabs, "no tab was opened");
    }

    #[test]
    fn switching_a_finished_answer_keeps_the_readers_place() {
        let long: String = (1..=60)
            .map(|n| format!("Đoạn văn số {n} nhé.\n\n"))
            .collect();
        let mut app = answering_app(Locale::Vi);
        let film = film(
            &mut app,
            (80, 24),
            &long,
            400,
            Duration::from_millis(12),
            |_, _| {},
        );
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
        let first = |frame: &ratatui::buffer::Buffer, area| {
            let shown = rows(frame, area);
            let at = shown.find("số ").unwrap() + "số ".len();
            let number = shown[at..].split(' ').next().unwrap();
            number.parse::<i32>().unwrap()
        };
        app.tabs[app.active].review.top = 50;
        let mut seen = Vec::new();
        for _ in 0..3 {
            terminal
                .draw(|frame| crate::render::draw(frame, &mut app))
                .unwrap();
            let area = match app.tabs[app.active].review.mode {
                crate::review::ViewMode::Review => film.text,
                _ => app.hits.editor_text,
            };
            seen.push(first(terminal.backend().buffer(), area));
            press(&mut app, KeyCode::F(8));
        }
        assert!(seen[0] > 20, "{seen:?}");
        assert!(seen.iter().all(|n| (n - seen[0]).abs() <= 1), "{seen:?}");
    }

    #[test]
    fn plain_text_thinking_leaves_the_view_and_stays_out_of_it_next_time() {
        let mut app = answering_app(Locale::Vi);
        let (tx, rx) = mpsc::channel();
        app.ai_job.as_mut().unwrap().rx = rx;
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 24)).unwrap();
        let mut show = |app: &mut App| {
            for _ in 0..40 {
                app.poll_jobs();
                terminal
                    .draw(|frame| crate::render::draw(frame, app))
                    .unwrap();
                std::thread::sleep(Duration::from_millis(4));
            }
            screen(&terminal)
        };
        tx.send(Update::Text("Để tôi nghĩ xem đã nhé. ".into()))
            .unwrap();
        assert!(show(&mut app).contains("nghĩ xem"));
        tx.send(Update::AnswerWasThinking).unwrap();
        let shown = show(&mut app);
        assert!(!shown.contains("nghĩ xem"), "taken out at once\n{shown}");
        tx.send(Update::Text("Trả lời đây nhé. ".into())).unwrap();
        assert!(show(&mut app).contains("Trả lời đây"));
        tx.send(Update::Done(Ok(guinea_llm::Finish::default())))
            .unwrap();
        show(&mut app);
        // The same model again: held until its thinking ends.
        app.start_ai("y".into(), "p".into(), None, &default_context());
        let (tx, rx) = mpsc::channel();
        app.ai_job.as_mut().unwrap().rx = rx;
        tx.send(Update::Text("Lại nghĩ thêm chút. ".into()))
            .unwrap();
        let shown = show(&mut app);
        assert!(!shown.contains("nghĩ thêm"), "{shown}");
        assert!(shown.contains("AI ĐANG SUY NGHĨ"), "{shown}");
        tx.send(Update::AnswerWasThinking).unwrap();
        tx.send(Update::Text("Xong rồi nhé. ".into())).unwrap();
        assert!(show(&mut app).contains("Xong rồi"));
    }

    #[test]
    fn a_short_pane_keeps_its_rows_for_the_text_and_the_bar_on_its_border() {
        for (width, height) in [(60, 12), (40, 12), (30, 9)] {
            let mut app = answering_app(Locale::En);
            let film = film(
                &mut app,
                (width, height),
                "Partial words come in here.",
                6,
                Duration::from_millis(40),
                |_, _| {},
            );
            let whole = ratatui::layout::Rect::new(0, 0, width, height);
            let shown = film.frames[..film.done]
                .iter()
                .map(|f| rows(f, whole))
                .find(|t| t.contains("Partial"))
                .unwrap_or_else(|| panic!("{width}x{height}: no text"));
            assert!(shown.contains('━'), "{width}x{height}: bar\n{shown}");
            assert!(!rows(film.frames.last().unwrap(), whole).contains("AI IS"));
        }
    }

    /// A prompt tab holding `text`, active.
    fn with_prompt(app: &mut App, text: &str) -> usize {
        let mut document = Document::from_text(text);
        document.path = Some(std::env::temp_dir().join("gn-context-test.prompt.md"));
        app.tabs.push(Tab::new(document));
        app.active = app.tabs.len() - 1;
        app.active
    }

    #[test]
    fn choosing_a_context_makes_it_the_prompts_own_in_one_undo_step() {
        let mut app = app_with_ai("http://127.0.0.1:9/v1".into());
        let prompt = with_prompt(&mut app, "Xin chào\n");
        app.document_mut().select(4, 8).unwrap();
        alt_shift(&mut app, 'X');
        // Down to Translate, then Space: chosen, nothing sent.
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Char(' '));
        assert!(app.modal.is_none() && app.ai_job.is_none());
        assert_eq!(app.named_context(prompt).unwrap().id, "translate");
        assert_eq!(
            app.document().text(),
            "---\ncontext: translate\n---\nXin chào\n"
        );
        assert_eq!(
            app.document().selected_text(),
            "chào",
            "caret kept its words"
        );
        // Another one changes the same line; the same one changes nothing.
        alt_shift(&mut app, 'X');
        let Some(Modal::AiQuick(quick)) = &app.modal else {
            panic!("no context picker");
        };
        assert!(quick.rows[quick.selected].current);
        let revision = app.document().revision();
        press(&mut app, KeyCode::Char(' '));
        assert_eq!(app.document().revision(), revision);
        app.document_mut().undo().unwrap();
        assert_eq!(app.document().text(), "Xin chào\n");
    }

    #[test]
    fn an_answer_and_its_prompt_lead_to_each_other_and_share_the_context() {
        let endpoint = server(vec![
            r#"{"choices":[{"delta":{"content":"Hello"},"finish_reason":"stop"}]}"#,
            "[DONE]",
        ]);
        let mut app = app_with_ai(endpoint);
        let prompt = with_prompt(&mut app, "Xin chào");
        alt_shift(&mut app, 'G');
        assert_eq!(app.active, prompt, "no answer yet: {}", app.message);
        alt_shift(&mut app, 'X');
        press(&mut app, KeyCode::Char('2'));
        wait(&mut app);
        let answer = app.active;
        let asked = app.tabs[answer].local_ai.as_deref().unwrap();
        assert_eq!(asked.context, "translate");
        assert!(asked.took.is_some());
        assert_eq!(
            app.named_context(prompt).unwrap().id,
            "translate",
            "it stays"
        );
        alt_shift(&mut app, 'G');
        assert_eq!(app.active, prompt);
        alt_shift(&mut app, 'G');
        assert_eq!(app.active, answer);
        // From the answer the picker is the prompt's.
        alt_shift(&mut app, 'X');
        assert_eq!(app.active, prompt);
        assert!(matches!(&app.modal, Some(Modal::AiQuick(q)) if q.prompt.is_some()));
    }

    #[test]
    fn a_failed_answer_says_what_to_do_and_leads_back_to_its_text() {
        // Nothing listens on a port that was just given back.
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let mut app = app_with_ai(format!("http://127.0.0.1:{port}/v1"));
        app.document_mut().insert("dữ liệu thô").unwrap();
        let source = app.active;
        app.command("ai-run");
        press(&mut app, KeyCode::Enter);
        wait(&mut app);
        let answer = app.active;
        assert_ne!(answer, source);
        let text = app.document().text();
        assert!(
            text.contains("No AI server") && text.contains("Alt+Shift+R"),
            "{text}"
        );
        assert!(!app.document().is_dirty(), "nothing worth keeping");
        assert!(app.message_is_error(), "{}", app.message);
        assert!(!app.ai_apply_ready());
        app.command("ai-run");
        assert_eq!(app.active, source);
        assert!(matches!(&app.modal, Some(Modal::AiQuick(q)) if q.prompt.is_none()));
    }

    #[test]
    fn a_context_that_does_not_exist_is_asked_about_not_replaced_unsaid() {
        let mut app = app_with_ai("http://127.0.0.1:9/v1".into());
        let prompt = with_prompt(&mut app, "---\ncontext: dichh\n---\nXin chào");
        assert_eq!(app.named_context(prompt), Err("dichh".into()));
        app.command("ai-run");
        assert!(app.ai_job.is_none());
        let Some(Modal::AiQuick(quick)) = &app.modal else {
            panic!("no context picker");
        };
        assert_eq!(quick.unknown.as_deref(), Some("dichh"));
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Char(' '));
        assert_eq!(
            app.document().text(),
            "---\ncontext: translate\n---\nXin chào"
        );
    }

    #[test]
    fn the_seconds_go_on_while_the_server_says_nothing() {
        let mut app = app_with_ai("http://127.0.0.1:9/v1".into());
        fake_streaming(&mut app, AiPhase::Waiting, Duration::from_secs(12));
        app.tabs[app.active].review.mode = crate::review::ViewMode::Source;
        app.ai_job.as_mut().unwrap().last_note = Instant::now() - Duration::from_millis(1100);
        app.message.clear();
        app.poll_local_ai();
        assert!(app.redraw);
        assert!(app.message.contains("12 s"), "{}", app.message);
    }

    #[test]
    fn an_answer_in_another_tab_does_not_redraw_the_tab_being_read() {
        let endpoint = server(vec![
            r##"{"choices":[{"delta":{"content":"a"}}]}"##,
            "[DONE]",
        ]);
        let mut app = app_with_ai(endpoint);
        app.start_ai("x".into(), "p".into(), None, &default_context());
        let answer = app.active;
        // The reader goes back to the first tab while the answer streams.
        app.active = 0;
        assert_ne!(answer, 0);
        let job = app.ai_job.as_mut().unwrap();
        job.last_note = Instant::now();
        job.answering = Some(Instant::now());
        app.redraw = false;
        let (tx, rx) = mpsc::channel();
        job.rx = rx;
        tx.send(Update::Started).unwrap();
        tx.send(Update::Text("more".into())).unwrap();
        app.poll_local_ai();
        assert!(!app.redraw, "nothing on screen changed");
        assert_eq!(app.tabs[answer].document.text(), "more");
        drop(tx);
    }

    #[test]
    fn the_finished_answer_can_be_copied_from_its_view() {
        let endpoint = server(vec![
            r##"{"choices":[{"delta":{"content":"# Tiêu đề\n\nDòng **đậm**."}}]}"##,
            "[DONE]",
        ]);
        let mut app = app_with_ai(endpoint);
        app.clipboard = crate::clipboard::Clipboard::new(crate::clipboard::Mode::Internal);
        app.start_ai("x".into(), "p".into(), None, &default_context());
        wait(&mut app);
        assert!(app.reading(), "still in its Markdown view");
        app.handle(crossterm::event::Event::Key(KeyEvent::new(
            KeyCode::Char('c'),
            KeyModifiers::CONTROL,
        )));
        assert!(matches!(
            app.clipboard.paste(),
            crate::clipboard::Paste::Ready(t) if t == "# Tiêu đề\n\nDòng **đậm**."
        ));
        assert!(app.message.contains("Copied"), "{}", app.message);
    }

    #[test]
    fn quick_actions_send_their_context_and_skip_thinking_for_translation() {
        let (endpoint, seen) = server_seeing(vec![
            r#"{"choices":[{"delta":{"content":"Hello"}}]}"#,
            "[DONE]",
        ]);
        let mut app = app_with_ai(endpoint);
        app.document_mut().insert("Xin chào").unwrap();
        app.command("ai-run");
        let Some(Modal::AiQuick(quick)) = &app.modal else {
            panic!("no quick actions");
        };
        assert_eq!(quick.rows.len(), 9);
        assert!(quick.is_custom(8));
        // 4: Translate to English.
        app.handle(Event::Key(KeyEvent::new(
            KeyCode::Char('4'),
            KeyModifiers::NONE,
        )));
        wait(&mut app);
        let request = seen.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(request.contains(r#""role":"system""#));
        assert!(request.contains("You are a translator."));
        assert!(request.contains(r#""chat_template_kwargs":{"enable_thinking":false}"#));
        assert!(request.contains(r#""temperature":0.2"#));
        assert_eq!(app.document().text(), "Hello");
    }

    #[test]
    fn a_prompt_tab_uses_its_context_line_then_the_default_and_can_pick_another() {
        let dir =
            std::env::temp_dir().join(format!("gn-ai-context-{}-{}", std::process::id(), line!()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = app_with_ai("http://127.0.0.1:9/v1".into());
        let mut document = Document::from_text("---\ncontext: dich\n---\nXin chào");
        document.path = Some(dir.join("a.prompt.md"));
        app.tabs[0] = Tab::new(document);
        assert_eq!(app.named_context(0).unwrap().id, "translate");
        let mut plain = Document::from_text("Xin chào");
        plain.path = Some(dir.join("b.prompt.md"));
        app.tabs[0] = Tab::new(plain);
        assert_eq!(app.named_context(0).unwrap().id, "default");
        app.config.ai.context = "prompt".into();
        assert_eq!(app.named_context(0).unwrap().id, "prompt");
        // F2 ai-run-with offers every context, the current one chosen.
        app.command("ai-run-with");
        let Some(Modal::AiQuick(quick)) = &app.modal else {
            panic!("no context picker");
        };
        assert!(quick.prompt.is_some());
        assert_eq!(quick.rows.len(), ai_context::builtins().len());
        assert_eq!(quick.rows[quick.selected].context, "prompt");
        // Each row says what it is for; the one in use and the fast ones
        // are marked.
        assert!(quick.rows.iter().all(|r| !r.about.is_empty()));
        assert!(quick.rows[quick.selected].current);
        assert_eq!(quick.rows.iter().filter(|r| r.current).count(), 1);
        let translate = quick
            .rows
            .iter()
            .find(|r| r.context == "translate")
            .unwrap();
        assert!(translate.fast);
        let _ = std::fs::remove_dir_all(&dir);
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
        app.start_ai("x".into(), "p".into(), None, &default_context());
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
        app.start_ai("x".into(), "p".into(), None, &default_context());
        std::thread::sleep(Duration::from_millis(60));
        app.poll_local_ai();
        app.handle(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
        wait(&mut app);
        assert!(app.document().text().starts_with('x'));
        assert!(!app.document().readonly);
    }

    #[test]
    fn alt_shift_r_in_the_answer_view_stops_it_and_later_sends_again() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = answering_app(Locale::En);
        let source = app.tabs[0].id;
        app.tabs[0].document.path = Some(dir.path().join("a.prompt.md"));
        app.tabs[0].document.insert("Hi").unwrap();
        app.tabs[1].local_ai.as_mut().unwrap().source = Some(source);
        let again = |app: &mut App| {
            let modifiers = KeyModifiers::ALT | KeyModifiers::SHIFT;
            app.handle(Event::Key(KeyEvent::new(KeyCode::Char('R'), modifiers)));
        };
        assert!(app.reading(), "the view, not the raw text");
        again(&mut app);
        let job = app.ai_job.as_ref().unwrap();
        assert!(job.cancel.load(Ordering::Acquire), "{}", app.message);
        wait(&mut app);
        assert!(app.reading() && !app.tabs[1].ai_running());
        again(&mut app);
        assert!(app.ai_job.is_some(), "{}", app.message);
        assert_eq!(
            app.tabs[app.active].local_ai.as_ref().unwrap().source,
            Some(source)
        );
    }

    #[test]
    fn fences_outgrow_backticks_inside_the_text() {
        assert_eq!(fenced("a"), "```\na\n```");
        assert_eq!(fenced("x ```` y"), "`````\nx ```` y\n`````");
    }
}
