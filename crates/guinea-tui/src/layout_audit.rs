//! Layout audit: draws every screen and dialog at several terminal sizes and
//! both languages into a Ratatui `TestBackend`, and finds places where text
//! touches a border or another label. `layout_audit_dump` (ignored) writes the
//! screens to `GUINEANOTE_LAYOUT_AUDIT_DIR` for review; `no_screen_has_text_
//! touching_a_border` keeps the fixed layouts from regressing.
//!
//! ```sh
//! GUINEANOTE_LAYOUT_AUDIT_DIR=target/layout-audit \
//!   cargo test -p guinea-tui layout_audit_dump -- --ignored --nocapture
//! ```
use crate::{app::App, config::Config, i18n::Locale};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend, buffer::Buffer};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub(crate) const SIZES: &[(u16, u16)] =
    &[(30, 9), (44, 16), (60, 20), (80, 24), (120, 36), (220, 50)];

fn key(code: KeyCode, modifiers: KeyModifiers) -> Event {
    Event::Key(KeyEvent::new(code, modifiers))
}

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        let event = if c == '\n' {
            key(KeyCode::Enter, KeyModifiers::NONE)
        } else {
            key(KeyCode::Char(c), KeyModifiers::NONE)
        };
        app.handle(event);
    }
}

fn settle(app: &mut App, terminal: &mut Terminal<TestBackend>) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        terminal.draw(|f| crate::render::draw(f, app)).unwrap();
        app.poll_jobs();
        let review_busy = app.tabs.get(app.active).is_some_and(|t| t.review.busy());
        let search_busy = matches!(&app.modal, Some(crate::app::Modal::Search(s)) if s.busy());
        let large_busy = app.large_busy();
        if !app.busy() && app.queued.is_empty() && !review_busy && !search_busy && !large_busy {
            terminal.draw(|f| crate::render::draw(f, app)).unwrap();
            app.poll_jobs();
            terminal.draw(|f| crate::render::draw(f, app)).unwrap();
            return;
        }
        assert!(Instant::now() < deadline, "jobs did not settle");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// An AI answer cut off in the middle of a bold phrase.
const STREAMED: &str = "## Tính ngày âm lịch\n\nChào bạn, đây là **ba cách** phổ biến, xếp từ dễ đến khó:\n\n- **Cách nhanh:** dùng công cụ `lunar-date`.\n- **Tra bảng:** xem lịch giấy rồi đối chiếu.\n\n| Thành phần | Mục đích |\n| --- | --- |\n| Vai trò | AI đóng vai gì |\n\nCách thứ ba cần **tính số ngày trong ";

pub(crate) struct Fixtures {
    _dir: tempfile::TempDir,
    pub root: PathBuf,
}

impl Fixtures {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let write = |name: &str, text: &str| std::fs::write(root.join(name), text).unwrap();
        write(
            "ghi-chú.md",
            "# Kế hoạch phát hành Guinea Note\n\n\
             Một đoạn văn tiếng Việt có dấu: Nguyễn Thị Ánh Tuyết đã kiểm tra bản dựng. \
             Emoji 👩‍💻 và chữ rộng 漢字かな.\n\n\
             ## Việc cần làm\n\n- [x] Sửa bố cục\n- [ ] Đo hiệu năng `cargo bench`\n\n\
             | Cột A | Cột B dài hơn |\n|---|---|\n| một | hai |\n\n\
             ```rust\nfn main() { println!(\"xin chào\"); }\n```\n\n> Trích dẫn ngắn.\n",
        );
        let mut csv = String::from("id,họ_tên,thành_phố,số_tiền,ghi_chú\n");
        for i in 0..60 {
            csv.push_str(&format!(
                "{i},Nguyễn Văn {i},Hồ Chí Minh,{}.50,\"dòng có dấu phẩy, và chữ 漢字\"\n",
                i * 1234
            ));
        }
        write("dữ-liệu.csv", &csv);
        write(
            "truy-vấn.sql",
            "SELECT u.id, u.name, COUNT(o.id) AS orders\nFROM users u\nLEFT JOIN orders o ON o.user_id = u.id\nWHERE u.city = 'Hà Nội'\nGROUP BY u.id, u.name\nORDER BY orders DESC;\n",
        );
        write(
            "config.json",
            "{\"name\":\"Guinea Note\",\"version\":\"0.2.0\",\"tags\":[\"tiếng Việt\",\"terminal\"],\"nested\":{\"a\":1,\"b\":[true,false,null]}}\n",
        );
        let mut rust = String::new();
        for i in 0..200 {
            rust.push_str(&format!(
                "pub fn hàm_{i}(value: u64) -> u64 {{ value.wrapping_mul({i}) // chú thích tiếng Việt rất dài để kiểm tra cuộn ngang\n}}\n"
            ));
        }
        write("main.rs", &rust);
        write(
            "Báo cáo tài chính quý bốn năm 2026 — bản nháp cuối cùng.md",
            "# Báo cáo\n\nNội dung.\n",
        );
        write("prompt.md", "Tóm tắt {{tài_liệu}} cho {{người_đọc}}.\n");
        write(
            "log.txt",
            &"2026-12-19T10:00:00Z INFO server started on :8080\n".repeat(40),
        );
        let mut big = String::new();
        for i in 0..5000 {
            big.push_str(&format!(
                "2026-12-20T04:{:02}:{:02}Z WARN yêu cầu {i} tới /api/đơn-hàng mất {} ms · 漢字\n",
                (i / 60) % 60,
                i % 60,
                i % 997
            ));
        }
        write("nhật-ký-lớn.log", &big);
        write(
            "dòng-dài.txt",
            &format!(
                "{}\nDòng thứ hai ngắn.\n",
                "Một câu tiếng Việt có dấu rất dài để kiểm tra tự xuống dòng và chữ rộng 漢字かな. ".repeat(12)
            ),
        );
        Self { _dir: dir, root }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }
}

fn config(locale: Locale) -> Config {
    Config {
        session: false,
        recovery: false,
        hot_exit: false,
        language: locale,
        large_file_warning_bytes: u64::MAX,
        basic_colors: false,
        ansi_colors: false,
        no_color: false,
        ..Config::default()
    }
}

type Setup = fn(&mut App, &Fixtures, &mut Terminal<TestBackend>);

/// One screen: a name, the files it opens and what it does after opening.
pub(crate) struct Scene {
    pub name: &'static str,
    pub files: &'static [&'static str],
    pub setup: Setup,
}

fn cmd(app: &mut App, terminal: &mut Terminal<TestBackend>, command: &str) {
    app.command(command);
    settle(app, terminal);
}

/// Four files and an untitled draft, two of them unsaved, on the third.
fn several_tabs(a: &mut App, t: &mut Terminal<TestBackend>) {
    a.active = 1;
    type_text(a, "sửa ");
    cmd(a, t, "new");
    type_text(a, "ghi nhanh");
    a.active = 2;
    settle(a, t);
}

pub(crate) const SCENES: &[Scene] = &[
    Scene {
        name: "welcome",
        files: &[],
        setup: |_, _, _| {},
    },
    Scene {
        name: "editor-rust",
        files: &["main.rs"],
        setup: |_, _, _| {},
    },
    Scene {
        name: "tabs-vietnamese",
        files: &[
            "ghi-chú.md",
            "Báo cáo tài chính quý bốn năm 2026 — bản nháp cuối cùng.md",
            "dữ-liệu.csv",
            "truy-vấn.sql",
            "config.json",
            "main.rs",
        ],
        setup: |a, _, t| {
            type_text(a, "x");
            settle(a, t);
        },
    },
    Scene {
        name: "review-markdown",
        files: &["ghi-chú.md"],
        setup: |a, _, t| cmd(a, t, "review-tab"),
    },
    Scene {
        name: "split-markdown",
        files: &["ghi-chú.md"],
        setup: |a, _, t| cmd(a, t, "split"),
    },
    Scene {
        name: "review-csv",
        files: &["dữ-liệu.csv"],
        setup: |a, _, t| cmd(a, t, "review-tab"),
    },
    Scene {
        name: "review-table",
        files: &["dữ-liệu.csv"],
        setup: |a, _, t| cmd(a, t, "review-table"),
    },
    Scene {
        name: "review-sql",
        files: &["truy-vấn.sql"],
        setup: |a, _, t| cmd(a, t, "review-tab"),
    },
    Scene {
        name: "review-json",
        files: &["config.json"],
        setup: |a, _, t| cmd(a, t, "review-tab"),
    },
    Scene {
        name: "review-log",
        files: &["log.txt"],
        setup: |a, _, t| cmd(a, t, "review-tab"),
    },
    Scene {
        name: "prompt-tab",
        files: &["ghi-chú.md"],
        setup: |a, _, t| {
            cmd(a, t, "new-prompt");
            type_text(a, "Tóm tắt {{tài_liệu}} cho {{người_đọc}} bằng tiếng Việt.");
            settle(a, t);
        },
    },
    Scene {
        name: "prompt-variables",
        files: &["prompt.md"],
        setup: |a, _, t| {
            cmd(a, t, "new-prompt");
            type_text(a, "Tóm tắt {{tài_liệu}} cho {{người_đọc}}.");
            cmd(a, t, "prompt-variables");
        },
    },
    Scene {
        name: "find",
        files: &["main.rs"],
        setup: |a, _, t| {
            cmd(a, t, "find");
            type_text(a, "hàm_1");
            settle(a, t);
        },
    },
    Scene {
        name: "replace",
        files: &["main.rs"],
        setup: |a, _, t| {
            cmd(a, t, "replace");
            type_text(a, "value");
            settle(a, t);
        },
    },
    Scene {
        name: "find-in-files",
        files: &["main.rs"],
        setup: |a, _, t| cmd(a, t, "find-in-files"),
    },
    Scene {
        name: "goto",
        files: &["main.rs"],
        setup: |a, _, t| cmd(a, t, "goto"),
    },
    Scene {
        name: "open",
        files: &["main.rs"],
        setup: |a, _, t| cmd(a, t, "open"),
    },
    Scene {
        name: "open-recent",
        files: &["main.rs"],
        setup: |a, _, t| cmd(a, t, "open-recent"),
    },
    Scene {
        name: "save-as",
        files: &["main.rs"],
        setup: |a, _, t| cmd(a, t, "save-as"),
    },
    Scene {
        name: "tab-manager",
        files: &[
            "ghi-chú.md",
            "Báo cáo tài chính quý bốn năm 2026 — bản nháp cuối cùng.md",
            "dữ-liệu.csv",
            "main.rs",
        ],
        setup: |a, _, t| cmd(a, t, "tabs"),
    },
    Scene {
        name: "encoding",
        files: &["main.rs"],
        setup: |a, _, t| cmd(a, t, "encoding"),
    },
    Scene {
        name: "tab-menu",
        files: &["main.rs", "ghi-chú.md", "dữ-liệu.csv", "config.json"],
        setup: |a, _, t| {
            several_tabs(a, t);
            let active = a.active;
            match a.hits.tabs.iter().find(|(_, i)| *i == active).copied() {
                Some((rect, _)) => a.handle(Event::Mouse(crossterm::event::MouseEvent {
                    kind: crossterm::event::MouseEventKind::Down(
                        crossterm::event::MouseButton::Right,
                    ),
                    column: rect.x + 2,
                    row: rect.y,
                    modifiers: KeyModifiers::NONE,
                })),
                // The smallest screen has no room for tabs in its strip.
                None => a.command("close-tabs"),
            }
            a.handle(key(KeyCode::Down, KeyModifiers::NONE));
            settle(a, t);
        },
    },
    Scene {
        name: "close-others-unsaved",
        files: &["main.rs", "ghi-chú.md", "dữ-liệu.csv", "config.json"],
        setup: |a, _, t| {
            several_tabs(a, t);
            cmd(a, t, "close-others");
        },
    },
    Scene {
        name: "close-left-unsaved-files",
        files: &["main.rs", "ghi-chú.md", "dữ-liệu.csv", "config.json"],
        setup: |a, _, t| {
            for index in [0, 1] {
                a.active = index;
                type_text(a, "sửa ");
            }
            a.active = 3;
            cmd(a, t, "close-left");
        },
    },
    Scene {
        name: "close-left-done",
        files: &["main.rs", "ghi-chú.md", "dữ-liệu.csv", "config.json"],
        setup: |a, _, t| {
            a.active = 2;
            cmd(a, t, "close-left");
        },
    },
    Scene {
        name: "help",
        files: &["main.rs"],
        setup: |a, _, t| cmd(a, t, "help"),
    },
    Scene {
        name: "commands-f2",
        files: &["main.rs"],
        setup: |a, _, t| cmd(a, t, "commands"),
    },
    Scene {
        name: "review-options",
        files: &["ghi-chú.md"],
        setup: |a, _, t| cmd(a, t, "preview"),
    },
    Scene {
        name: "settings-f9",
        files: &["main.rs"],
        setup: |a, _, t| cmd(a, t, "settings"),
    },
    Scene {
        name: "file-info",
        files: &["ghi-chú.md"],
        setup: |a, _, t| cmd(a, t, "file-info"),
    },
    Scene {
        name: "outline",
        files: &["ghi-chú.md"],
        setup: |a, _, t| cmd(a, t, "outline"),
    },
    Scene {
        name: "focus-mode",
        files: &["main.rs"],
        setup: |a, _, t| cmd(a, t, "focus-mode"),
    },
    Scene {
        name: "split-editor",
        files: &["main.rs", "ghi-chú.md"],
        setup: |a, _, t| cmd(a, t, "split-editor"),
    },
    Scene {
        name: "compare",
        files: &["main.rs", "ghi-chú.md"],
        setup: |a, _, t| cmd(a, t, "compare-tabs"),
    },
    Scene {
        name: "go-to-section",
        files: &["ghi-chú.md"],
        setup: |a, _, t| cmd(a, t, "go-to-section"),
    },
    Scene {
        name: "prompt-insert",
        files: &["ghi-chú.md", "dữ-liệu.csv"],
        setup: |a, _, t| {
            cmd(a, t, "new-prompt");
            cmd(a, t, "prompt-insert");
        },
    },
    Scene {
        name: "send-rows",
        files: &["dữ-liệu.csv"],
        setup: |a, _, t| {
            cmd(a, t, "new-prompt");
            a.active = 0;
            cmd(a, t, "review-table");
            a.handle(key(KeyCode::Char('p'), KeyModifiers::NONE));
            settle(a, t);
        },
    },
    Scene {
        name: "review-filter",
        files: &["dữ-liệu.csv"],
        setup: |a, _, t| {
            cmd(a, t, "review-tab");
            a.handle(key(KeyCode::Char('/'), KeyModifiers::NONE));
            type_text(a, "thành_phố:Hồ");
            settle(a, t);
        },
    },
    Scene {
        name: "review-filtered",
        files: &["dữ-liệu.csv"],
        setup: |a, _, t| {
            cmd(a, t, "review-tab");
            a.handle(key(KeyCode::Char('/'), KeyModifiers::NONE));
            type_text(a, "số_tiền>40000\n");
            settle(a, t);
        },
    },
    Scene {
        name: "command-input",
        files: &["main.rs"],
        setup: |a, _, t| {
            cmd(a, t, "commands");
            type_text(a, "sort");
            settle(a, t);
        },
    },
    Scene {
        name: "large-view",
        files: &[],
        setup: |a, f, t| {
            a.open_large_view(f.path("nhật-ký-lớn.log"), None);
            settle(a, t);
        },
    },
    Scene {
        name: "large-find",
        files: &[],
        setup: |a, f, t| {
            a.open_large_view(f.path("nhật-ký-lớn.log"), None);
            settle(a, t);
            a.handle(key(KeyCode::Char('f'), KeyModifiers::CONTROL));
            type_text(a, "đơn-hàng");
            settle(a, t);
        },
    },
    Scene {
        name: "complete-word",
        files: &["main.rs"],
        setup: |a, _, t| {
            a.handle(key(KeyCode::End, KeyModifiers::CONTROL));
            type_text(a, "\nhàm");
            cmd(a, t, "complete-word");
        },
    },
    Scene {
        name: "quit-unsaved-many",
        files: &["main.rs", "ghi-chú.md"],
        setup: |a, _, t| {
            type_text(a, "x");
            a.active = 0;
            type_text(a, "y");
            cmd(a, t, "quit");
        },
    },
    Scene {
        name: "encoding-reopen",
        files: &["ghi-chú.md"],
        setup: |a, _, t| {
            cmd(a, t, "encoding");
            a.handle(key(KeyCode::Tab, KeyModifiers::NONE));
            settle(a, t);
        },
    },
    Scene {
        name: "word-wrap",
        files: &["dòng-dài.txt"],
        setup: |a, _, t| cmd(a, t, "word-wrap"),
    },
    Scene {
        name: "find-no-match",
        files: &["main.rs"],
        setup: |a, _, t| {
            cmd(a, t, "find");
            type_text(a, "không có chữ này đâu");
            settle(a, t);
        },
    },
    Scene {
        name: "mark-bookmarks",
        files: &["main.rs"],
        setup: |a, _, t| {
            cmd(a, t, "bookmark-toggle");
            cmd(a, t, "find");
            type_text(a, "value");
            settle(a, t);
            cmd(a, t, "mark-all");
            a.handle(key(KeyCode::Esc, KeyModifiers::NONE));
            settle(a, t);
        },
    },
    Scene {
        name: "status-error",
        files: &["ghi-chú.md"],
        setup: |a, _, t| {
            a.message = "Không thể lưu /một/đường/dẫn/rất/dài/tới/thư-mục/không-tồn-tại/ghi-chú.md: Permission denied (os error 13)".into();
            settle(a, t);
        },
    },
    Scene {
        name: "ai-quick-actions",
        files: &["ghi-chú.md"],
        setup: |a, _, t| {
            a.config.ai.enabled = true;
            cmd(a, t, "ai-run");
        },
    },
    Scene {
        name: "ai-context-picker",
        files: &["ghi-chú.md"],
        setup: |a, _, t| {
            a.config.ai.enabled = true;
            let mut document = guinea_core::Document::from_text(
                "---\ncontext: translate\n---\nDịch đoạn sau sang tiếng Anh: {{đoạn_văn}}\n",
            );
            document.path = Some(a.root.join("dich.prompt.md"));
            a.tabs.push(crate::app::Tab::new(document));
            a.active = a.tabs.len() - 1;
            settle(a, t);
            cmd(a, t, "ai-run-with");
        },
    },
    Scene {
        name: "prompt-bar-run-ai",
        files: &["ghi-chú.md"],
        setup: |a, _, t| {
            let mut document = guinea_core::Document::from_text(
                "---\ncontext: translate\n---\nDịch đoạn sau sang tiếng Anh: {{đoạn_văn}}\n",
            );
            document.path = Some(a.root.join("dich.prompt.md"));
            a.tabs.push(crate::app::Tab::new(document));
            a.active = a.tabs.len() - 1;
            settle(a, t);
        },
    },
    Scene {
        name: "ai-waiting",
        files: &["ghi-chú.md"],
        setup: |a, _, t| {
            let prompt = asked_prompt(a);
            let mut document = guinea_core::Document::from_text("");
            document.name_hint = Some("answer.md".into());
            document.readonly = true;
            let mut tab = crate::app::Tab::new(document);
            tab.title_override = Some("AI · dich".into());
            tab.review.mode = crate::review::ViewMode::Review;
            a.tabs.push(tab);
            a.active = a.tabs.len() - 1;
            crate::app::local_ai::fake_streaming(
                a,
                crate::app::local_ai::AiPhase::Waiting,
                Duration::from_millis(9500),
            );
            a.tabs[a.active].local_ai.as_mut().unwrap().source = Some(prompt);
            settle(a, t);
        },
    },
    Scene {
        name: "ai-linked-answer",
        files: &["ghi-chú.md"],
        setup: |a, _, t| linked_answer(a, t),
    },
    Scene {
        name: "ai-failed",
        files: &["ghi-chú.md"],
        setup: |a, _, t| {
            linked_answer(a, t);
            let tab = &mut a.tabs[a.active];
            tab.document = guinea_core::Document::from_text(
                "Không thấy server AI ở 127.0.0.1:1234. Đã mở LM Studio hoặc Ollama chưa?\n\n- **Alt+Shift+R** gửi lại\n- **Alt+Shift+G** về prompt để sửa\n- **F9 › 4 AI local** chọn server hoặc model khác\n",
            );
            tab.document.name_hint = Some("answer.md".into());
            tab.local_ai.as_mut().unwrap().failed = true;
            settle(a, t);
        },
    },
    Scene {
        name: "ai-partial",
        files: &["ghi-chú.md"],
        setup: |a, _, t| {
            linked_answer(a, t);
            a.tabs[a.active].local_ai.as_mut().unwrap().partial =
                Some(crate::app::local_ai::Partial::Stopped);
        },
    },
    Scene {
        name: "ai-prompt-cut",
        files: &["ghi-chú.md"],
        setup: |a, _, t| {
            linked_answer(a, t);
            a.tabs[a.active].local_ai.as_mut().unwrap().partial =
                Some(crate::app::local_ai::Partial::PromptCut {
                    read: 4096,
                    sent: 30_250,
                });
        },
    },
    Scene {
        name: "ai-linked-prompt",
        files: &["ghi-chú.md"],
        setup: |a, _, t| {
            linked_answer(a, t);
            cmd(a, t, "ai-link");
        },
    },
    Scene {
        name: "ai-context-unknown",
        files: &["ghi-chú.md"],
        setup: |a, _, t| {
            a.config.ai.enabled = true;
            let mut document =
                guinea_core::Document::from_text("---\ncontext: dichh\n---\nXin chào các bạn.\n");
            document.path = Some(a.root.join("dich.prompt.md"));
            a.tabs.push(crate::app::Tab::new(document));
            a.active = a.tabs.len() - 1;
            settle(a, t);
            cmd(a, t, "ai-run");
        },
    },
    Scene {
        name: "ai-answer-review",
        files: &["ghi-chú.md"],
        setup: |a, _, t| {
            let mut document = guinea_core::Document::from_text(
                "Chào bạn, đây là câu trả lời.\n\n## Phần 1: Tính ngày âm lịch\n\n- **Cách nhanh:** dùng công cụ chuyển đổi.\n- Kiểm tra lại với lịch giấy.\n\n| Thành phần | Mục đích |\n| --- | --- |\n| Vai trò | AI đóng vai gì |\n",
            );
            document.name_hint = Some("answer.md".into());
            let mut tab = crate::app::Tab::new(document);
            tab.title_override = Some("AI · Hỏi đáp".into());
            tab.review.mode = crate::review::ViewMode::Review;
            crate::app::local_ai::fake_answer(&mut tab, None);
            a.tabs.push(tab);
            a.active = a.tabs.len() - 1;
            settle(a, t);
        },
    },
    Scene {
        name: "ai-answer-apply",
        files: &["ghi-chú.md"],
        setup: |a, _, t| put_back_answer(a, t),
    },
    Scene {
        name: "ai-answer-applied",
        files: &["ghi-chú.md"],
        setup: |a, _, t| {
            put_back_answer(a, t);
            cmd(a, t, "ai-apply");
        },
    },
    Scene {
        name: "ai-answer-streaming",
        files: &["ghi-chú.md"],
        setup: |a, _, t| {
            let mut document = guinea_core::Document::from_text(STREAMED);
            document.name_hint = Some("answer.md".into());
            document.readonly = true;
            let mut tab = crate::app::Tab::new(document);
            tab.title_override = Some("AI · Hỏi đáp".into());
            tab.review.mode = crate::review::ViewMode::Review;
            a.tabs.push(tab);
            a.active = a.tabs.len() - 1;
            crate::app::local_ai::fake_streaming(
                a,
                crate::app::local_ai::AiPhase::Answering,
                Duration::from_millis(500),
            );
            settle(a, t);
        },
    },
    Scene {
        name: "ai-answer-streaming-raw",
        files: &["ghi-chú.md"],
        setup: |a, _, t| {
            let mut document = guinea_core::Document::from_text(STREAMED);
            document.name_hint = Some("answer.md".into());
            document.readonly = true;
            let mut tab = crate::app::Tab::new(document);
            tab.title_override = Some("AI · Hỏi đáp".into());
            tab.review.mode = crate::review::ViewMode::Source;
            a.tabs.push(tab);
            a.active = a.tabs.len() - 1;
            crate::app::local_ai::fake_streaming(
                a,
                crate::app::local_ai::AiPhase::Answering,
                Duration::from_millis(500),
            );
            settle(a, t);
        },
    },
    Scene {
        name: "ai-answer-streaming-split",
        files: &["ghi-chú.md"],
        setup: |a, _, t| {
            let mut document = guinea_core::Document::from_text(STREAMED);
            document.name_hint = Some("answer.md".into());
            document.readonly = true;
            let mut tab = crate::app::Tab::new(document);
            tab.title_override = Some("AI · Hỏi đáp".into());
            tab.review.mode = crate::review::ViewMode::Split;
            a.tabs.push(tab);
            a.active = a.tabs.len() - 1;
            crate::app::local_ai::fake_streaming(
                a,
                crate::app::local_ai::AiPhase::Answering,
                Duration::from_millis(500),
            );
            settle(a, t);
        },
    },
    Scene {
        name: "ai-answer-thinking",
        files: &["ghi-chú.md"],
        setup: |a, _, t| {
            let mut document = guinea_core::Document::from_text("");
            document.name_hint = Some("answer.md".into());
            document.readonly = true;
            let mut tab = crate::app::Tab::new(document);
            tab.title_override = Some("AI · Hỏi đáp".into());
            tab.review.mode = crate::review::ViewMode::Review;
            a.tabs.push(tab);
            a.active = a.tabs.len() - 1;
            crate::app::local_ai::fake_streaming(
                a,
                crate::app::local_ai::AiPhase::Thinking,
                Duration::from_millis(500),
            );
            settle(a, t);
        },
    },
    Scene {
        name: "ai-answer-close",
        files: &["ghi-chú.md"],
        setup: |a, _, t| {
            let mut document = guinea_core::Document::from_text(STREAMED);
            document.name_hint = Some("answer.md".into());
            let mut tab = crate::app::Tab::new(document);
            tab.title_override = Some("AI · Hỏi đáp".into());
            tab.review.mode = crate::review::ViewMode::Review;
            a.tabs.push(tab);
            a.active = a.tabs.len() - 1;
            crate::app::local_ai::fake_streaming(
                a,
                crate::app::local_ai::AiPhase::Answering,
                Duration::from_millis(500),
            );
            settle(a, t);
            cmd(a, t, "close");
        },
    },
    Scene {
        name: "settings-local-ai",
        files: &["main.rs"],
        setup: |a, _, t| {
            a.open_settings(Some(crate::settings_form::SettingsForm::AI_CONTEXT));
            settle(a, t);
        },
    },
    Scene {
        name: "settings-about",
        files: &["main.rs"],
        setup: |a, _, t| {
            use crate::app::update_ui::fake_check;
            fake_check(a, guinea_update::Install::NpmGlobal, Ok(NEWER));
            a.open_settings(Some(crate::settings_form::SettingsForm::ABOUT));
            settle(a, t);
        },
    },
    Scene {
        name: "update-archive",
        files: &["ghi-chú.md"],
        setup: |a, _, _| {
            let program = guinea_update::Install::Archive("/home/an/guinea/guinea".into());
            update_scene(a, program, Ok(NEWER));
        },
    },
    Scene {
        name: "update-npm",
        files: &["ghi-chú.md"],
        setup: |a, _, _| update_scene(a, guinea_update::Install::NpmGlobal, Ok(NEWER)),
    },
    Scene {
        name: "update-source",
        files: &["ghi-chú.md"],
        setup: |a, _, _| update_scene(a, guinea_update::Install::Source, Ok(NEWER)),
    },
    Scene {
        name: "update-latest",
        files: &["ghi-chú.md"],
        setup: |a, _, _| {
            let latest = guinea_update::Version(0, 4, 3);
            update_scene(a, guinea_update::Install::NpmGlobal, Ok(latest));
        },
    },
    Scene {
        name: "update-offline",
        files: &["ghi-chú.md"],
        setup: |a, _, _| {
            let offline = Err(guinea_update::Error::Offline);
            update_scene(a, guinea_update::Install::NpmGlobal, offline);
        },
    },
    Scene {
        name: "update-notice",
        files: &["ghi-chú.md"],
        setup: |a, _, t| {
            use crate::app::update_ui::fake_check;
            fake_check(a, guinea_update::Install::NpmGlobal, Ok(NEWER));
            a.message = a.config.language.render(crate::i18n::Msg::UpdateOut(NEWER));
            settle(a, t);
        },
    },
    Scene {
        name: "save-as-untitled",
        files: &[],
        setup: |a, _, t| {
            type_text(a, "ghi chú mới");
            cmd(a, t, "save");
        },
    },
    Scene {
        name: "open-filtered",
        files: &["main.rs"],
        setup: |a, _, t| {
            cmd(a, t, "open");
            a.handle(Event::Paste("ghi chu".into()));
            settle(a, t);
        },
    },
    Scene {
        name: "status-save-error",
        files: &["main.rs"],
        setup: |a, _, t| {
            a.fail("Không lưu được main.rs: Permission denied (os error 13)".into());
            settle(a, t);
        },
    },
    Scene {
        name: "unsaved-close",
        files: &["main.rs"],
        setup: |a, _, t| {
            type_text(a, "x");
            cmd(a, t, "close");
        },
    },
];

const NEWER: guinea_update::Version = guinea_update::Version(0, 5, 0);

/// The Update dialog with a finished check.
/// A prompt tab that says it is to be translated; its tab id.
fn asked_prompt(a: &mut App) -> u64 {
    let mut document = guinea_core::Document::from_text(
        "---\ncontext: translate\n---\nDịch thư mời dưới đây sang tiếng Anh, giọng thân mật:\n\nChào bạn, mời bạn tới dự buổi ra mắt Guinea Note vào thứ Bảy này.\n",
    );
    document.path = Some(a.root.join("dich.prompt.md"));
    let tab = crate::app::Tab::new(document);
    let id = tab.id;
    a.tabs.push(tab);
    id
}

/// That prompt and its finished answer, which is active.
fn linked_answer(a: &mut App, t: &mut Terminal<TestBackend>) {
    let prompt = asked_prompt(a);
    let mut document = guinea_core::Document::from_text(
        "Hi there,\n\nCome and join us for the launch of **Guinea Note** this Saturday!\n",
    );
    document.name_hint = Some("answer.md".into());
    let mut tab = crate::app::Tab::new(document);
    tab.title_override = Some("AI · dich".into());
    tab.review.mode = crate::review::ViewMode::Review;
    crate::app::local_ai::fake_answer(&mut tab, None);
    let answer = tab.local_ai.as_mut().unwrap();
    answer.source = Some(prompt);
    answer.context = "translate".into();
    a.tabs.push(tab);
    a.active = a.tabs.len() - 1;
    settle(a, t);
}

fn update_scene(
    a: &mut App,
    install: guinea_update::Install,
    latest: Result<guinea_update::Version, guinea_update::Error>,
) {
    crate::app::update_ui::fake_check(a, install, latest);
    a.session_enabled = true;
    a.modal = Some(crate::app::Modal::Update(Box::default()));
}

/// A finished Proofread answer for the first paragraph of the note, still
/// able to go back in its place (Alt+Shift+A).
fn put_back_answer(a: &mut App, t: &mut Terminal<TestBackend>) {
    let source = &mut a.tabs[0];
    let text = source.document.text();
    let start = text
        .find("Một đoạn")
        .map_or(0, |b| text[..b].chars().count());
    let end = text
        .find("\n\n## Việc")
        .map_or(start, |b| text[..b].chars().count());
    source.document.select(start, end).unwrap();
    let target = crate::app::local_ai::ApplyTarget {
        tab: source.id,
        revision: source.document.revision(),
        range: start..end,
    };
    let mut document = guinea_core::Document::from_text(
        "Một đoạn văn tiếng Việt có dấu: Nguyễn Thị Ánh Tuyết đã kiểm tra bản dựng. Có emoji 👩‍💻 và chữ rộng 漢字かな.",
    );
    document.name_hint = Some("answer.md".into());
    let mut tab = crate::app::Tab::new(document);
    tab.title_override = Some("AI · Sửa câu chữ · ghi-chú.md".into());
    tab.review.mode = crate::review::ViewMode::Review;
    crate::app::local_ai::fake_answer(&mut tab, Some(target));
    a.tabs.push(tab);
    a.active = a.tabs.len() - 1;
    a.message = "AI local · xong · Alt+Shift+A thay vào bản gốc · qwen3-4b · Sửa câu chữ · 2.1 giây · 128 B".into();
    settle(a, t);
}

/// Draws one scene at one size and returns the buffer.
pub(crate) fn render(
    scene: &Scene,
    fixtures: &Fixtures,
    locale: Locale,
    size: (u16, u16),
) -> Buffer {
    render_with_dialog(scene, fixtures, locale, size).0
}

/// Like [`render`], with the dialog's rectangle (empty without a dialog).
pub(crate) fn render_with_dialog(
    scene: &Scene,
    fixtures: &Fixtures,
    locale: Locale,
    size: (u16, u16),
) -> (Buffer, ratatui::layout::Rect) {
    let files = scene.files.iter().map(|f| fixtures.path(f)).collect();
    let mut app = App::new(files, false, config(locale));
    app.root = fixtures.root.clone();
    app.preferences.path = Some(fixtures.root.join("settings").join("preferences.toml"));
    let mut terminal = Terminal::new(TestBackend::new(size.0, size.1)).unwrap();
    settle(&mut app, &mut terminal);
    (scene.setup)(&mut app, fixtures, &mut terminal);
    settle(&mut app, &mut terminal);
    (terminal.backend().buffer().clone(), app.hits.modal)
}

pub(crate) fn text(buffer: &Buffer) -> Vec<String> {
    let area = buffer.area;
    (0..area.height)
        .map(|y| {
            let mut line = String::new();
            let mut skip = 0;
            for x in 0..area.width {
                if skip > 0 {
                    skip -= 1;
                    continue;
                }
                let symbol = buffer[(x, y)].symbol();
                line.push_str(symbol);
                skip = unicode_width::UnicodeWidthStr::width(symbol).saturating_sub(1);
            }
            line
        })
        .collect()
}

fn is_vertical(s: &str) -> bool {
    matches!(
        s,
        "│" | "┃"
            | "║"
            | "├"
            | "┤"
            | "┌"
            | "┐"
            | "└"
            | "┘"
            | "╭"
            | "╮"
            | "╰"
            | "╯"
            | "┼"
            | "┬"
            | "┴"
    )
}

fn is_word(s: &str) -> bool {
    s.chars().next().is_some_and(|c| c.is_alphanumeric())
}

/// Places where a letter or digit sits right against a box's side, or where
/// a box title runs into its corner. `(x, y, what)`.
pub(crate) fn touching(buffer: &Buffer) -> Vec<(u16, u16, &'static str)> {
    let area = buffer.area;
    let mut found = Vec::new();
    let sym = |x: u16, y: u16| buffer[(x, y)].symbol();
    for y in 0..area.height {
        for x in 0..area.width {
            let s = sym(x, y);
            // A vertical side: a box border has border cells above or below.
            if matches!(s, "│" | "┃" | "║") {
                let above = y > 0 && is_vertical(sym(x, y - 1));
                let below = y + 1 < area.height && is_vertical(sym(x, y + 1));
                if !(above && below) {
                    continue;
                }
                if x > 0 && is_word(sym(x - 1, y)) {
                    found.push((x, y, "text before side"));
                }
                if x + 1 < area.width && is_word(sym(x + 1, y)) {
                    found.push((x, y, "text after side"));
                }
            }
            // Two boxes side by side with no gap: their sides touch.
            if matches!(s, "│" | "┃" | "║" | "┐" | "┘" | "╮" | "╯" | "┤")
                && x + 1 < area.width
                && matches!(sym(x + 1, y), "│" | "┃" | "║" | "┌" | "└" | "╭" | "╰" | "├")
            {
                found.push((x, y, "box against box"));
            }
            // A clipped label running straight into the next one.
            if s == "…"
                && x > 0
                && is_word(sym(x - 1, y))
                && x + 1 < area.width
                && is_word(sym(x + 1, y))
            {
                found.push((x, y, "clipped text into text"));
            }
            // Two labels with their own backgrounds side by side: a
            // letter of one touches a letter of the next.
            if x + 1 < area.width
                && is_word(s)
                && is_word(sym(x + 1, y))
                && buffer[(x, y)].bg != buffer[(x + 1, y)].bg
                && std::env::var_os("GUINEANOTE_LAYOUT_AUDIT_STYLES").is_some()
            {
                found.push((x, y, "labels touching"));
            }
            if matches!(s, "┐" | "╮") && x > 0 && is_word(sym(x - 1, y)) {
                found.push((x, y, "title into corner"));
            }
            if matches!(s, "┌" | "╭") && x + 1 < area.width && is_word(sym(x + 1, y)) {
                found.push((x, y, "title from corner"));
            }
        }
    }
    found
}

#[test]
#[ignore = "manual audit; set GUINEANOTE_LAYOUT_AUDIT_DIR"]
fn layout_audit_dump() {
    let out = PathBuf::from(
        std::env::var("GUINEANOTE_LAYOUT_AUDIT_DIR")
            .unwrap_or_else(|_| "target/layout-audit".into()),
    );
    std::fs::create_dir_all(&out).unwrap();
    let fixtures = Fixtures::new();
    let only = std::env::var("GUINEANOTE_LAYOUT_AUDIT_SCENE").unwrap_or_default();
    let mut report = String::new();
    for scene in SCENES {
        if !only.is_empty() && !only.split(',').any(|s| s == scene.name) {
            continue;
        }
        for locale in [Locale::Vi, Locale::En] {
            for &size in SIZES {
                let buffer = render(scene, &fixtures, locale, size);
                let lines = text(&buffer);
                let name =
                    format!("{}-{:?}-{}x{}", scene.name, locale, size.0, size.1).to_lowercase();
                write_dump(&out, &name, &lines);
                write_cells(&out, &name, &buffer);
                for (x, y, what) in touching(&buffer) {
                    report.push_str(&format!("{name}: {x},{y} {what}: {}\n", lines[y as usize]));
                }
            }
        }
    }
    std::fs::write(out.join("touching.txt"), &report).unwrap();
    println!("{report}");
}

fn write_dump(out: &Path, name: &str, lines: &[String]) {
    std::fs::write(out.join(format!("{name}.txt")), lines.join("\n")).unwrap();
}

/// The screen with colours, one cell per entry, for `scripts/layout_audit_png.py`.
fn write_cells(out: &Path, name: &str, buffer: &Buffer) {
    use ratatui::style::{Color, Modifier};
    let color = |c: Color| match c {
        Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        Color::Indexed(i) => format!("i{i}"),
        Color::Reset => String::new(),
        other => format!("{other:?}").to_lowercase(),
    };
    let mut json = format!(
        "{{\"width\":{},\"height\":{},\"cells\":[",
        buffer.area.width, buffer.area.height
    );
    for (index, cell) in buffer.content.iter().enumerate() {
        if index > 0 {
            json.push(',');
        }
        let symbol = cell.symbol().replace('\\', "\\\\").replace('"', "\\\"");
        json.push_str(&format!(
            "[\"{symbol}\",\"{}\",\"{}\",{}]",
            color(cell.fg),
            color(cell.bg),
            u8::from(cell.modifier.contains(Modifier::BOLD))
        ));
    }
    json.push_str("]}");
    std::fs::write(out.join(format!("{name}.json")), json).unwrap();
}

/// Every scene at the sizes people use most, in both languages: no text
/// touches a box's side and no clipped label runs into the next one.
#[test]
fn no_screen_has_text_touching_a_border() {
    let fixtures = Fixtures::new();
    let mut problems = Vec::new();
    for scene in SCENES {
        for (locale, sizes) in [
            (Locale::Vi, &[(44, 16), (80, 24), (120, 36)][..]),
            (Locale::En, &[(60, 20)][..]),
        ] {
            for &size in sizes {
                let buffer = render(scene, &fixtures, locale, size);
                let lines = text(&buffer);
                for (x, y, what) in touching(&buffer) {
                    problems.push(format!(
                        "{} {locale:?} {}x{} at {x},{y} {what}: {}",
                        scene.name, size.0, size.1, lines[y as usize]
                    ));
                }
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn a_dialog_stands_apart_from_the_screen_behind_it() {
    let fixtures = Fixtures::new();
    let scene = SCENES.iter().find(|s| s.name == "find").unwrap();
    for size in [(44, 16), (80, 24), (120, 36)] {
        let (buffer, dialog) = render_with_dialog(scene, &fixtures, Locale::Vi, size);
        let area = buffer.area;
        let (left, top) = (dialog.x, dialog.y);
        let (right, bottom) = (dialog.right() - 1, dialog.bottom() - 1);
        assert_eq!(buffer[(left, top)].symbol(), "╭", "{size:?}");
        assert_eq!(buffer[(right, bottom)].symbol(), "╯", "{size:?}");
        // One blank cell all round the frame.
        for y in top.saturating_sub(1)..=(bottom + 1).min(area.height - 1) {
            for x in [left.saturating_sub(1), (right + 1).min(area.width - 1)] {
                assert_eq!(buffer[(x, y)].symbol(), " ", "{size:?} {x},{y}");
            }
        }
        for x in left.saturating_sub(1)..=(right + 1).min(area.width - 1) {
            for y in [top.saturating_sub(1), (bottom + 1).min(area.height - 1)] {
                assert_eq!(buffer[(x, y)].symbol(), " ", "{size:?} {x},{y}");
            }
        }
        // The screen behind is faded: one colour pair everywhere outside
        // the dialog.
        let corner = (buffer[(0, 0)].fg, buffer[(0, 0)].bg);
        for y in 0..area.height {
            for x in 0..area.width {
                let inside = (left..=right).contains(&x) && (top..=bottom).contains(&y);
                if !inside {
                    let cell = &buffer[(x, y)];
                    assert_eq!((cell.fg, cell.bg), corner, "{size:?} {x},{y}");
                }
            }
        }
    }
}

#[test]
fn confirm_buttons_show_whole_labels_on_a_narrow_screen() {
    let fixtures = Fixtures::new();
    let scene = SCENES.iter().find(|s| s.name == "unsaved-close").unwrap();
    for locale in [Locale::Vi, Locale::En] {
        for size in [(44, 16), (60, 20), (80, 24)] {
            let lines = text(&render(scene, &fixtures, locale, size));
            let screen = lines.join("\n");
            let (save, discard) = if locale == Locale::Vi {
                ("Lưu", "Không lưu")
            } else {
                ("Save", "Don't save")
            };
            assert!(
                screen.contains(save) && screen.contains(discard),
                "{screen}"
            );
            let buttons = lines.iter().find(|l| l.contains(discard)).unwrap();
            assert!(!buttons.contains('…'), "{buttons}");
            // Each label has a blank before the button's right side.
            assert!(!buttons.contains(&format!("{discard}│")), "{buttons}");
        }
    }
}

#[test]
fn the_status_message_ends_in_an_ellipsis_before_the_shortcuts() {
    let mut app = App::new(Vec::new(), false, config(Locale::En));
    app.message = "A very long status message that cannot fit beside the shortcuts at all".into();
    let mut terminal = Terminal::new(TestBackend::new(60, 20)).unwrap();
    terminal.draw(|f| crate::render::draw(f, &mut app)).unwrap();
    let lines = text(terminal.backend().buffer());
    let row = &lines[18];
    let at = row.find("F1").unwrap();
    assert!(row[..at].ends_with("…  "), "{row}");
}

#[test]
fn editor_text_keeps_a_blank_column_before_the_right_side() {
    let fixtures = Fixtures::new();
    let scene = SCENES.iter().find(|s| s.name == "editor-rust").unwrap();
    for size in [(44, 16), (80, 24), (120, 36), (220, 50)] {
        let buffer = render(scene, &fixtures, Locale::Vi, size);
        let lines = text(&buffer);
        // Line 1 is longer than any of these widths.
        let row = lines.iter().position(|l| l.contains("hàm_0")).unwrap() as u16;
        let side = (0..buffer.area.width)
            .rev()
            .find(|&x| matches!(buffer[(x, row)].symbol(), "│" | "┃"))
            .unwrap();
        assert_eq!(
            buffer[(side - 1, row)].symbol(),
            " ",
            "{size:?}: {}",
            lines[row as usize]
        );
    }
}

#[test]
fn fit_line_cuts_whole_graphemes_and_marks_the_cut() {
    use crate::workspace_render::fit_line;
    use ratatui::style::{Color, Style};
    use ratatui::text::{Line, Span};
    let line = Line::from(vec![
        Span::styled("Tiếng ", Style::default().fg(Color::Red)),
        Span::styled("Việt 漢字", Style::default().fg(Color::Green)),
    ]);
    assert_eq!(fit_line(line.clone(), 40), line);
    let cut = fit_line(line.clone(), 10);
    assert_eq!(cut.width(), 10);
    assert_eq!(cut.to_string(), "Tiếng Việ…");
    assert_eq!(cut.spans[0].style.fg, Some(Color::Red));
    // A wide character that does not fit whole is dropped.
    let cut = fit_line(line, 12);
    assert_eq!(cut.to_string(), "Tiếng Việt…");
    assert!(cut.width() <= 12);
    // Cutting only trailing blanks adds no mark.
    assert_eq!(fit_line(Line::from("abc     "), 5).to_string(), "abc  ");
}
