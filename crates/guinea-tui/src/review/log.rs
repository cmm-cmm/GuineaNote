//! Log review: how many lines of each level, the time span, the errors and
//! warnings as a list to jump to (Alt+M), and the log itself with the
//! timestamp dimmed and the level of every line in its colour. Stack traces
//! and other continuation lines take the level of the line they belong to.
use super::structured::summary_card;
use super::{OutlineEntry, Writer};
use crate::{i18n::Locale, render::safe, theme::Theme, workspace_render::clipped};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

/// Problems listed (and given outline entries) before "… +n".
const MAX_LISTED: usize = 300;
/// Bytes of a line searched for a timestamp and a level.
const PREFIX: usize = 160;

fn fg(color: Color) -> Style {
    Style::default().fg(color)
}

fn bold(color: Color) -> Style {
    fg(color).add_modifier(Modifier::BOLD)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Level {
    Fatal,
    Error,
    Warn,
    Info,
    Debug,
}

impl Level {
    const ALL: [Level; 5] = [
        Level::Fatal,
        Level::Error,
        Level::Warn,
        Level::Info,
        Level::Debug,
    ];

    fn name(self) -> &'static str {
        match self {
            Level::Fatal => "FATAL",
            Level::Error => "ERROR",
            Level::Warn => "WARN",
            Level::Info => "INFO",
            Level::Debug => "DEBUG",
        }
    }

    fn color(self, theme: Theme) -> Color {
        match self {
            Level::Fatal | Level::Error => theme.danger,
            Level::Warn => theme.warm,
            Level::Info => theme.key,
            Level::Debug => theme.muted,
        }
    }

    fn of(word: &str) -> Option<Level> {
        let upper = word.to_ascii_uppercase();
        Some(match upper.as_str() {
            "FATAL" | "CRITICAL" | "CRIT" | "EMERG" | "EMERGENCY" | "ALERT" | "PANIC" => {
                Level::Fatal
            }
            "ERROR" | "ERR" | "SEVERE" | "FAIL" | "FAILED" | "E" => Level::Error,
            "WARN" | "WARNING" | "W" => Level::Warn,
            "INFO" | "NOTICE" | "I" => Level::Info,
            "DEBUG" | "TRACE" | "VERBOSE" | "FINE" | "FINER" | "FINEST" | "D" | "V" => Level::Debug,
            _ => return None,
        })
    }
}

/// The parts of one log line.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Parsed {
    /// Byte range of a leading timestamp.
    pub time: Option<std::ops::Range<usize>>,
    /// Level and the byte range of its word.
    pub level: Option<(Level, std::ops::Range<usize>)>,
}

fn digits(b: &[u8], at: usize, n: usize) -> bool {
    b.len() >= at + n && b[at..at + n].iter().all(u8::is_ascii_digit)
}

/// `2026-12-19T08:00:01.123Z`, `2026/12/19 08:00:01`, `19/Dec/2026:08:00:01`,
/// `Dec 19 08:00:01`, `08:00:01.5`: the timestamp's end when one starts at `at`.
fn time_at(b: &[u8], at: usize) -> Option<usize> {
    let clock = |at: usize| -> Option<usize> {
        if digits(b, at, 2) && b.get(at + 2) == Some(&b':') && digits(b, at + 3, 2) {
            let mut end = at + 5;
            if b.get(end) == Some(&b':') && digits(b, end + 1, 2) {
                end += 3;
            }
            if matches!(b.get(end), Some(b'.' | b',')) && digits(b, end + 1, 1) {
                end += 1;
                while b.get(end).is_some_and(u8::is_ascii_digit) {
                    end += 1;
                }
            }
            // Zone: `Z`, `+07:00`, `+0700`, ` +0000`.
            if b.get(end) == Some(&b'Z') {
                end += 1;
            } else if matches!(b.get(end), Some(b'+' | b'-')) && digits(b, end + 1, 2) {
                end += 3;
                if b.get(end) == Some(&b':') {
                    end += 1;
                }
                if digits(b, end, 2) {
                    end += 2;
                }
            } else if b.get(end) == Some(&b' ')
                && matches!(b.get(end + 1), Some(b'+' | b'-'))
                && digits(b, end + 2, 2)
            {
                if digits(b, end + 4, 2) {
                    end += 6;
                } else if b.get(end + 4) == Some(&b':') && digits(b, end + 5, 2) {
                    end += 7;
                }
            }
            Some(end)
        } else {
            None
        }
    };
    // ISO date, with `-` or `/`.
    if digits(b, at, 4)
        && matches!(b.get(at + 4), Some(b'-' | b'/'))
        && digits(b, at + 5, 2)
        && b.get(at + 7) == b.get(at + 4)
        && digits(b, at + 8, 2)
    {
        if matches!(b.get(at + 10), Some(b'T' | b' ' | b'_'))
            && let Some(end) = clock(at + 11)
        {
            return Some(end);
        }
        return Some(at + 10);
    }
    // Common log format: `19/Dec/2026:08:00:01 +0000`.
    if digits(b, at, 2)
        && b.get(at + 2) == Some(&b'/')
        && b.get(at + 3..at + 6)
            .is_some_and(|m| m.iter().all(u8::is_ascii_alphabetic))
        && b.get(at + 6) == Some(&b'/')
        && digits(b, at + 7, 4)
        && b.get(at + 11) == Some(&b':')
    {
        return clock(at + 12);
    }
    // Syslog: `Dec 19 08:00:01`.
    if b.get(at..at + 3)
        .is_some_and(|m| m.iter().all(u8::is_ascii_alphabetic))
        && b.get(at + 3) == Some(&b' ')
    {
        let day = if b.get(at + 4) == Some(&b' ') {
            at + 5
        } else {
            at + 4
        };
        if digits(b, day, 1) {
            let after = if digits(b, day, 2) { day + 2 } else { day + 1 };
            if b.get(after) == Some(&b' ') {
                return clock(after + 1);
            }
        }
        return None;
    }
    // Clock only.
    clock(at)
}

/// Timestamp and level of a line, looked for in its first bytes.
pub(super) fn parse(line: &str) -> Parsed {
    let b = line.as_bytes();
    let limit = b.len().min(PREFIX);
    let mut parsed = Parsed::default();
    // The timestamp opens the line, maybe after `[` or a bracketed field.
    let start = b
        .iter()
        .take(limit)
        .position(|c| !matches!(c, b' ' | b'\t' | b'['));
    if let Some(start) = start
        && let Some(end) = time_at(b, start)
    {
        parsed.time = Some(start..end.min(b.len()));
    }
    // A level word: upper case (`ERROR`), bracketed (`[error]`, `<warn>`),
    // or a field value (`level=error`, `"level":"warn"`, `severity: info`).
    let mut i = parsed.time.as_ref().map_or(0, |t| t.end);
    while i < limit {
        if !b[i].is_ascii_alphabetic() {
            i += 1;
            continue;
        }
        let begin = i;
        while i < b.len() && b[i].is_ascii_alphabetic() {
            i += 1;
        }
        let word = &line[begin..i];
        let Some(level) = Level::of(word) else {
            continue;
        };
        let before = begin.checked_sub(1).map(|p| b[p]);
        let after = b.get(i).copied();
        let single = word.len() == 1;
        // `E`, `W`, `I`, `D` only in the Android/glog style `E/Tag` or ` E `
        // after a timestamp.
        if single {
            let glog =
                parsed.time.is_some() && before == Some(b' ') && matches!(after, Some(b' ' | b'/'));
            if glog && word.chars().all(|c| c.is_ascii_uppercase()) {
                parsed.level = Some((level, begin..i));
                break;
            }
            continue;
        }
        let upper = word.bytes().all(|c| c.is_ascii_uppercase());
        let bracketed = matches!(before, Some(b'[' | b'<' | b'(' | b'|'))
            && matches!(after, Some(b']' | b'>' | b')' | b'|' | b':'));
        let field = matches!(before, Some(b'=' | b'"' | b'\''))
            || (before == Some(b' ') && begin >= 2 && b[begin - 2] == b':');
        if upper || bracketed || field {
            parsed.level = Some((level, begin..i));
            break;
        }
    }
    parsed
}

/// A stack frame or wrapped message: belongs to the line above.
fn continuation(line: &str) -> bool {
    line.starts_with([' ', '\t'])
        || line.starts_with("at ")
        || line.starts_with("Caused by")
        || line.starts_with("Traceback")
        || line.starts_with("...")
}

fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub(super) fn render(writer: &mut Writer, text: &str, theme: Theme) {
    let locale = writer.locale;
    let vi = locale == Locale::Vi;
    // Pass 1: levels, problems and the time span.
    let mut counts = [0usize; 5];
    let mut first_time: Option<&str> = None;
    let mut last_time: Option<&str> = None;
    let mut problems: Vec<(usize, Level)> = Vec::new();
    let mut problem_count = 0;
    let mut current: Option<Level> = None;
    let mut total = 0;
    let mut levels: Vec<Option<Level>> = Vec::new();
    let mut timed = false;
    for (n, line) in text.lines().enumerate() {
        total += 1;
        let parsed = parse(line);
        // In a log whose entries start with a time, a line without one
        // (an exception name, a wrapped message) belongs to the entry above.
        let follows = continuation(line)
            || line.trim().is_empty()
            || (timed && parsed.time.is_none() && parsed.level.is_none());
        timed |= parsed.time.is_some();
        if let Some(time) = &parsed.time {
            let stamp = &line[time.clone()];
            first_time.get_or_insert(stamp);
            last_time = Some(stamp);
        }
        let level = match parsed.level {
            Some((level, _)) => {
                counts[level as usize] += 1;
                if level <= Level::Warn {
                    problem_count += 1;
                    if problems.len() < MAX_LISTED {
                        problems.push((n, level));
                    }
                }
                Some(level)
            }
            None if follows => current,
            None => None,
        };
        if parsed.level.is_some() || !follows {
            current = level;
        }
        if levels.len() < 1_000_000 {
            levels.push(level);
        }
    }
    let badge = if vi {
        format!("Log · {} dòng", thousands(total))
    } else {
        format!("Log · {} lines", thousands(total))
    };
    let mut detail: Vec<String> = Level::ALL
        .iter()
        .filter(|l| counts[**l as usize] > 0)
        .map(|l| format!("{} {}", thousands(counts[*l as usize]), l.name()))
        .collect();
    if let (Some(a), Some(b)) = (first_time, last_time) {
        detail.push(if a == b {
            a.to_string()
        } else {
            format!("{a} → {b}")
        });
    }
    summary_card(writer, &badge, &detail.join(" · "), theme.accent, theme);

    // Level bars.
    let tagged: usize = counts.iter().sum();
    if tagged > 0 {
        let bar_room = writer.width.saturating_sub(24).min(48);
        let most = counts.iter().copied().max().unwrap_or(1).max(1);
        for level in Level::ALL {
            let count = counts[level as usize];
            if count == 0 {
                continue;
            }
            let bar = (count * bar_room).div_ceil(most).max(1);
            let percent = count * 100 / tagged.max(1);
            writer.row(Line::from(vec![
                Span::styled(format!(" {:<6}", level.name()), bold(level.color(theme))),
                Span::styled(format!("{:>9} ", thousands(count)), fg(theme.text)),
                Span::styled(format!("{percent:>3}% "), fg(theme.muted)),
                Span::styled("█".repeat(bar), fg(level.color(theme))),
            ]));
        }
    }

    // Problems, newest last, each jumps to its line below.
    let mut problem_rows: Vec<(usize, Level, usize)> = Vec::new();
    if problem_count > 0 {
        writer.blank();
        writer.row(Line::styled(
            if vi {
                format!("Lỗi và cảnh báo · {}", thousands(problem_count))
            } else {
                format!("Errors and warnings · {}", thousands(problem_count))
            },
            bold(theme.accent),
        ));
        let lines: Vec<&str> = if problems.is_empty() {
            vec![]
        } else {
            text.lines().collect()
        };
        let gutter = (problems.last().map_or(1, |p| p.0 + 1)).to_string().len();
        for &(n, level) in &problems {
            let line = lines.get(n).copied().unwrap_or("");
            let parsed = parse(line);
            let message = parsed
                .level
                .as_ref()
                .map_or(line, |(_, range)| &line[range.end..])
                .trim_start_matches([']', '>', ')', '|', ':', ' ', '"', '\''])
                .trim();
            let room = writer.width.saturating_sub(gutter + 10);
            problem_rows.push((n, level, writer.lines.len()));
            writer.row(Line::from(vec![
                Span::styled(format!(" {:>gutter$} ", n + 1), fg(theme.muted)),
                Span::styled(
                    format!(" {:<5} ", level.name()),
                    Style::default()
                        .fg(theme.canvas)
                        .bg(level.color(theme))
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(" "),
                Span::styled(clipped(message, room), fg(theme.text)),
            ]));
        }
        if problem_count > problems.len() {
            writer.row(Line::styled(
                format!(" … +{}", thousands(problem_count - problems.len())),
                fg(theme.muted),
            ));
        }
    }

    // The log.
    writer.blank();
    writer.row(Line::styled(
        if vi { "Nội dung log" } else { "Log lines" }.to_string(),
        bold(theme.accent),
    ));
    let gutter = total.max(1).to_string().len();
    let mut rows_of_problems = Vec::new();
    let mut next_problem = 0;
    for (n, raw) in text.lines().enumerate() {
        if writer.full() {
            break;
        }
        writer.mark_source(n);
        if problems.get(next_problem).is_some_and(|p| p.0 == n) {
            rows_of_problems.push(writer.lines.len());
            next_problem += 1;
        }
        let line = safe(&raw.strip_suffix('\r').unwrap_or(raw).replace('\t', "    "));
        let parsed = parse(&line);
        let level = levels.get(n).copied().flatten();
        writer.push(&format!("{:>gutter$} ", n + 1), fg(theme.faint));
        let body = match level {
            Some(Level::Fatal | Level::Error) => fg(theme.danger),
            Some(Level::Warn) => fg(theme.warm),
            Some(Level::Debug) => fg(theme.muted),
            _ => fg(theme.text),
        };
        let mut at = 0;
        if let Some(time) = &parsed.time {
            writer.push(&line[..time.end], fg(theme.secondary));
            at = time.end;
        }
        if let Some((lvl, range)) = &parsed.level
            && range.start >= at
        {
            writer.push(&line[at..range.start], body);
            writer.push(&line[range.clone()], bold(lvl.color(theme)));
            at = range.end;
        }
        writer.push(&line[at..], body);
        writer.newline();
    }
    // Outline: the sections, then every listed problem at its log line.
    writer.outline.push(OutlineEntry {
        level: 1,
        title: if vi {
            "Lỗi và cảnh báo"
        } else {
            "Errors and warnings"
        }
        .to_string(),
        row: problem_rows.first().map_or(0, |p| p.2),
        column: None,
    });
    for (i, &(n, level, _)) in problem_rows.iter().enumerate() {
        let row = rows_of_problems
            .get(i)
            .copied()
            .unwrap_or(problem_rows[i].2);
        writer.outline.push(OutlineEntry {
            level: 2,
            title: format!(
                "{} · {}",
                level.name(),
                if vi {
                    format!("dòng {}", n + 1)
                } else {
                    format!("line {}", n + 1)
                }
            ),
            row,
            column: None,
        });
    }
    if problem_rows.is_empty() {
        writer.outline.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(line: &str) -> Option<Level> {
        parse(line).level.map(|(l, _)| l)
    }

    fn time(line: &str) -> Option<&str> {
        parse(line).time.map(|t| &line[t])
    }

    #[test]
    fn levels_and_timestamps_of_common_log_formats() {
        let cases: &[(&str, Option<&str>, Option<Level>)] = &[
            (
                "2026-12-19T08:00:01.123Z ERROR db: timeout",
                Some("2026-12-19T08:00:01.123Z"),
                Some(Level::Error),
            ),
            (
                "2026-12-19 08:00:01,5 [main] WARN  app - slow",
                Some("2026-12-19 08:00:01,5"),
                Some(Level::Warn),
            ),
            (
                "[2026-12-19 08:00:01 +07:00] [info] ready",
                Some("2026-12-19 08:00:01 +07:00"),
                Some(Level::Info),
            ),
            (
                "Dec 19 08:00:01 host sshd[42]: error: auth failed",
                Some("Dec 19 08:00:01"),
                Some(Level::Error),
            ),
            (
                "127.0.0.1 - - [19/Dec/2026:08:00:01 +0000] \"GET / HTTP/1.1\" 200",
                None,
                None,
            ),
            ("level=debug msg=\"cache hit\"", None, Some(Level::Debug)),
            (
                "{\"level\":\"warn\",\"msg\":\"disk 91%\"}",
                None,
                Some(Level::Warn),
            ),
            (
                "12-19 08:00:01.000  123  456 E/Camera: open failed",
                None,
                None,
            ),
            (
                "08:00:01 E camera open failed",
                Some("08:00:01"),
                Some(Level::Error),
            ),
            ("No error occurred, information only", None, None),
            ("FATAL: out of memory", None, Some(Level::Fatal)),
        ];
        for (line, want_time, want_level) in cases {
            assert_eq!(time(line), *want_time, "{line}");
            assert_eq!(level(line), *want_level, "{line}");
        }
        assert_eq!(
            time("19/Dec/2026:08:00:01 +0000 GET"),
            Some("19/Dec/2026:08:00:01 +0000")
        );
    }

    #[test]
    fn continuation_lines_take_the_level_of_their_entry() {
        let text = "2026-12-19 08:00:00 INFO start\n\
                    2026-12-19 08:00:01 ERROR boom\n\
                    java.io.IOException: closed\n\
                    \tat app.main(Main.java:1)\n\
                    Caused by: x\n\
                    2026-12-19 08:00:02 INFO done\n";
        let mut writer = Writer::new(80, Locale::En);
        render(&mut writer, text, Theme::new(false));
        let flat: Vec<String> = writer
            .lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect();
        assert!(flat[0].contains("Log · 6 lines"), "{flat:?}");
        assert!(
            !flat.iter().any(|l| l.contains('\u{fffd}')),
            "tabs are expanded"
        );
        assert!(flat[1].contains("1 ERROR · 2 INFO · 2026-12-19 08:00:00 → 2026-12-19 08:00:02"));
        let danger = Theme::new(false).danger;
        let trace = writer
            .lines
            .iter()
            .find(|l| l.spans.iter().any(|s| s.content.contains("Main.java")))
            .unwrap();
        assert!(
            trace
                .spans
                .iter()
                .any(|s| s.content.contains("Main.java") && s.style.fg == Some(danger))
        );
        let exception = writer
            .lines
            .iter()
            .find(|l| l.spans.iter().any(|s| s.content.contains("IOException")))
            .unwrap();
        assert!(
            exception
                .spans
                .iter()
                .any(|s| s.content.contains("IOException") && s.style.fg == Some(danger))
        );
        assert_eq!(writer.outline.len(), 2, "section and one error");
        let error_row = writer.outline[1].row;
        assert!(
            flat[error_row].contains("ERROR boom"),
            "{}",
            flat[error_row]
        );
    }
}
