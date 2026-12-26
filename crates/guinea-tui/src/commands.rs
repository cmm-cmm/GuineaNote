//! Keymap v1: the single source of truth for actions, their key bindings and
//! their F2 descriptions. The dispatcher, the F2 action list, the tab-switch
//! shortcuts inside dialogs and the documentation checks all read this table.
//!
//! Terminal policy (see docs/KEYBOARD_SHORTCUTS.md): every action has a key
//! that ordinary terminals transmit (F-keys, Ctrl+letter, Alt+letter or
//! Alt/Ctrl+arrows) and is always reachable from F2. Ctrl+Shift+letter,
//! Ctrl+Tab and similar combinations are listed only as extra aliases because
//! legacy terminal encodings cannot distinguish them or terminals reserve them.
use crate::i18n::Locale;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

const NONE: KeyModifiers = KeyModifiers::NONE;
const CTRL: KeyModifiers = KeyModifiers::CONTROL;
const ALT: KeyModifiers = KeyModifiers::ALT;
const SHIFT: KeyModifiers = KeyModifiers::SHIFT;
const CTRL_SHIFT: KeyModifiers = KeyModifiers::CONTROL.union(KeyModifiers::SHIFT);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Main window without a dialog: editor, explorer or review.
    Global,
    /// Like Global, and also inside search/project dialogs and the tab
    /// manager (tab switching closes those dialogs safely).
    Tabs,
    /// Only while the source editor has focus (not explorer or full review).
    Editor,
}

pub struct Binding {
    pub code: KeyCode,
    pub modifiers: KeyModifiers,
    pub label: &'static str,
}

const fn key(code: KeyCode, modifiers: KeyModifiers, label: &'static str) -> Binding {
    Binding {
        code,
        modifiers,
        label,
    }
}

pub struct Command {
    pub id: &'static str,
    pub en: &'static str,
    pub vi: &'static str,
    /// The first binding is the primary key shown in F2 and the guide.
    pub keys: &'static [Binding],
    pub scope: Scope,
}

macro_rules! command {
    ($id:literal, $en:literal, $vi:literal, $scope:ident, [$($key:expr),* $(,)?]) => {
        Command {
            id: $id,
            en: $en,
            vi: $vi,
            keys: &[$($key),*],
            scope: Scope::$scope,
        }
    };
}

use KeyCode::{Backspace, Char, Delete, Down, F, Left, PageDown, PageUp, Right, Tab, Up};

pub const COMMANDS: &[Command] = &[
    // Files and tabs.
    command!(
        "new",
        "New blank tab",
        "Tạo thẻ trống",
        Global,
        [
            key(Char('n'), CTRL, "Ctrl+N"),
            key(Char('t'), CTRL, "Ctrl+T"),
        ]
    ),
    command!(
        "open",
        "Open a file (file picker)",
        "Mở file (bộ chọn file)",
        Global,
        [key(Char('o'), CTRL, "Ctrl+O"),]
    ),
    command!(
        "open-recent",
        "Open a recent file (Ctrl+R in Open)",
        "Mở file gần đây (Ctrl+R trong Mở)",
        Global,
        []
    ),
    command!(
        "save",
        "Save current file",
        "Lưu file hiện tại",
        Global,
        [key(Char('s'), CTRL, "Ctrl+S"),]
    ),
    command!(
        "save-as",
        "Save to a new file: browse to a folder, type the name",
        "Lưu thành file mới: duyệt tới thư mục, gõ tên file",
        Global,
        [
            key(Char('s'), ALT, "Alt+S"),
            key(Char('s'), CTRL_SHIFT, "Ctrl+Shift+S"),
        ]
    ),
    command!(
        "save-as-path",
        "Save to a new path typed in full",
        "Lưu vào đường dẫn mới gõ đầy đủ",
        Global,
        []
    ),
    command!(
        "close",
        "Close tab",
        "Đóng thẻ",
        Global,
        [key(Char('w'), CTRL, "Ctrl+W")]
    ),
    command!(
        "close-tabs",
        "Close several tabs: a menu for the others, left, right, saved, all",
        "Đóng nhiều thẻ: menu chọn thẻ khác, bên trái, bên phải, đã lưu, tất cả",
        Global,
        [key(Char('w'), ALT.union(SHIFT), "Alt+Shift+W")]
    ),
    command!(
        "close-others",
        "Close every tab but this one (asks about unsaved ones first)",
        "Đóng các thẻ khác thẻ này (hỏi trước nếu có thẻ chưa lưu)",
        Global,
        []
    ),
    command!(
        "close-left",
        "Close the tabs to the left (asks about unsaved ones first)",
        "Đóng các thẻ bên trái (hỏi trước nếu có thẻ chưa lưu)",
        Global,
        []
    ),
    command!(
        "close-right",
        "Close the tabs to the right (asks about unsaved ones first)",
        "Đóng các thẻ bên phải (hỏi trước nếu có thẻ chưa lưu)",
        Global,
        []
    ),
    command!(
        "close-saved",
        "Close the tabs with nothing unsaved",
        "Đóng các thẻ đã lưu, giữ thẻ chưa lưu",
        Global,
        []
    ),
    command!(
        "close-all",
        "Close all tabs (asks about unsaved ones first)",
        "Đóng tất cả thẻ (hỏi trước nếu có thẻ chưa lưu)",
        Global,
        []
    ),
    command!(
        "quit",
        "Quit with unsaved-change protection",
        "Thoát, bảo vệ thay đổi chưa lưu",
        Global,
        [key(Char('q'), CTRL, "Ctrl+Q"),]
    ),
    command!(
        "tabs",
        "Manage all tabs",
        "Quản lý các thẻ",
        Tabs,
        [key(F(12), NONE, "F12"), key(Char('p'), CTRL, "Ctrl+P"),]
    ),
    command!(
        "tab-1",
        "Go to tab 1",
        "Đến thẻ 1",
        Tabs,
        [key(Char('1'), ALT, "Alt+1")]
    ),
    command!(
        "tab-2",
        "Go to tab 2",
        "Đến thẻ 2",
        Tabs,
        [key(Char('2'), ALT, "Alt+2")]
    ),
    command!(
        "tab-3",
        "Go to tab 3",
        "Đến thẻ 3",
        Tabs,
        [key(Char('3'), ALT, "Alt+3")]
    ),
    command!(
        "tab-4",
        "Go to tab 4",
        "Đến thẻ 4",
        Tabs,
        [key(Char('4'), ALT, "Alt+4")]
    ),
    command!(
        "tab-5",
        "Go to tab 5",
        "Đến thẻ 5",
        Tabs,
        [key(Char('5'), ALT, "Alt+5")]
    ),
    command!(
        "tab-6",
        "Go to tab 6",
        "Đến thẻ 6",
        Tabs,
        [key(Char('6'), ALT, "Alt+6")]
    ),
    command!(
        "tab-7",
        "Go to tab 7",
        "Đến thẻ 7",
        Tabs,
        [key(Char('7'), ALT, "Alt+7")]
    ),
    command!(
        "tab-8",
        "Go to tab 8",
        "Đến thẻ 8",
        Tabs,
        [key(Char('8'), ALT, "Alt+8")]
    ),
    command!(
        "tab-last",
        "Go to the last tab",
        "Đến thẻ cuối",
        Tabs,
        [key(Char('9'), ALT, "Alt+9")]
    ),
    command!(
        "prev",
        "Previous tab",
        "Thẻ trước",
        Tabs,
        [
            key(F(6), NONE, "F6"),
            key(F(6), SHIFT, "Shift+F6"),
            key(Left, ALT, "Alt+Left"),
            key(PageUp, CTRL, "Ctrl+PageUp"),
            key(Tab, CTRL_SHIFT, "Ctrl+Shift+Tab"),
        ]
    ),
    command!(
        "next",
        "Next tab",
        "Thẻ tiếp theo",
        Tabs,
        [
            key(F(7), NONE, "F7"),
            key(Right, ALT, "Alt+Right"),
            key(PageDown, CTRL, "Ctrl+PageDown"),
            key(Tab, CTRL, "Ctrl+Tab"),
        ]
    ),
    command!(
        "reload",
        "Reload from disk with confirmation",
        "Tải lại từ đĩa sau xác nhận",
        Global,
        []
    ),
    command!(
        "encoding",
        "Encoding: reopen with or save with (UTF-16, Windows-1252, 1258…)",
        "Mã hóa: mở lại bằng hoặc lưu bằng (UTF-16, Windows-1252, 1258…)",
        Global,
        []
    ),
    // Search and navigation.
    command!(
        "find",
        "Find and replace",
        "Tìm và thay thế",
        Global,
        [key(Char('f'), CTRL, "Ctrl+F")]
    ),
    command!(
        "replace",
        "Find and replace, replacement field",
        "Tìm và thay thế, ô thay bằng",
        Global,
        [key(Char('h'), CTRL, "Ctrl+H"),]
    ),
    command!(
        "find-in-files",
        "Find in Files (folder, filters, results tab)",
        "Tìm trong nhiều file (thư mục, bộ lọc, thẻ kết quả)",
        Global,
        [
            key(F(3), CTRL, "Ctrl+F3"),
            key(Char('f'), CTRL_SHIFT, "Ctrl+Shift+F"),
        ]
    ),
    command!(
        "result-next",
        "Next Find in Files result",
        "Kết quả tìm trong nhiều file tiếp theo",
        Global,
        []
    ),
    command!(
        "result-prev",
        "Previous Find in Files result",
        "Kết quả tìm trong nhiều file trước",
        Global,
        []
    ),
    command!(
        "find-next",
        "Find next match",
        "Tìm kết quả tiếp theo",
        Global,
        [key(F(3), NONE, "F3")]
    ),
    command!(
        "goto",
        "Go to line[:column]",
        "Đến dòng[:cột]",
        Global,
        [
            key(Char('l'), CTRL, "Ctrl+L"),
            key(Char('g'), CTRL, "Ctrl+G")
        ]
    ),
    // View.
    command!(
        "help",
        "Keyboard guide",
        "Hướng dẫn phím tắt",
        Global,
        [key(F(1), NONE, "F1")]
    ),
    command!(
        "commands",
        "Action list",
        "Danh sách thao tác",
        Global,
        [key(F(2), NONE, "F2")]
    ),
    command!(
        "preview",
        "Choose source/review layout",
        "Chọn bố cục xem trước",
        Global,
        [key(F(8), NONE, "F8"),]
    ),
    command!(
        "settings",
        "Interface language",
        "Ngôn ngữ giao diện",
        Global,
        [key(F(9), NONE, "F9")]
    ),
    command!(
        "file-info",
        "File details",
        "Thông tin file",
        Global,
        [key(F(10), NONE, "F10")]
    ),
    command!(
        "focus-mode",
        "Toggle distraction-free editor",
        "Bật hoặc tắt chế độ tập trung",
        Global,
        [key(F(11), NONE, "F11"), key(F(11), SHIFT, "Shift+F11"),]
    ),
    command!(
        "outline",
        "Show or hide Markdown contents",
        "Hiện hoặc ẩn mục lục Markdown",
        Global,
        [key(Char('m'), ALT, "Alt+M"),]
    ),
    command!(
        "word-wrap",
        "Word wrap on/off: long lines continue on the next row",
        "Bật/tắt tự xuống dòng: dòng dài tiếp tục ở hàng dưới",
        Global,
        [key(Char('z'), ALT, "Alt+Z")]
    ),
    command!(
        "scroll-up",
        "Scroll the view up one row (caret stays)",
        "Cuộn khung nhìn lên một hàng (con trỏ giữ nguyên)",
        Editor,
        [key(Up, CTRL, "Ctrl+Up")]
    ),
    command!(
        "scroll-down",
        "Scroll the view down one row (caret stays)",
        "Cuộn khung nhìn xuống một hàng (con trỏ giữ nguyên)",
        Editor,
        [key(Down, CTRL, "Ctrl+Down")]
    ),
    command!(
        "scroll-left",
        "Scroll the view left half a screen",
        "Cuộn khung nhìn sang trái nửa màn hình",
        Editor,
        [key(PageUp, ALT, "Alt+PageUp")]
    ),
    command!(
        "scroll-right",
        "Scroll the view right half a screen",
        "Cuộn khung nhìn sang phải nửa màn hình",
        Editor,
        [key(PageDown, ALT, "Alt+PageDown")]
    ),
    command!(
        "review-tab",
        "Open a linked read-only review tab",
        "Mở thẻ xem trước chỉ đọc",
        Global,
        []
    ),
    command!(
        "review-table",
        "Review as table (CSV, logs, reports, raw data)",
        "Xem dạng bảng (CSV, log, báo cáo, dữ liệu thô)",
        Global,
        []
    ),
    command!(
        "source",
        "Close split/review and return to source",
        "Đóng xem song song/xem trước và về nguồn",
        Global,
        [key(F(8), SHIFT, "Shift+F8"), key(F(8), ALT, "Alt+F8")]
    ),
    command!(
        "split",
        "Source and review side by side",
        "Nguồn và xem trước song song",
        Global,
        []
    ),
    // Bookmarks (Notepad++ Search › Bookmark). F2 itself opens the action
    // list, so "next" uses Alt+F2 instead of Notepad++'s plain F2.
    command!(
        "bookmark-toggle",
        "Toggle bookmark on the caret line",
        "Bật/tắt bookmark ở dòng hiện tại",
        Editor,
        [key(F(2), CTRL, "Ctrl+F2"),]
    ),
    command!(
        "bookmark-next",
        "Next bookmark",
        "Bookmark tiếp theo",
        Editor,
        [key(F(2), ALT, "Alt+F2")]
    ),
    command!(
        "bookmark-prev",
        "Previous bookmark",
        "Bookmark trước",
        Editor,
        [key(F(2), SHIFT, "Shift+F2")]
    ),
    // Change history (Notepad++ Search › Change History).
    command!(
        "change-next",
        "Next change (change history margin)",
        "Chỗ sửa tiếp theo (lề lịch sử thay đổi)",
        Editor,
        []
    ),
    command!(
        "change-prev",
        "Previous change (change history margin)",
        "Chỗ sửa trước (lề lịch sử thay đổi)",
        Editor,
        []
    ),
    command!(
        "bookmark-copy",
        "Copy bookmarked lines",
        "Sao chép các dòng có bookmark",
        Editor,
        []
    ),
    command!(
        "bookmark-remove-lines",
        "Remove bookmarked lines",
        "Xóa các dòng có bookmark",
        Editor,
        []
    ),
    command!(
        "bookmark-clear",
        "Clear all bookmarks",
        "Xóa mọi bookmark",
        Editor,
        []
    ),
    // Mark (Notepad++ Search › Mark All / Mark tab); F2 only because Ctrl+M
    // is Enter in terminals. The target is the selection, else the caret
    // word, else the Find query, with the Find options (Alt+C / Alt+W).
    command!(
        "mark-all",
        "Mark all occurrences of the selection, caret word or Find query",
        "Đánh dấu mọi chỗ trùng với vùng chọn, từ tại con trỏ hoặc nội dung tìm",
        Editor,
        []
    ),
    command!(
        "mark-bookmark",
        "Bookmark every line with a mark",
        "Đặt bookmark cho mọi dòng có đánh dấu",
        Editor,
        []
    ),
    command!("mark-clear", "Clear marks", "Xóa đánh dấu", Editor, []),
    // Line and text operations (Notepad++ Edit menu); F2 only.
    command!(
        "edit-keybindings",
        "Change keyboard shortcuts (keybindings.toml; saving applies it)",
        "Đổi phím tắt (keybindings.toml; lưu là áp dụng)",
        Global,
        []
    ),
    command!(
        "edit-theme",
        "Change the colours of the Custom theme (theme.toml; saving applies it)",
        "Đổi màu của giao diện Tùy chỉnh (theme.toml; lưu là áp dụng)",
        Global,
        []
    ),
    command!(
        "split-editor",
        "Split the editor: this tab and another side by side (again to close)",
        "Chia đôi màn hình: thẻ này và một thẻ khác cạnh nhau (lần nữa để đóng)",
        Editor,
        [key(Char('\\'), CTRL, "Ctrl+\\")]
    ),
    command!(
        "focus-other-pane",
        "Move to the other side of the split editor",
        "Chuyển sang nửa màn hình bên kia",
        Editor,
        [key(Char('w'), ALT, "Alt+W")]
    ),
    command!(
        "new-prompt",
        "New AI prompt: blank or from a template, in the prompt library",
        "Prompt AI mới: trống hoặc từ mẫu, trong thư viện prompt",
        Global,
        [key(Char('p'), ALT.union(SHIFT), "Alt+Shift+P")]
    ),
    command!(
        "mcp-setup",
        "Connect AI apps to your prompts over MCP (guinea --mcp)",
        "Kết nối ứng dụng AI với prompt qua MCP (guinea --mcp)",
        Global,
        []
    ),
    command!(
        "check-update",
        "Check for a new version of Guinea Note and update",
        "Kiểm tra bản mới của Guinea Note và cập nhật",
        Global,
        []
    ),
    command!(
        "prompt-template",
        "Insert a prompt template at the caret",
        "Chèn một mẫu prompt tại con trỏ",
        Editor,
        [key(Char('t'), ALT.union(SHIFT), "Alt+Shift+T")]
    ),
    command!(
        "copy-prompt",
        "Copy the finished AI prompt (variables filled in)",
        "Chép prompt AI hoàn chỉnh (đã điền biến)",
        Editor,
        [key(Char('c'), ALT.union(SHIFT), "Alt+Shift+C")]
    ),
    command!(
        "ai-run",
        "Send this prompt (or a quick action on the selection) to the local AI; again cancels",
        "Gửi prompt này (hoặc thao tác nhanh trên vùng chọn) tới AI local; bấm lại để hủy",
        Global,
        [key(Char('r'), ALT.union(SHIFT), "Alt+Shift+R")]
    ),
    command!(
        "ai-run-with",
        "Choose this prompt's AI context (translate, summarize …), from the prompt or its answer",
        "Chọn ngữ cảnh AI cho prompt này (dịch, tóm tắt …), ở tab prompt hoặc tab trả lời",
        Global,
        [key(Char('x'), ALT.union(SHIFT), "Alt+Shift+X")]
    ),
    command!(
        "ai-link",
        "Go between a prompt and its AI answer",
        "Chuyển qua lại giữa prompt và câu trả lời AI của nó",
        Global,
        [key(Char('g'), ALT.union(SHIFT), "Alt+Shift+G")]
    ),
    command!(
        "ai-apply",
        "Replace the text a quick action read with its AI answer (one Undo step)",
        "Thay đoạn văn bản thao tác nhanh đã đọc bằng câu trả lời AI (một bước Hoàn tác)",
        Global,
        [key(Char('a'), ALT.union(SHIFT), "Alt+Shift+A")]
    ),
    command!(
        "ai-thinking",
        "Show the model's thinking for this AI answer (when kept in F9)",
        "Xem phần suy nghĩ của model cho câu trả lời AI này (khi F9 chọn Giữ)",
        Global,
        []
    ),
    command!(
        "edit-ai-contexts",
        "Edit your local AI contexts (ai-contexts.toml; saving applies)",
        "Sửa các ngữ cảnh AI local của bạn (ai-contexts.toml; lưu là áp dụng)",
        Global,
        []
    ),
    command!(
        "ai-cancel",
        "Stop the local AI answer",
        "Dừng câu trả lời của AI local",
        Global,
        []
    ),
    command!(
        "ai-settings",
        "Local AI server and model (F9 Settings › Local AI)",
        "Server và model AI local (F9 Thiết lập › AI local)",
        Global,
        []
    ),
    command!(
        "prompt-variables",
        "Fill in the {{variables}} of this prompt",
        "Điền các {{biến}} của prompt này",
        Editor,
        [key(Char('v'), ALT.union(SHIFT), "Alt+Shift+V")]
    ),
    command!(
        "prompt-insert",
        "Insert another tab's text (or selection) into this prompt",
        "Chèn nội dung (hoặc vùng chọn) của tab khác vào prompt",
        Editor,
        [key(Char('i'), ALT.union(SHIFT), "Alt+Shift+I")]
    ),
    command!(
        "go-to-section",
        "Go to a heading or section of this file",
        "Đi tới tiêu đề hoặc mục trong file",
        Editor,
        [key(Char('r'), CTRL, "Ctrl+R")]
    ),
    command!(
        "next-section",
        "Move to the next heading or section",
        "Đến tiêu đề hoặc mục tiếp theo",
        Editor,
        []
    ),
    command!(
        "prev-section",
        "Move to the previous heading or section",
        "Đến tiêu đề hoặc mục phía trước",
        Editor,
        []
    ),
    command!(
        "format-document",
        "Format JSON or SQL (selection or document)",
        "Định dạng JSON hoặc SQL (vùng chọn hoặc cả file)",
        Editor,
        [key(Char('f'), ALT.union(SHIFT), "Alt+Shift+F")]
    ),
    command!(
        "minify-json",
        "Minify JSON onto one line (selection or document)",
        "Thu gọn JSON thành một dòng (vùng chọn hoặc cả file)",
        Editor,
        []
    ),
    command!(
        "sort-lines",
        "Sort lines ascending (selection or document)",
        "Sắp xếp dòng tăng dần (vùng chọn hoặc cả file)",
        Editor,
        []
    ),
    command!(
        "sort-lines-desc",
        "Sort lines descending (selection or document)",
        "Sắp xếp dòng giảm dần (vùng chọn hoặc cả file)",
        Editor,
        []
    ),
    command!(
        "remove-duplicate-lines",
        "Remove duplicate lines",
        "Xóa dòng trùng",
        Editor,
        []
    ),
    command!(
        "remove-empty-lines",
        "Remove empty lines",
        "Xóa dòng trống",
        Editor,
        []
    ),
    command!(
        "trim-trailing",
        "Trim trailing spaces and tabs",
        "Cắt khoảng trắng cuối dòng",
        Editor,
        []
    ),
    command!(
        "reverse-lines",
        "Reverse line order (selection or document)",
        "Đảo thứ tự dòng (vùng chọn hoặc cả file)",
        Editor,
        []
    ),
    command!(
        "join-lines",
        "Join lines (selection, or caret line with the next)",
        "Nối dòng (vùng chọn, hoặc dòng hiện tại với dòng sau)",
        Editor,
        []
    ),
    command!(
        "tabs-to-spaces",
        "Convert tabs to spaces (selection or document)",
        "Đổi tab thành dấu cách (vùng chọn hoặc cả file)",
        Editor,
        []
    ),
    command!(
        "leading-spaces-to-tabs",
        "Convert leading spaces to tabs (selection or document)",
        "Đổi dấu cách đầu dòng thành tab (vùng chọn hoặc cả file)",
        Editor,
        []
    ),
    command!(
        "eol-lf",
        "Convert line endings to LF (Unix)",
        "Chuyển xuống dòng sang LF (Unix)",
        Editor,
        []
    ),
    command!(
        "eol-crlf",
        "Convert line endings to CRLF (Windows)",
        "Chuyển xuống dòng sang CRLF (Windows)",
        Editor,
        []
    ),
    command!(
        "upper-case",
        "UPPER CASE (selection or line)",
        "CHỮ HOA (vùng chọn hoặc dòng)",
        Editor,
        []
    ),
    command!(
        "lower-case",
        "lower case (selection or line)",
        "chữ thường (vùng chọn hoặc dòng)",
        Editor,
        []
    ),
    command!(
        "title-case",
        "Title Case (selection or line)",
        "Viết Hoa Đầu Từ (vùng chọn hoặc dòng)",
        Editor,
        []
    ),
    command!(
        "toggle-comment",
        "Toggle line comment",
        "Bật/tắt comment dòng",
        Editor,
        [key(Char('/'), CTRL, "Ctrl+/")]
    ),
    command!(
        "goto-bracket",
        "Go to matching bracket",
        "Đến dấu ngoặc tương ứng",
        Editor,
        [key(Char('j'), ALT, "Alt+J")]
    ),
    command!(
        "select-to-bracket",
        "Select to matching bracket",
        "Chọn đến dấu ngoặc tương ứng",
        Editor,
        [key(Char('j'), ALT.union(SHIFT), "Alt+Shift+J")]
    ),
    // Multiple carets (Alt+Shift+arrows select a block; Alt+click adds a
    // caret; Esc goes back to one).
    command!(
        "add-next-occurrence",
        "Select the next occurrence too (another caret)",
        "Chọn thêm chỗ trùng kế tiếp (thêm con trỏ)",
        Editor,
        [key(Char('n'), ALT, "Alt+N")]
    ),
    command!(
        "select-all-occurrences",
        "Select every occurrence (a caret at each)",
        "Chọn mọi chỗ trùng (mỗi chỗ một con trỏ)",
        Editor,
        [key(Char('n'), ALT.union(SHIFT), "Alt+Shift+N")]
    ),
    command!(
        "add-caret-above",
        "Add a caret on the line above",
        "Thêm con trỏ ở dòng trên",
        Editor,
        [key(Up, CTRL.union(ALT), "Ctrl+Alt+Up")]
    ),
    command!(
        "add-caret-below",
        "Add a caret on the line below",
        "Thêm con trỏ ở dòng dưới",
        Editor,
        [key(Down, CTRL.union(ALT), "Ctrl+Alt+Down")]
    ),
    command!(
        "single-caret",
        "Back to one caret",
        "Trở về một con trỏ",
        Editor,
        []
    ),
    // Editing.
    command!(
        "undo",
        "Undo",
        "Hoàn tác",
        Editor,
        [key(Char('z'), CTRL, "Ctrl+Z")]
    ),
    command!(
        "redo",
        "Redo",
        "Làm lại",
        Editor,
        [
            key(Char('y'), CTRL, "Ctrl+Y"),
            key(Char('z'), CTRL_SHIFT, "Ctrl+Shift+Z"),
        ]
    ),
    command!(
        "select-all",
        "Select whole document",
        "Chọn toàn bộ tài liệu",
        Editor,
        [key(Char('a'), CTRL, "Ctrl+A"),]
    ),
    command!(
        "copy",
        "Copy selection, or the line without a selection",
        "Sao chép vùng chọn, hoặc cả dòng khi không chọn",
        Editor,
        [key(Char('c'), CTRL, "Ctrl+C"),]
    ),
    command!(
        "cut",
        "Cut selection, or the line without a selection",
        "Cắt vùng chọn, hoặc cả dòng khi không chọn",
        Editor,
        [key(Char('x'), CTRL, "Ctrl+X"),]
    ),
    command!(
        "paste",
        "Paste from clipboard",
        "Dán từ bộ nhớ tạm",
        Editor,
        [key(Char('v'), CTRL, "Ctrl+V")]
    ),
    command!(
        "duplicate",
        "Duplicate line or selection",
        "Nhân đôi dòng hoặc vùng chọn",
        Editor,
        [key(Char('d'), CTRL, "Ctrl+D"),]
    ),
    command!(
        "move-line-up",
        "Move line(s) up",
        "Đưa dòng lên",
        Editor,
        [key(Up, ALT, "Alt+Up")]
    ),
    command!(
        "move-line-down",
        "Move line(s) down",
        "Đưa dòng xuống",
        Editor,
        [key(Down, ALT, "Alt+Down")]
    ),
    command!(
        "indent",
        "Indent selected lines",
        "Thụt lề các dòng đã chọn",
        Editor,
        [key(Tab, NONE, "Tab")]
    ),
    command!(
        "outdent",
        "Outdent selected lines",
        "Lùi lề các dòng đã chọn",
        Editor,
        [key(Tab, SHIFT, "Shift+Tab"),]
    ),
    command!(
        "word-left",
        "Previous word",
        "Từ trước",
        Editor,
        [key(Left, CTRL, "Ctrl+Left"), key(Char('b'), ALT, "Alt+B"),]
    ),
    command!(
        "word-right",
        "Next word",
        "Từ sau",
        Editor,
        [key(Right, CTRL, "Ctrl+Right"), key(Char('f'), ALT, "Alt+F"),]
    ),
    command!(
        "select-word-left",
        "Extend selection to previous word",
        "Mở rộng vùng chọn tới từ trước",
        Editor,
        [key(Left, CTRL_SHIFT, "Ctrl+Shift+Left"),]
    ),
    command!(
        "select-word-right",
        "Extend selection to next word",
        "Mở rộng vùng chọn tới từ sau",
        Editor,
        [key(Right, CTRL_SHIFT, "Ctrl+Shift+Right"),]
    ),
    command!(
        "delete-word-left",
        "Delete previous word",
        "Xóa từ phía trước",
        Editor,
        [
            key(Backspace, CTRL, "Ctrl+Backspace"),
            key(Backspace, ALT, "Alt+Backspace"),
        ]
    ),
    command!(
        "delete-word-right",
        "Delete next word",
        "Xóa từ phía sau",
        Editor,
        [
            key(Delete, CTRL, "Ctrl+Delete"),
            key(Char('d'), ALT, "Alt+D"),
        ]
    ),
    // Word completion (Notepad++ Auto-Completion › Word Completion). Ctrl+Space
    // arrives as NUL, which every terminal sends; F2 is the fallback.
    command!(
        "complete-word",
        "Complete the word at the caret from open tabs",
        "Gợi ý từ cho từ tại con trỏ, lấy từ các thẻ đang mở",
        Editor,
        [key(Char(' '), CTRL, "Ctrl+Space")]
    ),
    // Compare (like the Notepad++ Compare plugin); F2 only.
    command!(
        "compare-tabs",
        "Compare this tab with the previous tab",
        "So sánh thẻ này với thẻ trước đó",
        Global,
        []
    ),
    command!(
        "compare-next",
        "Next change in the compare tab (n)",
        "Chỗ khác tiếp theo trong thẻ so sánh (n)",
        Global,
        []
    ),
    command!(
        "compare-prev",
        "Previous change in the compare tab (p)",
        "Chỗ khác trước trong thẻ so sánh (p)",
        Global,
        []
    ),
];

/// Commands kept for compatibility with earlier F2 names; not listed.
pub fn canonical(id: &str) -> &str {
    match id {
        "info" => "file-info",
        "language" | "language-vi" | "language-en" | "open-path" => id,
        other => other,
    }
}

fn normalize(key: KeyEvent) -> (KeyCode, KeyModifiers) {
    let mut modifiers = key.modifiers & (CTRL | ALT | SHIFT);
    let code = match key.code {
        // Terminals report Shift+Tab as BackTab with or without SHIFT.
        KeyCode::BackTab => {
            modifiers |= SHIFT;
            Tab
        }
        // Letters may arrive upper-case with SHIFT; bindings use lower case.
        Char(c) if c.is_ascii_alphabetic() => Char(c.to_ascii_lowercase()),
        // Most terminals send Ctrl+/ as 0x1F, which is read as Ctrl+7.
        Char('7') if modifiers == CTRL => Char('/'),
        // And Ctrl+\ as 0x1C, read as Ctrl+4.
        Char('4') if modifiers == CTRL => Char('\\'),
        other => other,
    };
    (code, modifiers)
}

fn applies(scope: Scope, editor: bool, dialog: bool) -> bool {
    match scope {
        Scope::Tabs => true,
        Scope::Global => !dialog,
        Scope::Editor => editor && !dialog,
    }
}

/// The action bound to `key`. `editor` is true when the source editor has
/// focus; `dialog` is true inside tab-safe dialogs (only Tabs scope applies).
pub fn lookup(key: KeyEvent, editor: bool, dialog: bool) -> Option<&'static str> {
    let (code, modifiers) = normalize(key);
    let matches = |c: &&'static Command| {
        crate::keymap::bindings(c)
            .iter()
            .any(|b| b.code == code && b.modifiers == modifiers)
    };
    // Your keys (keybindings.toml) first; a default that uses one of them
    // steps aside.
    if let Some(command) = COMMANDS
        .iter()
        .filter(|c| applies(c.scope, editor, dialog) && crate::keymap::overridden(c))
        .find(matches)
    {
        return Some(command.id);
    }
    if crate::keymap::claimed(code, modifiers) {
        return None;
    }
    COMMANDS
        .iter()
        .filter(|c| applies(c.scope, editor, dialog))
        .find(matches)
        .map(|c| c.id)
}

/// Tab switching/manager keys, valid in tab-safe dialogs too.
pub fn tab_command(key: KeyEvent) -> Option<&'static str> {
    lookup(key, false, true)
}

pub fn find(id: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.id == canonical(id))
}

pub fn keys(command: &'static Command) -> String {
    crate::keymap::bindings(command)
        .iter()
        .map(|b| b.label)
        .collect::<Vec<_>>()
        .join(" / ")
}

/// Compact primary key for buttons and hints ("Ctrl+O" → "^O", "F12").
/// Every on-screen key label is derived here, so labels cannot drift from
/// the dispatcher. Actions without a key show their F2 name.
pub fn short_key(id: &str) -> String {
    match find(id).and_then(|c| crate::keymap::bindings(c).first()) {
        Some(binding) => binding.label.replacen("Ctrl+", "^", 1),
        None => format!("F2 {id}"),
    }
}

/// (primary key, translated label) pairs of `hints`, for styled rendering.
pub fn hint_parts(items: &[(&str, &str)], locale: Locale) -> Vec<(String, String)> {
    items
        .iter()
        .map(|(id, label)| (short_key(id), locale.tr(label).into_owned()))
        .collect()
}

/// Actions matching the F2 filter, best match first: the typed name itself,
/// then names starting with it, names containing it, and descriptions, last
/// those that hold every typed word. Case and Vietnamese marks do not count,
/// nor does a space for a hyphen ("save as", "tai lai"). The
/// first row is the highlighted one, so a typed name runs what it names.
/// Equal ranks keep the keymap order (an empty filter lists every action).
pub fn suggestions(query: &str, locale: Locale) -> Vec<&'static Command> {
    let query = crate::file_picker::fold(query.trim());
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut matches = COMMANDS
        .iter()
        .filter_map(|command| {
            let id = crate::file_picker::fold(command.id);
            let rank = if id == query {
                0
            } else if id.starts_with(&query) {
                1
            } else if id.contains(&query) {
                2
            } else {
                let about = crate::file_picker::fold(&description(command, locale));
                if about.contains(&query) {
                    3
                } else if words
                    .iter()
                    .all(|word| id.contains(word) || about.contains(word))
                {
                    4
                } else {
                    return None;
                }
            };
            Some((rank, command))
        })
        .collect::<Vec<_>>();
    matches.sort_by_key(|(rank, _)| *rank);
    matches.into_iter().map(|(_, command)| command).collect()
}

pub fn description(command: &'static Command, locale: Locale) -> String {
    let text = if locale == Locale::Vi {
        command.vi
    } else {
        command.en
    };
    if crate::keymap::bindings(command).is_empty() {
        text.into()
    } else {
        format!("{text} · {}", keys(command))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_are_found_by_words_without_marks_or_hyphens() {
        let first = |query, locale| suggestions(query, locale).first().map(|c| c.id);
        assert_eq!(first("save as", Locale::En), Some("save-as"));
        assert_eq!(first("Tải lại", Locale::Vi), Some("reload"));
        assert_eq!(first("tai lai tu dia", Locale::Vi), Some("reload"));
        assert_eq!(first("disk reload", Locale::En), Some("reload"));
        assert_eq!(first("no such words", Locale::En), None);
    }

    #[test]
    fn keymap_has_unique_ids_and_no_conflicting_bindings() {
        let mut ids = std::collections::HashSet::new();
        for command in COMMANDS {
            assert!(ids.insert(command.id), "duplicate id {}", command.id);
        }
        for (i, a) in COMMANDS.iter().enumerate() {
            for b in &COMMANDS[i + 1..] {
                for x in a.keys {
                    for y in b.keys {
                        assert!(
                            !(x.code == y.code && x.modifiers == y.modifiers),
                            "{} and {} both bind {}",
                            a.id,
                            b.id,
                            x.label
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn every_bound_action_has_a_terminal_portable_primary_key() {
        for command in COMMANDS.iter().filter(|c| !c.keys.is_empty()) {
            let primary = &command.keys[0];
            // Ctrl+Shift+letter is indistinguishable from Ctrl+letter in
            // legacy terminal encodings, so it may only be an alias.
            assert!(
                !(primary.modifiers.contains(CTRL | SHIFT) && matches!(primary.code, Char(_))),
                "{} primary key {} is not portable",
                command.id,
                primary.label
            );
            // Ctrl+M, Ctrl+I, Ctrl+[ and Ctrl+J are Enter/Tab/Esc/LF.
            assert!(
                !(primary.modifiers == CTRL && matches!(primary.code, Char('m' | 'i' | '[' | 'j'))),
                "{} uses a control code that terminals send for another key",
                command.id
            );
        }
    }

    #[test]
    fn lookup_normalizes_case_backtab_and_respects_scope() {
        let upper = KeyEvent::new(Char('S'), CTRL);
        assert_eq!(lookup(upper, true, false), Some("save"));
        let alt_s = KeyEvent::new(Char('S'), ALT | SHIFT);
        assert_eq!(lookup(alt_s, true, false), None, "Alt+Shift+S is not Alt+S");
        let backtab = KeyEvent::new(KeyCode::BackTab, NONE);
        assert_eq!(lookup(backtab, true, false), Some("outdent"));
        assert_eq!(
            lookup(backtab, false, false),
            None,
            "explorer keeps Shift+Tab"
        );
        let undo = KeyEvent::new(Char('z'), CTRL);
        assert_eq!(lookup(undo, false, false), None);
        assert_eq!(lookup(KeyEvent::new(F(6), NONE), false, true), Some("prev"));
        assert_eq!(lookup(KeyEvent::new(F(1), NONE), false, true), None);
        for removed in [
            KeyEvent::new(Char('k'), CTRL),
            KeyEvent::new(Char('b'), CTRL),
            KeyEvent::new(Char('e'), CTRL),
            KeyEvent::new(F(4), NONE),
            KeyEvent::new(F(5), NONE),
        ] {
            assert_eq!(lookup(removed, true, false), None, "folder keys are gone");
        }
        assert_eq!(
            lookup(KeyEvent::new(Char('g'), CTRL), true, false),
            Some("goto")
        );
        for slash in [
            KeyEvent::new(Char('/'), CTRL),
            KeyEvent::new(Char('7'), CTRL),
        ] {
            assert_eq!(lookup(slash, true, false), Some("toggle-comment"));
        }
        assert_eq!(
            lookup(KeyEvent::new(Char('J'), ALT | SHIFT), true, false),
            Some("select-to-bracket")
        );
        assert_eq!(
            lookup(KeyEvent::new(Char('j'), ALT), true, false),
            Some("goto-bracket")
        );
        assert_eq!(find("info").unwrap().id, "file-info");
        assert!(description(find("save").unwrap(), Locale::Vi).ends_with("· Ctrl+S"));
    }

    #[test]
    fn keyboard_guides_mention_every_primary_key() {
        for command in COMMANDS.iter().filter(|c| !c.keys.is_empty()) {
            let label = command.keys[0].label;
            for (name, guide) in [
                ("EN", crate::keyboard::GUIDE_EN),
                ("VI", crate::keyboard::GUIDE_VI),
            ] {
                assert!(
                    guide.contains(label),
                    "{name} guide does not mention {label} ({})",
                    command.id
                );
            }
        }
    }

    /// The F1 guides may only name keys that the keymap binds, or keys that
    /// a dialog/context handles itself (listed here). Removed shortcuts such
    /// as Ctrl+K, Ctrl+B, Ctrl+E, Ctrl+G, F4 and F5 therefore cannot linger.
    #[test]
    fn keyboard_guides_only_name_bound_or_context_keys() {
        const CONTEXT: &[&str] = &[
            // Find/Replace panel, prompts, manager filters and confirmations.
            "Ctrl+R",
            "Ctrl+Shift+R",
            "Ctrl+U",
            "Alt+A",
            "Alt+C",
            "Alt+W",
            "Alt+R",
            "Shift+F3",
            "Shift+Enter",
            // The read-only view of a large file selects lines with these.
            "Shift+arrows",
            "Shift+mũi",
            // Editor movement handled outside the keymap.
            "Ctrl+Home",
            "Ctrl+End",
            // Block selection and carets with the mouse (editor input).
            "Alt+Shift+arrows",
            "Alt+Shift+mũi",
            "Alt+click",
            "Alt+drag",
            "Alt+kéo",
        ];
        let bound: Vec<&str> = COMMANDS
            .iter()
            .flat_map(|c| c.keys.iter().map(|b| b.label))
            .collect();
        // String literals of the UI code count too (titles, hints, labels).
        let mut unbound = Vec::new();
        let ui_literals = [
            include_str!("dialogs.rs"),
            include_str!("workspace_render.rs"),
            include_str!("i18n.rs"),
        ]
        .map(|code| {
            code.split("#[cfg(test)]")
                .next()
                .unwrap_or(code)
                .split('"')
                .skip(1)
                .step_by(2)
                .collect::<Vec<_>>()
                .join(
                    "
",
                )
        });
        for (name, guide) in [
            ("EN", crate::keyboard::GUIDE_EN),
            ("VI", crate::keyboard::GUIDE_VI),
            ("dialogs", ui_literals[0].as_str()),
            ("workspace", ui_literals[1].as_str()),
            ("i18n", ui_literals[2].as_str()),
        ] {
            // "Ctrl+/" holds the separator '/', so it is checked whole.
            assert!(bound.contains(&"Ctrl+/"));
            let guide = guide.replace("Ctrl+/", "");
            for token in guide.split(|c: char| {
                c.is_whitespace() || matches!(c, '/' | ',' | '·' | ':' | '(' | ')')
            }) {
                let key = token.trim_end_matches('.');
                let combo = key.starts_with("Ctrl+")
                    || key.starts_with("Alt+")
                    || key.starts_with("Shift+");
                let function = key.len() >= 2
                    && key.starts_with('F')
                    && key[1..].chars().all(|c| c.is_ascii_digit());
                if (combo || function) && !bound.contains(&key) && !CONTEXT.contains(&key) {
                    unbound.push(format!("{name}: {key}"));
                }
            }
        }
        assert!(unbound.is_empty(), "keys not in the keymap: {unbound:#?}");
    }
}
