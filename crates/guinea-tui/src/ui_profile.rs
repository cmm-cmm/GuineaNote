//! Interaction profile for the screens `frame_profile` does not cover: tab
//! switching with many tabs, the review views (Markdown, JSON, SQL, table),
//! the AI prompt tab, the large-file view and the dialogs that filter as you
//! type. Each sample is one key plus the frame it causes in a `TestBackend`.
//! Ignored by default:
//!
//! ```sh
//! cargo test -p guinea-tui --release ui_profile -- --ignored --nocapture
//! ```
//!
//! `GUINEANOTE_UI_PROFILE_SAMPLES` (default 200) and
//! `GUINEANOTE_UI_PROFILE_CASE` (comma separated case names) narrow a run;
//! `GUINEANOTE_UI_PROFILE_SIZE` is `WIDTHxHEIGHT` (default 120x36).
use crate::{app::App, config::Config};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn key(code: KeyCode, modifiers: KeyModifiers) -> Event {
    Event::Key(KeyEvent::new(code, modifiers))
}
fn plain(code: KeyCode) -> Event {
    key(code, KeyModifiers::NONE)
}

fn draw(app: &mut App, terminal: &mut Terminal<TestBackend>) {
    terminal.draw(|f| crate::render::draw(f, app)).unwrap();
}

fn settle(app: &mut App, terminal: &mut Terminal<TestBackend>) {
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        draw(app, terminal);
        app.poll_jobs();
        let tab = &app.tabs[app.active];
        let review_busy = tab.review.busy() || (tab.review_source.is_some() && !tab.review.ready());
        if !app.busy() && app.queued.is_empty() && !review_busy {
            draw(app, terminal);
            return;
        }
        assert!(Instant::now() < deadline, "jobs did not settle");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn config() -> Config {
    Config {
        session: false,
        recovery: false,
        hot_exit: false,
        large_file_warning_bytes: u64::MAX,
        ..Config::default()
    }
}

fn markdown(bytes: usize) -> String {
    let block = "## Mục có `code` và **đậm**\n\n\
                 Một đoạn văn tiếng Việt dài, có *nhấn mạnh* và [liên kết](https://example.com). \
                 The quick brown fox jumps over the lazy dog again and again.\n\n\
                 - việc một\n- việc hai với `inline`\n\n\
                 | Cột | Giá trị |\n|---|---|\n| a | 1 |\n\n\
                 ```rust\nfn main() { println!(\"chào\"); }\n```\n\n";
    block.repeat(bytes / block.len() + 1)
}

fn csv(rows: usize) -> String {
    let mut s = String::from("id,họ_tên,thành_phố,số_tiền,ngày,ghi_chú\n");
    for i in 0..rows {
        s.push_str(&format!(
            "{i},Nguyễn Văn {i},Hồ Chí Minh,{}.25,2026-12-{:02},\"ghi chú có dấu phẩy, số {i}\"\n",
            i * 37,
            i % 28 + 1
        ));
    }
    s
}

fn json(items: usize) -> String {
    let mut s = String::from("[\n");
    for i in 0..items {
        s.push_str(&format!(
            "  {{\"id\": {i}, \"name\": \"Nguyễn Văn {i}\", \"tags\": [\"a\", \"b\"], \"ok\": true, \"score\": {}.5}},\n",
            i * 3
        ));
    }
    s.push_str("  {}\n]\n");
    s
}

fn sql(statements: usize) -> String {
    let mut s = String::new();
    for i in 0..statements {
        s.push_str(&format!(
            "SELECT u.id, u.name, COUNT(o.id) AS orders_{i}\nFROM users u\nLEFT JOIN orders o ON o.user_id = u.id\nWHERE u.city = 'Hà Nội' AND o.total > {i}\nGROUP BY u.id, u.name\nORDER BY orders_{i} DESC;\n\n"
        ));
    }
    s
}

fn rust(bytes: usize) -> String {
    let block = "pub fn compute(values: &[u64]) -> u64 { values.iter().sum() } // tiếng Việt\n";
    block.repeat(bytes / block.len() + 1)
}

fn sample(
    app: &mut App,
    terminal: &mut Terminal<TestBackend>,
    case: &str,
    op: &str,
    event: &Event,
    samples: usize,
) {
    let mut durations = Vec::with_capacity(samples);
    for _ in 0..samples {
        let start = Instant::now();
        app.handle(event.clone());
        draw(app, terminal);
        durations.push(start.elapsed());
        app.poll_jobs();
    }
    durations.sort();
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    let n = durations.len();
    println!(
        "{case},{op},{n},{:.3},{:.3},{:.3}",
        ms(durations[n / 2]),
        ms(durations[(n * 95 / 100).min(n - 1)]),
        ms(durations[n - 1])
    );
}

fn timed(
    app: &mut App,
    terminal: &mut Terminal<TestBackend>,
    case: &str,
    op: &str,
    f: impl FnOnce(&mut App),
) {
    let start = Instant::now();
    f(app);
    settle(app, terminal);
    let ms = start.elapsed().as_secs_f64() * 1000.0;
    println!("{case},{op},1,{ms:.3},{ms:.3},{ms:.3}");
}

fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
#[ignore = "manual profile; run with --release --ignored --nocapture"]
fn ui_profile() {
    let samples: usize = std::env::var("GUINEANOTE_UI_PROFILE_SAMPLES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(200);
    let (width, height) = std::env::var("GUINEANOTE_UI_PROFILE_SIZE")
        .ok()
        .and_then(|v| {
            let (w, h) = v.split_once('x')?;
            Some((w.parse().ok()?, h.parse().ok()?))
        })
        .unwrap_or((120u16, 36u16));
    let only = std::env::var("GUINEANOTE_UI_PROFILE_CASE").unwrap_or_default();
    let wanted = |name: &str| only.is_empty() || only.split(',').any(|c| c == name);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    println!("case,operation,samples,p50_ms,p95_ms,max_ms");
    let new_terminal = || Terminal::new(TestBackend::new(width, height)).unwrap();

    let down = plain(KeyCode::Down);
    let page_down = plain(KeyCode::PageDown);
    let page_up = plain(KeyCode::PageUp);
    let right = plain(KeyCode::Right);

    // Many tabs: switching back and forth (F6 / F7) and the tab manager.
    if wanted("tabs") {
        let mut files = Vec::new();
        for i in 0..30 {
            let name = format!("thẻ-số-{i:02} báo cáo tiếng Việt.md");
            files.push(write(root, &name, &markdown(64 * 1024)));
        }
        let mut app = App::new(files, false, config());
        let mut terminal = new_terminal();
        settle(&mut app, &mut terminal);
        sample(
            &mut app,
            &mut terminal,
            "tabs",
            "next_tab_f7",
            &plain(KeyCode::F(7)),
            samples.min(29),
        );
        sample(
            &mut app,
            &mut terminal,
            "tabs",
            "prev_tab_f6",
            &plain(KeyCode::F(6)),
            samples.min(29),
        );
        sample(
            &mut app,
            &mut terminal,
            "tabs",
            "tab_manager_open_close",
            &plain(KeyCode::F(12)),
            samples,
        );
        app.modal = None;
        app.command("tabs");
        draw(&mut app, &mut terminal);
        sample(
            &mut app,
            &mut terminal,
            "tabs",
            "tab_manager_filter_type",
            &plain(KeyCode::Char('a')),
            50,
        );
        app.modal = None;
    }

    // Review views of large data: scrolling.
    let reviews: [(&str, &str, String); 4] = [
        ("review_markdown", "ghi-chú.md", markdown(4 << 20)),
        ("review_json", "dữ-liệu.json", json(40_000)),
        ("review_sql", "truy-vấn.sql", sql(5_000)),
        ("review_csv", "bảng.csv", csv(100_000)),
    ];
    for (case, file, text) in reviews {
        if !wanted(case) {
            continue;
        }
        let path = write(root, file, &text);
        let mut app = App::new(vec![path], false, config());
        let mut terminal = new_terminal();
        settle(&mut app, &mut terminal);
        timed(&mut app, &mut terminal, case, "job_review_tab", |a| {
            a.command("review-tab")
        });
        for _ in 0..3 {
            app.handle(page_down.clone());
        }
        settle(&mut app, &mut terminal);
        sample(&mut app, &mut terminal, case, "down", &down, samples);
        sample(
            &mut app,
            &mut terminal,
            case,
            "page_down",
            &page_down,
            samples,
        );
        sample(&mut app, &mut terminal, case, "page_up", &page_up, samples);
        sample(
            &mut app,
            &mut terminal,
            case,
            "redraw_only",
            &Event::FocusGained,
            samples,
        );
        if case == "review_csv" {
            timed(&mut app, &mut terminal, case, "job_review_table", |a| {
                a.command("source");
                a.command("review-table");
            });
            for _ in 0..3 {
                app.handle(page_down.clone());
            }
            settle(&mut app, &mut terminal);
            sample(
                &mut app,
                &mut terminal,
                "review_table",
                "down",
                &down,
                samples,
            );
            sample(&mut app, &mut terminal, "review_table", "right", &right, 4);
            sample(
                &mut app,
                &mut terminal,
                "review_table",
                "page_down",
                &page_down,
                samples,
            );
            sample(
                &mut app,
                &mut terminal,
                "review_table",
                "page_up",
                &page_up,
                samples,
            );
        }
    }

    // Split view: typing in the source with the review beside it.
    if wanted("split") {
        let path = write(root, "song-song.md", &markdown(256 * 1024));
        let mut app = App::new(vec![path], false, config());
        let mut terminal = new_terminal();
        settle(&mut app, &mut terminal);
        timed(&mut app, &mut terminal, "split", "job_split", |a| {
            a.command("split")
        });
        for _ in 0..10 {
            app.handle(page_down.clone());
        }
        settle(&mut app, &mut terminal);
        sample(
            &mut app,
            &mut terminal,
            "split",
            "type",
            &plain(KeyCode::Char('x')),
            samples,
        );
        sample(&mut app, &mut terminal, "split", "down", &down, samples);
        sample(
            &mut app,
            &mut terminal,
            "split",
            "page_down",
            &page_down,
            samples,
        );
    }

    // AI prompt tab: typing in a long prompt (the bar above it counts
    // variables and tokens).
    if wanted("prompt") {
        let library = root.join("prompts");
        std::fs::create_dir_all(&library).unwrap();
        let mut body =
            String::from("---\nname: tóm-tắt\n---\nTóm tắt {{tài_liệu}} cho {{người_đọc}}.\n\n");
        body.push_str(&markdown(512 * 1024));
        let path = write(&library, "tóm-tắt.prompt.md", &body);
        let mut app = App::new(vec![path], false, config());
        let mut terminal = new_terminal();
        settle(&mut app, &mut terminal);
        let prompt = app.is_prompt_tab(app.active);
        println!("prompt,is_prompt_tab,{prompt},0,0,0");
        for _ in 0..10 {
            app.handle(page_down.clone());
        }
        settle(&mut app, &mut terminal);
        sample(
            &mut app,
            &mut terminal,
            "prompt",
            "type",
            &plain(KeyCode::Char('x')),
            samples,
        );
        sample(
            &mut app,
            &mut terminal,
            "prompt",
            "backspace",
            &plain(KeyCode::Backspace),
            samples,
        );
        sample(&mut app, &mut terminal, "prompt", "down", &down, samples);
    }

    // Find dialog in a 10 MiB file: typing the query.
    if wanted("find") {
        let path = write(root, "lớn.rs", &rust(10 << 20));
        let mut app = App::new(vec![path], false, config());
        let mut terminal = new_terminal();
        settle(&mut app, &mut terminal);
        app.command("find");
        draw(&mut app, &mut terminal);
        let mut durations = Vec::new();
        for c in "compute".chars() {
            let start = Instant::now();
            app.handle(plain(KeyCode::Char(c)));
            draw(&mut app, &mut terminal);
            durations.push(start.elapsed());
            app.poll_jobs();
        }
        durations.sort();
        let max = durations.last().unwrap().as_secs_f64() * 1000.0;
        let p50 = durations[durations.len() / 2].as_secs_f64() * 1000.0;
        println!(
            "find,type_query,{},{p50:.3},{max:.3},{max:.3}",
            durations.len()
        );
        timed(&mut app, &mut terminal, "find", "job_search_10mib", |a| {
            a.handle(plain(KeyCode::Enter));
        });
        sample(
            &mut app,
            &mut terminal,
            "find",
            "next_result_f3",
            &plain(KeyCode::F(3)),
            samples,
        );
    }

    // Large-file view (read-only, reads only the lines on screen).
    if wanted("large") {
        let path = write(
            root,
            "nhật-ký.log",
            &"2026-12-19T10:00:00Z INFO máy chủ đã chạy trên cổng 8080 với tiếng Việt\n"
                .repeat(400_000),
        );
        let mut app = App::new(Vec::new(), false, config());
        let mut terminal = new_terminal();
        settle_empty(&mut app, &mut terminal);
        timed(&mut app, &mut terminal, "large", "job_open_view", |a| {
            a.open_large_view(path, None)
        });
        sample(&mut app, &mut terminal, "large", "down", &down, samples);
        sample(
            &mut app,
            &mut terminal,
            "large",
            "page_down",
            &page_down,
            samples,
        );
        sample(
            &mut app,
            &mut terminal,
            "large",
            "page_up",
            &page_up,
            samples,
        );
        sample(
            &mut app,
            &mut terminal,
            "large",
            "ctrl_end",
            &key(KeyCode::End, KeyModifiers::CONTROL),
            20,
        );
    }

    // F2 actions list and the open dialog over a folder of 3,000 files.
    if wanted("dialogs") {
        let folder = root.join("thư-mục");
        std::fs::create_dir_all(&folder).unwrap();
        for i in 0..3000 {
            std::fs::write(folder.join(format!("tài-liệu-{i:04}.md")), "x").unwrap();
        }
        let path = write(&folder, "a.md", "# a\n");
        let mut app = App::new(vec![path], false, config());
        let mut terminal = new_terminal();
        settle(&mut app, &mut terminal);
        timed(
            &mut app,
            &mut terminal,
            "dialogs",
            "job_open_dialog_3000",
            |a| a.command("open"),
        );
        sample(
            &mut app,
            &mut terminal,
            "dialogs",
            "open_dialog_down",
            &down,
            samples,
        );
        sample(
            &mut app,
            &mut terminal,
            "dialogs",
            "open_dialog_type",
            &plain(KeyCode::Char('1')),
            3,
        );
        app.modal = None;
        app.command("commands");
        draw(&mut app, &mut terminal);
        sample(
            &mut app,
            &mut terminal,
            "dialogs",
            "f2_down",
            &down,
            samples,
        );
        sample(
            &mut app,
            &mut terminal,
            "dialogs",
            "f2_type",
            &plain(KeyCode::Char('s')),
            3,
        );
        app.modal = None;
        app.command("help");
        draw(&mut app, &mut terminal);
        sample(
            &mut app,
            &mut terminal,
            "dialogs",
            "help_page_down",
            &page_down,
            samples,
        );
        app.modal = None;
    }
}

fn settle_empty(app: &mut App, terminal: &mut Terminal<TestBackend>) {
    for _ in 0..3 {
        draw(app, terminal);
        app.poll_jobs();
    }
}
