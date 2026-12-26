//! What the view of a local AI answer says while it streams: the steps the
//! model goes through, a loading bar that moves without jumping, how long it
//! has taken, and, until the first word comes, a card with what was sent.
//!
//! A terminal moves things a whole cell at a time, which looks rough at any
//! frame rate. The bar therefore never moves cells: it is one unbroken line
//! whose colours change, a soft light around a centre with a fraction of a
//! cell. Without 24-bit colour the light is a solid piece whose ends move by
//! half cells.
use crate::app::{group_digits, local_ai::size_text};
use crate::i18n::Locale;
use crate::theme::Theme;
use crate::workspace_render::clipped;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use std::time::Duration;

/// The time between two frames of the bar. A little under two ticks of the
/// Windows timer (15.6 ms): waiting any longer than that would skip to the
/// third tick now and then, and an uneven pace shows more than a slow one.
pub(crate) const FRAME: Duration = Duration::from_millis(30);

/// What a streaming answer is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AiPhase {
    /// Sent; no word back yet: the server loads the model or reads the prompt.
    Waiting,
    /// The model is thinking (hidden).
    Thinking,
    /// The answer is arriving.
    Answering,
}

/// The state of the answer streaming into a tab, as the view shows it.
#[derive(Debug, Clone)]
pub(crate) struct Activity {
    pub phase: AiPhase,
    pub elapsed: Duration,
    /// The part of the prompt read so far, when the server says.
    pub read: Option<f32>,
    /// Thinking and answer received, as of the last time they were counted
    /// (twice a second, so the figures can be read).
    pub thinking: usize,
    pub bytes: usize,
    /// It thought before it answered.
    pub thought: bool,
    /// The prompt or quick action it answers.
    pub name: String,
    pub model: String,
    pub server: String,
    /// The context's name and its line about what it does.
    pub context: String,
    pub about: String,
    /// Estimated tokens of the prompt and of the context.
    pub tokens: (usize, usize),
}

/// How the bar can be drawn on this terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Look {
    pub theme: Theme,
    /// 24-bit colour reaches the screen.
    pub smooth: bool,
}

impl Look {
    pub fn of(config: &crate::config::Config, theme: Theme) -> Self {
        let rgb = |color| matches!(color, Color::Rgb(..));
        Self {
            theme,
            smooth: !config.no_color
                && !config.ansi_colors
                && [theme.accent, theme.warm, theme.key, theme.line, theme.panel]
                    .into_iter()
                    .all(rgb),
        }
    }

    fn style(&self, color: Color) -> Style {
        Style::default().fg(color).bg(self.theme.panel)
    }

    fn bold(&self, color: Color) -> Style {
        self.style(color).add_modifier(Modifier::BOLD)
    }

    /// Each phase has its colour, so a glance at the bar tells which it is.
    fn light(&self, phase: AiPhase) -> Color {
        match phase {
            AiPhase::Waiting => self.theme.warm,
            AiPhase::Thinking => self.theme.key,
            AiPhase::Answering => self.theme.accent,
        }
    }
}

fn mix(from: Color, to: Color, part: f32) -> Color {
    let (Color::Rgb(r, g, b), Color::Rgb(x, y, z)) = (from, to) else {
        return if part >= 0.5 { to } else { from };
    };
    let part = part.clamp(0.0, 1.0);
    let channel = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * part).round();
    Color::Rgb(
        channel(r, x) as u8,
        channel(g, y) as u8,
        channel(b, z) as u8,
    )
}

/// Half the width of the light, in cells.
pub(crate) fn reach(width: usize) -> f32 {
    (width as f32 / 6.0).clamp(2.0, 16.0)
}

/// Where the middle of the light is after `elapsed`, in cells from the left
/// end. It swings to the other end and back like a pendulum: fastest in the
/// middle, turning without a stop. Wider bars take longer, so the light
/// never crosses more than a few cells per frame.
pub(crate) fn centre(width: usize, elapsed: Duration) -> f32 {
    let width = width as f32;
    let edge = (reach(width as usize) * 0.5).min(width / 2.0);
    let travel = width - 2.0 * edge;
    let cycle = (travel / 26.0).clamp(2.2, 4.4);
    let turn = (elapsed.as_secs_f32() / cycle).fract();
    edge + travel * (1.0 - (turn * std::f32::consts::TAU).cos()) / 2.0
}

/// How brightly each cell of the bar is lit, 0 to 1.
fn lit(width: usize, elapsed: Duration, read: Option<f32>) -> impl Fn(f32) -> f32 {
    let centre = centre(width, elapsed);
    let reach = reach(width);
    let read = read.map(|part| part.clamp(0.0, 1.0) * width as f32);
    move |x: f32| match read {
        // A known share of the prompt: filled up to there, the last cell in
        // part. Its end fades over two cells, so it creeps rather than hops.
        Some(end) => ((end - x) / 2.0 + 0.5).clamp(0.0, 1.0),
        None => {
            let away = (x - centre).abs() / reach;
            if away >= 1.0 {
                0.0
            } else {
                (1.0 + (away * std::f32::consts::PI).cos()) / 2.0
            }
        }
    }
}

/// The bar: `width` cells wide.
pub(crate) fn bar(
    width: usize,
    phase: AiPhase,
    elapsed: Duration,
    read: Option<f32>,
    look: Look,
) -> Line<'static> {
    let light = look.light(phase);
    let theme = look.theme;
    let read = read.filter(|_| phase == AiPhase::Waiting);
    let brightness = lit(width, elapsed, read);
    if look.smooth {
        let track = mix(theme.panel, theme.line, 0.6);
        // Neighbours of one colour share a span.
        let mut spans: Vec<(Color, usize)> = Vec::new();
        for x in 0..width {
            let color = mix(track, light, brightness(x as f32 + 0.5));
            match spans.last_mut() {
                Some((last, count)) if *last == color => *count += 1,
                _ => spans.push((color, 1)),
            }
        }
        return Line::from(
            spans
                .into_iter()
                .map(|(color, count)| Span::styled("━".repeat(count), look.style(color)))
                .collect::<Vec<_>>(),
        );
    }
    Line::from(
        (0..width)
            .map(|x| {
                let on = |x: f32| brightness(x) >= 0.4;
                let glyph = match (on(x as f32 + 0.25), on(x as f32 + 0.75)) {
                    (true, true) => "━",
                    (true, false) => "╾",
                    (false, true) => "╼",
                    (false, false) => "─",
                };
                if glyph == "─" {
                    Span::styled(glyph, look.style(theme.line))
                } else {
                    Span::styled(glyph, look.bold(light))
                }
            })
            .collect::<Vec<_>>(),
    )
}

/// `12 giây`, `1:05`.
pub(crate) fn clock(seconds: u64, vi: bool) -> String {
    match (seconds, vi) {
        (0..60, true) => format!("{seconds} giây"),
        (0..60, false) => format!("{seconds} s"),
        _ => format!("{}:{:02}", seconds / 60, seconds % 60),
    }
}

fn width_of(spans: &[Span<'_>]) -> usize {
    spans.iter().map(Span::width).sum()
}

impl Activity {
    fn label(&self, vi: bool) -> String {
        match (self.phase, self.read, vi) {
            (AiPhase::Waiting, Some(read), true) => {
                format!("AI ĐANG ĐỌC PROMPT {:.0}%", read * 100.0)
            }
            (AiPhase::Waiting, Some(read), false) => {
                format!("AI IS READING THE PROMPT {:.0}%", read * 100.0)
            }
            (AiPhase::Waiting, None, true) => "AI ĐANG CHUẨN BỊ".into(),
            (AiPhase::Waiting, None, false) => "AI IS GETTING READY".into(),
            (AiPhase::Thinking, _, true) => "AI ĐANG SUY NGHĨ".into(),
            (AiPhase::Thinking, _, false) => "AI IS THINKING".into(),
            (AiPhase::Answering, _, true) => "AI ĐANG TRẢ LỜI".into(),
            (AiPhase::Answering, _, false) => "AI IS ANSWERING".into(),
        }
    }

    /// The steps around the current one: those done, ticked, and the next.
    fn steps(&self, vi: bool, look: Look) -> (Vec<Span<'static>>, Vec<Span<'static>>) {
        let t = |vi_text: &'static str, en: &'static str| if vi { vi_text } else { en };
        let muted = look.style(look.theme.muted);
        let faint = look.style(look.theme.faint);
        let mut before = Vec::new();
        let mut done = |name: &'static str| {
            before.push(Span::styled("✓ ", look.style(look.theme.accent)));
            before.push(Span::styled(name, muted));
            before.push(Span::styled(" › ", faint));
        };
        if self.phase != AiPhase::Waiting {
            done(t("Đọc prompt", "Read"));
        }
        if self.phase == AiPhase::Answering && self.thought {
            done(t("Suy nghĩ", "Thought"));
        }
        let after = if self.phase == AiPhase::Answering {
            Vec::new()
        } else {
            vec![
                Span::styled(" › ", faint),
                Span::styled(t("Trả lời", "Answer"), faint),
            ]
        };
        (before, after)
    }

    /// The time, and what has come in so far.
    fn figures(&self, vi: bool) -> String {
        let time = clock(self.elapsed.as_secs(), vi);
        let size = match self.phase {
            AiPhase::Waiting => 0,
            AiPhase::Thinking => self.thinking,
            AiPhase::Answering => self.bytes,
        };
        if size == 0 {
            time
        } else {
            format!("{} · {time}", size_text(size))
        }
    }

    /// The header rows of a full view: the steps and the time, the bar, then
    /// what was sent and the keys.
    pub fn header(&self, frame: &mut Frame<'_>, body: Rect, look: Look, locale: Locale) {
        let vi = locale == Locale::Vi;
        let theme = look.theme;
        let width = body.width.saturating_sub(2) as usize;
        let row = |offset: u16| Rect::new(body.x + 1, body.y + offset, width as u16, 1);
        let label = Span::styled(self.label(vi), look.bold(look.light(self.phase)));
        let figures = Span::styled(self.figures(vi), look.bold(theme.text));
        let (before, after) = self.steps(vi, look);
        // The current step always; the time next, then the steps around it.
        let mut head = vec![label];
        let room = width.saturating_sub(figures.width() + 2);
        let shown_figures = head[0].width() <= room;
        let room = if shown_figures { room } else { width };
        if width_of(&head) + width_of(&before) <= room {
            head.splice(0..0, before);
        }
        if width_of(&head) + width_of(&after) <= room {
            head.extend(after);
        }
        frame.render_widget(Paragraph::new(Line::from(head)), row(0));
        if shown_figures {
            let w = figures.width() as u16;
            let area = Rect::new(body.x + 1 + width as u16 - w, body.y, w, 1);
            frame.render_widget(Paragraph::new(Line::from(figures)), area);
        }
        frame.render_widget(
            Paragraph::new(bar(width, self.phase, self.elapsed, self.read, look)),
            row(1),
        );
        // What it works with on the left, the keys on the right.
        let keys = [
            if vi {
                "Esc Hủy · F8 Xem thô · ↑↓ Cuộn"
            } else {
                "Esc Cancel · F8 Raw text · ↑↓ Scroll"
            },
            if vi { "Esc Hủy" } else { "Esc Cancel" },
        ];
        let context = if vi {
            format!("Ngữ cảnh {}", self.context)
        } else {
            format!("Context {}", self.context)
        };
        let mut sent = vec![Span::styled(context, look.style(theme.secondary))];
        if !self.model.is_empty() {
            let model = Span::styled(format!(" · {}", self.model), look.style(theme.muted));
            if width_of(&sent) + model.width() + Line::from(keys[1]).width() + 3 <= width {
                sent.push(model);
            }
        }
        let used = width_of(&sent);
        let keys = keys
            .into_iter()
            .find(|keys| used + Line::from(*keys).width() + 3 <= width);
        if keys.is_some() || used <= width {
            frame.render_widget(Paragraph::new(Line::from(sent)), row(2));
        }
        if let Some(keys) = keys {
            let w = Line::from(keys).width() as u16;
            frame.render_widget(
                Paragraph::new(Span::styled(keys, look.style(theme.muted))),
                Rect::new(body.x + 1 + width as u16 - w, body.y + 2, w, 1),
            );
        }
    }

    /// The step, the bar and the time on a top border, for panes whose rows
    /// all go to the text.
    pub fn on_border(
        &self,
        frame: &mut Frame<'_>,
        at: (u16, u16),
        room: usize,
        look: Look,
        locale: Locale,
    ) {
        let vi = locale == Locale::Vi;
        let (mut x, y) = at;
        let mut left = room;
        let short = match (self.phase, vi) {
            (AiPhase::Waiting, true) => "Chuẩn bị",
            (AiPhase::Waiting, false) => "Starting",
            (AiPhase::Thinking, true) => "Suy nghĩ",
            (AiPhase::Thinking, false) => "Thinking",
            (AiPhase::Answering, true) => "Trả lời",
            (AiPhase::Answering, false) => "Answering",
        };
        // What it is doing comes first, in one word where the pane is narrow.
        let badge = [self.label(vi), short.to_string()]
            .into_iter()
            .map(|label| Span::styled(format!(" {label} "), look.bold(look.light(self.phase))))
            .find(|badge| badge.width() + 6 <= left);
        let time = Span::styled(
            format!(" {} ", clock(self.elapsed.as_secs(), vi)),
            look.style(look.theme.muted),
        );
        if let Some(badge) = badge {
            let w = badge.width() as u16;
            frame.render_widget(Paragraph::new(badge), Rect::new(x, y, w, 1));
            x += w;
            left -= w as usize;
        }
        let timed = time.width() + 9 <= left;
        let bar_width = left.saturating_sub(1 + if timed { time.width() } else { 0 });
        if bar_width >= 4 {
            frame.render_widget(
                Paragraph::new(bar(bar_width, self.phase, self.elapsed, self.read, look)),
                Rect::new(x, y, bar_width as u16, 1),
            );
            if timed {
                let w = time.width() as u16;
                frame.render_widget(
                    Paragraph::new(time),
                    Rect::new(x + bar_width as u16, y, w, 1),
                );
            }
        }
    }

    /// Until the first word comes: what was sent, with which context, and
    /// what the wait is for, where the answer will be.
    pub fn card(&self, frame: &mut Frame<'_>, area: Rect, look: Look, locale: Locale) {
        let vi = locale == Locale::Vi;
        let t = |vi_text: &'static str, en: &'static str| if vi { vi_text } else { en };
        let theme = look.theme;
        let (prompt, context) = self.tokens;
        let number = |n| group_digits(n, vi);
        let mut rows: Vec<(&'static str, String, String)> = vec![
            ("Prompt", self.name.clone(), String::new()),
            (
                t("Ngữ cảnh", "Context"),
                self.context.clone(),
                self.about.clone(),
            ),
            (
                "Model",
                if self.model.is_empty() {
                    "…".into()
                } else {
                    self.model.clone()
                },
                self.server.clone(),
            ),
            (
                t("Đã gửi", "Sent"),
                format!("≈{} token", number(prompt + context)),
                if vi {
                    format!("prompt {} · ngữ cảnh {}", number(prompt), number(context))
                } else {
                    format!("prompt {} · context {}", number(prompt), number(context))
                },
            ),
        ];
        let note = match self.phase {
            AiPhase::Thinking => t(
                "Phần suy nghĩ được ẩn. Câu trả lời sẽ hiện ở đây.",
                "Its thinking stays hidden. The answer will show here.",
            ),
            _ if self.read.is_some() => t(
                "Đang đọc prompt. Câu trả lời sẽ hiện ở đây.",
                "Reading the prompt. The answer will show here.",
            ),
            _ if self.elapsed >= Duration::from_secs(8) => t(
                "Vẫn đang chờ: lần đầu, server cần nạp model vào bộ nhớ.",
                "Still waiting: the first time, the server loads the model into memory.",
            ),
            _ => t("Câu trả lời sẽ hiện ở đây.", "The answer will show here."),
        };
        let height = area.height as usize;
        // The note, a blank row and the rows that fit; the context first.
        if height < 6 {
            rows.truncate(2);
        }
        if height < 4 {
            rows.clear();
        }
        let column = rows
            .iter()
            .map(|(name, _, _)| Line::from(*name).width())
            .max()
            .unwrap_or(0)
            + 3;
        let width = area.width as usize;
        let mut lines: Vec<Line<'static>> = Vec::new();
        for (name, value, about) in rows {
            let pad = " ".repeat(column - Line::from(name).width());
            let mut line = vec![
                Span::styled(format!("{name}{pad}"), look.style(theme.muted)),
                Span::styled(
                    clipped(&value, width.saturating_sub(column)),
                    look.bold(theme.text),
                ),
            ];
            let about = Span::styled(format!("  {about}"), look.style(theme.faint));
            if about.width() > 2 && width_of(&line) + about.width() <= width {
                line.push(about);
            }
            lines.push(Line::from(line));
        }
        if !lines.is_empty() {
            lines.push(Line::default());
        }
        lines.push(Line::styled(clipped(note, width), look.style(theme.muted)));
        for (offset, line) in lines.into_iter().take(height).enumerate() {
            frame.render_widget(
                Paragraph::new(line),
                Rect::new(area.x, area.y + offset as u16, area.width, 1),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeName;

    fn look(name: ThemeName, basic: bool) -> Look {
        // The environment these tests run in may ask for no colour.
        let config = crate::config::Config {
            no_color: false,
            ansi_colors: false,
            ..Default::default()
        };
        Look::of(&config, Theme::of(name, basic))
    }

    fn frames(width: usize, look: Look) -> Vec<Vec<(String, Color)>> {
        (0..160)
            .map(|n| {
                bar(width, AiPhase::Answering, FRAME * n, None, look)
                    .spans
                    .iter()
                    .flat_map(|s| {
                        let color = s.style.fg.unwrap();
                        s.content.chars().map(move |c| (c.to_string(), color))
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn the_light_glides_and_no_cell_jumps_between_two_frames() {
        for name in ThemeName::BUILT_IN {
            for width in [20, 40, 76, 116, 216] {
                let look = look(name, false);
                assert!(look.smooth);
                let frames = frames(width, look);
                let far = |a: Color, b: Color| match (a, b) {
                    (Color::Rgb(r, g, b), Color::Rgb(x, y, z)) => {
                        u32::from(r.abs_diff(x))
                            + u32::from(g.abs_diff(y))
                            + u32::from(b.abs_diff(z))
                    }
                    _ => panic!("24-bit colours"),
                };
                let track = mix(look.theme.panel, look.theme.line, 0.6);
                let whole = far(track, look.theme.accent);
                for pair in frames.windows(2) {
                    assert_eq!(pair[0].len(), width);
                    for (a, b) in pair[0].iter().zip(&pair[1]) {
                        assert_eq!(a.0, "━", "the line itself never moves");
                        let step = far(a.1, b.1);
                        assert!(
                            step * 100 <= whole * 42,
                            "{name:?} {width}: a cell changed by {step} of {whole}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_light_reaches_both_ends_and_stays_inside() {
        for width in [1, 3, 4, 10, 37, 120] {
            let places: Vec<f32> = (0..200).map(|n| centre(width, FRAME * n)).collect();
            let low = places.iter().copied().fold(f32::MAX, f32::min);
            let high = places.iter().copied().fold(f32::MIN, f32::max);
            assert!(low >= 0.0 && high <= width as f32, "{width}: {low}..{high}");
            let edge = (reach(width) * 0.5).min(width as f32 / 2.0);
            assert!((low - edge).abs() < 0.2, "{width}: reaches the left end");
            assert!(
                (high - (width as f32 - edge)).abs() < 0.2,
                "{width}: and the right"
            );
        }
        assert!(
            bar(
                0,
                AiPhase::Waiting,
                FRAME,
                None,
                look(ThemeName::Navy, false)
            )
            .spans
            .is_empty()
        );
    }

    #[test]
    fn without_24_bit_colour_the_ends_move_by_half_cells() {
        let look = look(ThemeName::Navy, true);
        assert!(!look.smooth);
        let mut halves = 0;
        for frame in frames(60, look) {
            let text: String = frame.iter().map(|(c, _)| c.as_str()).collect();
            let lit: Vec<usize> = (0..60).filter(|&x| frame[x].0 != "─").collect();
            assert!(!lit.is_empty(), "{text}");
            assert_eq!(
                lit.len(),
                lit[lit.len() - 1] - lit[0] + 1,
                "one piece: {text}"
            );
            halves += usize::from(text.contains('╾') || text.contains('╼'));
        }
        assert!(halves > 60, "half cells in use: {halves}");
    }

    #[test]
    fn a_known_share_of_the_prompt_fills_the_bar() {
        let look = look(ThemeName::Navy, false);
        let at = |part: f32, x: usize| {
            let line = bar(100, AiPhase::Waiting, FRAME, Some(part), look);
            let mut seen = 0;
            for span in line.spans {
                seen += span.width();
                if seen > x {
                    return span.style.fg.unwrap();
                }
            }
            panic!("{x} is outside the bar");
        };
        assert_eq!(at(0.5, 10), look.theme.warm);
        assert_ne!(at(0.5, 90), look.theme.warm);
        assert_eq!(at(1.0, 90), look.theme.warm);
    }

    #[test]
    fn the_time_reads_as_seconds_then_minutes() {
        assert_eq!(clock(9, true), "9 giây");
        assert_eq!(clock(59, false), "59 s");
        assert_eq!(clock(65, true), "1:05");
    }
}
