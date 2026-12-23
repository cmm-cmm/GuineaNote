//! F9 Settings: every option in sections (Appearance, Editor, Files &
//! session, Local AI, MCP, About), committed together on Apply.
//!
//! Focus moves over one list of rows; the section shown is the focused
//! row's. Options marked "next start" are saved now and take effect when
//! Guinea Note opens again (mouse capture, recovery, session, clipboard,
//! tab width), because changing them under open tabs is not safe.
use crate::clipboard::Mode;
use crate::config::AiConfig;
use crate::i18n::Locale;
use crate::theme::ThemeName;

/// Paths and facts shown in the MCP and About sections.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettingsInfo {
    pub version: &'static str,
    pub preferences: Option<String>,
    pub config_file: Option<String>,
    pub prompt_library: Option<String>,
    pub prompts: usize,
    pub mcp_program: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SettingsForm {
    pub theme: ThemeName,
    pub wrap: bool,
    pub history: bool,
    pub tab_wrap: bool,
    pub hot_exit: bool,
    pub auto_pair: bool,
    pub language: Locale,
    pub syntax: bool,
    pub mouse: bool,
    pub tab_width: usize,
    pub recovery: bool,
    pub session: bool,
    pub large_file: u64,
    pub clipboard: Mode,
    pub ai: AiConfig,
    pub update_check: bool,
    /// The contexts on offer: id and name in this language.
    pub contexts: Vec<(String, String)>,
    /// Servers found by the last probe (F9 opens with one running).
    pub servers: Vec<guinea_llm::Found>,
    /// A probe is running.
    pub probing: bool,
    /// The last probe or test result, shown under the AI rows.
    pub ai_note: Option<(String, bool)>,
    /// The server address being typed (A), if any.
    pub editing: Option<String>,
    /// Keys the `--config` file sets.
    pub explicit: Vec<String>,
    pub info: Box<SettingsInfo>,
    /// Focused row, `0..SettingsForm::ROWS`.
    pub focus: u8,
}

pub const MB: u64 = 1024 * 1024;
pub const LARGE_FILE_CHOICES: [u64; 4] = [5 * MB, 10 * MB, 50 * MB, 100 * MB];
pub const TAB_WIDTH_CHOICES: [usize; 3] = [2, 4, 8];
/// Model chips shown at most (each needs a fixed mouse action id).
pub const MAX_MODELS: usize = 12;
pub const MAX_SERVERS: usize = 6;

impl SettingsForm {
    pub const ROWS: u8 = 22;
    pub const THEME: u8 = 0;
    pub const LANGUAGE: u8 = 1;
    pub const SYNTAX: u8 = 2;
    pub const MOUSE: u8 = 3;
    pub const WRAP: u8 = 4;
    pub const HISTORY: u8 = 5;
    pub const AUTO_PAIR: u8 = 6;
    pub const TAB_WIDTH: u8 = 7;
    pub const TAB_WRAP: u8 = 8;
    pub const HOT_EXIT: u8 = 9;
    pub const RECOVERY: u8 = 10;
    pub const SESSION: u8 = 11;
    pub const LARGE_FILE: u8 = 12;
    pub const CLIPBOARD: u8 = 13;
    pub const AI_ENABLED: u8 = 14;
    pub const AI_SERVER: u8 = 15;
    pub const AI_MODEL: u8 = 16;
    pub const AI_CONTEXT: u8 = 17;
    pub const AI_THINKING: u8 = 18;
    pub const MCP: u8 = 19;
    pub const ABOUT: u8 = 20;
    pub const UPDATE_CHECK: u8 = 21;

    /// Sections: first row and end (exclusive).
    pub const SECTIONS: [(u8, u8); 6] = [(0, 4), (4, 9), (9, 14), (14, 19), (19, 20), (20, 22)];

    pub fn section_names(locale: Locale) -> [&'static str; 6] {
        let t = |en, vi| if locale == Locale::Vi { vi } else { en };
        [
            t("Appearance", "Giao diện"),
            t("Editor", "Soạn thảo"),
            t("Files & session", "File & phiên"),
            t("Local AI", "AI local"),
            t("MCP apps", "Kết nối MCP"),
            t("About", "Thông tin"),
        ]
    }

    pub fn of(app: &crate::app::App) -> Self {
        let config = &app.config;
        let next = app.next_launch;
        let library = app.prompt_library();
        let info = SettingsInfo {
            version: env!("CARGO_PKG_VERSION"),
            preferences: app.preferences.path.as_deref().map(crate::paths::text),
            config_file: config.source.as_deref().map(crate::paths::text),
            prompts: library
                .as_deref()
                .map_or(0, crate::mcp_setup::count_prompts),
            prompt_library: library.as_deref().map(crate::paths::text),
            mcp_program: crate::mcp_setup::program(),
        };
        Self {
            theme: config.theme,
            wrap: config.wrap,
            history: config.change_history,
            tab_wrap: config.tab_wrap,
            hot_exit: config.hot_exit,
            auto_pair: config.auto_pair,
            language: config.language,
            syntax: config.syntax,
            mouse: next.mouse,
            tab_width: next.tab_width,
            recovery: next.recovery,
            session: next.session,
            large_file: config.large_file_warning_bytes,
            clipboard: next.clipboard,
            ai: config.ai.clone(),
            update_check: config.update_check,
            contexts: app
                .contexts()
                .iter()
                .map(|c| (c.id.clone(), c.name(config.language).to_string()))
                .collect(),
            servers: Vec::new(),
            probing: false,
            ai_note: None,
            editing: None,
            explicit: config.explicit.clone(),
            info: Box::new(info),
            focus: 0,
        }
    }

    /// The section (0..6) of a row.
    pub fn section_of(row: u8) -> usize {
        Self::SECTIONS
            .iter()
            .position(|(start, end)| (*start..*end).contains(&row))
            .unwrap_or(0)
    }

    pub fn section(&self) -> usize {
        Self::section_of(self.focus)
    }

    /// Moves to the first row of section `index`.
    pub fn go_section(&mut self, index: usize) {
        self.focus = Self::SECTIONS[index.min(Self::SECTIONS.len() - 1)].0;
    }

    pub fn next_section(&mut self, forward: bool) {
        let n = Self::SECTIONS.len();
        let section = self.section();
        self.go_section(if forward {
            (section + 1) % n
        } else {
            (section + n - 1) % n
        });
    }

    /// Options that wait for the next start.
    pub fn next_start(row: u8) -> bool {
        matches!(
            row,
            Self::MOUSE | Self::TAB_WIDTH | Self::RECOVERY | Self::SESSION | Self::CLIPBOARD
        )
    }

    /// The config-file key behind a row, if any.
    pub fn key_of(row: u8) -> Option<&'static str> {
        Some(match row {
            Self::THEME => "theme",
            Self::LANGUAGE => "language",
            Self::SYNTAX => "syntax",
            Self::MOUSE => "mouse",
            Self::WRAP => "wrap",
            Self::HISTORY => "change_history",
            Self::AUTO_PAIR => "auto_pair",
            Self::TAB_WIDTH => "tab_width",
            Self::TAB_WRAP => "tab_wrap",
            Self::HOT_EXIT => "hot_exit",
            Self::RECOVERY => "recovery",
            Self::SESSION => "session",
            Self::LARGE_FILE => "large_file_warning_bytes",
            Self::CLIPBOARD => "clipboard",
            Self::AI_ENABLED
            | Self::AI_SERVER
            | Self::AI_MODEL
            | Self::AI_CONTEXT
            | Self::AI_THINKING => "ai",
            Self::UPDATE_CHECK => "update_check",
            _ => return None,
        })
    }

    /// The config file sets this row's key, so it wins at the next start.
    pub fn locked(&self, row: u8) -> bool {
        Self::key_of(row).is_some_and(|key| self.explicit.iter().any(|k| k == key))
    }

    /// The built-in defaults (language and the local AI server stay).
    pub fn reset(&mut self) {
        self.theme = ThemeName::Navy;
        self.wrap = false;
        self.history = true;
        self.tab_wrap = false;
        self.hot_exit = true;
        self.auto_pair = true;
        self.syntax = true;
        self.mouse = true;
        self.tab_width = 4;
        self.recovery = true;
        self.session = true;
        self.large_file = 10 * MB;
        self.clipboard = Mode::Auto;
        self.update_check = true;
    }

    /// Server choices: those found, then the configured address when the
    /// probe did not find it.
    pub fn server_choices(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = self
            .servers
            .iter()
            .take(MAX_SERVERS)
            .map(|found| (found.name.to_string(), found.endpoint.to_string()))
            .collect();
        let current = guinea_llm::Endpoint::parse(&self.ai.endpoint)
            .map(|e| e.to_string())
            .unwrap_or_else(|_| self.ai.endpoint.clone());
        if !out.iter().any(|(_, e)| *e == current) {
            out.push((String::new(), current));
        }
        out
    }

    pub fn current_server(&self) -> usize {
        let choices = self.server_choices();
        let current = guinea_llm::Endpoint::parse(&self.ai.endpoint)
            .map(|e| e.to_string())
            .unwrap_or_else(|_| self.ai.endpoint.clone());
        choices.iter().position(|(_, e)| *e == current).unwrap_or(0)
    }

    /// Models offered by the chosen server (from the last probe).
    pub fn models(&self) -> Vec<String> {
        let current = guinea_llm::Endpoint::parse(&self.ai.endpoint).ok();
        let mut models: Vec<String> = self
            .servers
            .iter()
            .find(|f| Some(&f.endpoint) == current.as_ref())
            .map(|f| f.models.clone())
            .unwrap_or_default();
        models.truncate(MAX_MODELS);
        if !self.ai.model.is_empty() && !models.contains(&self.ai.model) {
            models.push(self.ai.model.clone());
        }
        models
    }

    pub fn choose_server(&mut self, index: usize) {
        let choices = self.server_choices();
        let Some((_, endpoint)) = choices.get(index) else {
            return;
        };
        if *endpoint != self.ai.endpoint {
            self.ai.endpoint = endpoint.clone();
            // Keep the model if the new server offers it, else its first.
            let models = self.models_of(endpoint);
            if !models.contains(&self.ai.model) {
                self.ai.model = models.first().cloned().unwrap_or_default();
            }
        }
        self.focus = Self::AI_SERVER;
    }

    fn models_of(&self, endpoint: &str) -> Vec<String> {
        self.servers
            .iter()
            .find(|f| f.endpoint.to_string() == endpoint)
            .map(|f| f.models.clone())
            .unwrap_or_default()
    }

    pub fn choose_model(&mut self, index: usize) {
        if let Some(model) = self.models().get(index) {
            self.ai.model = model.clone();
        }
        self.focus = Self::AI_MODEL;
    }

    /// Takes a finished probe: keeps the chosen server when found. When it
    /// is not found, a server on this computer replaces it only if the
    /// chosen one was on this computer too: an address typed for another
    /// computer on the network is kept (that computer may just be off).
    pub fn take_probe(&mut self, found: Vec<guinea_llm::Found>, vi: bool) {
        self.probing = false;
        self.servers = found;
        let current = guinea_llm::Endpoint::parse(&self.ai.endpoint).ok();
        let known = self
            .servers
            .iter()
            .any(|f| Some(&f.endpoint) == current.as_ref());
        let elsewhere = current.as_ref().filter(|e| !e.is_this_computer());
        let names: Vec<String> = self
            .servers
            .iter()
            .map(|f| {
                let place = match &f.endpoint.host {
                    _ if f.endpoint.is_this_computer() => String::new(),
                    guinea_llm::Host::Ip(ip) => format!(" @ {ip}"),
                    guinea_llm::Host::Name(name) => format!(" @ {name}"),
                };
                format!("{}{place} ({} model)", f.name, f.models.len())
            })
            .collect();
        let note = match (elsewhere, known) {
            (Some(endpoint), false) => (
                if vi {
                    let mut text = format!(
                        "Không thấy server AI ở {endpoint}. Kiểm tra máy đó đã bật server và mở cho mạng nội bộ, rồi bấm R"
                    );
                    if !names.is_empty() {
                        text.push_str(&format!(" · Trên máy này: {}", names.join(", ")));
                    }
                    text
                } else {
                    let mut text = format!(
                        "No AI server at {endpoint}. Check that it runs and is shared on the network, then press R"
                    );
                    if !names.is_empty() {
                        text.push_str(&format!(" · On this computer: {}", names.join(", ")));
                    }
                    text
                },
                false,
            ),
            _ if self.servers.is_empty() => (
                if vi {
                    "Không thấy LM Studio (1234), Ollama (11434) hay llama.cpp (8080) trên máy này. Mở server rồi bấm R, hoặc bấm A nhập địa chỉ máy khác trong mạng nội bộ".to_string()
                } else {
                    "No LM Studio (1234), Ollama (11434) or llama.cpp (8080) on this computer. Start one and press R, or press A for another computer on your network".to_string()
                },
                false,
            ),
            _ => (
                if vi {
                    format!("Tìm thấy: {}", names.join(", "))
                } else {
                    format!("Found: {}", names.join(", "))
                },
                true,
            ),
        };
        self.ai_note = Some(note);
        if !known
            && elsewhere.is_none()
            && let Some(first) = self.servers.first()
        {
            self.ai.endpoint = first.endpoint.to_string();
            if !first.models.contains(&self.ai.model) {
                self.ai.model = first.models.first().cloned().unwrap_or_default();
            }
        } else if known && self.ai.model.is_empty() {
            self.ai.model = self.models().first().cloned().unwrap_or_default();
        }
    }

    /// Moves the focused option one step; `forward` is Right / Space.
    pub fn change(&mut self, forward: bool) {
        fn step<T: PartialEq + Copy>(all: &[T], current: T, forward: bool) -> T {
            let at = all.iter().position(|v| *v == current).unwrap_or(0);
            let n = all.len();
            all[if forward {
                (at + 1) % n
            } else {
                (at + n - 1) % n
            }]
        }
        match self.focus {
            Self::THEME => {
                self.theme = if forward {
                    self.theme.next()
                } else {
                    self.theme.previous()
                }
            }
            Self::LANGUAGE => self.language = self.language.toggle(),
            Self::SYNTAX => self.syntax = !self.syntax,
            Self::MOUSE => self.mouse = !self.mouse,
            Self::WRAP => self.wrap = !self.wrap,
            Self::HISTORY => self.history = !self.history,
            Self::AUTO_PAIR => self.auto_pair = !self.auto_pair,
            Self::TAB_WIDTH => {
                let mut all = TAB_WIDTH_CHOICES.to_vec();
                if !all.contains(&self.tab_width) {
                    all.push(self.tab_width);
                    all.sort_unstable();
                }
                self.tab_width = step(&all, self.tab_width, forward);
            }
            Self::TAB_WRAP => self.tab_wrap = !self.tab_wrap,
            Self::HOT_EXIT => self.hot_exit = !self.hot_exit,
            Self::RECOVERY => self.recovery = !self.recovery,
            Self::SESSION => self.session = !self.session,
            Self::LARGE_FILE => {
                let mut all = LARGE_FILE_CHOICES.to_vec();
                if !all.contains(&self.large_file) {
                    all.push(self.large_file);
                    all.sort_unstable();
                }
                self.large_file = step(&all, self.large_file, forward);
            }
            Self::CLIPBOARD => self.clipboard = step(&Mode::ALL, self.clipboard, forward),
            Self::AI_ENABLED => self.ai.enabled = !self.ai.enabled,
            Self::AI_SERVER => {
                let n = self.server_choices().len();
                if n > 0 {
                    let at = self.current_server();
                    self.choose_server(if forward {
                        (at + 1) % n
                    } else {
                        (at + n - 1) % n
                    });
                }
            }
            Self::AI_MODEL => {
                let models = self.models();
                if !models.is_empty() {
                    let at = models.iter().position(|m| *m == self.ai.model);
                    let next = match (at, forward) {
                        (None, _) => 0,
                        (Some(at), true) => (at + 1) % models.len(),
                        (Some(at), false) => (at + models.len() - 1) % models.len(),
                    };
                    self.choose_model(next);
                }
            }
            Self::AI_CONTEXT => {
                let n = self.contexts.len();
                if n > 0 {
                    let at = self.current_context();
                    self.ai.context = self.contexts[if forward {
                        (at + 1) % n
                    } else {
                        (at + n - 1) % n
                    }]
                    .0
                    .clone();
                }
            }
            Self::AI_THINKING => self.ai.show_thinking = !self.ai.show_thinking,
            Self::UPDATE_CHECK => self.update_check = !self.update_check,
            _ => {}
        }
    }

    /// The default context's place in `contexts` (an unknown id: Default).
    pub fn current_context(&self) -> usize {
        self.contexts
            .iter()
            .position(|(id, _)| *id == self.ai.context)
            .unwrap_or(0)
    }
}

/// Mouse action ids (they must be `'static`).
pub const ROW_ACTIONS: [&str; 22] = [
    "settings-row-0",
    "settings-row-1",
    "settings-row-2",
    "settings-row-3",
    "settings-row-4",
    "settings-row-5",
    "settings-row-6",
    "settings-row-7",
    "settings-row-8",
    "settings-row-9",
    "settings-row-10",
    "settings-row-11",
    "settings-row-12",
    "settings-row-13",
    "settings-row-14",
    "settings-row-15",
    "settings-row-16",
    "settings-row-17",
    "settings-row-18",
    "settings-row-19",
    "settings-row-20",
    "settings-row-21",
];
pub const SECTION_ACTIONS: [&str; 6] = [
    "settings-section-0",
    "settings-section-1",
    "settings-section-2",
    "settings-section-3",
    "settings-section-4",
    "settings-section-5",
];
const SERVER_ACTIONS: [&str; MAX_SERVERS + 1] = [
    "settings-server-0",
    "settings-server-1",
    "settings-server-2",
    "settings-server-3",
    "settings-server-4",
    "settings-server-5",
    "settings-server-6",
];
pub const CONTEXT_ACTIONS: [&str; crate::ai_context::MAX_CONTEXTS] = [
    "settings-context-0",
    "settings-context-1",
    "settings-context-2",
    "settings-context-3",
    "settings-context-4",
    "settings-context-5",
    "settings-context-6",
    "settings-context-7",
    "settings-context-8",
    "settings-context-9",
    "settings-context-10",
    "settings-context-11",
    "settings-context-12",
    "settings-context-13",
    "settings-context-14",
    "settings-context-15",
];
const MODEL_ACTIONS: [&str; MAX_MODELS + 1] = [
    "settings-model-0",
    "settings-model-1",
    "settings-model-2",
    "settings-model-3",
    "settings-model-4",
    "settings-model-5",
    "settings-model-6",
    "settings-model-7",
    "settings-model-8",
    "settings-model-9",
    "settings-model-10",
    "settings-model-11",
    "settings-model-12",
];

/// A row's label and help line.
pub struct RowText {
    pub label: &'static str,
    pub help: &'static str,
}

impl SettingsForm {
    pub fn row_text(row: u8, locale: Locale) -> RowText {
        let t = |en: &'static str, vi: &'static str| if locale == Locale::Vi { vi } else { en };
        let (label, help) = match row {
            Self::THEME => (
                t("Color theme", "Chủ đề màu"),
                t(
                    "Colors for the whole editor, previewed now · F2 edit-theme sets Custom.",
                    "Màu cho cả chương trình, đang xem trước · F2 edit-theme để chỉnh Tùy chỉnh.",
                ),
            ),
            Self::LANGUAGE => (
                t("Display language", "Ngôn ngữ hiển thị"),
                t(
                    "Menus, dialogs and messages.",
                    "Menu, hộp thoại và thông báo.",
                ),
            ),
            Self::SYNTAX => (
                t("Syntax colors", "Tô màu cú pháp"),
                t(
                    "Colors keywords, strings and comments by file type.",
                    "Tô màu từ khóa, chuỗi và chú thích theo loại file.",
                ),
            ),
            Self::MOUSE => (
                t("Mouse", "Chuột"),
                t(
                    "Click, drag and scroll in the editor; off leaves the mouse to the terminal (text selection).",
                    "Nhấp, kéo, cuộn trong trình soạn thảo; tắt để terminal tự chọn chữ bằng chuột.",
                ),
            ),
            Self::WRAP => (
                t("Word wrap", "Tự xuống dòng"),
                t(
                    "Long lines continue on the next row instead of scrolling sideways.",
                    "Dòng dài tiếp tục ở hàng dưới thay vì cuộn ngang.",
                ),
            ),
            Self::HISTORY => (
                t("Change margin", "Lề thay đổi"),
                t(
                    "Marks saved and unsaved changed lines in the margin.",
                    "Đánh dấu ở lề các dòng đã sửa, đã lưu và chưa lưu.",
                ),
            ),
            Self::AUTO_PAIR => (
                t("Auto-close brackets", "Tự đóng ngoặc"),
                t(
                    "Adds ) ] } and code quotes as you type; Backspace removes an empty pair.",
                    "Tự thêm ) ] } và dấu nháy trong code; Backspace xóa cặp rỗng.",
                ),
            ),
            Self::TAB_WIDTH => (
                t("Tab width", "Độ rộng tab"),
                t(
                    "Columns a tab character takes on screen.",
                    "Số cột một ký tự tab chiếm trên màn hình.",
                ),
            ),
            Self::TAB_WRAP => (
                t("Wrap tab switching", "Chuyển thẻ vòng tròn"),
                t(
                    "Next tab on the last tab goes to the first, and back (F6 / F7).",
                    "Thẻ kế tiếp ở thẻ cuối quay về thẻ đầu, và ngược lại (F6 / F7).",
                ),
            ),
            Self::HOT_EXIT => (
                t("Keep unsaved tabs", "Giữ thẻ chưa lưu"),
                t(
                    "Quit without asking; unsaved tabs reopen next time as they were.",
                    "Thoát không hỏi lưu; lần mở sau các thẻ chưa lưu vẫn còn nguyên.",
                ),
            ),
            Self::RECOVERY => (
                t("Draft recovery", "Khôi phục bản nháp"),
                t(
                    "Private periodic copies of unsaved text, reopened after a crash.",
                    "Bản sao riêng định kỳ của chữ chưa lưu, mở lại sau khi chương trình lỗi.",
                ),
            ),
            Self::SESSION => (
                t("Remember session", "Nhớ phiên làm việc"),
                t(
                    "Reopen last time's files and carets, and keep the recent files list.",
                    "Mở lại file và vị trí con trỏ lần trước, giữ danh sách file gần đây.",
                ),
            ),
            Self::LARGE_FILE => (
                t("Large file warning", "Cảnh báo file lớn"),
                t(
                    "Files above this size ask first and can open read-only.",
                    "File lớn hơn mức này sẽ hỏi trước và có thể mở chỉ đọc.",
                ),
            ),
            Self::CLIPBOARD => (
                t("Clipboard", "Bộ nhớ tạm"),
                t(
                    "Auto: the system clipboard here, the terminal (OSC 52) over SSH.",
                    "Tự động: bộ nhớ tạm hệ thống trên máy, qua terminal (OSC 52) khi dùng SSH.",
                ),
            ),
            Self::AI_ENABLED => (
                t("Local AI", "AI local"),
                t(
                    "Alt+Shift+R sends a prompt or the selection to an AI server on this computer or your local network.",
                    "Alt+Shift+R gửi prompt hoặc vùng chọn tới server AI trên máy này hoặc trong mạng nội bộ.",
                ),
            ),
            Self::AI_SERVER => (
                t("Server", "Server"),
                t(
                    "Found on 127.0.0.1 · A types another, e.g. http://192.168.1.20:11434 · R search again.",
                    "Tìm thấy trên 127.0.0.1 · A nhập địa chỉ khác, ví dụ http://192.168.1.20:11434 · R dò lại.",
                ),
            ),
            Self::AI_MODEL => (
                t("Model", "Model"),
                t(
                    "Models the server offers · T sends a short test.",
                    "Các model server đang có · T gửi thử một câu ngắn.",
                ),
            ),
            Self::AI_CONTEXT => (
                t("Default context", "Ngữ cảnh mặc định"),
                t(
                    "For prompt tabs; a prompt's context: line wins · E edits contexts · F2 ai-run-with picks one per send.",
                    "Cho tab prompt; dòng context: trong prompt được ưu tiên · E sửa ngữ cảnh · F2 ai-run-with chọn cho từng lần gửi.",
                ),
            ),
            Self::AI_THINKING => (
                t("Model thinking", "Phần suy nghĩ"),
                t(
                    "Never written into the answer tab · Keep: F2 ai-thinking opens it in its own tab.",
                    "Không bao giờ ghi vào tab câu trả lời · Giữ: F2 ai-thinking mở nó trong tab riêng.",
                ),
            ),
            Self::MCP => (
                t("Connect AI apps", "Kết nối ứng dụng AI"),
                t(
                    "Claude, Codex, opencode, Antigravity … read your prompts through guinea --mcp · M or → shows how.",
                    "Claude, Codex, opencode, Antigravity … đọc prompt qua guinea --mcp · M hoặc → xem cách kết nối.",
                ),
            ),
            Self::UPDATE_CHECK => (
                t("Look for new versions", "Tự tìm bản mới"),
                t(
                    "Once a day, asks only which version is out; nothing about you or your files is sent.",
                    "Mỗi ngày một lần, chỉ hỏi bản mới nhất là bản nào; không gửi gì về bạn hay file của bạn.",
                ),
            ),
            _ => (
                t("Version", "Phiên bản"),
                t(
                    "U or → checks for a new version now and updates to it.",
                    "U hoặc → kiểm tra bản mới ngay và cập nhật.",
                ),
            ),
        };
        RowText { label, help }
    }

    /// A row's choices: `(text, mouse action, chosen)`. Rows without
    /// choices (MCP, About) give none.
    pub fn choices(&self, row: u8, locale: Locale) -> Vec<(String, &'static str, bool)> {
        let vi = locale == Locale::Vi;
        let on_off = |on: bool, on_id: &'static str, off_id: &'static str| {
            vec![
                ((if vi { "Tắt" } else { "Off" }).to_string(), off_id, !on),
                ((if vi { "Bật" } else { "On" }).to_string(), on_id, on),
            ]
        };
        match row {
            Self::THEME => ThemeName::ALL
                .into_iter()
                .map(|name| {
                    let (en, vi_label) = name.label();
                    let action = match name {
                        ThemeName::Navy => "settings-theme-navy",
                        ThemeName::Graphite => "settings-theme-graphite",
                        ThemeName::Light => "settings-theme-light",
                        ThemeName::Contrast => "settings-theme-contrast",
                        ThemeName::Custom => "settings-theme-custom",
                    };
                    (
                        (if vi { vi_label } else { en }).to_string(),
                        action,
                        name == self.theme,
                    )
                })
                .collect(),
            Self::LANGUAGE => vec![
                ("English".into(), "settings-en", self.language == Locale::En),
                (
                    "Tiếng Việt".into(),
                    "settings-vi",
                    self.language == Locale::Vi,
                ),
            ],
            Self::SYNTAX => on_off(self.syntax, "settings-syntax-on", "settings-syntax-off"),
            Self::MOUSE => on_off(self.mouse, "settings-mouse-on", "settings-mouse-off"),
            Self::WRAP => on_off(self.wrap, "settings-wrap-on", "settings-wrap-off"),
            Self::HISTORY => on_off(self.history, "settings-history-on", "settings-history-off"),
            Self::AUTO_PAIR => on_off(self.auto_pair, "settings-pair-on", "settings-pair-off"),
            Self::TAB_WIDTH => {
                let mut out: Vec<_> = TAB_WIDTH_CHOICES
                    .iter()
                    .zip([
                        "settings-tabwidth-2",
                        "settings-tabwidth-4",
                        "settings-tabwidth-8",
                    ])
                    .map(|(w, id)| (w.to_string(), id, *w == self.tab_width))
                    .collect();
                if !TAB_WIDTH_CHOICES.contains(&self.tab_width) {
                    out.push((self.tab_width.to_string(), "settings-tabwidth-other", true));
                }
                out
            }
            Self::TAB_WRAP => on_off(self.tab_wrap, "settings-tabwrap-on", "settings-tabwrap-off"),
            Self::HOT_EXIT => on_off(self.hot_exit, "settings-hotexit-on", "settings-hotexit-off"),
            Self::RECOVERY => on_off(
                self.recovery,
                "settings-recovery-on",
                "settings-recovery-off",
            ),
            Self::SESSION => on_off(self.session, "settings-session-on", "settings-session-off"),
            Self::LARGE_FILE => {
                let mut out: Vec<_> = LARGE_FILE_CHOICES
                    .iter()
                    .zip([
                        "settings-large-0",
                        "settings-large-1",
                        "settings-large-2",
                        "settings-large-3",
                    ])
                    .map(|(b, id)| (format!("{} MB", b / MB), id, *b == self.large_file))
                    .collect();
                if !LARGE_FILE_CHOICES.contains(&self.large_file) {
                    let mb = self.large_file as f64 / MB as f64;
                    out.push((format!("{mb:.1} MB"), "settings-large-other", true));
                }
                out
            }
            Self::CLIPBOARD => Mode::ALL
                .into_iter()
                .zip([
                    "settings-clip-auto",
                    "settings-clip-system",
                    "settings-clip-osc52",
                    "settings-clip-internal",
                ])
                .map(|(mode, id)| {
                    let label = match (mode, vi) {
                        (Mode::Auto, true) => "Tự động",
                        (Mode::Auto, false) => "Auto",
                        (Mode::System, true) => "Hệ thống",
                        (Mode::System, false) => "System",
                        (Mode::Osc52, _) => "OSC 52",
                        (Mode::Internal, true) => "Nội bộ",
                        (Mode::Internal, false) => "Internal",
                    };
                    (label.to_string(), id, mode == self.clipboard)
                })
                .collect(),
            Self::AI_ENABLED => on_off(self.ai.enabled, "settings-ai-on", "settings-ai-off"),
            Self::AI_SERVER => {
                let current = self.current_server();
                self.server_choices()
                    .into_iter()
                    .enumerate()
                    .map(|(i, (name, endpoint))| {
                        let short = endpoint
                            .strip_prefix("http://")
                            .unwrap_or(&endpoint)
                            .trim_end_matches("/v1")
                            .to_string();
                        let text = if name.is_empty() {
                            short
                        } else {
                            format!("{name} · {short}")
                        };
                        (text, SERVER_ACTIONS[i.min(MAX_SERVERS)], i == current)
                    })
                    .collect()
            }
            Self::AI_MODEL => self
                .models()
                .into_iter()
                .enumerate()
                .map(|(i, model)| {
                    let chosen = model == self.ai.model;
                    (model, MODEL_ACTIONS[i.min(MAX_MODELS)], chosen)
                })
                .collect(),
            Self::AI_CONTEXT => {
                let current = self.current_context();
                self.contexts
                    .iter()
                    .take(CONTEXT_ACTIONS.len())
                    .enumerate()
                    .map(|(i, (_, name))| (name.clone(), CONTEXT_ACTIONS[i], i == current))
                    .collect()
            }
            Self::AI_THINKING => vec![
                (
                    (if vi { "Ẩn" } else { "Hide" }).to_string(),
                    "settings-thinking-off",
                    !self.ai.show_thinking,
                ),
                (
                    (if vi {
                        "Giữ để xem"
                    } else {
                        "Keep to view"
                    })
                    .to_string(),
                    "settings-thinking-on",
                    self.ai.show_thinking,
                ),
            ],
            Self::UPDATE_CHECK => on_off(
                self.update_check,
                "settings-updates-on",
                "settings-updates-off",
            ),
            _ => Vec::new(),
        }
    }

    /// A click on a choice chip: the row it belongs to, chosen.
    pub fn click(&mut self, action: &str) -> bool {
        for row in 0..Self::ROWS {
            let choices = self.choices(row, Locale::En);
            let Some(index) = choices.iter().position(|(_, id, _)| *id == action) else {
                continue;
            };
            self.focus = row;
            self.pick(row, index);
            return true;
        }
        false
    }

    fn pick(&mut self, row: u8, index: usize) {
        let on = index == 1;
        match row {
            Self::THEME => self.theme = ThemeName::ALL[index.min(ThemeName::ALL.len() - 1)],
            Self::LANGUAGE => self.language = if on { Locale::Vi } else { Locale::En },
            Self::SYNTAX => self.syntax = on,
            Self::MOUSE => self.mouse = on,
            Self::WRAP => self.wrap = on,
            Self::HISTORY => self.history = on,
            Self::AUTO_PAIR => self.auto_pair = on,
            Self::TAB_WIDTH => {
                if let Some(width) = TAB_WIDTH_CHOICES.get(index) {
                    self.tab_width = *width;
                }
            }
            Self::TAB_WRAP => self.tab_wrap = on,
            Self::HOT_EXIT => self.hot_exit = on,
            Self::RECOVERY => self.recovery = on,
            Self::SESSION => self.session = on,
            Self::LARGE_FILE => {
                if let Some(bytes) = LARGE_FILE_CHOICES.get(index) {
                    self.large_file = *bytes;
                }
            }
            Self::CLIPBOARD => self.clipboard = Mode::ALL[index.min(3)],
            Self::AI_ENABLED => self.ai.enabled = on,
            Self::AI_SERVER => self.choose_server(index),
            Self::AI_MODEL => self.choose_model(index),
            Self::AI_CONTEXT => {
                if let Some((id, _)) = self.contexts.get(index) {
                    self.ai.context = id.clone();
                }
            }
            Self::AI_THINKING => self.ai.show_thinking = on,
            Self::UPDATE_CHECK => self.update_check = on,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form() -> SettingsForm {
        let app = crate::app::App::new(Vec::new(), false, crate::config::Config::default());
        SettingsForm::of(&app)
    }

    #[test]
    fn sections_cover_every_row_once_and_tab_moves_between_them() {
        let mut covered = 0;
        for (start, end) in SettingsForm::SECTIONS {
            assert_eq!(start, covered);
            covered = end;
        }
        assert_eq!(covered, SettingsForm::ROWS);
        let mut f = form();
        f.next_section(true);
        assert_eq!(f.focus, SettingsForm::WRAP);
        f.next_section(false);
        f.next_section(false);
        assert_eq!(f.focus, SettingsForm::ABOUT);
    }

    #[test]
    fn a_probe_picks_a_found_server_and_model_and_cycling_follows_them() {
        let mut f = form();
        assert_eq!(f.ai.endpoint, "http://127.0.0.1:1234/v1");
        let found = vec![guinea_llm::Found {
            name: "Ollama",
            endpoint: guinea_llm::Endpoint::loopback(11434),
            models: vec!["qwen2.5:0.5b".into(), "llama3.2".into()],
        }];
        f.take_probe(found, true);
        assert_eq!(f.ai.endpoint, "http://127.0.0.1:11434/v1");
        assert_eq!(f.ai.model, "qwen2.5:0.5b");
        f.focus = SettingsForm::AI_MODEL;
        f.change(true);
        assert_eq!(f.ai.model, "llama3.2");
        assert!(f.ai_note.as_ref().unwrap().0.contains("Ollama"));
        f.take_probe(Vec::new(), true);
        assert!(!f.ai_note.as_ref().unwrap().1);
        // The configured address stays as a choice when nothing is found.
        assert_eq!(f.server_choices().len(), 1);
    }

    #[test]
    fn a_server_on_another_computer_is_kept_when_the_probe_misses_it() {
        let mut f = form();
        f.ai.endpoint = "http://192.168.1.20:11434/v1".into();
        f.ai.model = "llama3.2".into();
        let here = guinea_llm::Found {
            name: "LM Studio",
            endpoint: guinea_llm::Endpoint::loopback(1234),
            models: vec!["gemma-3".into()],
        };
        // The laptop is away from home: only a server on itself answers.
        f.take_probe(vec![here.clone()], true);
        assert_eq!(f.ai.endpoint, "http://192.168.1.20:11434/v1");
        assert_eq!(f.ai.model, "llama3.2");
        let (note, ok) = f.ai_note.clone().unwrap();
        assert!(!ok);
        assert!(
            note.contains("192.168.1.20") && note.contains("LM Studio"),
            "{note}"
        );
        assert_eq!(f.server_choices().len(), 2);
        // Back home: the LAN server answers and is shown with its address.
        let lan = guinea_llm::Found {
            name: "Ollama",
            endpoint: guinea_llm::Endpoint::parse("http://192.168.1.20:11434").unwrap(),
            models: vec!["llama3.2".into(), "qwen3:4b".into()],
        };
        f.take_probe(vec![here, lan], false);
        let (note, ok) = f.ai_note.clone().unwrap();
        assert!(
            ok && note.contains("Ollama @ 192.168.1.20 (2 model)"),
            "{note}"
        );
        assert_eq!(f.models(), vec!["llama3.2".to_string(), "qwen3:4b".into()]);
        assert_eq!(f.current_server(), 1);
    }

    #[test]
    fn steps_and_reset_cover_the_new_options() {
        let mut f = form();
        f.focus = SettingsForm::TAB_WIDTH;
        f.change(true);
        assert_eq!(f.tab_width, 8);
        f.focus = SettingsForm::LARGE_FILE;
        f.change(true);
        assert_eq!(f.large_file, 50 * MB);
        f.focus = SettingsForm::CLIPBOARD;
        f.change(true);
        assert_eq!(f.clipboard, Mode::System);
        f.reset();
        assert_eq!(
            (f.tab_width, f.large_file, f.clipboard),
            (4, 10 * MB, Mode::Auto)
        );
        assert!(SettingsForm::next_start(SettingsForm::MOUSE));
        assert!(!SettingsForm::next_start(SettingsForm::SYNTAX));
    }
}
