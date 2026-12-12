//! Application-side frame profile: one key handled plus one full frame drawn
//! into a Ratatui `TestBackend`. Excludes terminal transport and paint, so it
//! isolates the editor's own per-interaction cost. Ignored by default:
//!
//! ```sh
//! cargo test -p guinea-tui --release frame_profile -- --ignored --nocapture
//! ```
//!
//! `GUINEANOTE_FRAME_PROFILE_SAMPLES` changes the samples per operation,
//! `GUINEANOTE_FRAME_PROFILE_CASE` (`rust`, `markdown`, `minified`, comma
//! separated) and `GUINEANOTE_FRAME_PROFILE_WRAP` (`on`/`off`) narrow the run.
use crate::{app::App, config::Config};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use guinea_core::TextBuffer;
use ratatui::{Terminal, backend::TestBackend};
use std::time::{Duration, Instant};

fn key(code: KeyCode, modifiers: KeyModifiers) -> Event {
    Event::Key(KeyEvent::new(code, modifiers))
}

fn settle(app: &mut App, terminal: &mut Terminal<TestBackend>) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        terminal
            .draw(|f| crate::workspace_render::draw(f, app))
            .unwrap();
        app.poll_jobs();
        if !app.busy() && app.document().buffer().len_bytes() > 0 {
            terminal
                .draw(|f| crate::workspace_render::draw(f, app))
                .unwrap();
            return;
        }
        assert!(Instant::now() < deadline, "jobs did not settle");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn corpus(name: &str, bytes: usize) -> String {
    match name {
        "rust" => {
            let block = "/// Vietnamese: tiếng Việt có dấu, emoji 👩‍💻\n\
                         pub fn compute(values: &[u64], limit: usize) -> Option<u64> {\n\
                         \tlet mut total = 0u64; // running sum\n\
                         \tfor (index, value) in values.iter().enumerate() {\n\
                         \t\tif index >= limit { break; }\n\
                         \t\ttotal = total.wrapping_add(*value * 31 + 0x2f);\n\
                         \t}\n\
                         \tlet message = \"done: {total}\"; /* block */\n\
                         \tSome(total)\n\
                         }\n\n";
            block.repeat(bytes / block.len() + 1)
        }
        "markdown" => {
            let block = "## Heading with `code` and **bold**\n\n\
                         Một đoạn văn tiếng Việt dài, có *nhấn mạnh* và [liên kết](https://example.com). \
                         The quick brown fox jumps over the lazy dog again and again.\n\n\
                         - item one\n- item two with `inline`\n\n\
                         ```rust\nfn main() { println!(\"hi\"); }\n```\n\n";
            block.repeat(bytes / block.len() + 1)
        }
        "minified" => {
            let unit =
                "{\"id\":12345,\"name\":\"Nguyễn Văn A\",\"tags\":[\"a\",\"b\"],\"ok\":true},";
            format!("[{}]\n", unit.repeat(bytes / unit.len() + 1))
        }
        _ => unreachable!(),
    }
}

struct Stats {
    p50: f64,
    p95: f64,
    max: f64,
}

fn stats(mut samples: Vec<Duration>) -> Stats {
    samples.sort();
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    let n = samples.len();
    Stats {
        p50: ms(samples[n / 2]),
        p95: ms(samples[(n * 95 / 100).min(n - 1)]),
        max: ms(samples[n - 1]),
    }
}

#[test]
#[ignore = "manual profile; run with --release --ignored --nocapture"]
fn frame_profile() {
    let samples: usize = std::env::var("GUINEANOTE_FRAME_PROFILE_SAMPLES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(200);
    let dir = tempfile::tempdir().unwrap();
    println!("corpus,wrap,operation,samples,p50_ms,p95_ms,max_ms");
    let cases = [
        ("rust", "sample.rs", 10 * 1024 * 1024),
        ("markdown", "sample.md", 1024 * 1024),
        ("minified", "sample.json", 1024 * 1024),
    ];
    let only = std::env::var("GUINEANOTE_FRAME_PROFILE_CASE").unwrap_or_default();
    for (name, file, bytes) in cases {
        if !only.is_empty() && !only.split(',').any(|c| c == name) {
            continue;
        }
        let path = dir.path().join(file);
        std::fs::write(&path, corpus(name, bytes)).unwrap();
        let wraps: &[bool] = match std::env::var("GUINEANOTE_FRAME_PROFILE_WRAP").as_deref() {
            Ok("on") => &[true],
            Ok("off") => &[false],
            _ => &[false, true],
        };
        for &wrap in wraps {
            let config = Config {
                session: false,
                recovery: false,
                wrap,
                large_file_warning_bytes: u64::MAX,
                ..Config::default()
            };
            let opened = Instant::now();
            let mut app = App::new(vec![path.clone()], false, config);
            let mut terminal = Terminal::new(TestBackend::new(200, 50)).unwrap();
            settle(&mut app, &mut terminal);
            let open_ms = opened.elapsed().as_secs_f64() * 1000.0;
            println!(
                "{name},{wrap},job_open_to_first_frame,1,{open_ms:.3},{open_ms:.3},{open_ms:.3}"
            );
            // Move into the middle of the document first: 20 pages down, or
            // 5,000 graphemes into the single minified line.
            if name == "minified" {
                app.handle(key(KeyCode::Home, KeyModifiers::CONTROL));
                for _ in 0..5000 {
                    app.handle(key(KeyCode::Right, KeyModifiers::NONE));
                }
            } else {
                for _ in 0..20 {
                    app.handle(key(KeyCode::PageDown, KeyModifiers::NONE));
                }
            }
            settle(&mut app, &mut terminal);
            let ops: &[(&str, Event)] = &[
                ("type", key(KeyCode::Char('x'), KeyModifiers::NONE)),
                ("backspace", key(KeyCode::Backspace, KeyModifiers::NONE)),
                ("right", key(KeyCode::Right, KeyModifiers::NONE)),
                ("down", key(KeyCode::Down, KeyModifiers::NONE)),
                ("up", key(KeyCode::Up, KeyModifiers::NONE)),
                ("page_down", key(KeyCode::PageDown, KeyModifiers::NONE)),
                ("page_up", key(KeyCode::PageUp, KeyModifiers::NONE)),
                ("end", key(KeyCode::End, KeyModifiers::NONE)),
                ("home", key(KeyCode::Home, KeyModifiers::NONE)),
                ("redraw_only", Event::FocusGained),
            ];
            for (op, event) in ops {
                let mut durations = Vec::with_capacity(samples);
                for _ in 0..samples {
                    let start = Instant::now();
                    if !matches!(event, Event::FocusGained) {
                        app.handle(event.clone());
                    }
                    terminal
                        .draw(|f| crate::workspace_render::draw(f, &mut app))
                        .unwrap();
                    durations.push(start.elapsed());
                    app.poll_jobs();
                }
                let s = stats(durations);
                println!(
                    "{name},{wrap},{op},{samples},{:.3},{:.3},{:.3}",
                    s.p50, s.p95, s.max
                );
            }
            if !wrap {
                for command in ["review-tab", "source", "sort-lines", "undo"] {
                    let start = Instant::now();
                    app.command(command);
                    settle(&mut app, &mut terminal);
                    if command == "review-tab" {
                        let deadline = Instant::now() + Duration::from_secs(60);
                        while !app.tabs[app.active].review.ready()
                            || app.tabs[app.active].review.busy()
                        {
                            app.poll_jobs();
                            terminal
                                .draw(|f| crate::workspace_render::draw(f, &mut app))
                                .unwrap();
                            assert!(Instant::now() < deadline, "review did not settle");
                            std::thread::sleep(Duration::from_millis(1));
                        }
                    }
                    let ms = start.elapsed().as_secs_f64() * 1000.0;
                    println!("{name},{wrap},job_{command},1,{ms:.3},{ms:.3},{ms:.3}");
                }
            }
        }
    }
}
