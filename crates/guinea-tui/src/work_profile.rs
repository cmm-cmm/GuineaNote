//! Background work profile: search scans, tab compares and review renders on
//! large inputs, timed as the workers run them. Run with
//! `cargo test -p guinea-tui --release work_profile -- --ignored --nocapture`.
//! `GUINEANOTE_WORK_PROFILE_RUNS` (default 5) sets runs per job and
//! `GUINEANOTE_WORK_PROFILE_ONLY` (`open`, `search`, `compare`, `review`,
//! comma separated) and `GUINEANOTE_WORK_PROFILE_CASE` (case names, comma
//! separated) narrow the run. Output is CSV:
//! `job,case,runs,p50_ms,max_ms,result`.
use crate::compare::{Request, Side, compare};
use crate::i18n::Locale;
use guinea_core::{Document, SearchOptions};
use guinea_syntax::Language;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

fn rust(bytes: usize) -> String {
    let block = "/// Vietnamese: tiếng Việt có dấu, Nguyễn Văn A\n\
                 pub fn compute(values: &[u64], limit: usize) -> Option<u64> {\n\
                 \tlet mut total = 0u64; // running sum\n\
                 \tfor (index, value) in values.iter().enumerate() {\n\
                 \t\tif index >= limit { break; }\n\
                 \t\ttotal = total.wrapping_add(*value * 31 + 0x2f);\n\
                 \t}\n\
                 \tSome(total)\n\
                 }\n\n";
    let mut text = String::with_capacity(bytes + block.len());
    let mut n = 0;
    while text.len() < bytes {
        text.push_str(&block.replace("compute", &format!("compute_{n}")));
        n += 1;
    }
    text
}

fn markdown(bytes: usize) -> String {
    let block = "## Heading with `code` and **bold**\n\n\
                 Một đoạn văn tiếng Việt dài, có *nhấn mạnh* và [liên kết](https://example.com). \
                 The quick brown fox jumps over the lazy dog again and again.\n\n\
                 - item one\n- item two with `inline`\n\n\
                 | Tên | Số |\n| --- | ---: |\n| Nguyễn | 12 |\n\n\
                 ```rust\nfn main() { println!(\"hi\"); }\n```\n\n";
    block.repeat(bytes / block.len() + 1)
}

fn json(bytes: usize) -> String {
    let unit =
        "  {\"id\": 12345, \"name\": \"Nguyễn Văn A\", \"tags\": [\"a\", \"b\"], \"ok\": true},\n";
    let mut text = String::from("[\n");
    text.push_str(&unit.repeat(bytes / unit.len() + 1));
    text.push_str("  null\n]\n");
    text
}

fn csv(bytes: usize) -> String {
    let mut text = String::from("id,name,city,amount\n");
    let mut n = 0;
    while text.len() < bytes {
        text.push_str(&format!(
            "{n},Nguyễn Văn {n},Hà Nội,{}.{:02}\n",
            n * 7 % 1000,
            n % 100
        ));
        n += 1;
    }
    text
}

/// A SQL script: schema, queries and a dump of single-row and batched inserts.
fn sql(bytes: usize) -> String {
    let mut text = String::from(
        "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT NOT NULL, city TEXT, amount NUMERIC(10, 2));\n\
         CREATE TABLE orders (id INTEGER PRIMARY KEY, user_id INTEGER REFERENCES users(id), total REAL);\n",
    );
    let mut n = 0;
    while text.len() < bytes {
        if n % 50 == 0 {
            text.push_str(&format!(
                "SELECT u.name, count(o.id) AS orders, sum(o.total) AS spent FROM users u \
                 LEFT JOIN orders o ON o.user_id = u.id WHERE u.amount > {n} GROUP BY u.name ORDER BY spent DESC LIMIT 10;\n"
            ));
            text.push_str("INSERT INTO orders (id, user_id, total) VALUES\n");
            for k in 0..20 {
                text.push_str(&format!(
                    "  ({}, {n}, {k}.5){}\n",
                    n * 20 + k,
                    if k < 19 { "," } else { ";" }
                ));
            }
        }
        text.push_str(&format!(
            "INSERT INTO users (id, name, city, amount) VALUES ({n}, 'Nguyễn Văn {n}', 'Hà Nội', {}.{:02});\n",
            n * 7 % 1000,
            n % 100
        ));
        n += 1;
    }
    text
}

fn time(runs: usize, mut job: impl FnMut() -> String) -> (f64, f64, String) {
    let mut samples = Vec::new();
    let mut result = String::new();
    for _ in 0..runs {
        let start = Instant::now();
        result = job();
        samples.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    samples.sort_by(f64::total_cmp);
    (
        samples[samples.len() / 2],
        samples[samples.len() - 1],
        result,
    )
}

fn side(id: u64, name: &str, text: &str) -> (Side, guinea_core::ContentSnapshot) {
    (
        Side {
            id,
            revision: 0,
            name: name.into(),
        },
        Document::from_text(text).snapshot_buffer(),
    )
}

#[test]
#[ignore = "profile; run explicitly with --ignored --nocapture"]
fn work_profile() {
    let runs = std::env::var("GUINEANOTE_WORK_PROFILE_RUNS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(5usize)
        .max(1);
    let only = std::env::var("GUINEANOTE_WORK_PROFILE_ONLY").unwrap_or_default();
    let wanted = |job: &str| only.is_empty() || only.split(',').any(|j| j == job);
    let case_filter = std::env::var("GUINEANOTE_WORK_PROFILE_CASE").unwrap_or_default();
    let case_wanted =
        |case: &str| case_filter.is_empty() || case_filter.split(',').any(|c| c == case);
    println!("job,case,runs,p50_ms,max_ms,result");
    let row = |job: &str, case: &str, timing: &dyn Fn() -> (f64, f64, String)| {
        if case_wanted(case) {
            let (p50, max, result) = timing();
            println!("{job},{case},{runs},{p50:.3},{max:.3},{result}");
        }
    };
    if wanted("open") {
        let lf = rust(8 << 20);
        let crlf = lf.replace('\n', "\r\n");
        for (case, text) in [("lf", &lf), ("crlf", &crlf)] {
            row("open", case, &|| {
                time(runs, || {
                    let doc = Document::from_text(text);
                    format!("{:?}", doc.line_ending())
                })
            });
        }
    }
    if wanted("search") {
        let text = rust(10 << 20);
        let plain = SearchOptions::default();
        let cases: [(&str, &str, SearchOptions); 6] = [
            ("literal", "total", plain),
            (
                "ignore-case",
                "TOTAL",
                SearchOptions {
                    ignore_case: true,
                    ..plain
                },
            ),
            (
                "whole-word",
                "total",
                SearchOptions {
                    whole_word: true,
                    ..plain
                },
            ),
            (
                "regex",
                r"total\.\w+",
                SearchOptions {
                    regex: true,
                    ..plain
                },
            ),
            ("vietnamese", "Nguyễn", plain),
            (
                "vietnamese-ignore-case",
                "nguyễn văn",
                SearchOptions {
                    ignore_case: true,
                    ..plain
                },
            ),
        ];
        for (case, query, options) in cases {
            row("search", case, &|| {
                time(runs, || {
                    let (total, page) = crate::search::profile_scan(&text, query, options);
                    format!("{total} matches/{page} shown")
                })
            });
        }
    }
    if wanted("compare") {
        let a = rust(8 << 20);
        let mut lines: Vec<&str> = a.lines().collect();
        let edited: Vec<String> = (0..lines.len())
            .step_by(997)
            .map(|i| format!("{} // edited", lines[i]))
            .collect();
        for (n, i) in (0..lines.len()).step_by(997).enumerate() {
            lines[i] = &edited[n];
        }
        let b = lines.join("\n") + "\n";
        for (case, left, right) in [("identical", &a, &a), ("scattered-edits", &a, &b)] {
            let request = Request {
                a: side(1, "a.rs", left),
                b: side(2, "b.rs", right),
                locale: Locale::En,
            };
            row("compare", case, &|| {
                time(runs, || {
                    let outcome = compare(&request, &AtomicBool::new(false)).unwrap();
                    format!("{} changes", outcome.diff.changes)
                })
            });
        }
    }
    if wanted("review") {
        for (case, text, language) in [
            ("markdown", markdown(4 << 20), Language::Markdown),
            ("json", json(4 << 20), Language::Json),
            ("csv", csv(4 << 20), Language::Csv),
            ("sql", sql(4 << 20), Language::Sql),
        ] {
            row("review", case, &|| {
                time(runs, || {
                    format!(
                        "{} lines",
                        crate::review::profile_render(&text, language, 100)
                    )
                })
            });
        }
    }
}
