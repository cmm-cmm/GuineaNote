use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use guinea_core::{Document, Movement, MultiEdit, TextBuffer, TextEncoding};
use guinea_io::FileError;
use ratatui::layout::Rect;
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};
use unicode_segmentation::UnicodeSegmentation;

use crate::config::Config;
use crate::review::{Review, ViewMode};
#[path = "agent.rs"]
mod agent;
#[path = "close_tabs.rs"]
pub(crate) mod close_tabs;
#[path = "command_app.rs"]
mod command_ui;
#[path = "compare_app.rs"]
mod compare_ui;
#[path = "complete_app.rs"]
mod complete_ui;
#[path = "find_files_app.rs"]
mod find_files_ui;
#[path = "large_app.rs"]
mod large_ui;
#[path = "local_ai.rs"]
pub(crate) mod local_ai;
#[path = "modal_app.rs"]
mod modal_ui;
#[path = "mouse_app.rs"]
mod mouse_ui;
#[path = "prompt_app.rs"]
mod prompt_ui;
pub use prompt_ui::{
    PromptInsert, PromptStats, PromptTemplates, PromptVars, SendRows, group as group_digits, plural,
};
#[path = "search_app.rs"]
mod search_ui;
#[path = "update_app.rs"]
pub(crate) mod update_ui;
#[path = "view_app.rs"]
mod view_ui;
use crate::{
    file_info::FileInfo,
    file_picker::{Action as PickerAction, FilePicker, SaveMode},
    i18n::{Locale, Msg},
    preferences::Preferences,
    tab_manager::TabManager,
};

/// Whether typing a quote adds its closing quote: in code and data, not in
/// prose (plain text, Markdown, logs), where quotes are mostly apostrophes.
pub(crate) fn pairs_quotes(language: guinea_syntax::Language) -> bool {
    use guinea_syntax::Language as L;
    !matches!(
        language,
        L::Plain | L::Generic | L::Markdown | L::Diff | L::Other(_)
    )
}

/// The kind of file shown to the user (Open file, tab list, F10, status
/// bar). A `*.prompt.md` file is a Prompt, the editor's own prompt tab,
/// though its text is highlighted as Markdown.
pub(crate) fn kind_label(
    path: Option<&std::path::Path>,
    language: guinea_syntax::Language,
) -> &'static str {
    if path.is_some_and(guinea_prompt::is_prompt_path) {
        "Prompt"
    } else {
        language.label()
    }
}

/// [`kind_label`] for an open document.
pub(crate) fn document_kind(document: &Document) -> &'static str {
    kind_label(
        document
            .path
            .as_deref()
            .or(document.recovery_source.as_deref())
            .or(document.name_hint.as_deref()),
        document_language(document),
    )
}

pub(crate) fn document_language(document: &Document) -> guinea_syntax::Language {
    let detected = guinea_syntax::Language::detect(
        document
            .path
            .as_deref()
            .or(document.recovery_source.as_deref())
            .or(document.name_hint.as_deref()),
    );
    if !matches!(
        detected,
        guinea_syntax::Language::Plain
            | guinea_syntax::Language::Generic
            | guinea_syntax::Language::Config
    ) {
        return detected;
    }
    let mut prefix = String::with_capacity(160);
    let _ =
        document
            .buffer()
            .visit_chunks(0..document.buffer().len_chars().min(160), &mut |chunk| {
                prefix.push_str(chunk);
                !prefix.contains('\n')
            });
    guinea_syntax::Language::detect_content(
        document
            .path
            .as_deref()
            .or(document.recovery_source.as_deref()),
        &prefix,
    )
}

/// One text row drawn in the last frame: the line it belongs to, the text
/// it shows, the first visible cell, and whether it is the line's last row.
/// `clickable` is false while the row's long line is still being indexed
/// (it shows a placeholder, so a click there could not be placed exactly).
pub struct RowHit {
    pub line: usize,
    pub window: guinea_core::LineWindow,
    pub left: usize,
    pub last: bool,
    pub clickable: bool,
}

/// What a mouse drag that started on a scrollbar moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScrollDrag {
    Vertical,
    Horizontal,
}

#[derive(Clone, Copy)]
struct SelectionScroll {
    row: u16,
    right: bool,
    next_tick: Instant,
}

#[derive(Default)]
pub struct HitRegions {
    pub tabs: Vec<(Rect, usize)>,
    pub tab_closes: Vec<(Rect, usize)>,
    pub tab_strip: Rect,
    pub actions: Vec<(Rect, &'static str)>,
    pub editor: Rect,
    pub editor_text: Rect,
    /// Where the editor caret was drawn (for the completion popup).
    pub caret: Option<(u16, u16)>,
    pub review: Rect,
    /// Whether the last review drawn had room for the contents panel
    /// (None: no review on screen).
    pub outline_room: Option<bool>,
    pub modal_actions: Vec<(Rect, &'static str)>,
    pub modal: Rect,
    pub outline: Rect,
    /// Data grid columns and rows of the last frame.
    pub grid: Option<crate::review::GridHit>,
    pub commands: Vec<(Rect, &'static str)>,
    /// Editor rows of the last frame, top to bottom.
    pub rows: Vec<RowHit>,
    /// Scrollbar tracks on the editor border.
    pub vscroll: Rect,
    pub hscroll: Rect,
    /// The unfocused pane of a split editor; a click there focuses it.
    pub other_pane: Rect,
}

/// Two tabs side by side (Ctrl+\\): the focused pane shows the active tab,
/// the other pane `other`, on the left when `other_left`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplitPanes {
    pub other: u64,
    pub other_left: bool,
    /// The active tab when the split was last checked.
    pub last_active: u64,
}

pub const HELP: &str = crate::keyboard::GUIDE_EN;

pub struct Tab {
    pub id: u64,
    pub ai_action: Option<String>,
    pub title_override: Option<String>,
    pub document: Document,
    pub untitled: usize,
    pub review_source: Option<u64>,
    pub top: usize,
    /// With word wrap, the first visible row of line `top`.
    pub top_row: usize,
    pub left: usize,
    pub follow_cursor: bool,
    /// Word wrap Up/Down goal column: (caret it applies to, cell in the row).
    pub wrap_goal: Option<(usize, usize)>,
    pub wrap_cache: crate::wrap::WrapCache,
    pub review: Review,
    pub syntax: crate::syntax_state::SyntaxStates,
    /// Mark All query and options (Notepad++ Search › Mark), painted in the
    /// visible lines until cleared; it follows edits because it is a query.
    pub mark: Option<(String, guinea_core::SearchOptions)>,
    /// Find in Files results shown by this (read-only) tab.
    pub find: Option<Box<crate::find_files::Results>>,
    /// Compare of two tabs shown by this (read-only) tab.
    pub compare: Option<Box<crate::compare::Diff>>,
    /// Block selection corners while Alt+Shift+arrows (or Alt+drag) extend
    /// it; the carets themselves live in the document.
    pub block: Option<(guinea_core::BlockPoint, guinea_core::BlockPoint)>,
    /// A file too large to load, shown read-only from disk.
    pub large: Option<Box<crate::large_view::LargeView>>,
    /// The answer of a local AI server shown by this tab.
    pub local_ai: Option<Box<local_ai::AnswerTab>>,
}

impl Tab {
    pub(crate) fn new(document: Document) -> Self {
        static NEXT_TAB: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Self {
            id: NEXT_TAB.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            ai_action: None,
            title_override: None,
            document,
            untitled: 1,
            review_source: None,
            top: 0,
            top_row: 0,
            left: 0,
            follow_cursor: true,
            wrap_goal: None,
            wrap_cache: crate::wrap::WrapCache::default(),
            review: Review::default(),
            syntax: crate::syntax_state::SyntaxStates::default(),
            mark: None,
            find: None,
            compare: None,
            block: None,
            large: None,
            local_ai: None,
        }
    }
    /// Whether a local AI answer is still streaming into this tab.
    pub(crate) fn ai_running(&self) -> bool {
        self.local_ai.as_ref().is_some_and(|answer| answer.running)
    }
    /// Whether this tab is a local AI answer: F8 then switches between its
    /// formatted view and its raw text in place.
    pub(crate) fn ai_answer(&self) -> bool {
        self.local_ai.is_some()
    }
    pub fn title(&self, locale: Locale) -> String {
        let name = self
            .document
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|p| p.to_string_lossy().into_owned())
            .or_else(|| self.title_override.clone())
            .unwrap_or_else(|| format!("{} {}", locale.tr("Untitled"), self.untitled));
        if self.review_source.is_some() {
            format!("{name} [Review]")
        } else {
            name
        }
    }
}

#[derive(Debug, Clone)]
pub enum InputKind {
    Open,
    SaveAs,
    /// Save As chosen in the unsaved-changes dialog of an untitled tab: the
    /// tab (document id) closes once the save succeeds.
    SaveAsThenClose(u64),
    Command,
    GoToLine,
    /// Data grid row filter (text, `column:text`, `column>10`, …).
    ReviewFilter,
    /// Find in the read-only view of a large file.
    LargeFind,
}

impl InputKind {
    /// The dialog title, English and Vietnamese.
    pub fn title(&self) -> (&'static str, &'static str) {
        match self {
            Self::Open => ("OPEN A PATH", "MỞ THEO ĐƯỜNG DẪN"),
            Self::SaveAs | Self::SaveAsThenClose(_) => ("SAVE AS", "LƯU THÀNH"),
            Self::Command => ("RUN A COMMAND · F2", "CHẠY LỆNH · F2"),
            Self::GoToLine => ("GO TO LINE · Ctrl+G", "ĐI TỚI DÒNG · Ctrl+G"),
            Self::ReviewFilter => ("FILTER ROWS · /", "LỌC DÒNG · /"),
            Self::LargeFind => ("FIND IN FILE · Ctrl+F", "TÌM TRONG FILE · Ctrl+F"),
        }
    }

    pub fn label(&self) -> &str {
        match self {
            Self::Open => "File path to open",
            Self::SaveAs | Self::SaveAsThenClose(_) => "Save to NEW path",
            Self::Command => "Command (F1 lists commands)",
            Self::GoToLine => "Go to line[:column] (1-based)",
            Self::ReviewFilter => "Filter rows: text · column:text · column>10 (empty clears)",
            Self::LargeFind => "Find in the whole file (lowercase ignores case for A to Z)",
        }
    }
}

/// Quit/Close requested while a save runs: performed once that save
/// succeeds (with the usual unsaved-changes checks), dropped if it fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AfterSave {
    Quit,
    /// "Save all & quit": save the next unsaved file tab, then repeat; quit
    /// once nothing is unsaved.
    SaveAllQuit,
    /// Tab key: document id and whether it is a review tab.
    Close(u64, bool),
    /// "Save & close" of several tabs (`App::closing`): save the next
    /// unsaved one, then repeat; close them once each is saved.
    SaveAllClose,
}

/// A button of the confirmation dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// Save (or Save As / Save all), then perform the action.
    Save,
    /// Perform the action: discard, reload or open.
    Accept,
    /// Closing several tabs: close the saved ones, keep the unsaved open.
    Keep,
    /// Large file: show it read-only without loading it.
    View,
    Cancel,
}

#[derive(Debug, Clone)]
pub enum Action {
    Close,
    CloseTab(usize),
    /// Close several tabs, some of them unsaved.
    CloseMany(close_tabs::CloseMany),
    Quit,
    Reload,
    OpenLarge {
        path: PathBuf,
        replace: Option<u64>,
        encoding: Option<TextEncoding>,
    },
    /// Reopen the active tab's file decoding it with this encoding.
    ReopenWith(TextEncoding),
    /// The file's encoding cannot hold a character: save it as UTF-8.
    SaveUtf8,
}

#[derive(PartialEq, Eq)]
enum ModalClick {
    Tab(u64),
    File(PathBuf),
    Search(u64, usize),
    Symbol(usize),
}

pub use crate::settings_form::SettingsForm;

pub enum Modal {
    Input {
        kind: InputKind,
        value: String,
    },
    Confirm {
        action: Action,
        message: String,
        /// Index into `choices` of the focused button.
        selected: usize,
        choices: Vec<Choice>,
    },
    Help,
    /// F9 view and language options, committed on Apply.
    /// The screen previews the chosen theme while the dialog is open.
    Settings(SettingsForm),
    ReviewOptions {
        selected: usize,
    },
    FilePicker(Box<FilePicker>),
    FileInfo(FileInfo),
    Tabs(TabManager),
    /// Close this tab, the others, those to the left … (right-click a tab,
    /// Alt+Shift+W).
    TabMenu(close_tabs::TabMenu),
    Search(crate::search::Search),
    FindFiles(Box<crate::find_files::Form>),
    /// Reopen with / save with an encoding (F2 `encoding`, or a click on
    /// the encoding in the status bar).
    Encoding(EncodingForm),
    /// Go to section (Ctrl+R).
    Symbols(Box<crate::symbols::Picker>),
    /// The variables of an AI prompt tab (Alt+Shift+V).
    PromptVars(Box<PromptVars>),
    /// Alt+Shift+R on a tab that is not a prompt: a quick action for the
    /// local AI server.
    AiQuick(Box<local_ai::QuickActions>),
    /// Insert another tab's text into a prompt (Alt+Shift+I).
    PromptInsert(Box<PromptInsert>),
    /// Send the data grid's rows to a prompt (`p` in the grid).
    SendRows(Box<SendRows>),
    /// How a new prompt starts, or a template to insert (Alt+Shift+P / T).
    PromptTemplates(Box<PromptTemplates>),
    /// How to connect AI apps to `guinea --mcp` (F9 › M, F2 `mcp-setup`).
    McpSetup(Box<crate::mcp_setup::McpSetup>),
    /// Is there a newer version, and updating to it (F2 `check-update`).
    Update(Box<update_ui::UpdateDialog>),
}

/// The encodings the Encoding dialog lists, with UTF-8 BOM as its own row.
pub const ENCODING_CHOICES: [(TextEncoding, bool); 12] = [
    (TextEncoding::Utf8, false),
    (TextEncoding::Utf8, true),
    (TextEncoding::Utf16Le, false),
    (TextEncoding::Utf16Be, false),
    (TextEncoding::Windows1252, false),
    (TextEncoding::Windows1258, false),
    (TextEncoding::Windows1250, false),
    (TextEncoding::Windows1251, false),
    (TextEncoding::ShiftJis, false),
    (TextEncoding::Gb18030, false),
    (TextEncoding::Big5, false),
    (TextEncoding::EucKr, false),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EncodingForm {
    /// Index into [`ENCODING_CHOICES`].
    pub selected: usize,
    /// Reopen the file with the encoding (true) or save with it (false).
    pub reopen: bool,
}

#[derive(Debug, Clone)]
enum Job {
    Open {
        path: PathBuf,
        replace: Option<u64>,
        /// Decode with this encoding instead of detecting it.
        encoding: Option<TextEncoding>,
    },
    Save {
        id: u64,
    },
    /// `bookmarks`: merge the worker's bookmarks back (Mark → bookmark).
    Compute {
        id: u64,
        bookmarks: bool,
    },
}

#[derive(Debug, thiserror::Error)]
enum WorkerError {
    #[error(transparent)]
    File(#[from] FileError),
    #[error(transparent)]
    Edit(#[from] guinea_core::EditError),
}

struct Completed {
    job: Job,
    result: Result<Document, WorkerError>,
    warning: Option<String>,
}

/// One left click in the editor text, for counting quick clicks.
#[derive(Debug, Clone, Copy)]
pub(crate) struct EditorClick {
    at: Instant,
    column: u16,
    row: u16,
    count: u8,
    document: u64,
}

/// Settings applied when Guinea Note starts next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NextLaunch {
    pub mouse: bool,
    pub recovery: bool,
    pub session: bool,
    pub tab_width: usize,
    pub clipboard: crate::clipboard::Mode,
}

impl NextLaunch {
    pub fn of(config: &Config) -> Self {
        Self {
            mouse: config.mouse,
            recovery: config.recovery,
            session: config.session,
            tab_width: config.tab_width,
            clipboard: config.clipboard,
        }
    }
}

pub struct App {
    /// Two tabs side by side, when split.
    pub split: Option<SplitPanes>,
    /// Variable values of AI prompt tabs, by tab id (kept for the session).
    pub prompt_values: std::collections::HashMap<u64, std::collections::BTreeMap<String, String>>,
    pub prompt_values_revision: u64,
    pub prompt_stats_cache: Option<((u64, u64, u64), PromptStats)>,
    /// A long prompt's counts being made on a worker, for this cache key.
    pub(crate) prompt_stats_job: Option<((u64, u64, u64), std::sync::mpsc::Receiver<PromptStats>)>,
    pub agent: Option<guinea_service::ipc::Bridge>,
    agent_leases: std::collections::HashMap<u64, agent::LeaseState>,
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub config: Config,
    pub modal: Option<Modal>,
    pub message: String,
    /// The message shown as a failure (red on the status bar) while
    /// `message` still holds this text; see [`App::fail`].
    pub(crate) error_message: Option<String>,
    pub exit: bool,
    pub redraw: bool,
    pub page_height: usize,
    /// Columns the editor panes had in the last frame; `u16::MAX` until one
    /// is drawn, so nothing is treated as hidden before the layout is known.
    pub pane_width: u16,
    /// Text columns of the last frame (0 before one is drawn): the row width
    /// word wrap used, so Up/Down move by the rows on screen.
    pub text_width: usize,
    /// Logical lines shown in the last frame, for scrollbars and the map.
    pub visible_lines: usize,
    /// Other visible smart-highlight occurrences counted in the last frame.
    pub(crate) visible_occurrences: usize,
    /// Widest visible line in the last frame (cells), the horizontal
    /// scrollbar's extent.
    pub content_cells: usize,
    pub(crate) scroll_drag: Option<ScrollDrag>,
    /// Default file-picker location and Agent workspace scope (see `new`).
    pub root: PathBuf,
    pub hits: HitRegions,
    pub preferences: Preferences,
    /// F9 choices that take effect at the next start (mouse capture,
    /// recovery, session, clipboard, tab width), as chosen.
    pub next_launch: NextLaunch,
    /// A local AI answer streaming into a tab.
    pub(crate) ai_job: Option<local_ai::Job>,
    /// F9 › AI local: a server probe or test call running.
    pub(crate) ai_settings_job: Option<local_ai::SettingsJob>,
    /// Your contexts from `ai-contexts.toml` (built-in ones are added
    /// where they are used; see `ai_context::all`).
    pub(crate) ai_contexts: Vec<crate::ai_context::AiContext>,
    /// Newer versions of Guinea Note.
    pub updates: update_ui::Updates,
    /// Models that sent their thinking as plain text in this run.
    pub(crate) ai_plain_thinkers: Vec<String>,
    pub recovery: crate::recovery::Recovery,
    pub palette_index: usize,
    pub help_scroll: usize,
    pub help_height: usize,
    pub help_rows: usize,
    pub focus_mode: bool,
    pub layout: crate::layout_worker::LayoutWorker,
    /// Multi-line syntax state still propagating toward the viewport.
    pub syntax_pending: bool,
    mouse_selecting: Option<u64>,
    /// Alt+press in the editor: where it started (block corner and cell)
    /// and whether it was dragged (a block) or not (a caret toggles).
    alt_drag: Option<(guinea_core::BlockPoint, (u16, u16), bool)>,
    selection_scroll: Option<SelectionScroll>,
    last_modal_click: Option<(std::time::Instant, ModalClick)>,
    /// The last left click in the editor, to tell double and triple clicks.
    editor_clicks: Option<EditorClick>,
    saving: bool,
    after_save: Option<AfterSave>,
    /// The tabs `AfterSave::SaveAllClose` closes, and the tab to return to.
    closing: Option<(close_tabs::CloseMany, u64)>,
    quit_after_settings: bool,
    readonly: bool,
    next_untitled: usize,
    pub clipboard: crate::clipboard::Clipboard,
    paste_target: Option<u64>,
    input_batch: bool,
    /// Text Enter adds after the newline once the input burst ends (so a
    /// pasted newline adds nothing): document id, revision, text before the
    /// caret and text after it (the closer of a bracket pair), or the
    /// start of an empty list item to remove with the newline.
    pending_indent: Option<(u64, u64, command_ui::SmartEnter)>,
    /// Last wheel notch: when, which way, and how many came in quick
    /// succession (fast flicks scroll further).
    wheel: Option<(std::time::Instant, bool, u8)>,
    search: String,
    replacement: String,
    search_options: guinea_core::SearchOptions,
    /// Find in Files: the running search, its last shown progress (files,
    /// matches), the last folder and filters, and a result waiting for its
    /// file to open.
    find_job: Option<crate::find_files::Job>,
    find_progress: (usize, usize),
    find_folder: Option<String>,
    find_filters: String,
    find_jump: Option<find_files_ui::Jump>,
    /// Word completion popup and the word indexes of open documents.
    pub(crate) completion: Option<crate::complete::Popup>,
    word_indexes: complete_ui::WordIndexes,
    /// Compare tabs: the running job, and the text tab active now and
    /// the one active before it.
    compare_job: Option<crate::compare::Job>,
    current_doc: Option<u64>,
    previous_doc: Option<u64>,
    pending: Option<Receiver<Completed>>,
    worker: Option<thread::JoinHandle<()>>,
    pub(crate) queued: VecDeque<PathBuf>,
    /// Positions and active tab still to apply from the previous session.
    pub session: Option<crate::session::Restore>,
    /// A session file is written on exit (`session = true` and a place for
    /// it), so hot exit can name the kept drafts there.
    pub session_enabled: bool,
    /// Hot exit: each unsaved tab's kept draft, written into the session.
    pub kept: std::collections::HashMap<u64, PathBuf>,
    /// The empty tab the editor started on, until everything it was started
    /// with is open: it then gives way.
    pub(crate) start_tab: Option<u64>,
    /// Keeps the session file current while the editor runs.
    pub session_file: Option<crate::session::Live>,
    /// Crash recovery's draft of each unsaved document right now, by
    /// document id, and every draft it loaded at the start.
    drafts: std::collections::HashMap<u64, PathBuf>,
    loaded_drafts: std::collections::HashSet<PathBuf>,
    /// Quit waits for a settings save, then keeps the unsaved tabs.
    keep_on_exit: bool,
    /// Recently opened or saved files (F2 `open-recent`, Ctrl+R in Open).
    pub recent: crate::recent::Recent,
    /// Up/Down presses waiting for the caret line's display index: without
    /// it the goal column of a caret deep in a multi-MiB line would be
    /// counted on the input thread. Applied in order once the index lands,
    /// or before any other input so nothing is reordered.
    queued_moves: Vec<(Movement, bool)>,
    /// The document the running job reads or replaces; `None` when it
    /// touches no open tab (a file opening into a new tab).
    pending_document: Option<u64>,
    /// The running job is a line/case/comment tool that Esc may cancel.
    pending_cancellable: bool,
    /// Cancelled workers still finishing; their results are discarded.
    retired: Vec<thread::JoinHandle<()>>,
    /// The job's worker, waiting for the next frame flush, and the poll it
    /// was created in.
    deferred_worker: Option<(Box<dyn FnOnce() + Send + 'static>, u64)>,
    polls: u64,
    /// Keys and pastes received while a job paused edits, in arrival order.
    deferred: VecDeque<Event>,
    deferred_bytes: usize,
    /// Whether a dialog was open when the queue started.
    deferred_modal: bool,
    /// Input arrived after the queue filled and was refused.
    deferred_full: bool,
}

/// Split shows source and review side by side from this many columns; a
/// narrower layout shows the review alone (see `App::reading`).
pub(crate) const SPLIT_MIN_WIDTH: u16 = 76;

/// Bounds of the typing queue kept while a background job pauses edits.
const MAX_DEFERRED_EVENTS: usize = 1024;
const MAX_DEFERRED_PASTE_BYTES: usize = 4 * 1024 * 1024;

impl App {
    pub fn new(files: Vec<PathBuf>, readonly: bool, config: Config) -> Self {
        // Folders are rejected before the terminal starts (lib.rs). The root
        // only scopes the file-picker default and the Agent workspace policy:
        // the first file's folder, else the current directory.
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let root = files
            .first()
            .and_then(|path| path.parent())
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(|parent| cwd.join(parent))
            .unwrap_or(cwd);
        let mut document = Document::default();
        document.readonly = readonly;
        let clipboard = crate::clipboard::Clipboard::new(config.clipboard);
        let next_launch = NextLaunch::of(&config);
        Self {
            next_launch,
            ai_job: None,
            ai_settings_job: None,
            ai_contexts: Vec::new(),
            updates: update_ui::Updates::default(),
            ai_plain_thinkers: Vec::new(),
            split: None,
            prompt_values: std::collections::HashMap::new(),
            prompt_values_revision: 0,
            prompt_stats_cache: None,
            prompt_stats_job: None,
            agent: None,
            agent_leases: std::collections::HashMap::new(),
            tabs: vec![Tab::new(document)],
            active: 0,
            config,
            modal: None,
            message: "Ready — open a file to begin".into(),
            error_message: None,
            exit: false,
            redraw: true,
            page_height: 20,
            pane_width: u16::MAX,
            text_width: 0,
            visible_lines: 1,
            visible_occurrences: 0,
            content_cells: 0,
            scroll_drag: None,
            root,
            hits: HitRegions::default(),
            preferences: Preferences::default(),
            recovery: crate::recovery::Recovery::default(),
            palette_index: 0,
            help_scroll: 0,
            help_height: 1,
            help_rows: 0,
            focus_mode: false,
            layout: crate::layout_worker::LayoutWorker::default(),
            syntax_pending: false,
            mouse_selecting: None,
            alt_drag: None,
            selection_scroll: None,
            last_modal_click: None,
            editor_clicks: None,
            readonly,
            next_untitled: 2,
            saving: false,
            after_save: None,
            closing: None,
            quit_after_settings: false,
            clipboard,
            paste_target: None,
            input_batch: false,
            pending_indent: None,
            wheel: None,
            search: String::new(),
            replacement: String::new(),
            search_options: guinea_core::SearchOptions::default(),
            find_job: None,
            find_progress: (0, 0),
            find_folder: None,
            find_filters: String::new(),
            find_jump: None,
            completion: None,
            word_indexes: Default::default(),
            compare_job: None,
            current_doc: None,
            previous_doc: None,
            pending: None,
            worker: None,
            queued: files.into(),
            session: None,
            session_enabled: false,
            kept: std::collections::HashMap::new(),
            start_tab: None,
            session_file: None,
            drafts: std::collections::HashMap::new(),
            loaded_drafts: std::collections::HashSet::new(),
            keep_on_exit: false,
            recent: crate::recent::Recent::default(),
            queued_moves: Vec::new(),
            pending_document: None,
            pending_cancellable: false,
            retired: Vec::new(),
            deferred_worker: None,
            polls: 0,
            deferred: VecDeque::new(),
            deferred_bytes: 0,
            deferred_modal: false,
            deferred_full: false,
        }
    }

    /// A local AI answer streaming in, or F9 checking a server: the loop
    /// wakes every 20 ms (the answer arrives in small pieces; the loading
    /// bar steps every 40 ms), not every 8 ms.
    pub fn ai_work(&self) -> bool {
        self.ai_job.is_some() || self.ai_settings_job.is_some() || self.updates.asked()
    }

    /// Work that wants the loop to wake every 8 ms: everything but a local
    /// AI job, which polls at a calmer pace ([`App::ai_work`]).
    pub fn fast_work(&self) -> bool {
        !self.agent_leases.is_empty()
            || !self.retired.is_empty()
            || self.layout.busy()
            || self.syntax_pending
            || self.clipboard.busy()
            || (cfg!(not(windows)) && self.agent.is_some())
            || self.busy()
            || self.preferences.busy()
            || self.recovery.busy()
            || matches!(&self.modal, Some(Modal::FilePicker(p)) if p.busy())
            || matches!(&self.modal, Some(Modal::FileInfo(p)) if p.busy())
            || matches!(&self.modal, Some(Modal::Search(p)) if p.busy())
            || self.find_job.is_some()
            || self.completion.as_ref().is_some_and(|p| p.job.is_some())
            || self.compare_job.is_some()
            || self.large_busy()
            || self.prompt_stats_job.is_some()
            || std::iter::once(self.active)
                .chain(self.shown_beside())
                .map(|index| &self.tabs[index])
                .any(|tab| {
                    !tab.ai_running() && tab.review.needs_poll(&tab.document, self.config.language)
                })
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    /// The tab drawn in the pane beside the active one, when split.
    pub(crate) fn shown_beside(&self) -> Option<usize> {
        let split = self.split.as_ref()?;
        if self.hits.other_pane.width == 0 {
            return None;
        }
        self.tabs
            .iter()
            .position(|tab| tab.id == split.other)
            .filter(|index| *index != self.active)
    }
    pub fn document(&self) -> &Document {
        &self.tabs[self.active].document
    }
    /// Whether the caret line's exact layout is being (or must be) built on
    /// the layout worker; render and mouse code then avoid exact queries.
    pub fn caret_layout_pending(&self) -> bool {
        let document = self.document();
        let line = document.cursor_line();
        let start = document.buffer().line_to_char(line).unwrap_or(0);
        document.layout_pending(
            line,
            self.config.tab_width,
            document.cursor().saturating_sub(start),
            0,
        )
    }
    pub fn welcome(&self) -> bool {
        self.tabs.len() == 1
            && self.document().path.is_none()
            && self.document().buffer().len_chars() == 0
            && !self.document().is_dirty()
            && self.tabs[self.active].large.is_none()
    }
    fn document_mut(&mut self) -> &mut Document {
        &mut self.tabs[self.active].document
    }

    /// The review is the only pane on screen: a full review, or a split view
    /// in a layout too narrow for two panes. Keys then scroll the review and
    /// Esc returns to the source; a source that is not shown is never edited.
    pub(crate) fn reading(&self) -> bool {
        match self.tabs[self.active].review.mode {
            ViewMode::Review => true,
            ViewMode::Split => self.pane_width < SPLIT_MIN_WIDTH && !self.welcome(),
            ViewMode::Source => false,
        }
    }

    /// Shows `text` as a failure: red on the status bar until another
    /// message replaces it.
    pub(crate) fn fail(&mut self, text: String) {
        self.error_message = Some(text.clone());
        self.message = text;
        self.redraw = true;
    }

    /// Whether the status bar shows a failure now.
    pub(crate) fn message_is_error(&self) -> bool {
        self.error_message.as_deref() == Some(self.message.as_str()) && !self.message.is_empty()
    }

    pub(crate) fn prompt(&mut self, kind: InputKind) {
        self.palette_index = 0;
        self.modal = Some(Modal::Input {
            kind,
            value: String::new(),
        });
    }

    fn edit(&mut self, command: impl FnOnce(&mut Document) -> Result<(), guinea_core::EditError>) {
        if self.ai_streaming_here() {
            self.message = self
                .config
                .language
                .tr("The local AI is still answering; Esc cancels")
                .into_owned();
            return;
        }
        if self.tabs[self.active].ai_action.is_some() {
            self.message = "AI is working in this tab; read-only until it finishes".into();
            return;
        }
        if self.reading() {
            self.message = "Review is read-only; F8 or Esc returns to source".into();
            return;
        }
        let trimmed = self.document().history_status().trimmed;
        if let Err(error) = command(self.document_mut()) {
            self.message = error.to_string();
        } else if self.document().history_status().trimmed != trimmed {
            self.message = self
                .config
                .language
                .tr("Older Undo steps trimmed to keep history within its budget")
                .into_owned();
        }
    }

    fn start_open(&mut self, path: PathBuf, replace: Option<u64>, limit: u64) {
        self.start_open_with(path, replace, limit, None);
    }

    /// Opens (or, with `replace`, reloads) `path`, decoding it with
    /// `encoding` when one was chosen.
    fn start_open_with(
        &mut self,
        path: PathBuf,
        replace: Option<u64>,
        limit: u64,
        encoding: Option<TextEncoding>,
    ) {
        if self.pending.is_some() {
            // One file job at a time; this open follows the running one.
            self.queued.push_back(path);
            return;
        }
        // A reload pauses its tab; a new file pauses only the pristine blank
        // tab it would replace (typing there would otherwise be stranded).
        self.pending_document = replace.or_else(|| {
            (self.tabs.len() == 1
                && self.document().path.is_none()
                && self.document().text().is_empty()
                && !self.document().is_dirty())
            .then(|| self.document().id)
        });
        self.pending_cancellable = false;
        let readonly = self.readonly;
        let job = Job::Open {
            path: path.clone(),
            replace,
            encoding,
        };
        let (sender, receiver) = mpsc::channel();
        self.pending = Some(receiver);
        self.message = self.config.language.render(Msg::Opening(&path));
        let tab_width = self.config.tab_width;
        self.spawn_after_frame(Box::new(move || {
            let result = guinea_io::open_with(&path, readonly, limit, encoding)
                .inspect(|document| {
                    document.prepare_view(tab_width);
                })
                .map_err(Into::into);
            let _ = sender.send(Completed {
                job,
                result,
                warning: None,
            });
        }));
    }

    fn start_save(&mut self, path: PathBuf) {
        if self.pending.is_some() {
            self.message = "Background operation in progress; retry when complete".into();
            return;
        }
        if self.document().readonly {
            self.message = "Document is read-only".into();
            return;
        }
        let mut document = self.document().worker_snapshot();
        let job = Job::Save { id: document.id };
        self.pending_document = Some(document.id);
        self.pending_cancellable = false;
        let (sender, receiver) = mpsc::channel();
        self.pending = Some(receiver);
        self.saving = true;
        self.message = self.config.language.render(Msg::Saving(&path));
        self.spawn_after_frame(Box::new(move || {
            let report = guinea_io::save(&mut document, &path);
            let (result, warning) = match report {
                Ok(report) => (Ok(document), report.warning),
                Err(error) => (Err(error.into()), None),
            };
            let _ = sender.send(Completed {
                job,
                result,
                warning,
            });
        }));
    }

    fn start_compute(
        &mut self,
        label: &str,
        task: impl FnOnce(&mut Document) -> Result<String, guinea_core::EditError> + Send + 'static,
    ) {
        self.start_compute_with(label, false, task);
    }

    /// Like `start_compute`; with `bookmarks`, the bookmarks the task sets on
    /// the (initially bookmark-free) snapshot are added to the tab when the
    /// text is still at the same revision.
    fn start_compute_with(
        &mut self,
        label: &str,
        bookmarks: bool,
        task: impl FnOnce(&mut Document) -> Result<String, guinea_core::EditError> + Send + 'static,
    ) {
        if self.pending.is_some() {
            self.message = "Background operation in progress; retry when complete".into();
            return;
        }
        if self.retired.len() >= 2 {
            // Bound CPU spent on cancelled results that are still finishing.
            self.message = "Background operation in progress; retry when complete".into();
            return;
        }
        let mut document = self.document().worker_snapshot();
        self.pending_document = Some(document.id);
        self.pending_cancellable = true;
        let job = Job::Compute {
            id: document.id,
            bookmarks,
        };
        let (sender, receiver) = mpsc::channel();
        self.pending = Some(receiver);
        self.message = self.config.language.render(Msg::Working(label));
        self.spawn_after_frame(Box::new(move || {
            let (result, warning) = match task(&mut document) {
                Ok(message) => (Ok(document), Some(message)),
                Err(error) => (Err(error.into()), None),
            };
            let _ = sender.send(Completed {
                job,
                result,
                warning,
            });
        }));
    }

    /// Workers start after the next frame is flushed (or on the following
    /// poll when nothing draws): spawning before the frame let a just-started
    /// open of a 12 MiB file preempt that frame's terminal write for 52 ms on
    /// one CPU, the same effect the layout worker already avoids.
    fn spawn_after_frame(&mut self, work: Box<dyn FnOnce() + Send + 'static>) {
        self.deferred_worker = Some((work, self.polls));
    }

    /// Called by the event loop right after a frame is flushed.
    pub fn start_workers(&mut self) {
        if let Some((work, _)) = self.deferred_worker.take() {
            self.worker = Some(thread::spawn(work));
        }
    }

    fn join_worker(&mut self) {
        if let Some(worker) = self.worker.take()
            && let Err(panic) = worker.join()
        {
            std::panic::resume_unwind(panic);
        }
    }

    /// Joins cancelled workers that finished (a panic still propagates).
    fn reap_retired(&mut self) {
        let mut index = 0;
        while index < self.retired.len() {
            if self.retired[index].is_finished() {
                if let Err(panic) = self.retired.swap_remove(index).join() {
                    std::panic::resume_unwind(panic);
                }
            } else {
                index += 1;
            }
        }
    }

    /// Called once per event-loop iteration, never blocking on pending work.
    pub fn poll_jobs(&mut self) {
        self.polls = self.polls.wrapping_add(1);
        if self
            .deferred_worker
            .as_ref()
            .is_some_and(|(_, at)| self.polls.wrapping_sub(*at) > 1)
        {
            self.start_workers();
        }
        self.reap_retired();
        self.poll_recovery();
        if let Some(mut live) = self.session_file.take() {
            live.poll(self);
            self.session_file = Some(live);
        }
        self.poll_agent();
        self.poll_search();
        self.poll_find_files();
        self.poll_completion();
        self.poll_compare();
        self.poll_large();
        self.poll_prompt_stats();
        self.poll_local_ai();
        self.poll_updates();
        self.note_active();
        if self.layout.poll(&self.tabs) {
            self.redraw = true;
            if !self.queued_moves.is_empty() && !self.caret_layout_pending() {
                self.flush_moves();
            }
        }
        if self.syntax_pending {
            self.redraw = true;
        }
        self.poll_clipboard();
        let mut documents_changed = false;
        if let Some(result) = self.preferences.poll() {
            self.redraw = true;
            match result {
                Ok(true) => self.message = "Settings saved".into(),
                // A remembered view toggle keeps its own message.
                Ok(false) => {}
                Err(error) => {
                    let message = self
                        .config
                        .language
                        .render(Msg::SettingsSaveFailed(&error.to_string()));
                    self.fail(message);
                }
            }
        }
        let mut save_to = None;
        let opened = match &mut self.modal {
            Some(Modal::FilePicker(picker)) => {
                let (changed, path) = picker.poll();
                self.redraw |= changed;
                match (path, picker.save) {
                    (Some(path), Some(mode)) => {
                        save_to = Some((path, mode));
                        None
                    }
                    (path, _) => path,
                }
            }
            Some(Modal::FileInfo(info)) => {
                self.redraw |= info.poll();
                None
            }
            _ => None,
        };
        if let Some(path) = opened {
            self.modal = None;
            self.start_open(path, None, self.config.large_file_warning_bytes);
            self.redraw = true;
        }
        if let Some((path, mode)) = save_to {
            self.modal = None;
            self.save_from_picker(path, mode);
            self.redraw = true;
        }
        if let Some(receiver) = &self.pending {
            let result = receiver.try_recv();
            match result {
                Ok(completed) => {
                    documents_changed = true;
                    self.pending = None;
                    self.pending_document = None;
                    self.pending_cancellable = false;
                    self.saving = false;
                    self.join_worker();
                    self.redraw = true;
                    let saved = matches!(
                        (&completed.job, &completed.result),
                        (Job::Save { .. }, Ok(_))
                    );
                    self.finish_job(completed);
                    self.run_after_save(saved);
                }
                Err(TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.pending_document = None;
                    self.pending_cancellable = false;
                    self.saving = false;
                    self.join_worker();
                    self.redraw = true;
                    self.message =
                        "File worker failed; document retained. Retry or save to a new path."
                            .into();
                    self.run_after_save(false);
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if !self.busy()
            && self.modal.is_none()
            && let Some(path) = self.queued.pop_front()
        {
            self.start_open(path, None, self.config.large_file_warning_bytes);
            self.redraw = true;
        }
        self.sync_review_tabs();
        let mut cached = self
            .tabs
            .iter()
            .map(|t| t.review.cache_bytes())
            .sum::<usize>();
        let mut layouts = self
            .tabs
            .iter()
            .map(|t| t.document.view_cache_bytes())
            .sum::<usize>();
        let beside = self
            .shown_beside()
            .filter(|index| self.tabs[*index].ai_answer());
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            if index == self.active || Some(index) == beside {
                continue;
            }
            tab.review.suspend();
            if cached > 32 * 1024 * 1024 {
                let before = tab.review.cache_bytes();
                tab.review.release_cache();
                cached = cached.saturating_sub(before - tab.review.cache_bytes());
            }
            if layouts > 32 * 1024 * 1024 {
                let bytes = tab.document.view_cache_bytes();
                tab.document.clear_view_cache();
                layouts = layouts.saturating_sub(bytes);
            }
        }
        if documents_changed && let Some(Modal::Tabs(manager)) = &mut self.modal {
            manager.refresh(&self.tabs, self.active, self.config.language);
        }
        let theme = self.theme();
        let locale = self.config.language;
        // An answer in the pane beside the tab being typed in streams on.
        for index in std::iter::once(self.active).chain(beside) {
            if self.ai_guarded(self.tabs[index].id) {
                continue;
            }
            let tab = &mut self.tabs[index];
            if tab.review.poll(&tab.document, theme, locale) {
                self.redraw = true;
            }
        }
        if self.quit_after_settings && !self.preferences.busy() {
            if std::mem::take(&mut self.keep_on_exit) {
                self.quit_after_settings = false;
                self.keep_and_exit();
            } else {
                self.exit = true;
            }
        }
    }

    fn poll_recovery(&mut self) {
        if let Some(outcome) = self.recovery.poll() {
            match outcome {
                crate::recovery::Outcome::Loaded(drafts, warnings) => {
                    let mut count = 0;
                    let mut unwritten = 0;
                    for mut recovered in drafts {
                        recovered.document.readonly = self.readonly;
                        self.drafts
                            .insert(recovered.document.id, recovered.checkpoint.clone());
                        self.loaded_drafts.insert(recovered.checkpoint.clone());
                        // The session names this unsaved tab: it reopens as it
                        // was, on its file and without a "Recovered" title.
                        if let Some(target) = self.session.as_mut().and_then(|s| {
                            s.draft(
                                &recovered.checkpoint,
                                recovered.source.as_deref(),
                                recovered.document.id,
                            )
                        }) {
                            let mut document = recovered.document;
                            if let Some(path) = target.path {
                                // The session keeps the display form (`C:\…`);
                                // saving compares the resolved one (`\\?\C:\…`
                                // on Windows), and a mismatch was refused as
                                // "destination already exists".
                                document.path =
                                    Some(guinea_io::absolute_path(&path).unwrap_or(path));
                                document.fingerprint = target.fingerprint;
                                document.recovery_source = None;
                            }
                            self.tabs.push(Tab::new(document));
                            self.active = self.tabs.len() - 1;
                            if let Some((line, column)) = target.caret {
                                self.restore_caret(self.active, line, column);
                            }
                            self.restore_tab_state(self.active, target.tab);
                            continue;
                        }
                        // A file that was never written (a new prompt): the
                        // draft is all there is of it, so it goes on as that
                        // unsaved file. Saving still refuses to overwrite one
                        // that appears there meanwhile.
                        if let Some(path) = recovered
                            .source
                            .as_deref()
                            .filter(|p| !crate::file_picker::is_network_path(p))
                            .filter(|p| matches!(p.try_exists(), Ok(false)))
                            .and_then(|p| guinea_io::absolute_path(p).ok())
                        {
                            recovered.document.path = Some(path);
                            recovered.document.recovery_source = None;
                            self.tabs.push(Tab::new(recovered.document));
                            self.active = self.tabs.len() - 1;
                            unwritten += 1;
                            continue;
                        }
                        count += 1;
                        // The tab keeps the file's own name (or Untitled N),
                        // with no "Recovered" label; the status message says
                        // drafts were reopened.
                        let name = recovered
                            .source
                            .as_ref()
                            .and_then(|p| p.file_name())
                            .map(|p| p.to_string_lossy().into_owned());
                        let mut tab = Tab::new(recovered.document);
                        if name.is_none() {
                            tab.untitled = self.next_untitled;
                            self.next_untitled += 1;
                        }
                        tab.title_override = name;
                        self.tabs.push(tab);
                        self.active = self.tabs.len() - 1;
                    }
                    if unwritten > 0 && self.session.is_none() {
                        self.message = self.config.language.render(Msg::SessionRestored {
                            files: unwritten,
                            unsaved: unwritten,
                            missing: 0,
                        });
                    }
                    if count > 0 {
                        self.message = self
                            .config
                            .language
                            .tr("Recovered drafts opened; use Save As to keep them")
                            .into_owned();
                    }
                    if !warnings.is_empty() {
                        self.message = format!(
                            "{}: {}",
                            self.config.language.tr("Recovery warning"),
                            warnings.join("; ")
                        );
                    }
                    self.session_drafts_done();
                }
                crate::recovery::Outcome::Error(error) => {
                    self.session_drafts_done();
                    self.message =
                        format!("{}: {error}", self.config.language.tr("Recovery warning"));
                }
                crate::recovery::Outcome::Saved(drafts) => {
                    let drafts = drafts.into_iter().collect();
                    if self.drafts != drafts {
                        self.drafts = drafts;
                        if let Some(live) = &mut self.session_file {
                            live.hurry();
                        }
                    }
                }
            }
            self.redraw = true;
        }
        self.drop_start_tab();
        self.recovery.checkpoint(&self.tabs);
    }

    fn finish_job(&mut self, completed: Completed) {
        match completed.result {
            Err(WorkerError::File(FileError::LargeFile { size, limit })) => {
                if let Job::Open {
                    path,
                    replace,
                    encoding,
                } = completed.job
                {
                    // Confirming still opens the file, just at its start.
                    if let Some(session) = self.session.as_mut() {
                        session.deferred(&path);
                    }
                    self.session_file_done(&path, None);
                    // The question replaces the "Opening…" line; leaving it would
                    // say the open is still running while it waits on the user.
                    self.message.clear();
                    let message = self.config.language.render(Msg::LargeFile { size, limit });
                    self.modal = Some(self.confirm_modal(
                        Action::OpenLarge {
                            path,
                            replace,
                            encoding,
                        },
                        message,
                    ));
                }
            }
            Err(WorkerError::File(FileError::Malformed(name))) => {
                self.message = self.config.language.render(Msg::Malformed(name));
                if let Job::Open { path, .. } = &completed.job {
                    self.session_file_done(path, None);
                }
            }
            // The file's encoding cannot hold a typed character: offer UTF-8.
            Err(WorkerError::File(FileError::Unmappable {
                character,
                encoding,
            })) if matches!(completed.job, Job::Save { .. }) => {
                let message = self.config.language.render(Msg::Unmappable {
                    character,
                    encoding,
                });
                self.message = message.clone();
                self.modal = Some(self.confirm_modal(Action::SaveUtf8, message));
            }
            Err(error) => {
                // Say which file and what was being done, in the user's
                // language, then why.
                let locale = self.config.language;
                let vi = locale == Locale::Vi;
                let detail = locale.message(&error.to_string());
                let name_of = |path: &std::path::Path| {
                    path.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| crate::paths::text(path))
                };
                let text = match &completed.job {
                    Job::Open { path, .. } => {
                        if vi {
                            format!("Không mở được {}: {detail}", name_of(path))
                        } else {
                            format!("Cannot open {}: {detail}", name_of(path))
                        }
                    }
                    Job::Save { id } => {
                        let name = self
                            .tabs
                            .iter()
                            .find(|t| t.review_source.is_none() && t.document.id == *id)
                            .map(|t| t.title(locale))
                            .unwrap_or_default();
                        if vi {
                            format!("Không lưu được {name}: {detail}")
                        } else {
                            format!("Cannot save {name}: {detail}")
                        }
                    }
                    Job::Compute { .. } => detail,
                };
                self.fail(text);
                if let Job::Open { path, .. } = &completed.job {
                    self.session_file_done(path, None);
                }
            }
            Ok(mut document) => {
                match completed.job {
                    Job::Save { id } => {
                        if let Some(tab) = self
                            .tabs
                            .iter_mut()
                            .find(|t| t.review_source.is_none() && t.document.id == id)
                        {
                            tab.document.accept_saved_snapshot(&document);
                            if let Some(path) = tab.document.path.as_deref() {
                                self.recent.touch(path);
                            }
                        }
                        self.message = completed.warning.unwrap_or_else(|| "Saved".into());
                        if let Some(path) = document.path.clone() {
                            self.settings_file_saved(&path);
                        }
                    }
                    Job::Compute { id, bookmarks } => {
                        if let Some(tab) = self
                            .tabs
                            .iter_mut()
                            .find(|t| t.review_source.is_none() && t.document.id == id)
                        {
                            if document.revision() == tab.document.revision() {
                                let selection = document.selection();
                                let _ = tab.document.select(selection.anchor, selection.head);
                                if bookmarks {
                                    tab.document
                                        .add_bookmarks(document.bookmarks().collect::<Vec<_>>());
                                }
                            } else {
                                let revision = tab.document.revision();
                                let _ = tab.document.accept_prepared(&document, revision);
                            }
                        }
                        self.message = completed.warning.unwrap_or_else(|| "Saved".into());
                    }
                    Job::Open {
                        replace: Some(id), ..
                    } => {
                        if let Some(tab) = self
                            .tabs
                            .iter_mut()
                            .find(|t| t.review_source.is_none() && t.document.id == id)
                        {
                            document.continue_identity(&tab.document);
                            *tab = Tab::new(document);
                        }
                        self.message = "Reloaded".into();
                        self.note_encoding();
                    }
                    Job::Open { .. } => {
                        if let Some(idx) = self.tabs.iter().position(|t| {
                            t.review_source.is_none() && t.document.path == document.path
                        }) {
                            self.active = idx;
                            self.message = "Already open; switched to its tab".into();
                        } else if self.tabs.len() == 1
                            && self.document().path.is_none()
                            && self.document().text().is_empty()
                            && !self.document().is_dirty()
                        {
                            self.tabs[0] = Tab::new(document);
                            self.message = "Opened".into();
                        } else {
                            self.tabs.push(Tab::new(document));
                            self.active = self.tabs.len() - 1;
                            self.message = "Opened".into();
                        }
                        if let Some(path) = self.document().path.clone() {
                            self.recent.touch(&path);
                            let index = self.active;
                            self.session_file_done(&path, Some(index));
                        }
                        self.note_encoding();
                        self.finish_find_jump();
                    }
                }
            }
        }
    }

    /// Move the caret `count` lines up or down. When the caret line's display
    /// index is still being built (or moves are already waiting for it), the
    /// moves are queued instead of counting a multi-MiB prefix right now.
    fn move_vertical(&mut self, movement: Movement, extend: bool, count: usize) {
        // Word wrap: Up/Down follow the rows on screen.
        if self.queued_moves.is_empty()
            && self.move_visual(matches!(movement, Movement::Down), extend, count)
        {
            return;
        }
        if self.queued_moves.is_empty() && self.caret_layout_pending() {
            let document = &self.tabs[self.active].document;
            self.layout
                .request(document, document.cursor_line(), self.config.tab_width);
        }
        if (self.queued_moves.is_empty() && !self.caret_layout_pending()) || !self.layout.busy() {
            self.flush_moves();
            for _ in 0..count {
                self.document_mut().move_cursor(movement, extend);
            }
            return;
        }
        // Bounded: holding a key down cannot grow this without limit.
        let room = 4096usize.saturating_sub(self.queued_moves.len());
        self.queued_moves
            .extend(std::iter::repeat_n((movement, extend), count.min(room)));
        self.message = "Indexing the long line… the caret follows".into();
    }

    /// Apply queued Up/Down moves in order (exact, possibly slow if the index
    /// is still missing: only when other input must not overtake them).
    fn flush_moves(&mut self) {
        for (movement, extend) in std::mem::take(&mut self.queued_moves) {
            self.document_mut().move_cursor(movement, extend);
        }
        self.tabs[self.active].follow_cursor = true;
        self.redraw = true;
    }

    /// One queued session file finished opening (`Some(tab index)`) or did not
    /// (counted as skipped unless already deferred). Restores its caret; after
    /// the last one, reselects the previously active tab and reports the
    /// restore (an open error stays visible when nothing else reopened).
    fn session_file_done(&mut self, path: &std::path::Path, opened: Option<usize>) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        match opened {
            Some(index) => {
                let id = self.tabs[index].document.id;
                if let Some(entry) = session.opened(path, id) {
                    self.restore_caret(index, entry.line, entry.column);
                    self.restore_tab_state(index, entry.tab);
                }
            }
            None => session.failed(path),
        }
        self.finish_session();
    }

    /// Once the named files and the recovered drafts are open, the empty
    /// start tab beside them goes (a session drops it itself).
    fn drop_start_tab(&mut self) {
        if self.recovery.busy()
            || self.busy()
            || !self.queued.is_empty()
            || self.session.is_some()
            || self.modal.is_some()
        {
            return;
        }
        let Some(id) = self.start_tab.take() else {
            return;
        };
        let Some(index) = self.tabs.iter().position(|t| {
            t.document.id == id
                && t.document.path.is_none()
                && t.large.is_none()
                && !t.document.is_dirty()
                && t.document.buffer().len_chars() == 0
        }) else {
            return;
        };
        if self.tabs.len() > 1 {
            self.tabs.remove(index);
            if self.active > index {
                self.active -= 1;
            }
            self.active = self.active.min(self.tabs.len() - 1);
            self.redraw = true;
        }
    }

    /// Puts the caret of tab `index` at a stored line and grapheme column.
    fn restore_caret(&mut self, index: usize, line: usize, column: usize) {
        let document = &self.tabs[index].document;
        let at = modal_ui::grapheme_column_to_char(document, line, column)
            .or_else(|| document.line_bounds(line).ok().map(|b| b.start));
        // A draft already has its selection; only a moved caret replaces it.
        if let Some(at) = at
            && document.cursor() != at
            && self.tabs[index].document.select(at, at).is_ok()
        {
            self.tabs[index].follow_cursor = true;
        }
    }

    /// Makes tab `index` again what it was: an AI prompt with its values, an
    /// AI answer, the view it was read in, its name or number.
    fn restore_tab_state(&mut self, index: usize, state: crate::session::TabState) {
        let tab = &mut self.tabs[index];
        tab.review.mode = state.view();
        if tab.document.path.is_none() {
            // Sessions written by 0.4.3 and earlier name neither.
            tab.title_override = state.title.or_else(|| {
                let source = tab.document.recovery_source.as_deref()?;
                Some(source.file_name()?.to_string_lossy().into_owned())
            });
            if tab.title_override.is_none() {
                tab.untitled = state.untitled.unwrap_or(self.next_untitled);
                self.next_untitled = self.next_untitled.max(tab.untitled.saturating_add(1));
            }
        }
        if !state.values.is_empty() {
            self.prompt_values.insert(tab.id, state.values);
            self.prompt_values_revision += 1;
        }
        if let Some(answer) = state.answer {
            if let (Some(session), Some(prompt)) = (self.session.as_mut(), answer.prompt) {
                session.answers(tab.document.id, prompt);
            }
            local_ai::restore_answer(tab, answer);
        }
    }

    /// Starts reopening the previous session: blank new files (a prompt
    /// nothing was typed in yet) are back at once, the others follow.
    pub(crate) fn restore_session(&mut self, mut restore: crate::session::Restore) {
        let blanks = restore.take_blanks();
        for entry in &blanks {
            let mut document = Document::default();
            document.readonly = self.readonly;
            document.path =
                Some(guinea_io::absolute_path(&entry.path).unwrap_or_else(|_| entry.path.clone()));
            restore.placed(document.id, entry.at);
            self.tabs.push(Tab::new(document));
        }
        let first = self.tabs.len() - blanks.len();
        self.session = Some(restore);
        for (offset, entry) in blanks.into_iter().enumerate() {
            self.restore_tab_state(first + offset, entry.tab);
        }
        self.finish_session();
    }

    /// The draft holding document `id`'s unsaved text right now.
    pub(crate) fn draft_of(&self, id: u64) -> Option<PathBuf> {
        self.drafts.get(&id).cloned()
    }

    /// The open tabs for the session file: on exit (`leaving`) the unsaved
    /// ones are those hot exit kept, before that those crash recovery holds.
    pub(crate) fn session_snapshot(&self, leaving: bool) -> crate::session::Snapshot {
        let drafts = |id| {
            if leaving {
                return self.kept.get(&id).cloned();
            }
            // The draft of a document saved a moment ago is about to go.
            self.tabs
                .iter()
                .any(|t| t.document.id == id && t.document.is_dirty())
                .then(|| self.draft_of(id))
                .flatten()
        };
        let snapshot = crate::session::Snapshot::of(
            &self.tabs,
            self.active,
            drafts,
            &self.prompt_values,
            leaving,
        )
        .with_own(self.loaded_drafts.clone(), self.recovery.folder.clone());
        match &self.session {
            Some(restore) => snapshot.with_waiting(restore),
            None => snapshot,
        }
    }

    /// Crash recovery's first load finished (or failed, or recovery is off):
    /// hot-exit drafts that did not come back are counted as skipped.
    pub(crate) fn session_drafts_done(&mut self) {
        if let Some(session) = self.session.as_mut() {
            session.drafts_loaded();
            self.finish_session();
        }
    }

    /// Once every session file and kept draft has arrived: puts the tabs back
    /// in their saved order (dropping the blank start tab they replace),
    /// reselects the previously active tab and reports the restore (an open
    /// error stays visible when nothing else reopened).
    fn finish_session(&mut self) {
        if !self.session.as_ref().is_some_and(|s| s.is_empty()) {
            return;
        }
        let mut session = self.session.take().expect("checked above");
        for (answer, prompt) in session.take_answers() {
            let prompt = self
                .tabs
                .iter()
                .find(|t| t.review_source.is_none() && t.document.id == prompt)
                .map(|t| t.id);
            if let Some(tab) = self
                .tabs
                .iter_mut()
                .find(|t| t.review_source.is_none() && t.document.id == answer)
                && let Some(answer) = &mut tab.local_ai
            {
                answer.source = prompt;
            }
        }
        let (slots, active_at) = session.take_order();
        let legacy_active = session.take_active();
        if session.ordered && !slots.is_empty() {
            let blank = |t: &Tab| {
                t.review_source.is_none()
                    && t.document.path.is_none()
                    && !t.document.is_dirty()
                    && t.document.text().is_empty()
                    && !slots.contains_key(&t.document.id)
            };
            let current = self
                .tabs
                .get(self.active)
                .map(|t| (t.document.id, t.review_source.is_some()));
            self.tabs.retain(|t| !blank(t));
            // Stable: tabs that were not part of the session (crash-recovered
            // drafts, files opened meanwhile) keep their order after them.
            self.tabs.sort_by_key(|t| {
                if t.review_source.is_some() {
                    usize::MAX
                } else {
                    slots.get(&t.document.id).copied().unwrap_or(usize::MAX - 1)
                }
            });
            let chosen = active_at
                .and_then(|at| {
                    self.tabs.iter().position(|t| {
                        t.review_source.is_none() && slots.get(&t.document.id) == Some(&at)
                    })
                })
                .or_else(|| {
                    current.and_then(|(id, review)| {
                        self.tabs.iter().position(|t| {
                            (t.document.id, t.review_source.is_some()) == (id, review)
                        })
                    })
                });
            self.active = chosen.unwrap_or(0).min(self.tabs.len().saturating_sub(1));
            for tab in &mut self.tabs {
                tab.follow_cursor = true;
            }
        } else if let Some(active) = legacy_active
            && let Some(index) = self.tabs.iter().position(|t| {
                t.review_source.is_none()
                    && t.document.path.as_deref().map(crate::session::key) == Some(active.clone())
            })
        {
            self.active = index;
        }
        if session.total > 0 || session.missing > 1 {
            self.message = self.config.language.render(Msg::SessionRestored {
                files: session.total,
                unsaved: session.unsaved,
                missing: session.missing,
            });
        }
        self.redraw = true;
    }

    /// Input entry point. While an open/compute job pauses edits, keys and
    /// pastes are queued (bounded) instead of dropped and replayed in order
    /// when it ends. Queued input is held, not replayed, while a dialog the
    /// job opened (for example a large-file confirmation) is answered.
    pub fn handle(&mut self, event: Event) {
        if !matches!(
            event,
            Event::Mouse(MouseEvent {
                kind: MouseEventKind::Drag(MouseButton::Left),
                ..
            })
        ) {
            self.selection_scroll = None;
        }
        if self.quit_after_settings || matches!(event, Event::Resize(..)) {
            self.handle_now(event);
            return;
        }
        if self.after_save.is_some()
            && matches!(&event, Event::Key(key) if key.code == KeyCode::Esc
                && key.kind != KeyEventKind::Release && key.modifiers.is_empty())
        {
            self.after_save = None;
            self.closing = None;
            self.message = "Cancelled".into();
            self.redraw = true;
            return;
        }
        if self.modal.is_none()
            && self.ai_streaming_here()
            && matches!(&event, Event::Key(key) if key.code == KeyCode::Esc
                && key.kind != KeyEventKind::Release && key.modifiers.is_empty())
        {
            self.cancel_ai();
            return;
        }
        if self.input_paused() {
            if self.pending_cancellable
                && matches!(&event, Event::Key(key) if key.code == KeyCode::Esc
                    && key.kind != KeyEventKind::Release && key.modifiers.is_empty())
            {
                self.cancel_compute();
            } else {
                self.defer(event);
            }
            return;
        }
        if !self.deferred.is_empty() && self.replay_allowed() {
            self.replay_deferred();
            if self.input_paused() || !self.deferred.is_empty() {
                self.defer(event);
                return;
            }
        }
        // A message about the tab left behind ("Reviewing as a table…")
        // does not follow to the next one; a message the switch itself
        // set stays.
        let tab = self.tabs.get(self.active).map(|t| t.id);
        let message = self.message.clone();
        self.handle_now(event);
        if self.tabs.get(self.active).map(|t| t.id) != tab
            && self.message == message
            && self.modal.is_none()
        {
            self.message.clear();
            self.redraw = true;
        }
        self.refresh_completion();
        self.note_active();
    }

    /// Edits pause only in the tab a job works on (and its review tabs);
    /// other tabs stay editable. Saving never pauses input.
    /// Esc during a line/case/comment job: the UI is free at once and the
    /// worker's result is discarded when it arrives, so text and history are
    /// unchanged. Input queued before the Esc is then applied.
    fn cancel_compute(&mut self) {
        self.pending = None;
        self.pending_document = None;
        self.pending_cancellable = false;
        // A worker that has not started yet is simply never started.
        self.deferred_worker = None;
        if let Some(worker) = self.worker.take() {
            self.retired.push(worker);
        }
        self.message = "Cancelled; the document is unchanged".into();
        self.redraw = true;
    }

    pub(crate) fn input_paused(&self) -> bool {
        if !self.busy() || self.saving {
            return false;
        }
        let tab = &self.tabs[self.active];
        self.pending_document
            .is_some_and(|id| tab.document.id == id || tab.review_source == Some(id))
    }

    /// Replay only into the dialog state the input was typed in.
    fn replay_allowed(&self) -> bool {
        !self.input_paused() && self.modal.is_some() == self.deferred_modal
    }

    fn defer(&mut self, event: Event) {
        let bytes = match &event {
            Event::Key(key) if key.kind != KeyEventKind::Release => 0,
            Event::Paste(text) => text.len(),
            // Mouse positions refer to the frame they were made on; releases
            // carry no input.
            _ => return,
        };
        if self.deferred.is_empty() {
            self.deferred_modal = self.modal.is_some();
            self.deferred_bytes = 0;
            self.deferred_full = false;
        }
        if self.deferred_full
            || self.deferred.len() >= MAX_DEFERRED_EVENTS
            || self.deferred_bytes.saturating_add(bytes) > MAX_DEFERRED_PASTE_BYTES
        {
            // Refuse loudly; never apply part of the queue out of order.
            self.deferred_full = true;
            self.message = "Typing queue is full; further input is ignored until the background operation completes".into();
        } else {
            self.deferred_bytes += bytes;
            self.deferred.push_back(event);
            self.message =
                "Background operation in progress; typing is queued and applied when it completes"
                    .into();
        }
        self.redraw = true;
    }

    /// Applies queued input in order; stops if a replayed key starts another
    /// job (the rest waits for it).
    fn replay_deferred(&mut self) {
        while let Some(event) = self.deferred.pop_front() {
            if let Event::Paste(text) = &event {
                self.deferred_bytes = self.deferred_bytes.saturating_sub(text.len());
            }
            self.handle_now(event);
            if self.input_paused() {
                return;
            }
        }
        if self.deferred_full {
            self.deferred_full = false;
            self.message = "Typing queue was full; input after it filled was ignored".into();
        }
    }

    /// Called by the event loop when no input is waiting: replays queued
    /// input once its job (and any queued file opens) finished.
    pub fn replay_ready_input(&mut self) {
        if self.deferred.is_empty() || !self.queued.is_empty() || !self.replay_allowed() {
            return;
        }
        self.begin_input();
        self.replay_deferred();
        let drained = self.deferred.is_empty();
        self.end_input(drained);
        self.redraw = true;
    }

    fn handle_now(&mut self, event: Event) {
        if self.quit_after_settings {
            if matches!(event, Event::Key(key) if key.code == KeyCode::Esc) {
                self.quit_after_settings = false;
                self.keep_on_exit = false;
                self.updates.on_exit = false;
                self.message = "Cancelled".into();
                self.redraw = true;
            }
            return;
        }
        if matches!(event, Event::Resize(..)) {
            self.redraw = true;
            return;
        }
        if self.input_paused() {
            // Only reachable for replayed input; `handle` queues the rest.
            self.defer(event);
            return;
        }
        // Queued Up/Down apply before any other input, keeping the order.
        let vertical = matches!(
            &event,
            Event::Key(key) if self.modal.is_none()
                && !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                && matches!(key.code, KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown)
        );
        if !vertical && !self.queued_moves.is_empty() {
            self.flush_moves();
        }
        let before = (
            self.document().id,
            self.document().cursor(),
            self.document().revision(),
        );
        match event {
            Event::Paste(text) => {
                self.pending_indent = None;
                self.redraw = true;
                if let Some(Modal::Input { value, .. }) = self.modal.as_mut() {
                    // The filter changed: the F2 highlight restarts at the top.
                    self.palette_index = 0;
                    if value.len().saturating_add(text.len()) <= 4096 {
                        value.extend(text.chars().filter(|c| !c.is_control()));
                    } else {
                        self.message = "Input is limited to 4096 UTF-8 bytes".into();
                    }
                } else if let Some(Modal::FilePicker(picker)) = self.modal.as_mut() {
                    picker.paste(&text);
                } else if let Some(Modal::Tabs(manager)) = self.modal.as_mut() {
                    manager.paste(&text);
                } else if let Some(Modal::Symbols(picker)) = self.modal.as_mut() {
                    picker.paste(&text);
                } else if let Some(Modal::PromptVars(vars)) = self.modal.as_mut() {
                    Self::prompt_vars_paste(vars, &text);
                } else if let Some(Modal::FindFiles(form)) = self.modal.as_mut() {
                    form.paste(&text);
                } else if let Some(Modal::Search(search)) = self.modal.as_mut() {
                    search.paste(&text);
                    self.search = search.query.clone();
                    self.replacement = search.replacement.clone();
                } else if self.modal.is_none() {
                    // `edit` refuses (and says why) while only a review shows.
                    self.insert_text(&text);
                }
            }
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                // More input in the same burst after Enter means a paste.
                self.pending_indent = None;
                self.last_modal_click = None;
                if self.modal.is_none()
                    && self.reading()
                    && !key.modifiers.contains(KeyModifiers::CONTROL)
                    && !(key.modifiers == KeyModifiers::ALT
                        && matches!(key.code, KeyCode::Char('m' | 'M')))
                    && !self.review_char(&key)
                    // Shortcuts that work everywhere (Alt+Shift+A, Alt+Shift+R …)
                    // work in a review too.
                    && crate::commands::lookup(key, false, false).is_none()
                    && !matches!(
                        key.code,
                        KeyCode::Up
                            | KeyCode::Down
                            | KeyCode::Left
                            | KeyCode::Right
                            | KeyCode::PageUp
                            | KeyCode::PageDown
                            | KeyCode::Home
                            | KeyCode::End
                            | KeyCode::Esc
                            | KeyCode::Tab
                            | KeyCode::Enter
                            | KeyCode::F(1..=12)
                            | KeyCode::Char(
                                'j' | 'k' | ' ' | 'u' | 'd' | 'g' | 'G' | ']' | '[' | 'n' | 'p'
                            )
                    )
                {
                    let message = "Review is read-only; F8 or Esc returns to source";
                    if self.message != message {
                        self.message = message.into();
                        self.redraw = true;
                    }
                    return;
                }
                self.redraw = true;
                // Search/project panels can be dismissed safely by tab keys.
                // Confirmation and save-path dialogs retain their own keys.
                let tab_context = self.modal.is_none()
                    || matches!(&self.modal, Some(Modal::Search(search)) if !search.replacing());
                if tab_context && let Some(command) = crate::commands::tab_command(key) {
                    self.modal = None;
                    self.command(command);
                    return;
                }
                if self.modal.is_some() {
                    self.modal_key(key);
                } else {
                    self.editor_key(key);
                }
            }
            Event::Mouse(mouse) if self.config.mouse => {
                if self.modal.is_none() {
                    self.mouse(mouse);
                } else {
                    self.modal_mouse(mouse);
                }
            }
            _ => {}
        }
        if self.document().id == before.0
            && (self.document().cursor() != before.1 || self.document().revision() != before.2)
        {
            self.tabs[self.active].follow_cursor = true;
        }
    }

    /// Letters the review itself uses: `v` (switch view) and the grid keys.
    fn review_char(&self, key: &KeyEvent) -> bool {
        let KeyCode::Char(c) = key.code else {
            return false;
        };
        if key.modifiers.contains(KeyModifiers::ALT) {
            return false;
        }
        let review = &self.tabs[self.active].review;
        if matches!(c, 'v' | 'V') {
            return review.table.as_table
                || crate::review::structured(document_language(self.document()));
        }
        review.grid().is_some()
            && matches!(
                c,
                's' | 'S' | '/' | 'f' | 'F' | 'c' | 'C' | 'h' | 'H' | 'p' | 'P'
            )
    }

    /// Keys of the interactive data grid; false lets the review handle it.
    fn grid_key(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let review = &mut self.tabs[self.active].review;
        if review.outline_focus && self.hits.outline.width > 0 {
            return false;
        }
        let page = review.grid_page.max(1) as isize;
        let plain = !ctrl && !alt;
        match key.code {
            KeyCode::Up | KeyCode::Char('k') if !ctrl => review.grid_move(-1, 0),
            KeyCode::Down | KeyCode::Char('j') if !ctrl => review.grid_move(1, 0),
            KeyCode::Left if ctrl => review.grid_move(0, isize::MIN / 2),
            KeyCode::Right if ctrl => review.grid_move(0, isize::MAX / 2),
            KeyCode::Left => review.grid_move(0, -1),
            KeyCode::Right => review.grid_move(0, 1),
            KeyCode::PageUp => review.grid_move(-page, 0),
            KeyCode::PageDown | KeyCode::Char(' ') => review.grid_move(page, 0),
            KeyCode::Home => review.grid_home(),
            KeyCode::End => review.grid_end(),
            KeyCode::Enter => review.detail = !review.detail,
            KeyCode::Char('s' | 'S') if plain => {
                review.toggle_sort();
                self.message = match review.query.sort {
                    Some((_, false)) => "Sorted ascending; s again for descending",
                    Some((_, true)) => "Sorted descending; s again to unsort",
                    None => "Original row order",
                }
                .into();
            }
            KeyCode::Char('/' | 'f' | 'F') if plain => {
                let current = review.query.filter.clone();
                self.prompt(InputKind::ReviewFilter);
                if let Some(Modal::Input { value, .. }) = self.modal.as_mut() {
                    *value = current;
                }
            }
            KeyCode::Char('c') if !alt => {
                if let Some(text) = review.copy_text(false) {
                    self.copy_text(text);
                }
            }
            KeyCode::Char('C') if plain => {
                if let Some(text) = review.copy_text(true) {
                    self.copy_text(text);
                }
            }
            KeyCode::Char('p' | 'P') if plain => self.open_send_rows(),
            KeyCode::Char('h' | 'H') if plain => {
                let Some(current) = review.grid().and_then(|g| g.header_row) else {
                    self.message = "Header row applies to delimited text only".into();
                    return true;
                };
                review.table.header = Some(!current);
                review.query = Default::default();
                review.cursor = Default::default();
                review.top = 0;
                self.message = if current {
                    "First row is now data"
                } else {
                    "First row is now the header"
                }
                .into();
            }
            KeyCode::Esc if !review.query.filter.is_empty() => {
                review.set_filter("");
                self.message = "Filter cleared".into();
            }
            KeyCode::Esc if review.detail => review.detail = false,
            _ => return false,
        }
        true
    }

    fn editor_key(&mut self, key: KeyEvent) {
        if self.is_large() && self.large_key(key) {
            return;
        }
        if matches!(
            key.code,
            KeyCode::Left
                | KeyCode::Right
                | KeyCode::Up
                | KeyCode::Down
                | KeyCode::Home
                | KeyCode::End
                | KeyCode::PageUp
                | KeyCode::PageDown
        ) {
            self.tabs[self.active].follow_cursor = true;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let review = self.reading();
        // The completion popup takes its keys first.
        if !review && self.completion.is_some() && self.completion_key(key) {
            return;
        }
        // Esc cancels a running Find in Files (its partial results show).
        if key.code == KeyCode::Esc
            && key.modifiers.is_empty()
            && (self.cancel_find_files() || self.cancel_compare())
        {
            return;
        }
        // The compare tab: Enter opens the line in its tab, n / p move.
        if !review && self.tabs[self.active].compare.is_some() && key.modifiers.is_empty() {
            match key.code {
                KeyCode::Enter if self.open_compare_line() => return,
                KeyCode::Char('n') => return self.step_compare(true),
                KeyCode::Char('p') => return self.step_compare(false),
                KeyCode::Char('r') => return self.recompare(),
                _ => {}
            }
        }
        // Enter in the Find in Files results tab opens the result.
        if key.code == KeyCode::Enter
            && key.modifiers.is_empty()
            && !review
            && self.tabs[self.active].find.is_some()
            && self.open_find_result()
        {
            return;
        }
        if ctrl
            && review
            && matches!(key.code, KeyCode::Home | KeyCode::End)
            && self.tabs[self.active].review.grid().is_some()
        {
            let review = &mut self.tabs[self.active].review;
            if key.code == KeyCode::Home {
                review.grid_home();
            } else {
                review.grid_end();
            }
            return;
        }
        if ctrl && review && matches!(key.code, KeyCode::Home | KeyCode::End) {
            if key.code == KeyCode::Home {
                self.tabs[self.active].review.top = 0;
            } else {
                let height = self.page_height;
                self.tabs[self.active].review.scroll(isize::MAX, height);
            }
            return;
        }
        // Keymap v1 (commands.rs) owns every shortcut; the rest is context input.
        let editor = !review;
        if let Some(command) = crate::commands::lookup(key, editor, false) {
            self.command(command);
            return;
        }
        if review && self.tabs[self.active].review.grid().is_some() && self.grid_key(key) {
            return;
        }
        // Copy in a text review (a Markdown answer, a formatted file): the
        // review has no selection of its own, so the key copies the whole
        // source. It used to do nothing, so an AI answer read in its view
        // could not be copied at all.
        if review && crate::commands::lookup(key, true, false) == Some("copy") {
            let text = self.document().text();
            if text.is_empty() {
                self.message = "Nothing to copy".into();
            } else {
                self.copy_text(text);
            }
            return;
        }
        if review {
            let height = self.page_height;
            let language = document_language(self.document());
            let review = &mut self.tabs[self.active].review;
            if self.hits.outline.width == 0 {
                review.outline_focus = false;
            }
            if key.code == KeyCode::Tab
                && self.hits.outline.width > 0
                && review.outline_visible
                && !review.outline().is_empty()
            {
                review.outline_focus = !review.outline_focus;
                return;
            }
            if review.outline_focus {
                match key.code {
                    KeyCode::Up => {
                        review.outline_selected = review.outline_selected.saturating_sub(1)
                    }
                    KeyCode::Down => {
                        review.outline_selected = (review.outline_selected + 1)
                            .min(review.outline().len().saturating_sub(1))
                    }
                    KeyCode::Home => review.outline_selected = 0,
                    KeyCode::End => {
                        review.outline_selected = review.outline().len().saturating_sub(1)
                    }
                    KeyCode::Enter => review.jump_heading(),
                    KeyCode::Esc => review.outline_focus = false,
                    _ => {}
                }
                return;
            }
            match key.code {
                KeyCode::Char('v' | 'V') if !ctrl && !alt => {
                    review.cycle_data_view(language);
                }
                KeyCode::Up => review.scroll(-1, height),
                KeyCode::Down | KeyCode::Char('j') => review.scroll(1, height),
                KeyCode::Char('k') => review.scroll(-1, height),
                KeyCode::PageUp => review.scroll(-(height as isize), height),
                // Shift+Space pages back, as in a browser.
                KeyCode::Char(' ') if shift => review.scroll(-(height as isize), height),
                KeyCode::PageDown | KeyCode::Char(' ') => review.scroll(height as isize, height),
                KeyCode::Char('d') if !ctrl && !alt => {
                    review.scroll((height / 2).max(1) as isize, height)
                }
                KeyCode::Char('u') if !ctrl && !alt => {
                    review.scroll(-((height / 2).max(1) as isize), height)
                }
                KeyCode::Home | KeyCode::Char('g') => review.top = 0,
                KeyCode::End | KeyCode::Char('G') => review.scroll(isize::MAX, height),
                // Heading to heading (Markdown and the structured outlines).
                KeyCode::Char(']' | 'n') if !ctrl && !alt => {
                    if !review.step_heading(true, height) {
                        self.message = "No later heading".into();
                    }
                }
                KeyCode::Char('[' | 'p') if !ctrl && !alt => {
                    if !review.step_heading(false, height) {
                        self.message = "No earlier heading".into();
                    }
                }
                KeyCode::Esc => self.command("source"),
                _ => {}
            }
            return;
        }
        // Alt+Shift+arrows: block (column) selection, as in Notepad++.
        if alt
            && shift
            && !ctrl
            && matches!(
                key.code,
                KeyCode::Up | KeyCode::Down | KeyCode::Left | KeyCode::Right
            )
        {
            self.extend_block(key.code);
            return;
        }
        if self.document().has_carets() && self.caret_key(key) {
            return;
        }
        self.tabs[self.active].block = None;
        // Esc in the editor drops the selection and keeps the caret.
        if key.code == KeyCode::Esc
            && key.modifiers.is_empty()
            && !self.document().selection().is_empty()
        {
            let head = self.document().selection().head;
            let _ = self.document_mut().select(head, head);
            return;
        }
        if ctrl {
            match key.code {
                KeyCode::Home => self.document_mut().move_cursor(Movement::Start, shift),
                KeyCode::End => self.document_mut().move_cursor(Movement::Finish, shift),
                _ => {}
            }
            return;
        }
        let movement = match key.code {
            KeyCode::Left => Some(Movement::Left),
            KeyCode::Right => Some(Movement::Right),
            KeyCode::Up => Some(Movement::Up),
            KeyCode::Down => Some(Movement::Down),
            KeyCode::Home => Some(Movement::SmartHome),
            KeyCode::End => Some(Movement::End),
            _ => None,
        };
        if let Some(movement) = movement {
            let alt = key.modifiers.contains(KeyModifiers::ALT);
            if !alt && matches!(movement, Movement::Up | Movement::Down) {
                self.move_vertical(movement, shift, 1);
            } else if !alt {
                self.document_mut().move_cursor(movement, shift);
            }
            return;
        }
        match key.code {
            KeyCode::PageUp | KeyCode::PageDown => {
                let movement = if key.code == KeyCode::PageUp {
                    Movement::Up
                } else {
                    Movement::Down
                };
                self.move_vertical(movement, shift, self.page_height.max(1));
            }
            KeyCode::Backspace if self.config.auto_pair => self.edit(|d| {
                if d.backspace_pair()? {
                    Ok(())
                } else {
                    d.type_backspace()
                }
            }),
            KeyCode::Backspace => self.edit(Document::type_backspace),
            KeyCode::Delete => self.edit(Document::type_delete),
            KeyCode::Enter => self.newline(),
            KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::ALT) => {
                if self.config.auto_pair {
                    let quotes = pairs_quotes(document_language(self.document()));
                    self.edit(|d| match d.type_paired(ch, quotes)? {
                        guinea_core::Paired::No => d.type_text(&ch.to_string()),
                        _ => Ok(()),
                    })
                } else {
                    self.edit(|d| d.type_text(&ch.to_string()))
                }
            }
            _ => {}
        }
    }

    /// Keys while several carets are active: moves, typing, Backspace,
    /// Delete, Enter and Tab act at every caret; Esc goes back to one.
    /// False for keys that work on the main caret alone.
    fn caret_key(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let movement = match key.code {
            KeyCode::Left => Some(Movement::Left),
            KeyCode::Right => Some(Movement::Right),
            KeyCode::Up => Some(Movement::Up),
            KeyCode::Down => Some(Movement::Down),
            KeyCode::Home => Some(Movement::SmartHome),
            KeyCode::End => Some(Movement::End),
            _ => None,
        };
        if let Some(movement) = movement
            && !ctrl
            && !alt
        {
            self.tabs[self.active].block = None;
            self.document_mut().move_carets(movement, shift);
            self.tabs[self.active].follow_cursor = true;
            return true;
        }
        if ctrl || alt {
            return false;
        }
        let edit = match key.code {
            KeyCode::Esc => {
                self.document_mut().clear_carets();
                self.tabs[self.active].block = None;
                self.message = "One caret".into();
                return true;
            }
            KeyCode::Backspace => MultiEdit::Backspace,
            KeyCode::Delete => MultiEdit::Delete,
            KeyCode::Enter | KeyCode::Tab | KeyCode::Char(_) => {
                let text = match key.code {
                    KeyCode::Enter => self.document().line_ending().newline().to_string(),
                    KeyCode::Tab => self.document().indent_unit(self.config.tab_width),
                    KeyCode::Char(ch) => ch.to_string(),
                    _ => unreachable!(),
                };
                self.tabs[self.active].block = None;
                self.edit(|d| d.edit_carets(MultiEdit::Insert(&text)).map(|_| ()));
                self.tabs[self.active].follow_cursor = true;
                return true;
            }
            _ => return false,
        };
        self.tabs[self.active].block = None;
        self.edit(|d| d.edit_carets(edit).map(|_| ()));
        self.tabs[self.active].follow_cursor = true;
        true
    }

    /// Alt+Shift+arrows: starts a block at the caret or moves its corner by
    /// one line or one display cell, and selects it (one selection a line).
    fn extend_block(&mut self, code: KeyCode) {
        if !self.edit_ok() {
            return;
        }
        let tab_width = self.config.tab_width;
        let tab = &mut self.tabs[self.active];
        let (anchor, mut head) = tab.block.unwrap_or_else(|| {
            let corner = tab.document.cell_of(tab.document.cursor(), tab_width);
            (corner, corner)
        });
        let last = tab.document.buffer().len_lines().saturating_sub(1);
        match code {
            KeyCode::Up => head.line = head.line.saturating_sub(1),
            KeyCode::Down => head.line = (head.line + 1).min(last),
            KeyCode::Left => head.cell = head.cell.saturating_sub(1),
            _ => head.cell += 1,
        }
        if tab.document.select_block(anchor, head, tab_width) {
            tab.block = Some((anchor, head));
            tab.follow_cursor = true;
            self.note_carets();
        } else {
            self.message = self
                .config
                .language
                .render(Msg::TooManyCarets(guinea_core::MAX_CARETS));
        }
    }

    fn find_next(&mut self) {
        let needle = self.search.clone();
        let options = self.search_options;
        self.start_compute("Finding", move |d| {
            Ok(if d.find_with(&needle, options) {
                "Match selected (F3 next)"
            } else {
                "No grapheme-aligned match"
            }
            .into())
        });
    }

    fn confirm(&mut self, action: Action) {
        match action {
            Action::Quit => self.request_quit(),
            Action::Close => self.close(),
            Action::CloseTab(index) => self.close_at(index),
            Action::CloseMany(many) => self.close_many(&many, true),
            Action::Reload => {
                if let Some(path) = self.document().path.clone() {
                    // A file reopened with a chosen encoding reloads with it.
                    let encoding =
                        Some(self.document().encoding).filter(|e| *e != TextEncoding::Utf8);
                    self.start_open_with(
                        path,
                        Some(self.document().id),
                        self.config.large_file_warning_bytes,
                        encoding,
                    );
                }
            }
            Action::OpenLarge {
                path,
                replace,
                encoding,
            } => self.start_open_with(path, replace, u64::MAX, encoding),
            Action::ReopenWith(encoding) => {
                if let Some(path) = self.document().path.clone() {
                    let id = self.document().id;
                    self.start_open_with(
                        path,
                        Some(id),
                        self.config.large_file_warning_bytes,
                        Some(encoding),
                    );
                }
            }
            Action::SaveUtf8 => {
                let document = self.document_mut();
                document.encoding = TextEncoding::Utf8;
                document.bom = false;
                self.command("save");
            }
        }
    }

    /// The confirmation dialog for `action`. Closing or quitting with unsaved
    /// changes offers Save first (focused, as in Notepad++); "Save all" only
    /// when every unsaved file tab has a path. Other actions focus Cancel.
    pub(crate) fn confirm_modal(&self, action: Action, message: String) -> Modal {
        let unsaved = |tab: &Tab| tab.review_source.is_none() && tab.document.is_dirty();
        let can_save = match &action {
            Action::Close | Action::CloseTab(_) => {
                let index = match action {
                    Action::CloseTab(index) => index,
                    _ => self.active,
                };
                self.tabs
                    .get(index)
                    .is_some_and(|tab| !tab.document.readonly && tab.ai_action.is_none())
            }
            Action::Quit => self.tabs.iter().filter(|t| unsaved(t)).all(|tab| {
                tab.document.path.is_some() && !tab.document.readonly && tab.ai_action.is_none()
            }),
            Action::CloseMany(many) => self.can_save_many(many),
            Action::Reload
            | Action::OpenLarge { .. }
            | Action::ReopenWith(_)
            | Action::SaveUtf8 => false,
        };
        // Keeping the unsaved tabs is a choice only beside saved ones.
        let keep = matches!(&action, Action::CloseMany(m) if m.unsaved.len() < m.tabs.len());
        let choices = if keep && can_save {
            vec![Choice::Save, Choice::Keep, Choice::Accept, Choice::Cancel]
        } else if keep {
            vec![Choice::Keep, Choice::Accept, Choice::Cancel]
        } else if can_save {
            vec![Choice::Save, Choice::Accept, Choice::Cancel]
        } else if matches!(action, Action::OpenLarge { .. }) {
            vec![Choice::View, Choice::Accept, Choice::Cancel]
        } else {
            vec![Choice::Accept, Choice::Cancel]
        };
        // Saving as UTF-8 is the safe answer, so Enter takes it.
        let selected =
            if can_save || keep || matches!(action, Action::SaveUtf8 | Action::OpenLarge { .. }) {
                0
            } else {
                choices.len() - 1
            };
        Modal::Confirm {
            action,
            message,
            selected,
            choices,
        }
    }

    /// A confirmation dialog button was chosen.
    pub(crate) fn confirm_choice(&mut self, action: Action, choice: Choice) {
        match choice {
            Choice::Cancel => self.message = "Cancelled".into(),
            Choice::Accept => self.confirm(action),
            Choice::Keep => {
                if let Action::CloseMany(many) = action {
                    self.close_many(&many, false);
                }
            }
            Choice::View => {
                if let Action::OpenLarge { path, replace, .. } = action {
                    self.open_large_view(path, replace);
                }
            }
            Choice::Save => match action {
                Action::Close | Action::CloseTab(_) => {
                    if let Action::CloseTab(index) = action
                        && index < self.tabs.len()
                    {
                        self.active = index;
                    }
                    let id = self.document().id;
                    match self.document().path.clone() {
                        Some(path) => {
                            self.start_save(path);
                            if self.saving {
                                self.queue_after_save(AfterSave::Close(id, false));
                            }
                        }
                        None => self.open_save_picker(SaveMode::ThenClose(id)),
                    }
                }
                Action::Quit => self.save_all_then_quit(),
                Action::CloseMany(many) => {
                    self.closing = None;
                    self.save_then_close_many(many);
                }
                Action::Reload
                | Action::OpenLarge { .. }
                | Action::ReopenWith(_)
                | Action::SaveUtf8 => self.confirm(action),
            },
        }
    }

    /// Save the next unsaved file tab and come back here when it is saved;
    /// quit (with the usual checks) once none is left.
    fn save_all_then_quit(&mut self) {
        let next = self.tabs.iter().position(|tab| {
            tab.review_source.is_none() && tab.document.is_dirty() && tab.document.path.is_some()
        });
        let Some(index) = next else {
            self.command("quit");
            return;
        };
        self.active = index;
        let path = self.document().path.clone().expect("checked above");
        self.start_save(path);
        if self.saving {
            self.queue_after_save(AfterSave::SaveAllQuit);
        }
    }

    fn request_quit(&mut self) {
        if self.preferences.busy() {
            self.quit_after_settings = true;
            self.message = "Saving settings… Esc cancels exit".into();
        } else {
            self.exit = true;
        }
    }

    /// After opening a file that is not UTF-8: say which encoding it was read
    /// with and how to change it.
    fn note_encoding(&mut self) {
        let encoding = self.document().encoding;
        if encoding != TextEncoding::Utf8 {
            self.message = self
                .config
                .language
                .render(Msg::OpenedEncoding(encoding.label()));
        }
    }

    /// Opens the Encoding dialog on the active tab's encoding. Reopening is
    /// preselected for a saved file, saving with an encoding otherwise.
    pub(crate) fn open_encoding_dialog(&mut self) {
        let document = self.document();
        let current = (
            document.encoding,
            document.bom && document.encoding == TextEncoding::Utf8,
        );
        let selected = ENCODING_CHOICES
            .iter()
            .position(|choice| *choice == current)
            .unwrap_or(0);
        let reopen = document.path.is_some() && !document.is_dirty();
        self.modal = Some(Modal::Encoding(EncodingForm { selected, reopen }));
    }

    /// The Encoding dialog's choice: reopen the file decoding it with the
    /// encoding (asking first when that drops unsaved edits), or save it
    /// encoded with it.
    pub(crate) fn apply_encoding(&mut self, form: EncodingForm) {
        let (encoding, bom) = ENCODING_CHOICES[form.selected.min(ENCODING_CHOICES.len() - 1)];
        if form.reopen {
            if self.document().path.is_none() {
                self.message = "Untitled buffer has no file to reload".into();
            } else if self.document().is_dirty() {
                let message = self
                    .config
                    .language
                    .render(Msg::ReopenEncoding(encoding.label()));
                self.modal = Some(self.confirm_modal(Action::ReopenWith(encoding), message));
            } else {
                self.confirm(Action::ReopenWith(encoding));
            }
            return;
        }
        if self.document().readonly {
            self.message = "Document is read-only".into();
            return;
        }
        let document = self.document_mut();
        document.encoding = encoding;
        document.bom = bom;
        self.message = self.config.language.render(Msg::SaveEncoding(if bom {
            "UTF-8 BOM"
        } else {
            encoding.label()
        }));
        if self.document().path.is_some() {
            self.command("save");
        } else {
            self.open_save_picker(SaveMode::SaveAs);
        }
    }

    /// Hot exit is possible: it is turned on, the session is written on exit
    /// and crash recovery (which holds the drafts) is running.
    pub(crate) fn can_keep_unsaved(&self) -> bool {
        self.config.hot_exit
            && self.session_enabled
            && self.recovery.enabled
            && !self.recovery.failed
    }

    /// Quit with unsaved tabs and hot exit on: no question, the tabs are
    /// kept for the next launch (after a running settings save).
    pub(crate) fn quit_keeping_unsaved(&mut self) {
        if self.preferences.busy() {
            self.keep_on_exit = true;
            self.quit_after_settings = true;
            self.message = "Saving settings… Esc cancels exit".into();
        } else {
            self.keep_and_exit();
        }
    }

    /// Writes every unsaved tab as a kept draft and exits; when a draft
    /// cannot be written nothing is lost: the usual question appears.
    fn keep_and_exit(&mut self) {
        let kept = {
            let _span = crate::trace::span("hot_exit_keep");
            self.recovery.keep(&self.tabs)
        };
        match kept {
            Ok(kept) => {
                self.kept = kept.into_iter().collect();
                self.exit = true;
            }
            Err(error) => {
                self.updates.on_exit = false;
                let message = self.config.language.render(Msg::HotExitFailed(&error));
                self.modal = Some(self.confirm_modal(Action::Quit, message));
                self.redraw = true;
            }
        }
    }

    /// Quit/Close pressed during a save waits for that save (Esc cancels)
    /// instead of being refused.
    pub(crate) fn queue_after_save(&mut self, action: AfterSave) {
        self.after_save = Some(action);
        self.message = match action {
            AfterSave::Quit => "Quits when the save completes; Esc cancels",
            AfterSave::SaveAllQuit => "Saving unsaved tabs, then quitting; Esc cancels",
            AfterSave::Close(..) => "Closes the tab when the save completes; Esc cancels",
            AfterSave::SaveAllClose => "Saving unsaved tabs, then closing; Esc cancels",
        }
        .into();
        self.redraw = true;
    }

    /// Runs the Quit/Close queued during a save. A failed save keeps every
    /// tab open and says so next to the error.
    fn run_after_save(&mut self, saved: bool) {
        let Some(action) = self.after_save.take() else {
            return;
        };
        if !saved {
            self.closing = None;
            let quit = matches!(action, AfterSave::Quit | AfterSave::SaveAllQuit);
            self.message = self.config.language.render(Msg::AfterSaveCancelled {
                error: &self.message,
                quit,
            });
            return;
        }
        match action {
            AfterSave::Quit => self.command("quit"),
            AfterSave::SaveAllQuit => self.save_all_then_quit(),
            AfterSave::SaveAllClose => {
                if let Some(many) = self.closing.as_ref().map(|(many, _)| many.clone()) {
                    self.save_then_close_many(many);
                }
            }
            AfterSave::Close(id, review) => {
                if let Some(index) = self
                    .tabs
                    .iter()
                    .position(|t| (t.document.id, t.review_source.is_some()) == (id, review))
                {
                    self.request_close_tab(index);
                }
            }
        }
    }
    fn close(&mut self) {
        self.close_at(self.active);
    }
    fn new_blank(&mut self) {
        let mut document = Document::default();
        document.readonly = self.readonly;
        let mut tab = Tab::new(document);
        tab.untitled = self.next_untitled;
        self.next_untitled += 1;
        self.tabs.push(tab);
        self.active = self.tabs.len() - 1;
    }
    fn request_close_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        if self.tabs[index].ai_action.is_some() {
            self.message = "AI is working in this tab; read-only until it finishes".into();
            return;
        }
        if self
            .ai_job
            .as_ref()
            .is_some_and(|job| job.answers(self.tabs[index].id))
        {
            self.cancel_ai();
        }
        if self.saving {
            let tab = &self.tabs[index];
            self.queue_after_save(AfterSave::Close(
                tab.document.id,
                tab.review_source.is_some(),
            ));
        } else if self.busy() {
            self.message = "Background operation in progress; retry when complete".into();
        } else if self.tabs[index].review_source.is_none() && self.tabs[index].document.is_dirty() {
            self.modal = Some(self.confirm_modal(Action::CloseTab(index), String::new()));
        } else {
            self.close_at(index);
        }
    }
    fn close_at(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        let active_key = (
            self.document().id,
            self.tabs[self.active].review_source.is_some(),
        );
        let review_source = self.tabs[index].review_source;
        let source = self.tabs[index]
            .review_source
            .is_none()
            .then_some(self.tabs[index].document.id);
        self.tabs.remove(index);
        if let Some(id) = source {
            self.tabs.retain(|tab| tab.review_source != Some(id));
        }
        self.active = self
            .tabs
            .iter()
            .position(|t| (t.document.id, t.review_source.is_some()) == active_key)
            .or_else(|| {
                review_source.and_then(|id| {
                    self.tabs
                        .iter()
                        .position(|tab| tab.review_source.is_none() && tab.document.id == id)
                })
            })
            .unwrap_or_else(|| index.min(self.tabs.len().saturating_sub(1)));
        if self.tabs.is_empty() {
            self.new_blank();
        }
    }

    fn sync_review_tabs(&mut self) {
        for index in 0..self.tabs.len() {
            let Some(id) = self.tabs[index].review_source else {
                continue;
            };
            let source = self
                .tabs
                .iter()
                .find(|tab| tab.review_source.is_none() && tab.document.id == id);
            if let Some(source) = source {
                let old = &self.tabs[index].document;
                if old.revision() != source.document.revision()
                    || old.path != source.document.path
                    || old.is_dirty() != source.document.is_dirty()
                    || old.bom != source.document.bom
                {
                    self.tabs[index].document = source.document.review_snapshot();
                    self.redraw = true;
                }
            }
        }
    }
    fn source_tab(&mut self) {
        if let Some(id) = self.tabs[self.active].review_source
            && let Some(index) = self
                .tabs
                .iter()
                .position(|t| t.review_source.is_none() && t.document.id == id)
        {
            self.active = index;
        }
    }
    /// An AI answer tab shows its formatted view (`true`) or its raw text in
    /// place: no second tab opens for it.
    pub(crate) fn show_answer_view(&mut self, view: bool) {
        let tab = &mut self.tabs[self.active];
        let mode = if view {
            ViewMode::Review
        } else {
            ViewMode::Source
        };
        if tab.review.mode == mode {
            return;
        }
        // A complete answer keeps the reader's place; one still streaming
        // follows its end in both.
        let lines = tab.document.buffer().len_lines();
        if !tab.ai_running() && tab.review.mode == ViewMode::Review {
            if let Some(line) = tab.review.source_top(lines) {
                (tab.top, tab.top_row) = (line, 0);
                tab.follow_cursor = false;
            }
        } else if !tab.ai_running() && tab.review.mode == ViewMode::Source {
            tab.review.show_source_line(tab.top, lines);
        }
        tab.review.mode = mode;
        tab.review.reset_sync();
        self.redraw = true;
    }
    fn open_review_tab(&mut self) {
        if self.tabs[self.active].ai_answer() {
            self.show_answer_view(true);
            return;
        }
        self.source_tab();
        let id = self.document().id;
        if let Some(index) = self
            .tabs
            .iter()
            .position(|tab| tab.review_source == Some(id))
        {
            self.active = index;
        } else {
            let mut tab = Tab::new(self.document().review_snapshot());
            tab.ai_action = self.tabs[self.active].ai_action.clone();
            tab.untitled = self.tabs[self.active].untitled;
            tab.review_source = Some(id);
            tab.review.outline_visible = true;
            tab.review.mode = ViewMode::Review;
            self.tabs.push(tab);
            self.active = self.tabs.len() - 1;
        }
    }
    /// F9: Settings with the current values; a probe for local AI servers
    /// starts at once (three loopback ports, under half a second, plus the
    /// chosen server when it is on another computer).
    pub(crate) fn open_settings(&mut self, focus: Option<u8>) {
        let mut form = SettingsForm::of(self);
        if let Some(focus) = focus {
            form.focus = focus;
        }
        form.probing = true;
        self.start_ai_probe(&form.ai.endpoint);
        self.modal = Some(Modal::Settings(form));
        self.redraw = true;
    }

    fn apply_settings(&mut self, form: SettingsForm) {
        let SettingsForm {
            language,
            wrap,
            theme,
            history,
            tab_wrap,
            hot_exit,
            auto_pair,
            syntax,
            large_file,
            ai,
            ..
        } = form.clone();
        self.config.language = language;
        self.preferences.request(language);
        let next = NextLaunch {
            mouse: form.mouse,
            recovery: form.recovery,
            session: form.session,
            tab_width: form.tab_width,
            clipboard: form.clipboard,
        };
        let restart = next != NextLaunch::of(&self.config);
        let view_changed = theme != self.config.theme
            || history != self.config.change_history
            || tab_wrap != self.config.tab_wrap
            || hot_exit != self.config.hot_exit
            || auto_pair != self.config.auto_pair
            || form.update_check != self.config.update_check
            || syntax != self.config.syntax
            || large_file != self.config.large_file_warning_bytes
            || next != self.next_launch;
        self.config.theme = theme;
        self.config.change_history = history;
        self.config.tab_wrap = tab_wrap;
        self.config.hot_exit = hot_exit;
        self.config.auto_pair = auto_pair;
        self.config.update_check = form.update_check;
        if syntax != self.config.syntax {
            self.config.syntax = syntax;
            for tab in &mut self.tabs {
                tab.syntax = Default::default();
            }
        }
        self.config.large_file_warning_bytes = large_file;
        self.next_launch = next;
        if ai != self.config.ai {
            self.config.ai = ai;
            self.preferences.request_ai(&self.config.ai);
        }
        // Toggling wrap resets scroll state and remembers the choice (and
        // the other view options with it).
        if wrap != self.config.wrap {
            self.toggle_wrap();
        } else if view_changed {
            self.save_view();
        }
        self.message = if self.preferences.path.is_none() {
            "Settings applied for this session"
        } else if restart {
            "Settings saved; some take effect when Guinea Note opens again"
        } else {
            "Saving settings…"
        }
        .into();
    }
    /// The palette to draw with: the one being previewed in Settings, or
    /// the configured one.
    pub(crate) fn theme(&self) -> crate::theme::Theme {
        let name = match &self.modal {
            Some(Modal::Settings(form)) => form.theme,
            _ => self.config.theme,
        };
        crate::theme::Theme::of(name, self.config.basic_colors)
    }

    fn picker_action(&mut self, action: PickerAction, mut picker: Box<FilePicker>) {
        for path in picker.removed.drain(..) {
            self.recent.remove(&path);
        }
        match action {
            PickerAction::Keep => self.modal = Some(Modal::FilePicker(picker)),
            PickerAction::Cancel => self.message = "Cancelled".into(),
            PickerAction::Open(path) => {
                self.start_open(path, None, self.config.large_file_warning_bytes)
            }
        }
    }

    fn save_from_picker(&mut self, path: PathBuf, mode: SaveMode) {
        let value = path.to_string_lossy().into_owned();
        match mode {
            SaveMode::SaveAs => self.submit(InputKind::SaveAs, value),
            SaveMode::ThenClose(id) => self.submit(InputKind::SaveAsThenClose(id), value),
        }
    }

    /// Save As (and Save of a tab without a file): browse to a folder and
    /// type the name, starting where the file is (else the working folder).
    pub(crate) fn open_save_picker(&mut self, mode: SaveMode) {
        if self.document().readonly {
            self.message = "Document is read-only".into();
            return;
        }
        let document = self.document();
        let root = document
            .path
            .as_ref()
            .and_then(|p| p.parent())
            .filter(|p| !p.as_os_str().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| self.root.clone());
        let name = match document.path.as_ref().and_then(|p| p.file_name()) {
            Some(name) => name.to_string_lossy().into_owned(),
            // An AI answer is Markdown.
            None if self.tabs[self.active].local_ai.is_some() => "ai-answer.md".into(),
            None => String::new(),
        };
        let recent = self.recent.files().to_vec();
        let mut picker = FilePicker::save(root, name, mode, recent);
        picker.current = self.document().path.clone();
        self.modal = Some(Modal::FilePicker(Box::new(picker)));
        self.redraw = true;
    }
}

#[cfg(test)]
#[path = "restore_tests.rs"]
mod restore_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn function_keys_follow_previous_next_review_settings_and_outline_mapping() {
        let mut app = app();
        app.command("new");
        app.command("new");
        assert_eq!(app.active, 2);
        app.handle(key(KeyCode::F(6)));
        assert_eq!(app.active, 1);
        app.handle(key(KeyCode::F(7)));
        assert_eq!(app.active, 2);
        app.handle(key(KeyCode::F(8)));
        assert!(matches!(app.modal, Some(Modal::ReviewOptions { .. })));
        app.handle(key(KeyCode::F(8)));
        assert!(app.modal.is_none());
        app.handle(key(KeyCode::F(9)));
        assert!(matches!(app.modal, Some(Modal::Settings(_))));
        app.handle(key(KeyCode::F(9)));
        assert!(app.modal.is_none());
        app.tabs[app.active].review.mode = ViewMode::Review;
        let before = app.tabs[app.active].review.outline_visible;
        app.handle(Event::Key(KeyEvent::new(
            KeyCode::Char('m'),
            KeyModifiers::ALT,
        )));
        assert_eq!(app.tabs[app.active].review.outline_visible, !before);
        assert_eq!(app.active, 2);
    }
    #[test]
    fn goto_uses_grapheme_columns_and_rejects_out_of_range_without_moving() {
        let mut a = app();
        a.handle(Event::Paste("e\u{301}👩‍💻\r\nnext".into()));
        a.submit(InputKind::GoToLine, "1:2".into());
        drain_jobs(&mut a);
        assert_eq!(a.document().cursor(), 2);
        let original = a.document().text();
        for value in ["0", "1:0", "999:1", "1:99", "1:2:3", "invalid"] {
            a.submit(InputKind::GoToLine, value.into());
            drain_jobs(&mut a);
            assert_eq!(a.document().cursor(), 2, "{value}");
            assert_eq!(a.document().text(), original);
        }
        a.submit(InputKind::GoToLine, "1:3".into());
        drain_jobs(&mut a);
        assert_eq!(a.document().cursor(), 5);
    }

    #[test]
    fn palette_completion_focus_mode_and_removed_folder_keys_preserve_text() {
        let mut a = app();
        for code in ['e', 'k', 'b'] {
            a.handle(Event::Key(KeyEvent::new(
                KeyCode::Char(code),
                KeyModifiers::CONTROL,
            )));
            assert!(
                a.modal.is_none(),
                "Ctrl+{code} no longer opens folder features"
            );
        }
        // Ctrl+G is now a Notepad++-style alias of Ctrl+L (go to line).
        a.handle(Event::Key(KeyEvent::new(
            KeyCode::Char('g'),
            KeyModifiers::CONTROL,
        )));
        assert!(matches!(
            a.modal,
            Some(Modal::Input {
                kind: InputKind::GoToLine,
                ..
            })
        ));
        a.handle(key(KeyCode::Esc));
        a.handle(Event::Key(KeyEvent::new(
            KeyCode::Char('p'),
            KeyModifiers::CONTROL,
        )));
        assert!(matches!(a.modal, Some(Modal::Tabs(_))));
        a.handle(key(KeyCode::Esc));
        a.handle(key(KeyCode::F(2)));
        a.handle(Event::Paste("save-a".into()));
        a.handle(key(KeyCode::Tab));
        a.handle(key(KeyCode::Enter));
        assert!(matches!(
            &a.modal,
            Some(Modal::FilePicker(p)) if p.save.is_some()
        ));
        drain_jobs(&mut a);
        a.handle(key(KeyCode::Esc));
        a.handle(Event::Paste("draft".into()));
        a.handle(key(KeyCode::F(11)));
        assert!(a.focus_mode);
        a.handle(Event::Key(KeyEvent::new(
            KeyCode::F(11),
            KeyModifiers::SHIFT,
        )));
        assert!(!a.focus_mode);
        assert_eq!(a.document().text(), "draft");
        for removed in ["explorer", "open-folder", "files", "project-search"] {
            a.command(removed);
            assert!(a.message.contains("Unknown command"), "{removed}");
        }
        assert_eq!(a.document().text(), "draft");
    }

    #[test]
    fn palette_enter_runs_the_highlighted_action_and_exact_ids_rank_first() {
        let mut a = app();
        a.handle(key(KeyCode::F(2)));
        a.handle(Event::Paste("find".into()));
        // Move the highlight to find-next, wherever the ranking puts it.
        let target = crate::commands::suggestions("find", Locale::En)
            .iter()
            .position(|c| c.id == "find-next")
            .unwrap();
        assert!(target > 0);
        for _ in 0..target {
            a.handle(key(KeyCode::Down));
        }
        a.handle(key(KeyCode::Enter));
        assert!(
            a.modal.is_none(),
            "Enter ran the typed `find` instead of the highlighted find-next"
        );
        drain_jobs(&mut a);
        // A typed action name is the first, highlighted row in both languages.
        for locale in [Locale::En, Locale::Vi] {
            for id in [
                "copy", "source", "replace", "cut", "next", "prev", "indent", "find", "save",
            ] {
                assert_eq!(crate::commands::suggestions(id, locale)[0].id, id);
            }
            assert_eq!(
                crate::commands::suggestions("", locale).len(),
                crate::commands::COMMANDS.len()
            );
        }
        // Aliases that are not listed still run as typed.
        a.handle(key(KeyCode::F(2)));
        a.handle(Event::Paste("open-path".into()));
        a.handle(key(KeyCode::Enter));
        assert!(matches!(
            a.modal,
            Some(Modal::Input {
                kind: InputKind::Open,
                ..
            })
        ));
        a.handle(key(KeyCode::Esc));
        // Pasting or clearing the filter restarts the highlight at the top.
        a.handle(key(KeyCode::F(2)));
        a.handle(key(KeyCode::Down));
        a.handle(key(KeyCode::Down));
        a.handle(Event::Paste("quit".into()));
        assert_eq!(a.palette_index, 0);
        a.handle(key(KeyCode::Down));
        a.handle(keym(KeyCode::Char('u'), KeyModifiers::CONTROL));
        assert_eq!(a.palette_index, 0);
    }

    #[test]
    fn tab_keys_leave_search_safely_and_do_not_bypass_dirty_confirmation() {
        let mut a = app();
        a.document_mut().insert("first").unwrap();
        a.command("new");
        a.document_mut().insert("second").unwrap();
        a.command("find");
        a.handle(Event::Paste("query".into()));
        a.handle(Event::Key(KeyEvent::new(KeyCode::Left, KeyModifiers::ALT)));
        assert!(a.modal.is_none());
        assert_eq!(a.active, 0);
        assert_eq!(a.document().text(), "first");
        a.handle(key(KeyCode::F(12)));
        assert!(matches!(a.modal, Some(Modal::Tabs(_))));
        a.handle(key(KeyCode::Tab));
        a.handle(key(KeyCode::Enter));
        assert_eq!(a.active, 1);
        assert_eq!(a.document().text(), "second");
        a.command("close");
        assert!(matches!(a.modal, Some(Modal::Confirm { .. })));
        a.handle(Event::Key(KeyEvent::new(KeyCode::Right, KeyModifiers::ALT)));
        a.handle(key(KeyCode::F(12)));
        assert_eq!(a.active, 1);
        assert!(matches!(a.modal, Some(Modal::Confirm { .. })));
        a.handle(key(KeyCode::Enter)); // Safe default: keep working.
        assert_eq!(a.tabs.len(), 2);
        assert_eq!(a.document().text(), "second");
    }

    #[test]
    fn review_steps_heading_to_heading_and_scrolls_by_half_pages() {
        let mut a = app();
        let mut text = String::new();
        for n in 1..=6 {
            text.push_str(&format!("# Part {n}\n\n"));
            for _ in 0..30 {
                text.push_str("Some words to read.\n\n");
            }
        }
        a.tabs[a.active].document.path = Some("notes.md".into());
        a.handle(Event::Paste(text));
        a.command("review-tab");
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            terminal
                .draw(|f| crate::workspace_render::draw(f, &mut a))
                .unwrap();
            a.poll_jobs();
            let review = &a.tabs[a.active].review;
            if review.ready() && !review.busy() && review.outline().len() >= 6 {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "review timed out");
            thread::sleep(std::time::Duration::from_millis(2));
        }
        a.page_height = 20;
        let rows: Vec<usize> = a.tabs[a.active]
            .review
            .outline()
            .iter()
            .map(|entry| entry.row)
            .collect();
        a.handle(key(KeyCode::Char(']')));
        assert_eq!(a.tabs[a.active].review.top, rows[1]);
        a.handle(key(KeyCode::Char('n')));
        assert_eq!(a.tabs[a.active].review.top, rows[2]);
        assert_eq!(a.tabs[a.active].review.outline_selected, 2);
        a.handle(key(KeyCode::Char('[')));
        assert_eq!(a.tabs[a.active].review.top, rows[1]);
        a.handle(key(KeyCode::Char('d')));
        assert_eq!(a.tabs[a.active].review.top, rows[1] + 10);
        a.handle(key(KeyCode::Char('u')));
        assert_eq!(a.tabs[a.active].review.top, rows[1]);
        a.handle(key(KeyCode::Char('g')));
        a.handle(key(KeyCode::Char('[')));
        assert_eq!(a.message, "No earlier heading");
        // The last heading cannot always reach the top: stepping on stops.
        for _ in 0..8 {
            a.handle(key(KeyCode::Char(']')));
        }
        assert_eq!(a.message, "No later heading");
    }

    #[test]
    fn wheel_notches_speed_up_in_quick_succession_and_alt_pages() {
        let mut a = app();
        a.page_height = 30;
        assert_eq!(a.wheel_rows(true, KeyModifiers::NONE), 3);
        let steps: Vec<isize> = (0..10)
            .map(|_| a.wheel_rows(true, KeyModifiers::NONE))
            .collect();
        assert_eq!(steps.first(), Some(&3));
        assert_eq!(steps.last(), Some(&9), "{steps:?}");
        // Turning back starts slow again; Alt scrolls a page.
        assert_eq!(a.wheel_rows(false, KeyModifiers::NONE), -3);
        assert_eq!(a.wheel_rows(true, KeyModifiers::ALT), 30);
        a.wheel = Some((
            std::time::Instant::now() - std::time::Duration::from_millis(200),
            true,
            9,
        ));
        assert_eq!(a.wheel_rows(true, KeyModifiers::NONE), 3, "a pause resets");
    }

    #[test]
    fn closing_inactive_dirty_and_linked_tabs_preserves_selection_and_source() {
        let mut a = app();
        a.handle(Event::Paste("# draft".into()));
        a.command("review-tab");
        a.command("new");
        let active = a.document().id;
        let title = a.tabs[a.active].title(Locale::En);
        a.request_close_tab(0);
        assert!(matches!(
            a.modal,
            Some(Modal::Confirm {
                action: Action::CloseTab(0),
                ..
            })
        ));
        a.handle(key(KeyCode::Char('n')));
        assert_eq!(a.tabs.len(), 3);
        assert_eq!(a.document().id, active);
        assert_eq!(a.tabs[0].document.text(), "# draft");
        a.request_close_tab(1);
        assert_eq!(a.tabs.len(), 2);
        assert_eq!(a.document().id, active);
        assert_eq!(a.tabs[0].document.text(), "# draft");
        a.request_close_tab(0);
        a.handle(key(KeyCode::Char('y')));
        assert_eq!(a.tabs.len(), 1);
        assert_eq!(a.document().id, active);
        a.request_close_tab(0);
        assert_eq!(a.tabs.len(), 1);
        assert_eq!(a.document().text(), "");
        assert_ne!(a.tabs[0].title(Locale::En), title);
    }

    #[test]
    fn tab_manager_filters_duplicate_paths_and_cancels_without_editing() {
        let mut a = app();
        a.document_mut().path = Some("alpha/Việt.md".into());
        a.handle(Event::Paste("source".into()));
        a.command("new");
        a.document_mut().path = Some("beta/Việt.md".into());
        let active = a.document().id;
        a.handle(Event::Key(KeyEvent::new(
            KeyCode::Char('p'),
            KeyModifiers::CONTROL,
        )));
        a.handle(Event::Paste("alpha/Việt".into()));
        let Some(Modal::Tabs(manager)) = &a.modal else {
            panic!("missing tab manager")
        };
        assert_eq!(manager.current(), Some(0));
        a.handle(key(KeyCode::Esc));
        assert_eq!(a.document().id, active);
        assert_eq!(a.tabs[0].document.text(), "source");
        a.command("tabs");
        a.handle(Event::Paste("no match".into()));
        a.handle(key(KeyCode::Enter));
        assert!(matches!(a.modal, Some(Modal::Tabs(_))));
        a.handle(Event::Key(KeyEvent::new(
            KeyCode::Char('u'),
            KeyModifiers::CONTROL,
        )));
        a.handle(key(KeyCode::Home));
        a.handle(key(KeyCode::Enter));
        assert_eq!(a.active, 0);
        a.command("undo");
        assert_eq!(a.document().text(), "");
        a.handle(Event::Key(KeyEvent::new(
            KeyCode::PageDown,
            KeyModifiers::CONTROL,
        )));
        assert_eq!(a.active, 1);
        a.handle(Event::Key(KeyEvent::new(
            KeyCode::Char('t'),
            KeyModifiers::CONTROL,
        )));
        assert_eq!(a.tabs.len(), 3);
        assert!(a.document().path.is_none());
    }

    #[test]
    fn saving_an_unnamed_recovered_draft_updates_its_tab_title() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Bản lưu.txt");
        let mut a = app();
        a.document_mut().insert("Bản nháp\r\n").unwrap();
        a.document_mut().mark_recovered();
        assert!(a.document().recovery_source.is_none());
        assert_eq!(a.tabs[0].title(Locale::En), "Untitled 1");

        a.start_save(path.clone());
        a.command("tabs");
        drain_jobs(&mut a);
        assert_eq!(std::fs::read(path).unwrap(), "Bản nháp\r\n".as_bytes());
        assert_eq!(a.tabs[0].title(Locale::En), "Bản lưu.txt");
        let Some(Modal::Tabs(manager)) = &a.modal else {
            panic!("missing manager after save");
        };
        assert_eq!(manager.entries[0].title, "Bản lưu.txt");
        assert!(!manager.entries[0].dirty);
    }

    #[test]
    fn tab_manager_refreshes_metadata_after_pending_save_without_losing_filter() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("draft.txt");
        std::fs::write(&path, "original").unwrap();
        let mut a = App::new(vec![path.clone()], false, Config::default());
        drain_jobs(&mut a);
        a.handle(Event::Paste("new ".into()));
        a.command("save");
        a.command("tabs");
        a.handle(Event::Paste("draft".into()));
        drain_jobs(&mut a);
        let Some(Modal::Tabs(manager)) = &a.modal else {
            panic!("missing manager after save")
        };
        assert_eq!(manager.query, "draft");
        assert_eq!(manager.current(), Some(0));
        assert!(!manager.entries[0].dirty);
        assert_eq!(std::fs::read_to_string(path).unwrap(), "new original");
    }

    #[test]
    fn f8_opens_settings_cancel_does_not_change_language_and_apply_is_explicit() {
        let mut a = app();
        let initial = a.config.language;
        a.handle(key(KeyCode::F(9)));
        assert!(matches!(a.modal, Some(Modal::Settings(_))));
        a.handle(key(KeyCode::Right));
        assert_eq!(a.config.language, initial);
        a.handle(key(KeyCode::Esc));
        assert_eq!(a.config.language, initial);
        a.handle(key(KeyCode::F(9)));
        a.handle(key(KeyCode::Char('v')));
        a.handle(key(KeyCode::Enter));
        assert_eq!(a.config.language, Locale::Vi);
        assert!(a.modal.is_none());
    }

    #[test]
    fn review_tab_tracks_source_and_cannot_replace_editable_history() {
        let mut a = app();
        a.document_mut().path = Some("note.md".into());
        a.handle(Event::Paste("# Source".into()));
        a.command("review-tab");
        assert_eq!(a.tabs.len(), 2);
        assert_eq!(a.tabs[a.active].review_source, Some(a.tabs[0].document.id));
        let original = a.tabs[0].document.text();
        for cmd in [
            "save",
            "find-next",
            "replace",
            "undo",
            "redo",
            "paste",
            "cut",
            "reload",
        ] {
            a.command(cmd);
            assert!(!a.busy());
        }
        a.handle(Event::Paste("never edit".into()));
        assert_eq!(a.tabs[0].document.text(), original);
        a.command("source");
        a.handle(Event::Paste(" updated".into()));
        a.poll_jobs();
        assert_eq!(a.tabs[1].document.text(), a.tabs[0].document.text());
        a.command("review-tab");
        assert_eq!(a.tabs.len(), 2);
        a.command("close");
        assert_eq!(a.tabs.len(), 1);
        assert!(a.document().is_dirty());
        a.command("undo");
        assert_eq!(a.document().text(), original);
    }

    #[test]
    fn review_chooser_split_and_dirty_source_close_keep_document_safe() {
        let mut a = app();
        a.handle(Event::Paste("source".into()));
        a.handle(key(KeyCode::F(8)));
        assert!(matches!(a.modal, Some(Modal::ReviewOptions { .. })));
        a.handle(key(KeyCode::Char('1')));
        assert_eq!(a.tabs[a.active].review.mode, ViewMode::Split);
        a.handle(key(KeyCode::F(8)));
        a.handle(key(KeyCode::Char('2')));
        assert_eq!(a.tabs.len(), 2);
        a.command("source");
        a.command("close");
        assert!(matches!(a.modal, Some(Modal::Confirm { .. })));
        a.handle(key(KeyCode::Char('n')));
        assert_eq!(a.tabs.len(), 2);
        a.command("close");
        a.handle(key(KeyCode::Char('y')));
        assert_eq!(a.tabs.len(), 1);
        assert!(a.tabs[0].review_source.is_none());
        assert_eq!(a.document().text(), "");
    }

    #[test]
    fn reload_advances_preview_revision_even_for_saved_unedited_source() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("note.md");
        std::fs::write(&path, "# Original").unwrap();
        let mut a = App::new(vec![path.clone()], false, Config::default());
        drain_jobs(&mut a);
        a.command("review-tab");
        let old = a.document().revision();
        a.command("source");
        std::fs::write(&path, "# Changed").unwrap();
        a.command("reload");
        a.handle(key(KeyCode::Char('y')));
        drain_jobs(&mut a);
        assert!(a.document().revision() > old);
        assert_eq!(a.tabs[1].document.text(), "# Changed");
    }

    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }
    fn keym(code: KeyCode, modifiers: KeyModifiers) -> Event {
        Event::Key(KeyEvent::new(code, modifiers))
    }

    #[test]
    fn enter_continues_lists_ends_empty_items_and_splits_bracket_pairs() {
        let mut a = app();
        // Plain text and Markdown: the next bullet, numbers count up.
        for c in "- milk".chars() {
            a.handle(key(KeyCode::Char(c)));
        }
        a.handle(key(KeyCode::Enter));
        assert_eq!(a.document().text(), "- milk\n- ");
        // Enter on the empty item removes it and ends the list.
        a.handle(key(KeyCode::Enter));
        assert_eq!(a.document().text(), "- milk\n");
        // Undo first takes back the automatic step, like auto-indent.
        a.command("undo");
        assert_eq!(a.document().text(), "- milk\n- \n");
        a.command("select-all");
        a.handle(Event::Paste("1. one".into()));
        a.handle(key(KeyCode::Enter));
        assert_eq!(a.document().text(), "1. one\n2. ");
        // A pasted list arriving as keys keeps its own markers.
        a.command("select-all");
        a.begin_input();
        for c in "- a\n- \nb".chars() {
            a.handle(key(if c == '\n' {
                KeyCode::Enter
            } else {
                KeyCode::Char(c)
            }));
        }
        a.end_input(true);
        assert_eq!(a.document().text(), "- a\n- \nb");
        // Code: one more level after an opener; a pair is split.
        a.tabs[a.active].document.path = Some("main.rs".into());
        a.command("select-all");
        a.handle(Event::Paste("fn main() {}".into()));
        let _ = a.document_mut().select(11, 11);
        a.handle(key(KeyCode::Enter));
        // The unit is the document's (a tab here: nothing indented yet).
        assert_eq!(a.document().text(), "fn main() {\n\t\n}");
        assert_eq!(a.document().cursor(), 13, "caret on the indented line");
    }

    #[test]
    fn keymap_v1_editing_commands_are_single_undo_steps() {
        let mut a = app();
        a.handle(Event::Paste("    alpha beta\r\ngamma".into()));
        a.command("undo");
        a.handle(Event::Paste("    alpha beta\r\ngamma".into()));
        let _ = a.document_mut().select(14, 14);
        // Enter keeps indentation; newline + indent are one Undo step. A new
        // buffer inserts LF; pasted CRLF bytes stay as they are.
        a.handle(key(KeyCode::Enter));
        assert_eq!(a.document().text(), "    alpha beta\n    \r\ngamma");
        a.command("undo");
        assert_eq!(a.document().text(), "    alpha beta\r\ngamma");
        // A newline followed by more keys in one burst is a paste: no indent.
        let _ = a.document_mut().select(14, 14);
        a.begin_input();
        a.handle(key(KeyCode::Enter));
        for c in "  z".chars() {
            a.handle(key(KeyCode::Char(c)));
        }
        a.end_input(true);
        assert_eq!(a.document().text(), "    alpha beta\n  z\r\ngamma");
        a.command("undo");
        assert_eq!(
            a.document().text(),
            "    alpha beta\r\ngamma",
            "burst is one step"
        );
        // Word motion and word deletion.
        let _ = a.document_mut().select(14, 14);
        a.handle(keym(KeyCode::Left, KeyModifiers::CONTROL));
        assert_eq!(a.document().cursor(), 10);
        a.handle(keym(KeyCode::Backspace, KeyModifiers::ALT));
        assert_eq!(a.document().text(), "    beta\r\ngamma");
        a.command("undo");
        // Ctrl+X without a selection cuts the line; Ctrl+V restores it.
        let end = a.document().buffer().len_chars();
        let _ = a.document_mut().select(end, end);
        a.handle(keym(KeyCode::Char('x'), KeyModifiers::CONTROL));
        assert_eq!(a.document().text(), "    alpha beta");
        a.handle(keym(KeyCode::Char('v'), KeyModifiers::CONTROL));
        assert_eq!(a.document().text(), "    alpha betagamma\n");
        a.command("undo");
        a.command("undo");
        assert_eq!(a.document().text(), "    alpha beta\r\ngamma");
        // Duplicate, move and block indent.
        let _ = a.document_mut().select(0, 0);
        a.handle(keym(KeyCode::Char('d'), KeyModifiers::CONTROL));
        assert_eq!(
            a.document().text(),
            "    alpha beta\n    alpha beta\r\ngamma"
        );
        a.command("undo");
        let end = a.document().buffer().len_chars();
        let _ = a.document_mut().select(end, end);
        a.handle(keym(KeyCode::Up, KeyModifiers::ALT));
        assert_eq!(a.document().text(), "gamma\r\n    alpha beta");
        a.command("undo");
        a.command("select-all");
        a.handle(key(KeyCode::BackTab));
        assert_eq!(a.document().text(), "alpha beta\r\ngamma");
        a.handle(key(KeyCode::Tab));
        // No indented line remains to detect spaces from, so Tab uses \t.
        assert_eq!(a.document().text(), "\talpha beta\r\n\tgamma");
        assert!(a.unavailable("duplicate").is_none());
        a.tabs[a.active].document.readonly = true;
        assert_eq!(a.unavailable("duplicate"), Some("Document is read-only"));
        a.handle(keym(KeyCode::Char('d'), KeyModifiers::CONTROL));
        assert_eq!(a.message, "Document is read-only");
    }

    #[test]
    fn line_case_and_comment_actions_run_from_f2_with_reasons() {
        let mut a = app();
        a.handle(Event::Paste("b\na\nb\n".into()));
        a.command("remove-duplicate-lines");
        assert_eq!(a.document().text(), "b\na\n");
        a.command("sort-lines");
        assert_eq!(a.document().text(), "a\nb\n");
        a.command("sort-lines");
        assert_eq!(a.message, "Nothing to change");
        // Whole-document line tools leave no selection; case needs one.
        assert!(a.document().selection().is_empty());
        a.document_mut().select_all();
        a.command("upper-case");
        assert_eq!(a.document().text(), "A\nB\n");
        a.command("toggle-comment");
        assert_eq!(a.message, "This file type has no line comment");
        a.command("undo");
        assert_eq!(a.document().text(), "a\nb\n");
        a.tabs[a.active].document.readonly = true;
        assert_eq!(a.unavailable("sort-lines"), Some("Document is read-only"));
        // A Rust file uses its own comment token.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("main.rs");
        std::fs::write(&path, "fn main() {}\n").unwrap();
        let mut a = App::new(vec![path], false, Config::default());
        drain_jobs(&mut a);
        a.command("toggle-comment");
        assert_eq!(a.document().text(), "// fn main() {}\n");
        // Alt+J jumps between brackets; Alt+Shift+J selects the pair.
        a.document_mut().select(13, 13).unwrap();
        a.command("goto-bracket");
        assert_eq!(a.document().cursor(), 14);
        a.command("goto-bracket");
        assert_eq!(a.document().cursor(), 13);
        a.command("select-to-bracket");
        assert_eq!(a.document().selected_text(), "{}");
        a.document_mut().select(0, 0).unwrap();
        a.command("goto-bracket");
        assert_eq!(a.message, "No matching bracket at the cursor");
    }

    fn app() -> App {
        App::new(vec![], false, Config::default())
    }

    #[test]
    fn save_as_browses_folders_and_saves_the_typed_name_there() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("thư mục")).unwrap();
        let path = dir.path().join("gốc.md");
        std::fs::write(&path, "x").unwrap();
        let mut a = App::new(vec![path.clone()], false, Config::default());
        drain_jobs(&mut a);
        a.command("save-as");
        drain_jobs(&mut a);
        let Some(Modal::FilePicker(p)) = &a.modal else {
            panic!("Save As browser expected");
        };
        assert_eq!(p.query, "gốc.md", "starts with the current name");
        assert!(
            !p.name_taken() && p.names_current_file(),
            "its own file: a hint, not a warning"
        );
        assert!(p.entries[0].directory);
        // Down then Enter opens the folder; the name stays.
        a.handle(key(KeyCode::Down));
        a.handle(key(KeyCode::Enter));
        drain_jobs(&mut a);
        let Some(Modal::FilePicker(p)) = &a.modal else {
            panic!("still browsing");
        };
        assert!(p.root.ends_with("thư mục"), "{}", p.root.display());
        assert_eq!(p.query, "gốc.md");
        // Typing changes the name; Enter saves there.
        for _ in 0.."gốc.md".chars().count() {
            a.handle(key(KeyCode::Backspace));
        }
        a.handle(Event::Paste("bản sao.md".into()));
        a.handle(key(KeyCode::Enter));
        drain_jobs(&mut a);
        drain_jobs(&mut a);
        assert!(a.modal.is_none(), "closed after saving");
        let saved = dir.path().join("thư mục").join("bản sao.md");
        assert_eq!(std::fs::read_to_string(&saved).unwrap(), "x");
        // Save of an untitled tab browses too.
        a.command("new");
        a.handle(Event::Paste("mới".into()));
        a.command("save");
        assert!(matches!(
            &a.modal,
            Some(Modal::FilePicker(p)) if p.save == Some(SaveMode::SaveAs) && p.query.is_empty()
        ));
        drain_jobs(&mut a);
        a.handle(key(KeyCode::Enter));
        assert!(a.modal.is_some(), "an empty name saves nothing");
    }

    #[test]
    fn a_failed_save_names_the_file_and_shows_red_on_the_status_bar() {
        let mut a = App::new(Vec::new(), false, Config::default());
        a.document_mut().insert("x").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("không-có").join("a.txt");
        a.submit(InputKind::SaveAs, target.to_string_lossy().into_owned());
        drain_jobs(&mut a);
        assert!(a.message_is_error(), "{}", a.message);
        assert!(a.message.starts_with("Cannot save"), "{}", a.message);
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
        terminal.draw(|f| crate::render::draw(f, &mut a)).unwrap();
        let buffer = terminal.backend().buffer().clone();
        // The mark: "!" on a coloured cell at the start of the status row.
        let marked = (0..buffer.area.height).any(|y| {
            let cell = &buffer[(1, y)];
            cell.symbol() == "!" && cell.bg != ratatui::style::Color::Reset
        });
        assert!(marked, "a red mark on the status bar");
        // The next message is not red.
        a.message = "Saved".into();
        assert!(!a.message_is_error());
    }

    #[test]
    fn save_as_starts_from_the_current_path_and_ctrl_w_removes_its_last_part() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ghi chú.md");
        std::fs::write(&path, "x").unwrap();
        let mut a = App::new(vec![path.clone()], false, Config::default());
        drain_jobs(&mut a);
        a.command("save-as-path");
        let shown = crate::paths::display(&a.document().path.clone().unwrap())
            .to_string_lossy()
            .into_owned();
        let value = |a: &App| match &a.modal {
            Some(Modal::Input {
                kind: InputKind::SaveAs,
                value,
            }) => value.clone(),
            _ => panic!("Save As dialog expected"),
        };
        assert_eq!(value(&a), shown);
        assert!(!shown.starts_with(r"\\?\"), "{shown}");
        let ctrl_w = Event::Key(KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL));
        a.handle(ctrl_w.clone());
        assert!(
            value(&a).ends_with(std::path::MAIN_SEPARATOR),
            "{}",
            value(&a)
        );
        assert!(!value(&a).contains("ghi"), "{}", value(&a));
        assert_eq!(
            a.tabs.len(),
            1,
            "Ctrl+W in the dialog does not close the tab"
        );
        a.handle(Event::Paste("bản sao.md".into()));
        a.handle(key(KeyCode::Enter));
        drain_jobs(&mut a);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("bản sao.md")).unwrap(),
            "x"
        );
        // An untitled tab starts empty.
        a.command("new");
        a.command("save-as-path");
        assert_eq!(value(&a), "");
    }

    #[test]
    fn prompt_files_are_shown_as_prompts_not_markdown() {
        use std::path::Path;
        let markdown = guinea_syntax::Language::detect(Some(Path::new("a.prompt.md")));
        assert_eq!(
            kind_label(Some(Path::new("review.prompt.md")), markdown),
            "Prompt"
        );
        assert_eq!(
            kind_label(Some(Path::new("notes.md")), markdown),
            "Markdown"
        );
        let mut document = Document::from_text("x");
        document.path = Some("tóm tắt.PROMPT.md".into());
        assert_eq!(document_kind(&document), "Prompt");
    }

    #[test]
    fn a_message_about_one_tab_does_not_follow_to_the_next() {
        let mut a = app();
        a.command("new");
        assert_eq!(a.tabs.len(), 2);
        a.message = "Reviewing as a table".into();
        a.handle(Event::Key(KeyEvent::new(KeyCode::F(6), KeyModifiers::NONE)));
        assert_eq!(a.active, 0);
        assert!(a.message.is_empty(), "{}", a.message);
        // A message the switch itself gives stays.
        a.handle(Event::Key(KeyEvent::new(KeyCode::F(6), KeyModifiers::NONE)));
        assert_eq!(a.active, 0);
        assert!(a.message.starts_with("First tab"), "{}", a.message);
    }

    fn drain_jobs(a: &mut App) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            a.poll_jobs();
            let picker = matches!(&a.modal, Some(Modal::FilePicker(p)) if p.busy());
            if !a.busy() && a.queued.is_empty() && !picker {
                return;
            }
            assert!(std::time::Instant::now() < deadline, "worker timed out");
            thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    fn finish_find(a: &mut App) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while a.find_job.is_some() {
            a.poll_jobs();
            assert!(
                std::time::Instant::now() < deadline,
                "find in files timed out"
            );
            thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    fn finish_completion(a: &mut App) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while a.completion.as_ref().is_some_and(|p| p.job.is_some()) {
            a.poll_jobs();
            assert!(std::time::Instant::now() < deadline, "word index timed out");
            thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    #[test]
    fn word_completion_offers_words_from_open_tabs_and_inserts_one_undo_step() {
        let ctrl_space = || keym(KeyCode::Char(' '), KeyModifiers::CONTROL);
        let mut a = App::new(Vec::new(), false, Config::default());
        drain_jobs(&mut a);
        a.tabs[a.active]
            .document
            .insert("configuration config_value\n")
            .unwrap();
        a.command("new");
        a.tabs[a.active].document.insert("let x = ").unwrap();
        a.handle(ctrl_space());
        assert!(a.completion.is_none());
        assert_eq!(a.message, "Type the start of a word, then Ctrl+Space");
        for c in "co".chars() {
            a.handle(key(KeyCode::Char(c)));
        }
        a.handle(ctrl_space());
        finish_completion(&mut a);
        let items = |a: &App| a.completion.as_ref().map(|p| p.items.clone());
        // Equal counts: the shorter word first.
        assert_eq!(
            items(&a).unwrap(),
            ["config_value", "configuration"],
            "words of the other tab"
        );
        // Typing narrows the list without rebuilding the index.
        for c in "nfigu".chars() {
            a.handle(key(KeyCode::Char(c)));
        }
        assert_eq!(items(&a).unwrap(), ["configuration"]);
        a.handle(key(KeyCode::Backspace));
        assert_eq!(items(&a).unwrap(), ["config_value", "configuration"]);
        a.handle(key(KeyCode::Down));
        a.handle(key(KeyCode::Enter));
        assert!(a.completion.is_none());
        assert_eq!(a.document().text(), "let x = configuration");
        // The completion is its own Undo step.
        a.command("undo");
        assert_eq!(a.document().text(), "let x = config");
        // Esc closes without a change; moving the caret closes too.
        a.handle(ctrl_space());
        finish_completion(&mut a);
        assert!(a.completion.is_some());
        a.handle(key(KeyCode::Esc));
        assert!(a.completion.is_none());
        assert_eq!(a.document().text(), "let x = config");
        a.handle(ctrl_space());
        finish_completion(&mut a);
        a.handle(key(KeyCode::Left));
        assert!(a.completion.is_none());
        // Switching tabs closes the popup; no word, no popup.
        a.handle(key(KeyCode::End));
        a.handle(ctrl_space());
        assert!(a.completion.is_some());
        a.handle(key(KeyCode::F(6)));
        assert!(a.completion.is_none());
        a.command("next");
        a.handle(Event::Paste(" zq".into()));
        a.handle(ctrl_space());
        finish_completion(&mut a);
        assert!(a.completion.is_none());
        assert_eq!(a.message, "No word starts with \"zq\"");
        // Read-only documents offer no completion.
        a.tabs[a.active].document.readonly = true;
        a.command("complete-word");
        assert!(a.completion.is_none());
        assert_eq!(a.message, "Document is read-only");
    }

    fn finish_compare(a: &mut App) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while a.compare_job.is_some() {
            a.poll_jobs();
            assert!(std::time::Instant::now() < deadline, "compare timed out");
            thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    #[test]
    fn tab_manager_opens_on_the_previous_tab_compares_any_tab_and_r_compares_again() {
        let mut a = App::new(Vec::new(), false, Config::default());
        drain_jobs(&mut a);
        a.handle(Event::Paste("a\nb\n".into()));
        let first = a.document().id;
        a.handle(keym(KeyCode::Char('n'), KeyModifiers::CONTROL));
        a.handle(Event::Paste("a\nB\n".into()));
        a.handle(keym(KeyCode::Char('n'), KeyModifiers::CONTROL));
        a.handle(Event::Paste("x\n".into()));
        let third = a.document().id;
        // From tab 3, Ctrl+P opens on tab 2 (used before): Enter goes back.
        a.handle(keym(KeyCode::Char('p'), KeyModifiers::CONTROL));
        let Some(Modal::Tabs(manager)) = &a.modal else {
            panic!("tab manager")
        };
        assert_eq!(manager.current(), Some(1));
        a.handle(key(KeyCode::Enter));
        assert_eq!(a.active, 1);
        a.handle(keym(KeyCode::Char('p'), KeyModifiers::CONTROL));
        let Some(Modal::Tabs(manager)) = &a.modal else {
            panic!("tab manager")
        };
        assert_eq!(
            manager.current(),
            Some(2),
            "and Ctrl+P, Enter again returns"
        );
        // Ctrl+D compares the chosen tab (tab 1) with the active one.
        a.handle(key(KeyCode::Up));
        a.handle(key(KeyCode::Up));
        a.handle(keym(KeyCode::Char('d'), KeyModifiers::CONTROL));
        assert!(a.modal.is_none());
        finish_compare(&mut a);
        let diff = a.tabs[a.active].compare.as_deref().expect("compare tab");
        assert_eq!(diff.a.id, first);
        assert_eq!(diff.changes, 1);
        // Edit the compared tab: n says the compare is out of date, r runs
        // it again on the current text into the same compare tab.
        let compare = a.active;
        a.active = 1;
        a.handle(key(KeyCode::End));
        a.handle(key(KeyCode::Char('!')));
        a.active = compare;
        a.handle(key(KeyCode::Char('n')));
        assert_eq!(a.message, "Press r to compare again with the current text");
        a.handle(key(KeyCode::Char('r')));
        finish_compare(&mut a);
        assert_eq!(a.active, compare, "the same compare tab is reused");
        let diff = a.tabs[a.active].compare.as_deref().unwrap();
        assert_eq!(
            (diff.removed, diff.added),
            (1, 2),
            "the new line is compared"
        );
        assert_eq!(a.tabs.iter().filter(|t| t.compare.is_some()).count(), 1);
        // A tab cannot be compared with itself.
        a.active = a.tabs.iter().position(|t| t.document.id == third).unwrap();
        a.compare_with(Some(a.active));
        assert_eq!(a.message, "Choose another file tab to compare with");
    }

    #[test]
    fn compare_tabs_diffs_the_previous_tab_and_enter_opens_each_side() {
        let mut a = App::new(Vec::new(), false, Config::default());
        drain_jobs(&mut a);
        a.command("compare-tabs");
        assert_eq!(a.message, "Open a second tab to compare with");
        a.handle(Event::Paste(
            "một\nhai\nba\nbốn\nl5\nl6\nl7\nl8\nl9\nl10\n".into(),
        ));
        let old_id = a.document().id;
        a.handle(keym(KeyCode::Char('n'), KeyModifiers::CONTROL));
        a.handle(Event::Paste(
            "một\nHAI\nba\nbốn\nl5\nl6\nl7\nl8\nl9\nl10\nnăm\n".into(),
        ));
        let new_id = a.document().id;
        // A third tab, then back: the previous text tab is the old one.
        a.handle(keym(KeyCode::Char('n'), KeyModifiers::CONTROL));
        a.handle(key(KeyCode::F(6)));
        a.handle(key(KeyCode::F(6)));
        assert_eq!(a.document().id, old_id);
        a.handle(key(KeyCode::F(7)));
        assert_eq!(a.document().id, new_id);
        a.command("compare-tabs");
        assert!(a.compare_job.is_some());
        finish_compare(&mut a);
        let diff = a.tabs[a.active].compare.as_deref().expect("compare tab");
        assert_eq!((diff.a.id, diff.b.id), (old_id, new_id));
        assert_eq!((diff.changes, diff.removed, diff.added), (2, 1, 2));
        assert!(a.document().readonly);
        assert!(
            a.tabs[a.active]
                .title(Locale::En)
                .starts_with("Compare: Untitled")
        );
        let text = a.document().text();
        assert!(text.contains(" 2    − hai"), "{text}");
        assert!(text.contains("    2 + HAI"), "{text}");
        assert!(text.contains("   11 + năm"), "{text}");
        assert!(a.message.starts_with("2 changes (−1 +2 lines)"));
        // The caret starts on the first change header; Enter opens the
        // removed line in the old tab.
        let header = a.document().cursor_line();
        assert!(
            a.document()
                .text()
                .lines()
                .nth(header)
                .unwrap()
                .starts_with("@@")
        );
        a.handle(key(KeyCode::Enter));
        assert_eq!(a.document().id, old_id);
        assert_eq!(a.document().cursor_line(), 1);
        // Back to the compare tab: n moves to the next change, Enter opens
        // the added line in the new tab.
        let compare = a.tabs.iter().position(|t| t.compare.is_some()).unwrap();
        a.active = compare;
        a.handle(key(KeyCode::Char('n')));
        let line = a.document().cursor_line();
        assert!(line > header);
        a.handle(key(KeyCode::Char('p')));
        assert_eq!(a.document().cursor_line(), header);
        a.handle(key(KeyCode::Char('n')));
        a.handle(key(KeyCode::Enter));
        assert_eq!(a.document().id, new_id);
        assert_eq!(a.document().cursor_line(), 10, "the added line");
        // Typing is refused in the compare tab; Esc cancels a running compare.
        a.active = compare;
        let before = a.document().text();
        a.handle(key(KeyCode::Char('x')));
        assert_eq!(a.document().text(), before);
        a.active = a.tabs.iter().position(|t| t.document.id == new_id).unwrap();
        a.command("compare-tabs");
        a.handle(key(KeyCode::Esc));
        assert!(a.compare_job.is_none());
        assert_eq!(a.message, "Compare cancelled");
        // Closing a compared tab: Enter says so.
        a.command("compare-tabs");
        finish_compare(&mut a);
        let compare = a.active;
        let old = a.tabs.iter().position(|t| t.document.id == old_id).unwrap();
        a.tabs[old].document.mark_saved();
        a.tabs.remove(old);
        a.active = compare - 1;
        let header = a.document().cursor_line();
        assert!(
            a.document()
                .text()
                .lines()
                .nth(header)
                .unwrap()
                .starts_with("@@")
        );
        a.handle(key(KeyCode::Enter));
        assert_eq!(a.message, "The compared tab was closed");
    }

    #[test]
    fn find_in_files_lists_results_by_file_and_enter_opens_the_match() {
        let dir = tempfile::tempdir().unwrap();
        // Canonical, as documents are (Windows temp paths may be 8.3 short).
        let root = std::fs::canonicalize(dir.path()).unwrap();
        std::fs::create_dir(root.join("sub")).unwrap();
        let a_txt = root.join("a.txt");
        let b_txt = root.join("sub").join("b.txt");
        std::fs::write(&a_txt, "alpha\nneedle một\n").unwrap();
        std::fs::write(&b_txt, "needle two\n").unwrap();
        let mut a = App::new(vec![b_txt.clone()], false, Config::default());
        drain_jobs(&mut a);
        // An unsaved edit in an open tab is searched as edited.
        a.tabs[a.active]
            .document
            .insert("unsaved needle\n")
            .unwrap();
        a.command("find-in-files");
        let Some(Modal::FindFiles(form)) = &a.modal else {
            panic!("Find in Files form opens");
        };
        assert_eq!(
            form.fields[1],
            crate::paths::text(&root.join("sub")),
            "active file's folder"
        );
        a.handle(Event::Paste("needle".into()));
        // A folder that does not exist keeps the form open with the reason.
        a.handle(key(KeyCode::Tab));
        a.handle(keym(KeyCode::Char('u'), KeyModifiers::CONTROL));
        a.handle(Event::Paste("/no/such/folder".into()));
        a.handle(key(KeyCode::Enter));
        assert!(
            matches!(&a.modal, Some(Modal::FindFiles(f)) if f.error.as_deref() == Some("Folder not found"))
        );
        a.handle(keym(KeyCode::Char('u'), KeyModifiers::CONTROL));
        a.handle(Event::Paste(crate::paths::text(&root)));
        a.handle(key(KeyCode::Enter));
        assert!(a.modal.is_none());
        finish_find(&mut a);
        let results = a.tabs[a.active]
            .find
            .as_deref()
            .expect("results tab is active");
        assert_eq!(results.outcome.matches, 3);
        let text = a.document().text();
        assert!(text.contains("a.txt (1)"), "{text}");
        assert!(text.contains("b.txt (2) · open"), "{text}");
        assert!(text.contains("1: unsaved needle"), "{text}");
        assert!(a.document().readonly);
        assert!(
            a.message.starts_with("Found 3 matches in 2 files"),
            "{}",
            a.message
        );
        let results_tab = a.active;
        // Enter on a.txt's result opens the file with the match selected.
        let line = text
            .lines()
            .position(|l| l.contains("2: needle một"))
            .unwrap();
        let at = a.document().buffer().line_to_char(line).unwrap();
        a.tabs[results_tab].document.select(at, at).unwrap();
        a.handle(key(KeyCode::Enter));
        drain_jobs(&mut a);
        assert_eq!(a.document().path.as_deref(), Some(a_txt.as_path()));
        assert_eq!(a.document().selected_text(), "needle");
        assert_eq!(a.document().cursor_line(), 1);
        // result-next goes on to b.txt, already open, and selects its match.
        a.command("result-next");
        assert_eq!(a.document().path.as_deref(), Some(b_txt.as_path()));
        assert_eq!(a.document().selected_text(), "needle");
        assert_eq!(a.document().cursor_line(), 0);
        // A second search reuses the same results tab; Esc cancels a run.
        let tabs = a.tabs.len();
        a.command("find-in-files");
        a.handle(key(KeyCode::Enter));
        a.handle(key(KeyCode::Esc));
        finish_find(&mut a);
        assert_eq!(a.tabs.len(), tabs, "one results tab");
        assert!(a.tabs[a.active].find.is_some());
    }

    #[test]
    fn find_in_files_refuses_network_folders_and_shows_vietnamese_results() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("x.md"), "chào\n").unwrap();
        let mut a = App::new(
            vec![],
            false,
            Config {
                language: Locale::Vi,
                ..Config::default()
            },
        );
        a.command("find-in-files");
        a.handle(Event::Paste("chào".into()));
        a.handle(key(KeyCode::Tab));
        a.handle(keym(KeyCode::Char('u'), KeyModifiers::CONTROL));
        a.handle(Event::Paste("\\\\server\\share".into()));
        a.handle(key(KeyCode::Enter));
        assert!(
            matches!(&a.modal, Some(Modal::FindFiles(f)) if f.error.as_deref() == Some("Network folders are not searched"))
        );
        a.handle(keym(KeyCode::Char('u'), KeyModifiers::CONTROL));
        a.handle(Event::Paste(crate::paths::text(dir.path())));
        a.handle(key(KeyCode::Enter));
        finish_find(&mut a);
        assert!(
            a.document()
                .text()
                .starts_with("Tìm \"chào\" · 1 kết quả trong 1 file")
        );
        assert!(a.tabs[a.active].title(Locale::Vi).starts_with("Tìm: chào"));
        assert!(
            a.message.starts_with("Tìm xong: 1 kết quả"),
            "{}",
            a.message
        );
    }

    fn type_keys(a: &mut App, text: &str) {
        for ch in text.chars() {
            a.handle(Event::Key(KeyEvent::new(
                KeyCode::Char(ch),
                KeyModifiers::NONE,
            )));
        }
    }

    #[test]
    fn typing_during_a_background_job_is_queued_and_replayed_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("large.txt");
        let text = "line e\u{301}\r\n".repeat(800_000);
        std::fs::write(&path, &text).unwrap();
        let mut a = App::new(vec![path], false, Config::default());
        a.poll_jobs();
        assert!(a.busy(), "the open job is running");
        // Keys, a paste and more keys while the file opens.
        type_keys(&mut a, "Việt");
        a.handle(Event::Paste("+é👩‍💻+".into()));
        type_keys(&mut a, "x");
        a.handle(Event::Mouse(crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column: 0,
            row: 0,
            modifiers: KeyModifiers::NONE,
        }));
        assert_eq!(a.deferred.len(), 6, "mouse input is not queued");
        assert!(a.message.contains("typing is queued"));
        drain_jobs(&mut a);
        a.replay_ready_input();
        assert!(a.deferred.is_empty());
        // Applied to the opened document, at its caret, in arrival order.
        assert_eq!(a.document().text(), format!("Việt+é👩‍💻+x{text}"));
        // One typing group plus the paste: Undo restores the file text.
        while a.document().is_dirty() && a.document_mut().undo().unwrap() {}
        assert_eq!(a.document().text(), text);
        // Typing after the replay is applied directly.
        type_keys(&mut a, "!");
        assert!(a.document().text().starts_with('!'));
    }

    #[test]
    fn a_job_pauses_only_its_own_tab() {
        let mut a = app();
        let lines: Vec<String> = (0..120_000).rev().map(|n| format!("line {n:06}")).collect();
        a.handle(Event::Paste(lines.join("\n")));
        a.new_blank();
        let other = a.active;
        a.active = 0;
        a.document_mut().select(0, 0).unwrap();
        a.command("sort-lines");
        assert!(a.busy());
        // Another tab stays editable while tab 0 sorts.
        a.active = other;
        type_keys(&mut a, "Việt");
        assert_eq!(a.tabs[other].document.text(), "Việt", "applied immediately");
        assert!(a.deferred.is_empty());
        // Small commands still apply at once in the other tab.
        a.document_mut().select_all();
        a.command("upper-case");
        assert_eq!(a.tabs[other].document.text(), "VIỆT");
        // A second worker job is refused instead of replacing the running one.
        let big = "z\n".repeat(700_000);
        a.document_mut().select(0, 0).unwrap();
        a.handle(Event::Paste(big.clone()));
        a.document_mut().select_all();
        a.command("sort-lines");
        assert_eq!(
            a.message,
            "Background operation in progress; retry when complete"
        );
        assert_eq!(a.tabs[other].document.text(), format!("{big}VIỆT"));
        // Back in the sorting tab, typing is queued until the sort lands.
        a.active = 0;
        type_keys(&mut a, "!");
        assert_eq!(a.deferred.len(), 1);
        drain_jobs(&mut a);
        a.replay_ready_input();
        let text = a.tabs[0].document.text();
        // A whole-document sort leaves the caret (no selection), so the queued
        // key is inserted there instead of replacing the sorted text.
        assert!(
            text.starts_with("!line 000000\nline 000001\n"),
            "{}",
            &text[..24]
        );
    }

    #[test]
    fn esc_cancels_a_running_line_tool_and_leaves_text_and_history_unchanged() {
        let mut a = app();
        let lines: Vec<String> = (0..200_000).rev().map(|n| format!("dòng {n:06}")).collect();
        let text = lines.join("\r\n");
        a.handle(Event::Paste(text.clone()));
        let undo = a.document().history_status().undo;
        let revision = a.document().revision();
        a.document_mut().select(0, 0).unwrap();
        a.command("sort-lines");
        assert!(a.busy());
        type_keys(&mut a, "ab");
        a.handle(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
        assert!(!a.busy(), "control returns at once");
        assert_eq!(a.message, "Cancelled; the document is unchanged");
        // Keys typed before the Esc still apply, to the unsorted text.
        a.replay_ready_input();
        assert_eq!(a.document().text(), format!("ab{text}"));
        // The cancelled result never lands, even after its worker finishes.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !a.retired.is_empty() {
            a.poll_jobs();
            assert!(std::time::Instant::now() < deadline);
            thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(a.document().text(), format!("ab{text}"));
        assert!(a.document_mut().undo().unwrap());
        assert_eq!(a.document().text(), text);
        assert_eq!(a.document().history_status().undo, undo);
        assert!(a.document().revision() > revision);
        // Esc in another state keeps its usual meaning (no job: nothing).
        a.handle(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
        assert!(!a.busy());
    }

    #[test]
    fn a_full_typing_queue_refuses_more_input_loudly() {
        let mut a = app();
        a.handle(Event::Paste("b\na\n".repeat(600_000)));
        a.document_mut().select(0, 0).unwrap();
        a.command("sort-lines");
        assert!(a.busy());
        type_keys(&mut a, &"k".repeat(MAX_DEFERRED_EVENTS + 5));
        assert_eq!(a.deferred.len(), MAX_DEFERRED_EVENTS);
        assert!(a.message.starts_with("Typing queue is full"));
        drain_jobs(&mut a);
        a.replay_ready_input();
        assert_eq!(
            a.document().text().matches('k').count(),
            MAX_DEFERRED_EVENTS
        );
        assert!(a.message.starts_with("Typing queue was full"));
    }

    #[test]
    fn queued_typing_is_held_while_a_dialog_opened_by_the_job_is_answered() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.txt");
        std::fs::write(&path, "x".repeat(4096)).unwrap();
        let config = Config {
            large_file_warning_bytes: 1024,
            ..Config::default()
        };
        let mut a = App::new(vec![path], false, config);
        a.poll_jobs();
        assert!(a.busy(), "the open job is running");
        type_keys(&mut a, "yes");
        drain_jobs(&mut a);
        a.replay_ready_input();
        assert!(matches!(a.modal, Some(Modal::Confirm { .. })));
        assert_eq!(a.deferred.len(), 3, "typed text must not answer the dialog");
        // The user answers the dialog; then the held text is typed.
        a.handle(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
        assert!(a.modal.is_none());
        a.replay_ready_input();
        assert_eq!(a.document().text(), "yes");
    }

    #[test]
    fn large_block_edits_run_on_the_worker_and_undo_as_one_step() {
        let mut a = app();
        // More than OFFLOAD_SCALARS scalars of CRLF lines, unsorted.
        let lines: Vec<String> = (0..120_000).rev().map(|n| format!("line {n:06}")).collect();
        let text = lines.join("\r\n");
        assert!(text.chars().count() > command_ui::OFFLOAD_SCALARS);
        a.handle(Event::Paste(text.clone()));
        a.document_mut().select(0, 0).unwrap();
        let revision = a.document().revision();
        a.command("sort-lines");
        assert!(a.busy(), "sorting a large document must not block input");
        assert_eq!(a.document().revision(), revision);
        drain_jobs(&mut a);
        let sorted = a.document().text();
        assert!(sorted.starts_with("line 000000\r\nline 000001\r\n"));
        assert_eq!(sorted.len(), text.len());
        assert_eq!(a.message, "Done");
        a.command("sort-lines");
        drain_jobs(&mut a);
        assert_eq!(a.message, "Nothing to change");
        a.document_mut().select_all();
        a.command("upper-case");
        assert!(a.busy());
        drain_jobs(&mut a);
        assert!(a.document().text().starts_with("LINE 000000\r\n"));
        assert!(a.document_mut().undo().unwrap());
        assert_eq!(a.document().text(), sorted);
        assert!(a.document_mut().undo().unwrap());
        assert_eq!(a.document().text(), text);
        // Small scopes still apply immediately.
        a.document_mut().select(0, 0).unwrap();
        a.command("upper-case");
        assert!(!a.busy());
        assert!(a.document().text().starts_with("LINE 119999\r\n"));
    }

    #[test]
    fn new_line_tools_and_line_ending_conversion_run_from_f2() {
        use guinea_core::LineEnding;
        let mut a = app();
        a.handle(Event::Paste("one\n\ttwo  \n        three".into()));
        a.command("reverse-lines");
        assert_eq!(a.document().text(), "        three\n\ttwo  \none");
        a.command("leading-spaces-to-tabs");
        assert_eq!(a.document().text(), "\t\tthree\n\ttwo  \none");
        a.command("tabs-to-spaces");
        let width = a.config.tab_width;
        let pad = " ".repeat(width);
        assert_eq!(
            a.document().text(),
            format!("{pad}{pad}three\n{pad}two  \none")
        );
        a.document_mut().select(0, 0).unwrap();
        a.command("join-lines");
        assert_eq!(a.document().text(), format!("{pad}{pad}three two  \none"));
        a.command("undo");
        assert_eq!(
            a.document().text(),
            format!("{pad}{pad}three\n{pad}two  \none")
        );
        // Line endings: one Undo step restores text and Enter's newline.
        assert_eq!(a.document().line_ending(), LineEnding::Lf);
        a.command("eol-crlf");
        assert_eq!(a.document().line_ending(), LineEnding::CrLf);
        assert!(a.document().text().contains("three\r\n"));
        let end = a.document().buffer().len_chars();
        a.document_mut().select(end, end).unwrap();
        a.handle(key(KeyCode::Enter));
        assert!(a.document().text().ends_with("one\r\n"));
        a.command("undo");
        a.command("eol-crlf");
        assert_eq!(a.message, "Nothing to change");
        a.command("undo");
        assert_eq!(a.document().line_ending(), LineEnding::Lf);
        assert!(!a.document().text().contains('\r'));
        assert!(a.unavailable("eol-lf").is_none());
        a.tabs[a.active].document.readonly = true;
        assert_eq!(a.unavailable("eol-lf"), Some("Document is read-only"));
        assert_eq!(a.unavailable("join-lines"), Some("Document is read-only"));
    }

    #[test]
    fn large_line_ending_conversion_runs_on_the_worker() {
        use guinea_core::LineEnding;
        let mut a = app();
        let lines: Vec<String> = (0..120_000).map(|n| format!("line {n:06}")).collect();
        let text = lines.join("\n");
        assert!(text.chars().count() > command_ui::OFFLOAD_SCALARS);
        a.handle(Event::Paste(text.clone()));
        a.document_mut().select(0, 0).unwrap();
        a.command("eol-crlf");
        assert!(a.busy(), "a large conversion must not block input");
        drain_jobs(&mut a);
        assert_eq!(a.message, "Done");
        assert_eq!(a.document().line_ending(), LineEnding::CrLf);
        assert_eq!(a.document().text(), lines.join("\r\n"));
        assert!(a.document_mut().undo().unwrap());
        assert_eq!(a.document().text(), text);
        assert_eq!(a.document().line_ending(), LineEnding::Lf);
        assert!(a.document_mut().redo().unwrap());
        assert_eq!(a.document().line_ending(), LineEnding::CrLf);
    }

    #[test]
    fn mark_all_marks_caret_word_bookmarks_lines_and_clears() {
        let mut a = app();
        a.handle(Event::Paste(
            "let total = 1;\nnone\nTotal += total;\n".into(),
        ));
        a.document_mut().select(5, 5).unwrap();
        a.command("mark-all");
        assert_eq!(
            a.tabs[a.active].mark,
            Some(("total".into(), guinea_core::SearchOptions::default()))
        );
        assert!(a.message.contains("“total”"), "{}", a.message);
        let revision = a.document().revision();
        a.command("mark-bookmark");
        drain_jobs(&mut a);
        assert_eq!(a.document().bookmarks().collect::<Vec<_>>(), [0, 2]);
        assert_eq!(a.message, "Bookmarked 2 line(s) with marks");
        assert_eq!(a.document().revision(), revision, "text untouched");
        assert!(a.document().is_dirty(), "only the pasted text is unsaved");
        a.command("mark-clear");
        assert!(a.tabs[a.active].mark.is_none());
        assert_eq!(a.message, "Marks cleared");
        a.command("mark-bookmark");
        assert_eq!(a.message, "No marks: use mark-all first");
    }

    #[test]
    fn mark_all_falls_back_to_the_find_query_with_its_options() {
        let mut a = app();
        a.handle(Event::Paste("a  b\n".into()));
        a.document_mut().select(2, 2).unwrap();
        a.command("mark-all");
        assert!(a.tabs[a.active].mark.is_none(), "caret between spaces");
        assert!(a.message.starts_with("Nothing to mark"));
        a.search = "B".into();
        a.search_options.ignore_case = true;
        a.command("mark-all");
        let (needle, options) = a.tabs[a.active].mark.clone().unwrap();
        assert_eq!(needle, "B");
        assert!(options.ignore_case);
        a.command("mark-bookmark");
        drain_jobs(&mut a);
        assert_eq!(a.document().bookmarks().collect::<Vec<_>>(), [0]);
    }

    #[test]
    fn mark_all_keeps_selected_text_literal_and_find_regex_as_regex() {
        let mut a = app();
        a.handle(Event::Paste("a.b axb  12 345\n".into()));
        a.search_options.regex = true;
        a.document_mut().select(0, 3).unwrap();
        a.command("mark-all");
        let (needle, options) = a.tabs[a.active].mark.clone().unwrap();
        assert_eq!((needle.as_str(), options.regex), ("a.b", false));
        a.document_mut().select(8, 8).unwrap();
        a.search = r"\d+".into();
        a.command("mark-all");
        let (needle, options) = a.tabs[a.active].mark.clone().unwrap();
        assert_eq!((needle.as_str(), options.regex), (r"\d+", true));
        a.command("mark-bookmark");
        drain_jobs(&mut a);
        assert_eq!(a.document().bookmarks().collect::<Vec<_>>(), [0]);
        a.command("mark-clear");
        a.search = "(".into();
        a.command("mark-all");
        assert!(
            a.tabs[a.active].mark.is_none(),
            "invalid regex is not marked"
        );
    }

    #[test]
    fn previous_session_reopens_tabs_carets_and_active_tab() {
        let dir = tempfile::tempdir().unwrap();
        let a_path = dir.path().join("a.txt");
        let b_path = dir.path().join("b.rs");
        let gone = dir.path().join("gone.txt");
        std::fs::write(&a_path, "alpha\nbeta e\u{301}x\n").unwrap();
        std::fs::write(&b_path, "fn main() {}\n").unwrap();
        std::fs::write(&gone, "x").unwrap();
        let session = dir.path().join("session.toml");
        {
            let mut first = App::new(
                vec![a_path.clone(), gone.clone(), b_path.clone()],
                false,
                Config::default(),
            );
            drain_jobs(&mut first);
            first.active = 0;
            first.submit(InputKind::GoToLine, "2:7".into());
            assert_eq!(first.document().position(), (1, 6));
            first.new_blank();
            first.active = 2;
            crate::session::save(&session, &first.tabs, first.active, &first.kept).unwrap();
        }
        std::fs::remove_file(&gone).unwrap();

        let (files, restore, missing) = crate::session::Restore::load(&session);
        assert_eq!(missing, 1);
        let mut a = App::new(files, false, Config::default());
        a.session = Some(restore);
        drain_jobs(&mut a);
        assert!(a.session.is_none(), "every queued file was handled");
        // Opened documents carry canonical paths (`\\?\C:\…` on Windows).
        let paths: Vec<_> = a
            .tabs
            .iter()
            .map(|t| t.document.path.as_deref().map(crate::session::key))
            .collect();
        let expected = [&a_path, &b_path].map(|p| Some(crate::session::key(p)));
        assert_eq!(paths, expected);
        assert_eq!(a.active, 1, "b.rs was the active file tab");
        assert_eq!(a.tabs[0].document.position(), (1, 6), "grapheme caret kept");
        assert_eq!(
            a.message,
            "Previous session reopened: 2 tab(s); skipped 1 missing or unreadable tab(s)"
        );
    }

    /// Polls until crash recovery's first load and the session restore are
    /// both done.
    fn drain_restore(a: &mut App) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            a.poll_jobs();
            if !a.busy() && a.queued.is_empty() && !a.recovery.busy() && a.session.is_none() {
                return;
            }
            assert!(std::time::Instant::now() < deadline, "restore timed out");
            thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    #[test]
    fn hot_exit_keeps_unsaved_tabs_in_order_and_reopens_them_as_they_were() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("recovery");
        let a_path = dir.path().join("a.txt");
        let b_path = dir.path().join("b.txt");
        std::fs::write(&a_path, "alpha\n").unwrap();
        std::fs::write(&b_path, "beta\n").unwrap();
        let session = dir.path().join("session.toml");
        {
            let mut first = App::new(
                vec![a_path.clone(), b_path.clone()],
                false,
                Config::default(),
            );
            drain_jobs(&mut first);
            first.recovery = crate::recovery::Recovery::start_at(Some(store.clone()));
            first.session_enabled = true;
            drain_restore(&mut first);
            // a.txt edited, an untitled draft between the files, b.txt clean.
            first.active = 0;
            first.handle(keym(KeyCode::End, KeyModifiers::CONTROL));
            first.handle(Event::Paste("e\u{301} unsaved".into()));
            first.active = 1;
            first.new_blank();
            first.handle(Event::Paste("draft 👩‍💻".into()));
            let draft = first.tabs.remove(2);
            first.tabs.insert(1, draft);
            first.active = 1;
            first.command("quit");
            assert!(first.modal.is_none(), "hot exit asks nothing");
            assert!(first.exit);
            assert_eq!(first.kept.len(), 2);
            crate::session::save(&session, &first.tabs, first.active, &first.kept).unwrap();
            first.recovery.finish().unwrap();
        }
        // a.txt is a kept draft, so only b.txt is queued as a file.
        let (files, restore, missing) = crate::session::Restore::load(&session);
        assert_eq!(missing, 0);
        assert_eq!(files.len(), 1);
        let mut a = App::new(files, false, Config::default());
        a.session = Some(restore);
        a.recovery = crate::recovery::Recovery::start_at(Some(store.clone()));
        a.session_enabled = true;
        drain_restore(&mut a);
        let shown: Vec<_> = a
            .tabs
            .iter()
            .map(|t| {
                (
                    t.document.path.as_deref().map(crate::session::key),
                    t.document.text(),
                    t.document.is_dirty(),
                    t.title_override.is_some(),
                )
            })
            .collect();
        assert_eq!(
            shown,
            vec![
                (
                    Some(crate::session::key(&a_path)),
                    "alpha\ne\u{301} unsaved".to_string(),
                    true,
                    false
                ),
                (None, "draft 👩‍💻".to_string(), true, false),
                (
                    Some(crate::session::key(&b_path)),
                    "beta\n".to_string(),
                    false,
                    false
                ),
            ],
            "same order, same text, no blank start tab, no Recovered title"
        );
        assert_eq!(a.active, 1, "the untitled draft was active");
        assert_eq!(a.message, "Previous session reopened: 3 tab(s), 2 unsaved");
        // The kept tab is on its file in the form saving compares (on
        // Windows `\\?\C:\…`; the display form was refused as another file).
        assert_eq!(
            a.tabs[0].document.path,
            Some(guinea_io::absolute_path(&a_path).unwrap())
        );
        // The kept tab still saves to its file, and still refuses to
        // overwrite a file that changed on disk meanwhile.
        std::fs::write(&a_path, "changed elsewhere\n").unwrap();
        a.active = 0;
        a.command("save");
        drain_jobs(&mut a);
        assert_eq!(
            std::fs::read_to_string(&a_path).unwrap(),
            "changed elsewhere\n"
        );
        assert!(a.document().is_dirty());
        // Quitting again keeps them again; a normal quit after saving
        // everything leaves nothing behind.
        a.command("quit");
        assert!(a.exit && a.kept.len() == 2);
        a.recovery.finish().unwrap();
        let (_, mut third_restore, _) = crate::session::Restore::load(&session);
        third_restore.drafts_loaded();
        let mut third = App::new(Vec::new(), false, Config::default());
        third.recovery = crate::recovery::Recovery::start_at(Some(store.clone()));
        drain_restore(&mut third);
        assert_eq!(
            third.tabs.iter().filter(|t| t.document.is_dirty()).count(),
            2,
            "without the session they still come back, as recovered drafts"
        );
        for tab in &third.tabs {
            for locale in [Locale::En, Locale::Vi] {
                let title = tab.title(locale);
                assert!(
                    !title.contains("Recovered") && !title.contains("Khôi phục"),
                    "a recovered draft's tab shows no recovery label: {title}"
                );
            }
        }
        for tab in &mut third.tabs {
            tab.document = Document::default();
        }
        third.command("quit");
        assert!(third.exit && third.kept.is_empty() && third.modal.is_none());
        third.recovery.finish().unwrap();
        let fourth = crate::recovery::Recovery::start_at(Some(store));
        let mut fourth = fourth;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            if let Some(crate::recovery::Outcome::Loaded(found, _)) = fourth.poll() {
                assert!(found.is_empty(), "a normal quit discards the drafts");
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            thread::sleep(std::time::Duration::from_millis(2));
        }
        fourth.finish().unwrap();
    }

    #[test]
    fn quit_asks_when_hot_exit_is_off_or_cannot_keep_the_tabs() {
        let mut a = App::new(Vec::new(), false, Config::default());
        a.handle(Event::Paste("x".into()));
        // No session file is written: nothing could name the drafts.
        a.command("quit");
        assert!(matches!(a.modal, Some(Modal::Confirm { .. })) && !a.exit);
        a.modal = None;
        a.session_enabled = true;
        // Recovery is not running: the drafts would have nowhere to go.
        a.command("quit");
        assert!(matches!(a.modal, Some(Modal::Confirm { .. })) && !a.exit);
        a.modal = None;
        let dir = tempfile::tempdir().unwrap();
        a.recovery = crate::recovery::Recovery::start_at(Some(dir.path().join("r")));
        a.config.hot_exit = false;
        a.command("quit");
        assert!(matches!(a.modal, Some(Modal::Confirm { .. })) && !a.exit);
        a.modal = None;
        a.config.hot_exit = true;
        a.command("quit");
        assert!(a.exit && a.modal.is_none() && a.kept.len() == 1);
        a.recovery.finish().unwrap();
    }

    #[test]
    fn other_encodings_open_reopen_and_save_through_the_encoding_dialog() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ansi.csv");
        // "Vi" + 0xD2 (Windows-1258: combining hook above) + "t;caf" + 0xE9.
        std::fs::write(&path, b"Vi\xd2t;caf\xe9\r\n").unwrap();
        let mut a = App::new(vec![path.clone()], false, Config::default());
        drain_jobs(&mut a);
        assert_eq!(a.document().encoding, TextEncoding::Windows1252);
        assert_eq!(a.document().text(), "ViÒt;café\r\n");
        assert!(a.message.contains("Windows-1252"), "{}", a.message);
        // Reopen with Windows-1258: the dialog opens on the current one.
        a.command("encoding");
        let Some(Modal::Encoding(form)) = a.modal else {
            panic!("encoding dialog");
        };
        assert!(form.reopen, "a saved file preselects Reopen");
        assert_eq!(ENCODING_CHOICES[form.selected].0, TextEncoding::Windows1252);
        a.handle(key(KeyCode::Down));
        a.handle(key(KeyCode::Enter));
        drain_jobs(&mut a);
        assert_eq!(a.document().encoding, TextEncoding::Windows1258);
        assert_eq!(a.document().text(), "Vi\u{309}t;café\r\n");
        // Typing Vietnamese that 1258 holds saves back as 1258 bytes.
        a.handle(keym(KeyCode::End, KeyModifiers::CONTROL));
        a.handle(Event::Paste("Đ".into()));
        a.command("save");
        drain_jobs(&mut a);
        assert!(!a.document().is_dirty(), "{}", a.message);
        assert_eq!(std::fs::read(&path).unwrap(), b"Vi\xd2t;caf\xe9\r\n\xd0");
        // A character 1258 cannot hold refuses the save and offers UTF-8.
        a.handle(Event::Paste("👩‍💻".into()));
        a.command("save");
        drain_jobs(&mut a);
        assert!(matches!(
            a.modal,
            Some(Modal::Confirm {
                action: Action::SaveUtf8,
                ..
            })
        ));
        assert_eq!(std::fs::read(&path).unwrap(), b"Vi\xd2t;caf\xe9\r\n\xd0");
        a.handle(key(KeyCode::Char('y')));
        drain_jobs(&mut a);
        assert_eq!(a.document().encoding, TextEncoding::Utf8);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "Vi\u{309}t;café\r\nĐ👩‍💻"
        );
        // Save with UTF-16 LE from the dialog (Tab switches to Save).
        a.command("encoding");
        if let Some(Modal::Encoding(form)) = &mut a.modal {
            form.selected = 2;
        }
        a.handle(key(KeyCode::Tab));
        a.handle(key(KeyCode::Enter));
        drain_jobs(&mut a);
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.starts_with(b"\xff\xfeV\0i\0"), "{bytes:?}");
        assert_eq!(a.document().encoding, TextEncoding::Utf16Le);
        assert!(!a.document().is_dirty());
        // Reloading keeps the encoding; the status bar names it.
        a.command("reload");
        drain_jobs(&mut a);
        assert_eq!(a.document().encoding, TextEncoding::Utf16Le);
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 30)).unwrap();
        terminal.draw(|f| crate::render::draw(f, &mut a)).unwrap();
        let screen = format!("{:?}", terminal.backend().buffer());
        assert!(screen.contains("UTF-16 LE"));
    }

    #[test]
    fn contents_on_a_narrow_review_explain_instead_of_toggling_unseen() {
        let mut a = App::new(Vec::new(), false, Config::default());
        a.document_mut().path = Some("guide.md".into());
        a.handle(Event::Paste("# A\n\n## B\n".into()));
        a.command("review-tab");
        drain_jobs(&mut a);
        let draw = |a: &mut App, width| {
            let mut terminal =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, 24)).unwrap();
            terminal.draw(|f| crate::render::draw(f, a)).unwrap();
        };
        draw(&mut a, 80);
        let before = a.tabs[a.active].review.outline_visible;
        a.command("outline");
        assert_eq!(a.tabs[a.active].review.outline_visible, before);
        assert!(a.message.starts_with("Contents need"), "{}", a.message);
        draw(&mut a, 120);
        a.command("outline");
        assert_eq!(a.tabs[a.active].review.outline_visible, !before);
    }

    #[test]
    fn saved_keybindings_and_theme_files_apply_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = App::new(Vec::new(), false, Config::default());
        a.preferences.path = Some(dir.path().join("preferences.toml"));
        a.command("edit-keybindings");
        let keys = dir.path().join("keybindings.toml");
        let template = std::fs::read_to_string(&keys).unwrap();
        assert!(template.contains("# \"go-to-section\""), "{template}");
        std::fs::write(
            &keys,
            "\"go-to-section\" = \"Alt+O\"\n\"save\" = \"Ctrl+R\"\n",
        )
        .unwrap();
        a.settings_file_saved(&keys);
        assert!(
            a.message.contains("Keybindings applied (2"),
            "{}",
            a.message
        );
        // A save reports the path the open resolved (`\\?\C:\…` on Windows).
        a.message.clear();
        a.settings_file_saved(&keys.canonicalize().unwrap());
        assert!(
            a.message.contains("Keybindings applied (2"),
            "{}",
            a.message
        );
        let alt_o = KeyEvent::new(KeyCode::Char('o'), KeyModifiers::ALT);
        let ctrl_r = KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL);
        assert_eq!(
            crate::commands::lookup(alt_o, true, false),
            Some("go-to-section")
        );
        // Ctrl+R now saves: your key wins over the default.
        assert_eq!(crate::commands::lookup(ctrl_r, true, false), Some("save"));
        assert_eq!(crate::commands::short_key("go-to-section"), "Alt+O");
        // A broken file is reported and changes nothing.
        std::fs::write(&keys, "\"save\" = ").unwrap();
        a.settings_file_saved(&keys);
        assert!(a.message.contains("Not valid TOML"), "{}", a.message);
        assert_eq!(
            crate::commands::lookup(alt_o, true, false),
            Some("go-to-section")
        );
        // The theme file switches to Custom with its colours.
        a.command("edit-theme");
        let theme = dir.path().join("theme.toml");
        let text = std::fs::read_to_string(&theme).unwrap();
        let edited: String = text
            .lines()
            .map(|line| {
                if line.starts_with("accent") {
                    "accent = \"#123456\"\n".to_string()
                } else {
                    format!("{line}\n")
                }
            })
            .collect();
        std::fs::write(&theme, edited).unwrap();
        a.settings_file_saved(&theme);
        assert_eq!(a.config.theme, crate::theme::ThemeName::Custom);
        assert_eq!(
            crate::theme::Theme::of(crate::theme::ThemeName::Custom, false).accent,
            ratatui::style::Color::Rgb(0x12, 0x34, 0x56)
        );
        assert!(a.message.contains("Custom theme applied"), "{}", a.message);
    }

    #[test]
    fn go_to_section_filters_and_selects_the_name() {
        let mut a = App::new(Vec::new(), false, Config::default());
        a.document_mut().path = Some("shop.md".into());
        a.handle(Event::Paste(
            "# Shop\n## Load\ntext\n\n## Get user\nmore\n".into(),
        ));
        a.handle(keym(KeyCode::Home, KeyModifiers::CONTROL));
        a.handle(keym(KeyCode::Char('r'), KeyModifiers::CONTROL));
        let Some(Modal::Symbols(picker)) = &a.modal else {
            panic!("symbols dialog");
        };
        assert_eq!(picker.symbols.len(), 3);
        a.handle(Event::Paste("gu".into()));
        a.handle(key(KeyCode::Enter));
        assert!(a.modal.is_none());
        let selection = a.document().selection().range();
        assert_eq!(a.document().buffer().slice(selection).unwrap(), "Get user");
        // Next / previous symbol from the caret line.
        a.command("prev-section");
        assert_eq!(a.document().cursor_line(), 1);
        a.command("next-section");
        assert_eq!(a.document().cursor_line(), 4);
        a.command("next-section");
        assert!(a.message.contains("No section below"), "{}", a.message);
        // A plain-text file has none.
        let mut b = App::new(Vec::new(), false, Config::default());
        b.command("go-to-section");
        assert!(b.modal.is_none());
        assert!(b.message.contains("No headings"), "{}", b.message);
    }

    #[test]
    fn format_document_pretty_prints_json_and_undoes_in_one_step() {
        let mut a = App::new(Vec::new(), false, Config::default());
        a.document_mut().path = Some("data.json".into());
        a.handle(Event::Paste("{\"a\":[1,2],\"b\":{}}\n".into()));
        a.command("format-document");
        assert_eq!(
            a.document().text(),
            "{\n    \"a\": [\n        1,\n        2\n    ],\n    \"b\": {}\n}\n"
        );
        assert!(a.message.contains("Formatted"), "{}", a.message);
        a.command("format-document");
        assert!(a.message.contains("Already formatted"), "{}", a.message);
        a.command("minify-json");
        assert_eq!(a.document().text(), "{\"a\":[1,2],\"b\":{}}\n");
        a.command("undo");
        a.command("undo");
        assert_eq!(a.document().text(), "{\"a\":[1,2],\"b\":{}}\n");
        // A syntax error names the place and changes nothing.
        a.handle(keym(KeyCode::End, KeyModifiers::CONTROL));
        a.handle(Event::Paste("{\"x\" 1}".into()));
        a.command("format-document");
        assert_eq!(
            a.message,
            "Cannot format: text after the end of the value at line 2, column 1"
        );
        a.command("select-all");
        a.handle(Event::Paste("[\n  {\"x\" 1}]".into()));
        a.command("format-document");
        assert_eq!(
            a.message,
            "Cannot format: missing colon at line 2, column 8"
        );
        assert_eq!(a.document().text(), "[\n  {\"x\" 1}]");
        // SQL: a clause per line.
        let mut b = App::new(Vec::new(), false, Config::default());
        b.document_mut().path = Some("q.sql".into());
        b.handle(Event::Paste(
            "select a, b from t where a = 1 and b = 2;".into(),
        ));
        b.command("format-document");
        assert_eq!(
            b.document().text(),
            "select a, b\nfrom t\nwhere a = 1 and b = 2;"
        );
        b.command("format-document");
        assert!(b.message.contains("Already formatted"), "{}", b.message);
        let mut c = App::new(Vec::new(), false, Config::default());
        c.handle(Event::Paste("{}".into()));
        c.command("format-document");
        assert!(c.message.contains("JSON and SQL"), "{}", c.message);
    }

    #[test]
    fn brackets_close_themselves_and_prose_apostrophes_stay_single() {
        let mut a = App::new(Vec::new(), false, Config::default());
        for ch in "f(x".chars() {
            a.handle(key(KeyCode::Char(ch)));
        }
        assert_eq!(a.document().text(), "f(x)");
        // The typed closer steps over the one already there.
        a.handle(key(KeyCode::Char(')')));
        assert_eq!(a.document().text(), "f(x)");
        // Backspace in an empty pair takes both halves.
        a.handle(key(KeyCode::Char('[')));
        assert_eq!(a.document().text(), "f(x)[]");
        a.handle(key(KeyCode::Backspace));
        assert_eq!(a.document().text(), "f(x)");
        // Plain text: an apostrophe is only an apostrophe.
        for ch in " don't".chars() {
            a.handle(key(KeyCode::Char(ch)));
        }
        assert_eq!(a.document().text(), "f(x) don't");
        // Turned off in Settings, typing is literal again.
        let mut b = App::new(
            Vec::new(),
            false,
            Config {
                auto_pair: false,
                ..Config::default()
            },
        );
        b.handle(key(KeyCode::Char('(')));
        assert_eq!(b.document().text(), "(");
    }

    #[test]
    fn block_selection_and_several_carets_type_paste_copy_and_undo_together() {
        let mut a = App::new(Vec::new(), false, Config::default());
        a.handle(Event::Paste("let a = 1;\nlet bb = 2;\nlet c = 3;\n".into()));
        a.handle(keym(KeyCode::Home, KeyModifiers::CONTROL));
        // Alt+Shift+Down twice: a caret on each of the three lines.
        let alt_shift = KeyModifiers::ALT | KeyModifiers::SHIFT;
        a.handle(keym(KeyCode::Down, alt_shift));
        a.handle(keym(KeyCode::Down, alt_shift));
        assert_eq!(a.document().carets().len(), 3);
        assert!(a.message.contains("3 carets"), "{}", a.message);
        for ch in "pub ".chars() {
            a.handle(key(KeyCode::Char(ch)));
        }
        assert_eq!(
            a.document().text(),
            "pub let a = 1;\npub let bb = 2;\npub let c = 3;\n"
        );
        // End moves every caret; Backspace deletes at each.
        a.handle(key(KeyCode::End));
        a.handle(key(KeyCode::Backspace));
        assert_eq!(
            a.document().text(),
            "pub let a = 1\npub let bb = 2\npub let c = 3\n"
        );
        // A paste of three lines puts one at each caret.
        a.handle(Event::Paste("; // one\n; // two\n; // three\n".into()));
        assert_eq!(
            a.document().text(),
            "pub let a = 1; // one\npub let bb = 2; // two\npub let c = 3; // three\n"
        );
        // Undo: the paste, then Backspace, then the typed word, each once.
        a.command("undo");
        a.command("undo");
        a.command("undo");
        assert_eq!(a.document().text(), "let a = 1;\nlet bb = 2;\nlet c = 3;\n");
        assert!(!a.document().has_carets());
        // Alt+Shift+N: every occurrence of the word; copy joins them.
        a.handle(keym(KeyCode::Home, KeyModifiers::CONTROL));
        a.handle(keym(KeyCode::Char('n'), alt_shift));
        assert_eq!(a.document().carets().len(), 3);
        a.command("copy");
        assert!(
            matches!(a.clipboard.paste(), crate::clipboard::Paste::Ready(t) if t == "let\nlet\nlet")
        );
        a.handle(Event::Paste("const".into()));
        assert_eq!(
            a.document().text(),
            "const a = 1;\nconst bb = 2;\nconst c = 3;\n"
        );
        // A block two cells wide over the names "a ", "bb", "c ".
        a.handle(key(KeyCode::Esc));
        assert!(!a.document().has_carets());
        a.handle(keym(KeyCode::Home, KeyModifiers::CONTROL));
        for _ in 0..6 {
            a.handle(key(KeyCode::Right));
        }
        a.handle(keym(KeyCode::Right, alt_shift));
        a.handle(keym(KeyCode::Right, alt_shift));
        a.handle(keym(KeyCode::Down, alt_shift));
        a.handle(keym(KeyCode::Down, alt_shift));
        a.command("copy");
        assert!(
            matches!(a.clipboard.paste(), crate::clipboard::Paste::Ready(t) if t == "a \nbb\nc ")
        );
        a.handle(key(KeyCode::Char('x')));
        assert_eq!(
            a.document().text(),
            "const x= 1;\nconst x = 2;\nconst x= 3;\n"
        );
        // Any plain click or single-caret edit goes back to one caret.
        a.handle(key(KeyCode::Esc));
        assert!(!a.document().has_carets());
        // Rendering: the other carets show as reverse-video cells.
        a.handle(keym(
            KeyCode::Down,
            KeyModifiers::CONTROL | KeyModifiers::ALT,
        ));
        assert_eq!(a.document().carets().len(), 2);
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 20)).unwrap();
        terminal.draw(|f| crate::render::draw(f, &mut a)).unwrap();
        let reversed = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .filter(|c| c.modifier.contains(ratatui::style::Modifier::REVERSED))
            .count();
        assert!(reversed >= 1, "the second caret is drawn");
    }

    #[test]
    fn session_positions_beyond_a_changed_file_fall_back_safely() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("short.txt");
        std::fs::write(&path, "one\ntwo\n").unwrap();
        let session = dir.path().join("session.toml");
        std::fs::write(
            &session,
            format!(
                "version = 1\nactive = 0\n[[files]]\npath = {:?}\nline = 1\ncolumn = 99\n",
                path.to_str().unwrap()
            ),
        )
        .unwrap();
        let (files, restore, _) = crate::session::Restore::load(&session);
        let mut a = App::new(files, false, Config::default());
        a.session = Some(restore);
        drain_jobs(&mut a);
        assert_eq!(a.document().position(), (1, 0), "line kept, column clamped");
        std::fs::write(
            &session,
            format!(
                "version = 1\n[[files]]\npath = {:?}\nline = 500\ncolumn = 0\n",
                path.to_str().unwrap()
            ),
        )
        .unwrap();
        let (files, restore, _) = crate::session::Restore::load(&session);
        let mut a = App::new(files, false, Config::default());
        a.session = Some(restore);
        drain_jobs(&mut a);
        assert_eq!(a.document().cursor(), 0, "missing line stays at the start");
    }

    #[test]
    fn open_prompt_with_a_folder_path_opens_the_file_picker_there() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("file.txt");
        std::fs::write(&path, "file").unwrap();
        let mut a = App::new(vec![path], false, Config::default());
        drain_jobs(&mut a);
        a.submit(
            InputKind::Open,
            directory.path().to_string_lossy().into_owned(),
        );
        assert!(matches!(a.modal, Some(Modal::FilePicker(_))));
        assert_eq!(a.tabs.len(), 1);
        assert_eq!(a.document().text(), "file");
    }

    #[test]
    fn opened_and_saved_files_are_recent_and_reopen_from_f2() {
        let directory = tempfile::tempdir().unwrap();
        let a_path = directory.path().join("a.txt");
        let b_path = directory.path().join("Việt b.md");
        std::fs::write(&a_path, "a").unwrap();
        std::fs::write(&b_path, "b").unwrap();
        let mut a = App::new(
            vec![a_path.clone(), b_path.clone()],
            false,
            Config::default(),
        );
        drain_jobs(&mut a);
        let key_of = |p: &std::path::Path| crate::paths::display(&p.canonicalize().unwrap());
        assert_eq!(a.recent.files(), [key_of(&b_path), key_of(&a_path)]);
        // Save As records the new name first.
        let c_path = directory.path().join("c.txt");
        a.active = 0;
        a.submit(InputKind::SaveAs, c_path.to_string_lossy().into_owned());
        drain_jobs(&mut a);
        assert_eq!(a.recent.files()[0], key_of(&c_path));
        // F2 open-recent lists them; Delete forgets the selected one.
        std::fs::remove_file(&a_path).unwrap();
        a.command("open-recent");
        while matches!(&a.modal, Some(Modal::FilePicker(p)) if p.busy()) {
            a.poll_jobs();
            thread::sleep(std::time::Duration::from_millis(2));
        }
        let Some(Modal::FilePicker(picker)) = &a.modal else {
            panic!("recent list expected")
        };
        assert!(picker.recent_mode);
        let missing: Vec<bool> = picker.entries.iter().map(|e| e.missing).collect();
        assert_eq!(missing, [false, false, true], "a.txt was deleted");
        a.handle(key(KeyCode::End));
        a.handle(key(KeyCode::Delete));
        assert_eq!(a.recent.files().len(), 2);
        assert!(
            !a.recent
                .files()
                .contains(&key_of(&b_path).with_file_name("a.txt"))
        );
        // Enter on the second entry (b) switches to its open tab.
        a.handle(key(KeyCode::Home));
        a.handle(key(KeyCode::Down));
        a.handle(key(KeyCode::Enter));
        drain_jobs(&mut a);
        assert!(a.modal.is_none());
        assert_eq!(a.document().text(), "b");
        assert!(a.unavailable("open-recent").is_none());
    }

    #[test]
    fn mouse_hit_regions_activate_tabs_and_workspace_actions() {
        let mut a = app();
        a.command("new");
        a.hits.tabs.push((Rect::new(40, 3, 20, 1), 0));
        a.handle(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 42,
            row: 3,
            modifiers: KeyModifiers::NONE,
        }));
        assert_eq!(a.active, 0);
        a.hits.actions.push((Rect::new(1, 1, 16, 1), "save-as"));
        a.handle(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 3,
            row: 1,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(matches!(
                    &a.modal,
                    Some(Modal::FilePicker(p)) if p.save == Some(SaveMode::SaveAs)
        ));
    }

    #[test]
    fn mouse_cursor_placement_uses_cells_and_keeps_graphemes_whole() {
        let mut a = app();
        a.handle(Event::Paste("e\u{301}\t界👩‍💻\r\nnext".into()));
        // Clicks map through the rows the last frame drew.
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 28)).unwrap();
        terminal
            .draw(|frame| crate::workspace_render::draw(frame, &mut a))
            .unwrap();
        let (x, y) = (a.hits.editor_text.x, a.hits.editor_text.y);
        let click = |column, row| {
            Event::Mouse(MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: KeyModifiers::NONE,
            })
        };
        a.handle(click(x, y));
        assert_eq!(a.document().cursor(), 0);
        a.handle(click(x + 4, y));
        assert_eq!(a.document().cursor(), 3);
        a.handle(click(x + 6, y));
        assert_eq!(a.document().cursor(), 4);
        assert!(a.document().is_grapheme_boundary(a.document().cursor()));
        a.handle(click(x, y + 1));
        assert_eq!(a.document().position(), (1, 0));
    }

    #[test]
    fn worker_open_save_find_replace_and_conflict_keep_tabs_separate() {
        let dir = tempfile::tempdir().unwrap();
        let path_a = dir.path().join("a.txt");
        let path_b = dir.path().join("b.txt");
        std::fs::write(&path_a, "Việt\r\n").unwrap();
        std::fs::write(&path_b, "👩‍💻\n").unwrap();
        let mut a = App::new(
            vec![path_a.clone(), path_b.clone()],
            false,
            Config::default(),
        );
        drain_jobs(&mut a);
        assert_eq!(a.tabs.len(), 2);
        a.handle(Event::Paste("changed ".into()));
        a.command("save");
        a.handle(Event::Paste("typed during save ".into()));
        drain_jobs(&mut a);
        assert_eq!(std::fs::read_to_string(&path_b).unwrap(), "changed 👩‍💻\n");
        a.command("prev");
        assert_eq!(a.document().text(), "Việt\r\n");
        a.search = "Việt".into();
        a.find_next();
        drain_jobs(&mut a);
        assert_eq!(a.document().selected_text(), "Việt");
        a.start_compute("Replacing", |d| {
            d.replace_all("Việt", "Vietnam").map(|_| "Replaced".into())
        });
        drain_jobs(&mut a);
        assert_eq!(a.document().text(), "Vietnam\r\n");
        std::fs::write(&path_a, "external").unwrap();
        a.command("save");
        drain_jobs(&mut a);
        assert!(a.document().is_dirty());
        assert!(a.message.contains("changed outside"));
        assert_eq!(std::fs::read_to_string(path_a).unwrap(), "external");
        assert_eq!(a.tabs[1].document.text(), "changed typed during save 👩‍💻\n");
        assert!(a.tabs[1].document.is_dirty());
    }

    #[test]
    fn quit_and_close_during_a_save_wait_for_it_and_never_skip_checks() {
        let dir = tempfile::tempdir().unwrap();
        let (one, two) = (dir.path().join("one.txt"), dir.path().join("two.txt"));
        std::fs::write(&one, "một\n").unwrap();
        std::fs::write(&two, "hai\n").unwrap();
        let mut a = App::new(vec![one.clone(), two.clone()], false, Config::default());
        drain_jobs(&mut a);
        assert_eq!(a.tabs.len(), 2);
        // Close waits for the save of the active tab, then closes it.
        a.handle(Event::Paste("x".into()));
        a.command("save");
        a.command("close");
        assert_eq!(
            a.message,
            "Closes the tab when the save completes; Esc cancels"
        );
        assert_eq!(a.tabs.len(), 2);
        drain_jobs(&mut a);
        assert_eq!(a.tabs.len(), 1);
        assert_eq!(std::fs::read_to_string(&two).unwrap(), "xhai\n");
        // Esc withdraws a queued Quit; the save itself still completes.
        a.handle(Event::Paste("y".into()));
        a.command("save");
        a.command("quit");
        assert_eq!(a.message, "Quits when the save completes; Esc cancels");
        a.handle(key(KeyCode::Esc));
        assert_eq!(a.message, "Cancelled");
        drain_jobs(&mut a);
        assert!(!a.exit);
        assert_eq!(std::fs::read_to_string(&one).unwrap(), "ymột\n");
        // Typing after Quit makes the tab dirty again: Quit asks first.
        a.handle(Event::Paste("z".into()));
        a.command("save");
        a.command("quit");
        a.handle(Event::Paste("!".into()));
        drain_jobs(&mut a);
        assert!(!a.exit);
        assert!(matches!(
            a.modal,
            Some(Modal::Confirm {
                action: Action::Quit,
                ..
            })
        ));
        a.modal = None;
        // A failed save keeps everything open and says why.
        std::fs::write(&one, "external").unwrap();
        a.command("save");
        a.command("quit");
        drain_jobs(&mut a);
        assert!(!a.exit);
        assert!(a.message.contains("changed outside"), "{}", a.message);
        assert!(a.message.ends_with("not saved, so quit was cancelled"));
        assert_eq!(std::fs::read_to_string(&one).unwrap(), "external");
        // Once nothing is unsaved, a Quit queued behind a save exits.
        a.start_save(dir.path().join("three.txt"));
        a.command("quit");
        drain_jobs(&mut a);
        assert!(a.exit);
    }

    #[test]
    fn idle_does_not_request_redraw_and_large_open_needs_yes() {
        let mut a = app();
        a.redraw = false;
        for _ in 0..100 {
            a.poll_jobs();
        }
        assert!(!a.redraw);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("large");
        std::fs::write(&path, "larger than warning").unwrap();
        a.start_open(path, None, 1);
        assert!(a.message.contains("typing is queued"));
        drain_jobs(&mut a);
        assert!(matches!(
            a.modal,
            Some(Modal::Confirm {
                action: Action::OpenLarge { .. },
                ..
            })
        ));
        assert!(
            a.message.is_empty(),
            "the question replaces the Opening line"
        );
        a.handle(key(KeyCode::Char('n')));
        assert_eq!(a.document().text(), "");
    }

    #[test]
    fn unsaved_changes_dialog_saves_then_closes_or_quits() {
        let dir = tempfile::tempdir().unwrap();
        let one = dir.path().join("một.txt");
        let two = dir.path().join("two.txt");
        std::fs::write(&one, "1\r\n").unwrap();
        std::fs::write(&two, "2\n").unwrap();
        let mut a = App::new(vec![one.clone(), two.clone()], false, Config::default());
        drain_jobs(&mut a);
        // Close a file tab: Save is focused, Enter saves and then closes.
        a.handle(Event::Paste("é".into()));
        a.command("close");
        let Some(Modal::Confirm {
            selected, choices, ..
        }) = &a.modal
        else {
            panic!("confirm expected")
        };
        assert_eq!(choices, &[Choice::Save, Choice::Accept, Choice::Cancel]);
        assert_eq!(*selected, 0);
        a.handle(key(KeyCode::Enter));
        drain_jobs(&mut a);
        assert_eq!(std::fs::read_to_string(&two).unwrap(), "é2\n");
        assert_eq!(a.tabs.len(), 1, "closed once saved");
        // An untitled tab: S opens Save As; the tab closes after that save.
        a.command("new");
        a.handle(Event::Paste("mới".into()));
        a.command("close");
        a.handle(key(KeyCode::Char('s')));
        assert!(matches!(
            &a.modal,
            Some(Modal::FilePicker(p)) if matches!(p.save, Some(SaveMode::ThenClose(_)))
        ));
        drain_jobs(&mut a);
        // A whole path typed as the name works too.
        let three = dir.path().join("three.txt");
        if let Some(Modal::FilePicker(p)) = &mut a.modal {
            p.query.clear();
        }
        a.handle(Event::Paste(three.to_string_lossy().into_owned()));
        a.handle(key(KeyCode::Enter));
        drain_jobs(&mut a);
        drain_jobs(&mut a);
        assert_eq!(std::fs::read_to_string(&three).unwrap(), "mới");
        assert_eq!(a.tabs.len(), 1);
        // Cancelling that Save As keeps the tab, and a later Save As does
        // not close it.
        a.command("new");
        a.handle(Event::Paste("x".into()));
        a.command("close");
        a.handle(key(KeyCode::Char('s')));
        a.handle(key(KeyCode::Esc));
        let four = dir.path().join("four.txt");
        a.submit(InputKind::SaveAs, four.to_string_lossy().into_owned());
        drain_jobs(&mut a);
        assert_eq!(a.tabs.len(), 2);
        // D discards without saving.
        a.handle(Event::Paste("y".into()));
        a.command("close");
        a.handle(key(KeyCode::Char('d')));
        assert_eq!(a.tabs.len(), 1);
        assert_eq!(std::fs::read_to_string(&four).unwrap(), "x");
        // Quit: Save all writes every unsaved file tab, then quits.
        a.handle(Event::Paste("A".into()));
        a.submit(InputKind::Open, three.to_string_lossy().into_owned());
        drain_jobs(&mut a);
        a.handle(Event::Paste("B".into()));
        a.command("quit");
        a.handle(key(KeyCode::Enter));
        drain_jobs(&mut a);
        assert!(a.exit);
        assert_eq!(std::fs::read_to_string(&one).unwrap(), "A1\r\n");
        assert_eq!(std::fs::read_to_string(&three).unwrap(), "Bmới");
    }

    #[test]
    fn quit_with_an_untitled_tab_offers_no_save_all_and_focuses_cancel() {
        let mut a = app();
        a.handle(Event::Paste("draft".into()));
        a.command("quit");
        let Some(Modal::Confirm {
            selected, choices, ..
        }) = &a.modal
        else {
            panic!("confirm expected")
        };
        assert_eq!(choices, &[Choice::Accept, Choice::Cancel]);
        assert_eq!(*selected, 1);
        a.handle(key(KeyCode::Char('s')));
        assert!(a.modal.is_some(), "S does nothing without Save");
        a.handle(key(KeyCode::Tab));
        a.handle(key(KeyCode::Tab));
        a.handle(key(KeyCode::Enter));
        assert!(
            !a.exit && a.modal.is_none(),
            "Cancel again after a full cycle"
        );
        a.command("quit");
        a.handle(key(KeyCode::Left));
        a.handle(key(KeyCode::Enter));
        assert!(a.exit);
    }

    #[test]
    fn dirty_close_and_quit_require_explicit_yes() {
        let mut a = app();
        a.handle(key(KeyCode::Char('ế')));
        a.command("close");
        assert!(matches!(a.modal, Some(Modal::Confirm { .. })));
        a.handle(key(KeyCode::Enter));
        assert_eq!(a.document().text(), "ế");
        a.handle(key(KeyCode::Esc));
        assert!(a.document().is_dirty());
        a.command("quit");
        a.handle(key(KeyCode::Char('n')));
        assert!(!a.exit);
        a.command("quit");
        a.handle(key(KeyCode::Char('y')));
        assert!(a.exit);
    }

    #[test]
    fn tabs_clipboard_paste_history_and_fallback() {
        let mut a = app();
        a.handle(Event::Paste("e\u{301} 👩‍💻\r\n".into()));
        a.command("select-all");
        a.command("copy");
        a.command("new");
        a.command("paste");
        assert_eq!(a.document().text(), "e\u{301} 👩‍💻\r\n");
        a.command("undo");
        assert_eq!(a.document().text(), "");
        // F7 on the last tab stays there unless wrap-around is on.
        a.handle(key(KeyCode::F(7)));
        assert_eq!(a.active, 1);
        assert_eq!(a.message, "Last tab · F9 Settings can wrap to the first");
        a.config.tab_wrap = true;
        a.handle(key(KeyCode::F(7)));
        assert_eq!(a.document().text(), "e\u{301} 👩‍💻\r\n");
        a.handle(key(KeyCode::F(6)));
        assert_eq!(a.active, 1, "F6 on the first tab wraps to the last");
        a.config.tab_wrap = false;
        a.command("tab-1");
        assert_eq!(a.active, 0);
        a.command("tab-last");
        assert_eq!(a.active, 1);
        a.command("tab-5");
        assert_eq!(a.message, "Only 2 tabs are open");
        a.command("tab-1");
        a.handle(key(KeyCode::F(2)));
        a.handle(Event::Paste("new".into()));
        a.handle(key(KeyCode::Enter));
        assert_eq!(a.tabs.len(), 3);
        assert_eq!(a.document().text(), "");
    }

    #[test]
    fn windows_release_events_do_not_duplicate_text() {
        let mut a = app();
        let mut k = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE);
        a.handle(Event::Key(k));
        k.kind = KeyEventKind::Release;
        a.handle(Event::Key(k));
        assert_eq!(a.document().text(), "x");
    }

    #[test]
    fn readonly_applies_to_new_tabs_and_paste() {
        let mut a = App::new(vec![], true, Config::default());
        a.command("new");
        a.handle(Event::Paste("cannot insert".into()));
        assert_eq!(a.document().text(), "");
        assert!(a.document().readonly);
    }

    #[test]
    fn structured_review_cycles_data_views_and_navigates_outline_without_editing_source() {
        use ratatui::{Terminal, backend::TestBackend};
        let mut a = app();
        let original = "id,name,city\n1,An,Hanoi\n2,Binh,Saigon\n";
        a.tabs[0].document.path = Some("people.csv".into());
        a.tabs[0].document.insert(original).unwrap();
        a.command("review-tab");
        let mut terminal = Terminal::new(TestBackend::new(110, 28)).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            terminal
                .draw(|f| crate::workspace_render::draw(f, &mut a))
                .unwrap();
            a.poll_jobs();
            if a.tabs[a.active].review.ready()
                && !a.tabs[a.active].review.busy()
                && a.hits.outline.width > 0
            {
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(
            a.hits.outline.width > 0,
            "CSV review tab shows Columns outline"
        );
        assert_eq!(a.tabs[a.active].review.outline().len(), 3);
        // Tab into Columns outline, move to column 2 ("city"), Enter jumps horizontally.
        a.handle(key(KeyCode::Tab));
        a.handle(key(KeyCode::Down));
        a.handle(key(KeyCode::Down));
        a.handle(key(KeyCode::Enter));
        assert_eq!(a.tabs[a.active].review.cursor.col, 2);
        // Press 'v' to switch CSV Table -> Record Cards.
        a.handle(key(KeyCode::Char('v')));
        assert_eq!(
            a.tabs[a.active].review.data_view,
            crate::review::DataView::Tree
        );
        // Source remains untouched.
        assert_eq!(a.tabs[0].document.text(), original);
    }

    fn settle_grid(a: &mut App, terminal: &mut ratatui::Terminal<ratatui::backend::TestBackend>) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            terminal
                .draw(|f| crate::workspace_render::draw(f, a))
                .unwrap();
            a.poll_jobs();
            let review = &a.tabs[a.active].review;
            if review.ready() && !review.busy() && !review.ordering() {
                terminal
                    .draw(|f| crate::workspace_render::draw(f, a))
                    .unwrap();
                return;
            }
            assert!(std::time::Instant::now() < deadline, "grid did not settle");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    #[test]
    fn a_short_review_pane_shows_grid_rows_instead_of_its_hints() {
        use ratatui::{Terminal, backend::TestBackend};
        for (width, height) in [(40, 12), (30, 9)] {
            let mut a = app();
            a.tabs[0].document.path = Some("people.csv".into());
            a.tabs[0]
                .document
                .insert("name,city\nAn,Hà Nội\nBình,Huế\n")
                .unwrap();
            a.command("review-tab");
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            settle_grid(&mut a, &mut terminal);
            let screen = format!("{:?}", terminal.backend().buffer());
            assert!(screen.contains("An"), "{width}x{height}: {screen}");
            if height >= 12 {
                assert!(screen.contains("Hà Nội"), "{width}x{height}: {screen}");
            }
        }
    }

    #[test]
    fn data_grid_filters_copies_toggles_header_and_never_edits_the_source() {
        use ratatui::{Terminal, backend::TestBackend};
        fn clip(a: &mut App) -> String {
            match a.clipboard.paste() {
                crate::clipboard::Paste::Ready(text) => text,
                crate::clipboard::Paste::Pending => panic!("system clipboard in tests"),
            }
        }
        let mut a = app();
        let original = "1,An,Hà Nội\n2,Bình,Huế\n3,Chi,Hà Nội\n";
        a.tabs[0].document.path = Some("people.csv".into());
        a.tabs[0].document.insert(original).unwrap();
        a.command("review-tab");
        let mut terminal = Terminal::new(TestBackend::new(110, 28)).unwrap();
        settle_grid(&mut a, &mut terminal);
        {
            let grid = a.tabs[a.active].review.grid().unwrap();
            assert_eq!(grid.header_row, Some(false), "numbers: no header");
            assert_eq!(grid.rows(), 3);
        }
        // h: the first row becomes the header.
        a.handle(key(KeyCode::Char('h')));
        settle_grid(&mut a, &mut terminal);
        assert_eq!(a.tabs[a.active].review.grid().unwrap().headers[1], "An");
        a.handle(key(KeyCode::Char('h')));
        settle_grid(&mut a, &mut terminal);
        assert_eq!(a.tabs[a.active].review.grid().unwrap().rows(), 3);
        // / opens the filter prompt; Enter applies it; the grid follows.
        a.handle(key(KeyCode::Char('/')));
        assert!(matches!(
            a.modal,
            Some(Modal::Input {
                kind: InputKind::ReviewFilter,
                ..
            })
        ));
        a.handle(Event::Paste("C=hà nội".into()));
        a.handle(key(KeyCode::Enter));
        assert!(a.modal.is_none());
        settle_grid(&mut a, &mut terminal);
        assert_eq!(a.tabs[a.active].review.view_rows(), 2);
        a.handle(key(KeyCode::Down));
        a.handle(key(KeyCode::Right));
        assert_eq!(a.tabs[a.active].review.view_row(1), 2);
        a.handle(key(KeyCode::Char('c')));
        assert_eq!(clip(&mut a), "Chi");
        a.handle(key(KeyCode::Char('C')));
        assert_eq!(clip(&mut a), "3\tChi\tHà Nội");
        // The filter prompt reopens with the current filter; Esc clears it.
        a.handle(key(KeyCode::Char('/')));
        assert!(matches!(&a.modal, Some(Modal::Input { value, .. }) if value == "C=hà nội"));
        a.handle(key(KeyCode::Esc));
        a.handle(key(KeyCode::Esc));
        assert!(a.tabs[a.active].review.query.filter.is_empty());
        settle_grid(&mut a, &mut terminal);
        assert_eq!(a.tabs[a.active].review.view_rows(), 3);
        // Enter toggles the record panel; letters never reach the source.
        a.handle(key(KeyCode::Enter));
        assert!(a.tabs[a.active].review.detail);
        a.handle(key(KeyCode::Char('x')));
        assert_eq!(a.tabs[0].document.text(), original);
        // A mouse click selects a cell.
        settle_grid(&mut a, &mut terminal);
        let hit = a.hits.grid.clone().unwrap();
        let (x, _, col) = hit.columns[1];
        a.handle(Event::Mouse(crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column: x + 1,
            row: hit.rows.y + 2,
            modifiers: KeyModifiers::NONE,
        }));
        let cursor = a.tabs[a.active].review.cursor;
        assert_eq!((cursor.row, cursor.col), (2, col));
    }

    #[test]
    fn data_grid_rows_go_to_a_prompt_as_shown() {
        use ratatui::{Terminal, backend::TestBackend};
        let dir = tempfile::tempdir().unwrap();
        let mut a = app();
        a.preferences.path = Some(dir.path().join("preferences.toml"));
        a.tabs[0].document.path = Some(dir.path().join("ask.prompt.md"));
        a.tabs[0].document.insert("Phân tích:\n").unwrap();
        a.command("new");
        let csv = a.active;
        a.tabs[csv].document.path = Some("diem.csv".into());
        a.tabs[csv]
            .document
            .insert("ten,diem\nAn,8\nBình,9\nChi,7\n")
            .unwrap();
        a.command("review-tab");
        let mut terminal = Terminal::new(TestBackend::new(110, 28)).unwrap();
        settle_grid(&mut a, &mut terminal);
        a.handle(key(KeyCode::Char('/')));
        a.handle(Event::Paste("diem>7".into()));
        a.handle(key(KeyCode::Enter));
        settle_grid(&mut a, &mut terminal);
        assert_eq!(a.tabs[a.active].review.view_rows(), 2);
        a.handle(key(KeyCode::Char('p')));
        let Some(Modal::SendRows(send)) = &a.modal else {
            panic!("send rows dialog");
        };
        assert_eq!((send.rows, send.cols), (2, 2));
        assert!(matches!(
            send.targets[0].0,
            crate::app::prompt_ui::SendTarget::Tab(_)
        ));
        a.handle(key(KeyCode::Char('j')));
        a.handle(key(KeyCode::Enter));
        assert!(a.modal.is_none());
        assert_eq!(a.active, 0, "the prompt tab is shown");
        let text = a.document().text();
        assert!(
            text.contains("2 rows, 2 columns, filter “diem>7”"),
            "{text}"
        );
        assert!(
            text.contains("```json\n[\n  {\n    \"ten\": \"An\",\n    \"diem\": 8\n  },"),
            "{text}"
        );
        assert!(!text.contains("Chi"), "{text}");
        // Copy only, as CSV.
        a.active = a.tabs.len() - 1;
        settle_grid(&mut a, &mut terminal);
        a.handle(key(KeyCode::Char('p')));
        a.handle(key(KeyCode::Char('c')));
        a.handle(key(KeyCode::Up));
        a.handle(key(KeyCode::Enter));
        assert_eq!(a.clipboard.internal_text(), "ten,diem\nAn,8\nBình,9\n");
        assert!(a.message.contains("Copied 2 rows (CSV)"), "{}", a.message);
    }

    #[test]
    fn review_as_table_reads_reports_and_data_views_offer_grids() {
        use ratatui::{Terminal, backend::TestBackend};
        let mut terminal = Terminal::new(TestBackend::new(110, 28)).unwrap();
        let mut a = app();
        a.tabs[0].document.path = Some("report.txt".into());
        a.tabs[0]
            .document
            .insert("NAME        CITY\nAn Nguyen   Ha Noi\nBinh        Hue\n")
            .unwrap();
        a.command("review-table");
        assert!(a.tabs[a.active].review_source.is_some());
        settle_grid(&mut a, &mut terminal);
        let grid = a.tabs[a.active].review.grid().unwrap();
        assert_eq!(grid.headers, ["NAME", "CITY"]);
        assert_eq!(grid.cell(0, 1), "Ha Noi");
        a.command("review-table");
        settle_grid(&mut a, &mut terminal);
        assert!(a.tabs[a.active].review.grid().is_none());
        for (name, text, header) in [
            ("a.json", r#"[{"id":1,"tags":["x"]}]"#, "id"),
            (
                "a.xml",
                "<r><i id=\"1\"><n>A</n></i><i id=\"2\"/></r>",
                "@id",
            ),
            ("a.yaml", "- name: An\n  age: 3\n", "name"),
            ("a.toml", "[[item]]\nname = \"An\"\n", "name"),
        ] {
            let mut a = app();
            a.tabs[0].document.path = Some(name.into());
            a.tabs[0].document.insert(text).unwrap();
            a.command("review-tab");
            settle_grid(&mut a, &mut terminal);
            for _ in 0..3 {
                if a.tabs[a.active].review.grid().is_some() {
                    break;
                }
                a.handle(key(KeyCode::Char('v')));
                settle_grid(&mut a, &mut terminal);
            }
            let grid = a.tabs[a.active].review.grid().expect(name);
            assert_eq!(grid.headers[0], header, "{name}");
            assert_eq!(a.tabs[0].document.text(), text);
        }
    }

    #[test]
    fn large_file_question_views_it_read_only_without_loading() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.log");
        let text: String = (0..3000).map(|n| format!("dòng {n}\n")).collect();
        std::fs::write(&path, &text).unwrap();
        let mut a = app();
        a.start_open(path.clone(), None, 1);
        drain_jobs(&mut a);
        let Some(Modal::Confirm {
            choices, selected, ..
        }) = &a.modal
        else {
            panic!("large file question");
        };
        assert_eq!(choices[*selected], Choice::View, "Enter views it");
        a.handle(key(KeyCode::Char('v')));
        assert!(a.modal.is_none());
        assert_eq!(a.tabs.len(), 1, "the welcome tab is replaced");
        assert_eq!(a.document().text(), "", "nothing is loaded");
        for _ in 0..500 {
            a.poll_jobs();
            if !a.large_busy() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!a.large_busy(), "indexing ends and is shown once");
        a.page_height = 10;
        a.handle(Event::Key(KeyEvent::new(
            KeyCode::End,
            KeyModifiers::CONTROL,
        )));
        let view = a.tabs[0].large.as_deref().unwrap();
        assert_eq!((view.line, view.lines()), (3000, 3001));
        a.handle(key(KeyCode::Char('x')));
        assert!(a.message.contains("Read-only view"));
        a.submit(InputKind::GoToLine, "1501".into());
        a.handle(Event::Key(KeyEvent::new(
            KeyCode::Down,
            KeyModifiers::SHIFT,
        )));
        a.handle(Event::Key(KeyEvent::new(
            KeyCode::Char('c'),
            KeyModifiers::CONTROL,
        )));
        assert_eq!(a.clipboard.internal_text(), "dòng 1500\ndòng 1501");
        // After line 1502 nothing matches, so the search wraps to the top.
        a.submit(InputKind::LargeFind, "dòng 42".into());
        for _ in 0..500 {
            a.poll_jobs();
            if a.message.starts_with("Found") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(a.message, "Found on line 43");
        // The view is not a session file, a compare side or a prompt source.
        a.command("quit");
        assert!(a.exit, "nothing unsaved");
    }
}
