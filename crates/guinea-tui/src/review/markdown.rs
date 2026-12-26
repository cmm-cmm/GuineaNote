use super::{MarkdownStats, OutlineEntry, Writer, code, diagram, media};
use crate::{i18n::Locale, render::safe, theme::Theme, workspace_render::clipped};
use guinea_syntax::{BasicSyntax, Language, SyntaxProvider};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use std::{collections::BTreeMap, path::Path};
use unicode_segmentation::UnicodeSegmentation;

fn fg(color: ratatui::style::Color) -> Style {
    Style::default().fg(color)
}
fn bold(color: ratatui::style::Color) -> Style {
    fg(color).add_modifier(Modifier::BOLD)
}
fn label<'a>(locale: Locale, en: &'a str, vi: &'a str) -> &'a str {
    if locale == Locale::Vi { vi } else { en }
}
/// Running text, broken between words: punctuation stays with its word, and
/// no row starts with a space.
fn prose(writer: &mut Writer, text: &str, style: Style) {
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        if writer.full() {
            return;
        }
        if first == '\n' {
            writer.newline();
            rest = &rest[1..];
            continue;
        }
        let space = |c: char| c != '\n' && c.is_whitespace() && c != '\u{a0}';
        let blank = space(first);
        let end = rest
            .find(|c: char| c == '\n' || space(c) != blank)
            .unwrap_or(rest.len());
        let (run, after) = rest.split_at(end);
        rest = after;
        if blank {
            writer.space(run, style);
        } else {
            word(writer, run, style);
        }
    }
}

/// One run of text without spaces: whole when a row can hold it. Chinese and
/// Japanese, written without spaces, may break between any two characters
/// (but not before closing punctuation); a longer run breaks where it can.
fn word(writer: &mut Writer, run: &str, style: Style) {
    use unicode_width::UnicodeWidthStr;
    let wide = |token: &str| {
        token
            .chars()
            .next()
            .is_some_and(|c| matches!(c, '\u{2e80}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}'))
    };
    let closing = |token: &str| {
        token
            .chars()
            .next()
            .is_some_and(|c| "、。，．・：；？！）」』】〉》”’,.:;?!)]}…".contains(c))
    };
    if run.is_ascii() || !run.split_word_bounds().any(wide) {
        let room = writer.width.saturating_sub(writer.indent).max(1);
        if run.width() <= room {
            writer.piece(run, style);
            return;
        }
        for token in run.split_word_bounds() {
            if writer.full() {
                return;
            }
            writer.piece(token, style);
        }
        return;
    }
    let mut held = String::new();
    let mut before_wide = false;
    for token in run.split_word_bounds() {
        if writer.full() {
            return;
        }
        let now = wide(token);
        if !held.is_empty()
            && (now || before_wide)
            && !closing(token)
            && !held.ends_with(['「', '『', '（', '【', '《', '“', '(', '['])
        {
            writer.piece(&held, style);
            held.clear();
        }
        held.push_str(token);
        before_wide = now || (before_wide && closing(token));
    }
    if !held.is_empty() {
        writer.piece(&held, style);
    }
}

#[derive(Default)]
struct Metadata {
    stats: MarkdownStats,
    links: Vec<String>,
    indices: BTreeMap<String, usize>,
}
impl Metadata {
    fn observe(&mut self, event: &Event<'_>) {
        match event {
            Event::Start(Tag::Heading { .. }) => self.stats.headings += 1,
            Event::Start(Tag::CodeBlock(_)) => self.stats.code_blocks += 1,
            Event::Start(Tag::Table(_)) => self.stats.tables += 1,
            Event::Start(Tag::Image { .. }) => self.stats.images += 1,
            Event::TaskListMarker(done) => {
                self.stats.tasks += 1;
                self.stats.completed_tasks += usize::from(*done);
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                self.stats.links += 1;
                if self.links.len() < 500 && !self.indices.contains_key(dest_url.as_ref()) {
                    let url = clipped(dest_url, 512);
                    self.links.push(url);
                    self.indices.insert(dest_url.to_string(), self.links.len());
                }
            }
            _ => {}
        }
    }
}
fn collect<'a>(
    events: &mut impl Iterator<Item = (Event<'a>, std::ops::Range<usize>)>,
    end: TagEnd,
    meta: &mut Metadata,
) -> Vec<Event<'a>> {
    let mut collected = Vec::new();
    let mut bytes = 0;
    let mut depth = 0;
    for (event, _) in events.by_ref() {
        meta.observe(&event);
        if matches!(&event, Event::Start(tag) if tag.to_end()==end) {
            depth += 1;
        }
        if matches!(&event, Event::End(tag) if *tag==end) {
            if depth == 0 {
                break;
            }
            depth -= 1;
        }
        if collected.len() < 100_000 && bytes < 2 * 1024 * 1024 {
            bytes += match &event {
                Event::Text(s) | Event::Code(s) => s.len(),
                _ => 0,
            };
            collected.push(event);
        }
    }
    collected
}
/// The events up to the end of a block quote, still to be laid out.
fn quoted<'a>(events: &mut Events<'a>, end: TagEnd) -> Vec<(Event<'a>, std::ops::Range<usize>)> {
    let mut inside = Vec::new();
    let mut depth = 0;
    for (event, range) in events.by_ref() {
        match &event {
            Event::Start(tag) if tag.to_end() == end => depth += 1,
            Event::End(tag) if *tag == end => {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            }
            _ => {}
        }
        if inside.len() < 100_000 {
            inside.push((event, range));
        }
    }
    inside
}
fn inline(events: &[Event<'_>], theme: Theme, meta: &Metadata) -> Line<'static> {
    let mut spans = Vec::new();
    let mut style = fg(theme.text);
    let mut stack = Vec::new();
    let mut link_ids = Vec::new();
    for event in events {
        match event {
            Event::Start(tag) => {
                stack.push(style);
                match tag {
                    Tag::Strong => style = style.add_modifier(Modifier::BOLD),
                    Tag::Emphasis => style = style.add_modifier(Modifier::ITALIC),
                    Tag::Strikethrough => style = style.add_modifier(Modifier::CROSSED_OUT),
                    Tag::Link { dest_url, .. } => {
                        style = style.fg(theme.secondary).add_modifier(Modifier::UNDERLINED);
                        link_ids.push(meta.indices.get(dest_url.as_ref()).copied());
                    }
                    _ => {}
                }
            }
            Event::End(tag) => {
                if *tag == TagEnd::Link
                    && let Some(Some(id)) = link_ids.pop()
                {
                    spans.push(Span::styled(format!(" [{id}]"), fg(theme.muted)));
                }
                style = stack.pop().unwrap_or(fg(theme.text));
            }
            Event::Text(text) => spans.push(Span::styled(safe(text), style)),
            Event::Code(text) => {
                spans.push(Span::styled(safe(text), fg(theme.warm).bg(theme.raised)))
            }
            Event::SoftBreak => spans.push(Span::raw(" ")),
            Event::HardBreak => spans.push(Span::raw("\n")),
            Event::TaskListMarker(done) => spans.push(Span::styled(
                if *done { "[x] " } else { "[ ] " },
                fg(theme.accent),
            )),
            Event::Html(text) | Event::InlineHtml(text) => {
                html_inline(text, style, theme, &mut spans)
            }
            Event::FootnoteReference(name) => {
                spans.push(Span::styled(format!("[{name}]"), fg(theme.keyword)))
            }
            _ => {}
        }
    }
    Line::from(spans)
}
fn wrapped(line: Line<'static>, width: usize, locale: Locale) -> Vec<Line<'static>> {
    let mut writer = Writer::new(width.max(1), locale);
    for span in line.spans {
        prose(&mut writer, &span.content, span.style);
    }
    writer.finish()
}
fn clip_line(line: Line<'static>, width: usize) -> Line<'static> {
    if line.width() <= width {
        return line;
    }
    let style = line.style;
    let mut out = Vec::new();
    let mut used = 0usize;
    for span in line.spans {
        if used >= width {
            break;
        }
        let sw = Line::from(span.content.as_ref()).width();
        if used + sw <= width {
            used += sw;
            out.push(span);
        } else {
            let rem = width - used;
            out.push(Span::styled(clipped(&span.content, rem), span.style));
            break;
        }
    }
    Line::from(out).style(style)
}
fn box_line(writer: &mut Writer, line: Line<'static>, color: ratatui::style::Color, theme: Theme) {
    let width = writer.width.saturating_sub(4).max(1);
    let line = clip_line(line, width);
    let used = line.width().min(width);
    let mut spans = vec![Span::styled("│ ", fg(color))];
    spans.extend(line.spans);
    spans.push(Span::raw(" ".repeat(width - used)));
    spans.push(Span::styled(" │", fg(color)));
    writer.row(Line::from(spans).style(Style::default().bg(theme.raised)));
}
fn diagram_card(writer: &mut Writer, alias: &str, raw: &str, theme: Theme) {
    writer.blank();
    let inner = writer.width.saturating_sub(4);
    if writer.width < 12 {
        let rendered =
            diagram::render_diagram(alias, raw, writer.width.max(1), theme, writer.locale);
        for row in rendered.rows {
            writer.row(row);
        }
        writer.blank();
        return;
    }
    let rendered = diagram::render_diagram(alias, raw, inner, theme, writer.locale);
    border(writer, true, &rendered.title, theme.accent);
    for row in rendered.rows {
        if writer.full() {
            break;
        }
        box_line(writer, row, theme.line, theme);
    }
    border(writer, false, "", theme.accent);
    writer.blank();
}
fn image_card(
    writer: &mut Writer,
    dest_url: &str,
    alt: Line<'static>,
    doc_path: Option<&Path>,
    theme: Theme,
) {
    writer.blank();
    let inner = writer.width.saturating_sub(4);
    let rendered = media::render_image(
        dest_url,
        doc_path,
        inner,
        theme,
        writer.locale,
        &mut writer.images,
    );
    let display_url = if dest_url
        .trim()
        .get(..5)
        .is_some_and(|p| p.eq_ignore_ascii_case("data:"))
    {
        let header = dest_url.trim().split_once(',').map_or("data:", |(h, _)| h);
        format!(
            "{header},… ({} {})",
            crate::file_info::bytes(dest_url.len()),
            label(writer.locale, "inline", "nhúng")
        )
    } else {
        clipped(dest_url, 512)
    };
    if writer.width < 10 {
        writer.push(&rendered.badge, bold(theme.secondary));
        writer.newline();
        writer.push(&display_url, fg(theme.muted));
        writer.newline();
        writer.blank();
        return;
    }
    border(writer, true, &rendered.badge, theme.secondary);
    for row in rendered.rows {
        if writer.full() {
            break;
        }
        box_line(writer, row, theme.line, theme);
    }
    if let Some(note) = rendered.note {
        for line in wrapped(Line::styled(note, fg(theme.warm)), inner, writer.locale) {
            box_line(writer, line, theme.line, theme);
        }
    }
    if alt.width() > 0 {
        for line in wrapped(alt, inner, writer.locale) {
            box_line(writer, line, theme.line, theme);
        }
    }
    for line in wrapped(
        Line::styled(display_url, fg(theme.muted)),
        inner,
        writer.locale,
    ) {
        box_line(writer, line, theme.line, theme);
    }
    border(writer, false, "", theme.secondary);
    writer.blank();
}
fn html_attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let needle = format!("{name}=");
    let pos = lower.find(&needle)?;
    let rest = tag[pos + needle.len()..].trim_start();
    let quote = rest.chars().next()?;
    if quote == '"' || quote == '\'' {
        let inner = &rest[quote.len_utf8()..];
        let end = inner.find(quote)?;
        return Some(inner[..end].to_string());
    }
    let end = rest
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .unwrap_or(rest.len());
    Some(rest[..end].to_string())
}
/// One piece of raw HTML: text between tags, or a tag by lower-case name.
#[derive(Debug, PartialEq, Eq)]
enum Piece<'a> {
    Text(String),
    Open(String, &'a str),
    Close(String),
}

/// HTML split into text and tags; comments are dropped and the common
/// entities decoded. Malformed tags stay text.
fn html_pieces(html: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut rest = html;
    while !rest.is_empty() {
        let Some(open) = rest.find('<') else {
            out.push(Piece::Text(entities(rest)));
            break;
        };
        if open > 0 {
            out.push(Piece::Text(entities(&rest[..open])));
        }
        let tail = &rest[open..];
        if let Some(comment) = tail.strip_prefix("<!--") {
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
            continue;
        }
        let Some(close) = tail.find('>') else {
            out.push(Piece::Text(entities(tail)));
            break;
        };
        let tag = &tail[..=close];
        let closing = tag.starts_with("</");
        let name: String = tag[if closing { 2 } else { 1 }..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        if name.is_empty() {
            out.push(Piece::Text(entities(tag)));
        } else if closing {
            out.push(Piece::Close(name));
        } else {
            out.push(Piece::Open(name, tag));
        }
        rest = &tail[close + 1..];
    }
    out
}

fn entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let end = tail.find(';').filter(|&e| e <= 10);
        let decoded = end.and_then(|e| {
            let name = &tail[1..e];
            Some(match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => ' ',
                "copy" => '©',
                "reg" => '®',
                "middot" => '·',
                "mdash" => '—',
                "ndash" => '–',
                "hellip" => '…',
                _ => {
                    let code = name.strip_prefix('#')?;
                    let value = match code.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => code.parse().ok()?,
                    };
                    char::from_u32(value).filter(|c| !c.is_control())?
                }
            })
        });
        match (decoded, end) {
            (Some(ch), Some(e)) => {
                out.push(ch);
                rest = &tail[e + 1..];
            }
            _ => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn remote(url: &str) -> bool {
    let url = url.trim();
    ["http://", "https://", "//"].iter().any(|p| {
        url.get(..p.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(p))
    })
}

/// A remote image (badges, shields) as one compact chip: it cannot be shown
/// offline, and a card per badge would push the text off the screen.
fn image_chip(writer: &mut Writer, alt: &str, theme: Theme) {
    let alt = alt.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = if alt.is_empty() {
        label(writer.locale, "image", "ảnh").to_string()
    } else {
        clipped(&safe(&alt), writer.width.saturating_sub(2).max(1))
    };
    let chip = format!(" {text} ");
    let cells = Line::from(chip.as_str()).width();
    if writer.cell > 0 && writer.cell + cells + 1 > writer.width {
        writer.newline();
    }
    if writer.cell > 0
        && !writer
            .spans
            .last()
            .is_some_and(|s| s.content.ends_with(' '))
    {
        writer.push(" ", fg(theme.text));
    }
    writer.push(&chip, fg(theme.secondary).bg(theme.raised));
}

/// HTML in a Markdown document: layout tags are dropped, `<br>` and block
/// tags break lines, `<kbd>`, `<b>`, `<i>`, `<code>` style their text,
/// `<details>`/`<summary>` show as a titled section, remote images become
/// chips and local images are drawn.
#[allow(clippy::too_many_arguments)]
fn html_block(
    writer: &mut Writer,
    html: &str,
    style: &mut Style,
    stack: &mut Vec<Style>,
    images: &mut usize,
    doc_path: Option<&Path>,
    theme: Theme,
) {
    for piece in html_pieces(html) {
        match piece {
            Piece::Text(text) => {
                let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
                if collapsed.is_empty() {
                    if !text.is_empty() && writer.cell > 0 {
                        prose(writer, " ", *style);
                    }
                    continue;
                }
                if text.starts_with(char::is_whitespace) && writer.cell > 0 {
                    prose(writer, " ", *style);
                }
                prose(writer, &safe(&collapsed), *style);
                if text.ends_with(char::is_whitespace) {
                    prose(writer, " ", *style);
                }
            }
            Piece::Open(name, tag) => match name.as_str() {
                "img" => {
                    *images += 1;
                    let src = html_attr(tag, "src").unwrap_or_default();
                    let alt = html_attr(tag, "alt").unwrap_or_default();
                    if remote(&src) {
                        image_chip(writer, &alt, theme);
                    } else {
                        let alt_line = if alt.is_empty() {
                            Line::default()
                        } else {
                            Line::styled(safe(&alt), fg(theme.text))
                        };
                        image_card(writer, &src, alt_line, doc_path, theme);
                    }
                }
                "br" => writer.newline(),
                "hr" => {
                    writer.blank();
                    writer.row(Line::styled("─".repeat(writer.width), fg(theme.line)));
                    writer.blank();
                }
                "p" | "div" | "center" | "section" | "article" | "header" | "footer" | "table"
                | "tr" | "ul" | "ol" | "details" | "blockquote" | "figure" => {
                    if writer.cell > 0 {
                        writer.newline();
                    }
                }
                "li" => {
                    if writer.cell > 0 {
                        writer.newline();
                    }
                    writer.push("• ", fg(theme.secondary));
                }
                "summary" => {
                    if writer.cell > 0 {
                        writer.newline();
                    }
                    writer.push("▸ ", bold(theme.accent));
                    stack.push(*style);
                    *style = style.add_modifier(Modifier::BOLD);
                }
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    writer.blank();
                    stack.push(*style);
                    *style = bold(theme.accent);
                }
                "b" | "strong" => {
                    stack.push(*style);
                    *style = style.add_modifier(Modifier::BOLD);
                }
                "i" | "em" => {
                    stack.push(*style);
                    *style = style.add_modifier(Modifier::ITALIC);
                }
                "s" | "del" | "strike" => {
                    stack.push(*style);
                    *style = style.add_modifier(Modifier::CROSSED_OUT);
                }
                "u" | "ins" => {
                    stack.push(*style);
                    *style = style.add_modifier(Modifier::UNDERLINED);
                }
                "kbd" => {
                    stack.push(*style);
                    *style = bold(theme.key).bg(theme.raised);
                }
                "code" | "samp" | "tt" => {
                    stack.push(*style);
                    *style = fg(theme.warm).bg(theme.raised);
                }
                "mark" => {
                    stack.push(*style);
                    *style = fg(theme.canvas).bg(theme.warm);
                }
                "td" | "th" if writer.cell > 0 => writer.push("  ", *style),
                _ => {}
            },
            Piece::Close(name) => match name.as_str() {
                "summary" => {
                    *style = stack.pop().unwrap_or(fg(theme.text));
                    writer.newline();
                }
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    *style = stack.pop().unwrap_or(fg(theme.text));
                    writer.blank();
                }
                "b" | "strong" | "i" | "em" | "s" | "del" | "strike" | "u" | "ins" | "kbd"
                | "code" | "samp" | "tt" | "mark" => {
                    *style = stack.pop().unwrap_or(fg(theme.text));
                }
                "p" | "div" | "center" | "section" | "article" | "header" | "footer" | "table"
                | "ul" | "ol" | "details" | "blockquote" | "figure" => writer.blank(),
                "tr" | "li" if writer.cell > 0 => writer.newline(),
                _ => {}
            },
        }
    }
}

/// HTML inside a heading, table cell or quote: tags dropped, `<br>` kept as a
/// line break, images as their alt text.
fn html_inline(html: &str, style: Style, theme: Theme, spans: &mut Vec<Span<'static>>) {
    for piece in html_pieces(html) {
        match piece {
            Piece::Text(text) => spans.push(Span::styled(safe(&text), style)),
            Piece::Open(name, tag) if name == "img" => {
                let alt = html_attr(tag, "alt").unwrap_or_default();
                if !alt.trim().is_empty() {
                    spans.push(Span::styled(
                        format!(" {} ", safe(alt.trim())),
                        fg(theme.secondary).bg(theme.raised),
                    ));
                }
            }
            Piece::Open(name, _) if name == "br" => spans.push(Span::raw("\n")),
            _ => {}
        }
    }
}

fn border(writer: &mut Writer, top: bool, title: &str, color: ratatui::style::Color) {
    let width = writer.width;
    if width < 6 {
        return;
    }
    let title = clipped(title, width.saturating_sub(6));
    let length = Line::from(title.as_str()).width();
    let text = if top {
        format!(
            "╭─ {title} {}╮",
            "─".repeat(width.saturating_sub(length + 5))
        )
    } else {
        format!("╰{}╯", "─".repeat(width.saturating_sub(2)))
    };
    writer.row(Line::styled(text, fg(color)));
}

/// `open`: more lines are still arriving, so the title does not count them.
fn code_card(writer: &mut Writer, text: &str, alias: &str, open: bool, theme: Theme) {
    writer.blank();
    let language = Language::from_alias(alias);
    let count = text.lines().count();
    let name = if alias.is_empty() { "CODE" } else { alias };
    let title = if open {
        name.to_string()
    } else {
        format!(
            "{name}  ·  {count} {}",
            label(writer.locale, "lines", "dòng")
        )
    };
    if writer.width < 16 {
        code(writer, text, language, theme);
        return;
    }
    border(writer, true, &title, theme.secondary);
    let digits = count.max(1).to_string().len();
    let inner_width = writer.width.saturating_sub(4 + digits + 3).max(1);
    for (index, raw) in text.lines().enumerate() {
        if writer.full() {
            break;
        }
        let prefix_end = raw.char_indices().nth(8192).map_or(raw.len(), |(b, _)| b);
        let prefix = &raw[..prefix_end];
        let spans = BasicSyntax.highlight_line(language, prefix, 0);
        let painted = crate::render::styled_line(
            prefix,
            0,
            0..0,
            0,
            usize::MAX / 2,
            4,
            crate::render::LinePaint {
                cell_start: 0,
                theme,
                highlights: &spans.spans,
                marks: &[],
                tint: None,
            },
        );
        let mut inner = Writer::new(inner_width, writer.locale);
        for span in painted.spans {
            inner.push(&span.content, span.style);
        }
        inner.push(&raw[prefix_end..], fg(theme.text));
        let mut lines = inner.finish();
        if lines.is_empty() {
            lines.push(Line::default());
        }
        for (part, line) in lines.into_iter().enumerate() {
            if writer.full() {
                break;
            }
            let number = if part == 0 {
                format!("{:>digits$} │ ", index + 1)
            } else {
                format!("{:>digits$} │ ", "·")
            };
            let mut spans = vec![Span::styled(number, fg(theme.muted))];
            spans.extend(line.spans);
            box_line(writer, Line::from(spans), theme.line, theme);
        }
    }
    border(writer, false, "", theme.secondary);
    writer.blank();
}
fn table(
    writer: &mut Writer,
    events: &[Event<'_>],
    alignments: &[Alignment],
    theme: Theme,
    meta: &Metadata,
) {
    let mut rows: Vec<Vec<Line<'static>>> = Vec::new();
    let mut row = Vec::new();
    let mut cell = Vec::new();
    let mut in_cell = false;
    for event in events {
        match event {
            Event::Start(Tag::TableCell) => {
                in_cell = true;
                cell.clear();
            }
            Event::End(TagEnd::TableCell) => {
                in_cell = false;
                row.push(inline(&cell, theme, meta));
            }
            Event::End(TagEnd::TableHead) | Event::End(TagEnd::TableRow) => {
                if !row.is_empty() {
                    rows.push(std::mem::take(&mut row));
                }
                if rows.len() >= 10_000 {
                    break;
                }
            }
            _ if in_cell => cell.push(event.clone()),
            _ => {}
        }
    }
    let count = rows.iter().map(Vec::len).max().unwrap_or(0);
    if count == 0 {
        return;
    }
    if writer.width < 12 {
        for row in &rows {
            for cell in row {
                for span in &cell.spans {
                    writer.push(&span.content, span.style);
                }
                writer.push(" | ", fg(theme.muted));
            }
            writer.newline();
        }
        return;
    }
    let columns = count
        .min(12)
        .min((writer.width.saturating_sub(1) / 6).max(1));
    let available = writer.width.saturating_sub(columns * 3 + 1);
    let mut widths = vec![3; columns];
    for row in rows.iter().take(128) {
        for (index, cell) in row.iter().take(columns).enumerate() {
            widths[index] = widths[index].max(cell.width().min(32));
        }
    }
    while widths.iter().sum::<usize>() > available && widths.iter().any(|w| *w > 3) {
        let index = widths.iter().enumerate().max_by_key(|(_, w)| *w).unwrap().0;
        widths[index] -= 1;
    }
    // GFM alignment (`:--`, `:-:`, `--:`); unaligned numeric columns go right.
    let numeric: Vec<bool> = (0..columns)
        .map(|index| {
            let mut any = false;
            let all = rows.iter().skip(1).all(|row| {
                let text: String = row
                    .get(index)
                    .map(|cell| cell.spans.iter().map(|s| s.content.as_ref()).collect())
                    .unwrap_or_default();
                let text = text.trim();
                any |= !text.is_empty();
                text.is_empty() || super::grid::parse_number(text, false).is_some()
            });
            any && all
        })
        .collect();
    let align = |index: usize| match alignments.get(index) {
        Some(Alignment::Right) => Alignment::Right,
        Some(Alignment::Center) => Alignment::Center,
        Some(Alignment::Left) => Alignment::Left,
        _ if numeric[index] => Alignment::Right,
        _ => Alignment::None,
    };
    let rule = |left: &str, middle: &str, right: &str| {
        format!(
            "{left}{}{right}",
            widths
                .iter()
                .map(|w| "─".repeat(w + 2))
                .collect::<Vec<_>>()
                .join(middle)
        )
    };
    writer.blank();
    writer.row(Line::styled(rule("╭", "┬", "╮"), fg(theme.line)));
    for (row_index, row) in rows.iter().enumerate() {
        if writer.full() {
            break;
        }
        let cells = widths
            .iter()
            .enumerate()
            .map(|(index, width)| {
                wrapped(
                    row.get(index).cloned().unwrap_or_default(),
                    *width,
                    writer.locale,
                )
            })
            .collect::<Vec<_>>();
        let height = cells.iter().map(Vec::len).max().unwrap_or(1).clamp(1, 8);
        for offset in 0..height {
            let mut spans = vec![Span::styled("│", fg(theme.line))];
            for (index, width) in widths.iter().enumerate() {
                let line = cells[index].get(offset).cloned().unwrap_or_default();
                let used = line.width().min(*width);
                let gap = width - used;
                let before = match align(index) {
                    Alignment::Right => gap,
                    Alignment::Center => gap / 2,
                    _ => 0,
                };
                spans.push(Span::raw(" ".repeat(before + 1)));
                spans.extend(line.spans.into_iter().map(|span| {
                    if row_index == 0 {
                        span.style(bold(theme.accent))
                    } else {
                        span
                    }
                }));
                spans.push(Span::raw(" ".repeat(gap - before + 1)));
                spans.push(Span::styled("│", fg(theme.line)));
            }
            writer.row(
                Line::from(spans).style(Style::default().bg(if row_index % 2 == 0 {
                    theme.raised
                } else {
                    theme.panel
                })),
            );
        }
        if row_index == 0 {
            writer.row(Line::styled(rule("├", "┼", "┤"), fg(theme.line)));
        }
    }
    writer.row(Line::styled(rule("╰", "┴", "╯"), fg(theme.line)));
    if columns < count {
        writer.row(Line::styled(
            label(
                writer.locale,
                "… Additional columns remain in source.",
                "… Các cột còn lại được giữ trong nguồn.",
            ),
            fg(theme.muted),
        ));
    }
    writer.blank();
}

pub(super) fn render(writer: &mut Writer, text: &str, doc_path: Option<&Path>, theme: Theme) {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_GFM;
    let mut line_starts = vec![0usize];
    for (idx, &b) in text.as_bytes().iter().enumerate() {
        if b == b'\n' {
            line_starts.push(idx + 1);
        }
    }
    let page = Page {
        text,
        line_starts,
        doc_path,
        theme,
    };
    let mut meta = Metadata::default();
    meta.stats.words = guinea_core::coordinates::word_count(text);
    // What a file says about itself (a prompt's name and context, a page's
    // title …) is a small table, not a paragraph between two rules.
    let skip = front_matter(text);
    if skip > 0 {
        writer.mark_source(0);
        front_card(writer, &text[..skip], theme);
    }
    let parser: Box<dyn Iterator<Item = _>> = Box::new(
        Parser::new_ext(&text[skip..], options)
            .into_offset_iter()
            .map(move |(event, range)| (event, range.start + skip..range.end + skip)),
    );
    blocks(writer, &mut parser.peekable(), &mut meta, &page, 0);
    // The list of links would move down with every new line.
    if !meta.links.is_empty() && !writer.full() && !writer.growing {
        writer.blank();
        writer.text_rows = Some(writer.lines.len());
        writer.row(Line::styled(
            label(writer.locale, "LINK REFERENCES", "THAM CHIẾU LIÊN KẾT"),
            bold(theme.secondary),
        ));
        for (index, url) in meta.links.iter().enumerate() {
            writer.push(&format!("[{}] {url}\n", index + 1), fg(theme.muted));
        }
    }
    writer.stats = Some(meta.stats);
}

/// The bytes of `text` taken by a front matter: `---`, `key: value` lines and
/// a closing `---` (or `...`) at the very top; 0 without one.
fn front_matter(text: &str) -> usize {
    let mark = usize::from(text.starts_with('\u{feff}')) * '\u{feff}'.len_utf8();
    let mut end = mark;
    let mut keys = false;
    for (index, line) in text[mark..].split_inclusive('\n').enumerate() {
        end += line.len();
        let shown = line.trim_end();
        match (index, shown) {
            (0, "---") => {}
            (0, _) => return 0,
            (_, "---" | "...") => return if keys { end } else { 0 },
            // A long one is no longer a heading of the file.
            _ if index > 400 => return 0,
            _ => {
                keys |= !shown.starts_with([' ', '\t', '-', '#'])
                    && shown.split_once(':').is_some_and(|(key, value)| {
                        !key.is_empty()
                            && !key.contains(' ')
                            && (value.is_empty() || value.starts_with(' '))
                    });
            }
        }
    }
    0
}

/// The front matter as rows of names and values in a quiet box.
fn front_card(writer: &mut Writer, front: &str, theme: Theme) {
    let lines: Vec<&str> = front
        .lines()
        .skip(1)
        .map(str::trim_end)
        .filter(|line| !matches!(*line, "" | "---" | "..."))
        .collect();
    border(
        writer,
        true,
        label(writer.locale, "ABOUT THIS FILE", "THÔNG TIN FILE"),
        theme.line,
    );
    for line in lines {
        let line = safe(line);
        let spans = match line.split_once(':') {
            Some((key, value)) => vec![
                Span::styled(format!("{key}:"), fg(theme.muted)),
                Span::styled(value.to_string(), fg(theme.text)),
            ],
            None => vec![Span::styled(line, fg(theme.muted))],
        };
        box_line(writer, Line::from(spans), theme.line, theme);
    }
    border(writer, false, "", theme.line);
    writer.blank();
}

/// What every block of one document is laid out with.
struct Page<'a> {
    text: &'a str,
    line_starts: Vec<usize>,
    doc_path: Option<&'a Path>,
    theme: Theme,
}

type Events<'a> =
    std::iter::Peekable<Box<dyn Iterator<Item = (Event<'a>, std::ops::Range<usize>)> + 'a>>;

/// Quotes inside quotes are laid out as documents of their own this deep.
const MAX_QUOTES: usize = 6;

/// Lays out `events` as rows: a document, or what a block quote holds.
fn blocks<'a>(
    writer: &mut Writer,
    events: &mut Events<'a>,
    meta: &mut Metadata,
    page: &Page<'a>,
    quotes: usize,
) {
    let (theme, doc_path) = (page.theme, page.doc_path);
    let line_of = |byte: usize| -> usize {
        page.line_starts
            .partition_point(|&start| start <= byte)
            .saturating_sub(1)
    };
    let mut style = fg(theme.text);
    let mut stack = Vec::new();
    let mut lists: Vec<Option<u64>> = Vec::new();
    // The indent of the text around each open list.
    let mut indents: Vec<usize> = Vec::new();
    let mut after_bullet = false;
    let mut list_opened = false;
    let mut link_ids = Vec::new();
    while let Some((event, range)) = events.next() {
        if writer.full() {
            break;
        }
        if matches!(
            &event,
            Event::Start(
                Tag::Heading { .. }
                    | Tag::Paragraph
                    | Tag::CodeBlock(_)
                    | Tag::Table(_)
                    | Tag::BlockQuote(_)
                    | Tag::List(_)
                    | Tag::Item
                    | Tag::Image { .. }
            ) | Event::Rule
        ) {
            writer.mark_source(line_of(range.start));
        }
        meta.observe(&event);
        // Right after its bullet an item's first paragraph goes on the row.
        let fresh_item = after_bullet;
        let first_item = std::mem::replace(
            &mut list_opened,
            matches!(event, Event::Start(Tag::List(_))),
        );
        after_bullet = matches!(event, Event::Start(Tag::Item))
            || (after_bullet && matches!(event, Event::TaskListMarker(_)));
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                let contents = collect(events, TagEnd::Heading(level), meta);
                let line = inline(&contents, theme, meta);
                let title = line
                    .spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>();
                writer.blank();
                if writer.outline.len() < 2000 {
                    writer.outline.push(OutlineEntry {
                        level: level as usize,
                        title: clipped(&title, 180),
                        row: writer.lines.len(),
                        column: None,
                    });
                }
                if level as usize == 1 && writer.width >= 20 {
                    border(
                        writer,
                        true,
                        label(writer.locale, "DOCUMENT", "TÀI LIỆU"),
                        theme.accent,
                    );
                    for line in wrapped(
                        Line::styled(title.clone(), bold(theme.accent)),
                        writer.width.saturating_sub(4),
                        writer.locale,
                    ) {
                        box_line(writer, line, theme.accent, theme);
                    }
                    border(writer, false, "", theme.accent);
                } else {
                    let prefix = format!("H{}  ", level as usize);
                    writer.push(&prefix, bold(theme.secondary));
                    // A long heading goes on under its first word.
                    writer.indent = if writer.width >= 24 { writer.cell } else { 0 };
                    prose(
                        writer,
                        &title,
                        bold(if level as usize == 2 {
                            theme.accent
                        } else {
                            theme.text
                        }),
                    );
                    writer.newline();
                    writer.indent = 0;
                    if level as usize == 2 {
                        writer.row(Line::styled("─".repeat(writer.width), fg(theme.line)));
                    }
                }
                writer.blank();
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                let alias = match kind {
                    CodeBlockKind::Fenced(ref info) => info.split_whitespace().next().unwrap_or(""),
                    CodeBlockKind::Indented => "",
                }
                .to_string();
                let contents = collect(events, TagEnd::CodeBlock, meta);
                let raw = contents
                    .iter()
                    .filter_map(|event| {
                        if let Event::Text(s) = event {
                            Some(s.as_ref())
                        } else {
                            None
                        }
                    })
                    .collect::<String>();
                // The last block of text still arriving: a diagram would be
                // laid out anew for every line, so its source shows first.
                let open = writer.growing && events.peek().is_none();
                if !open && diagram::is_diagram_fence(&alias, &raw) {
                    meta.stats.code_blocks = meta.stats.code_blocks.saturating_sub(1);
                    meta.stats.diagrams += 1;
                    diagram_card(writer, &alias, &raw, theme);
                } else {
                    code_card(writer, &raw, &alias, open, theme);
                }
            }
            Event::Start(Tag::Table(alignments)) => {
                let contents = collect(events, TagEnd::Table, meta);
                table(writer, &contents, &alignments, theme, meta);
            }
            Event::Start(Tag::BlockQuote(kind)) => {
                let contents = quoted(events, TagEnd::BlockQuote(kind));
                // GitHub alerts get their own name and color.
                use pulldown_cmark::BlockQuoteKind as Kind;
                let locale = writer.locale;
                let (title, color) = match kind {
                    Some(Kind::Note) => (label(locale, "NOTE", "GHI CHÚ"), theme.key),
                    Some(Kind::Tip) => (label(locale, "TIP", "MẸO"), theme.accent),
                    Some(Kind::Important) => {
                        (label(locale, "IMPORTANT", "QUAN TRỌNG"), theme.keyword)
                    }
                    Some(Kind::Warning) => (label(locale, "WARNING", "CẢNH BÁO"), theme.warm),
                    Some(Kind::Caution) => (label(locale, "CAUTION", "THẬN TRỌNG"), theme.warm),
                    None => (label(locale, "QUOTE", "TRÍCH DẪN"), theme.keyword),
                };
                writer.blank();
                border(writer, true, title, color);
                // A quote holds paragraphs, lists, code … like the page.
                let mut inner = Writer::new(writer.width.saturating_sub(4), writer.locale);
                inner.growing = writer.growing && events.peek().is_none();
                inner.allocated = writer.allocated;
                if quotes < MAX_QUOTES {
                    let inside: Box<dyn Iterator<Item = _>> = Box::new(contents.into_iter());
                    blocks(&mut inner, &mut inside.peekable(), meta, page, quotes + 1);
                } else {
                    let events: Vec<_> = contents.into_iter().map(|(event, _)| event).collect();
                    for span in inline(&events, theme, meta).spans {
                        prose(&mut inner, &span.content, span.style);
                    }
                }
                while inner.spans.is_empty()
                    && inner.lines.last().is_some_and(|line| line.width() == 0)
                {
                    inner.lines.pop();
                }
                for line in inner.finish() {
                    box_line(writer, line, color, theme);
                }
                border(writer, false, "", color);
                writer.blank();
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                let contents = collect(events, TagEnd::Image, meta);
                let alt = inline(&contents, theme, meta);
                // A remote image alone in its paragraph keeps its card (which
                // says why it is not drawn); badges in a link or a row of
                // images become chips.
                let alone = writer.cell == 0
                    && matches!(events.peek(), Some((Event::End(TagEnd::Paragraph), _)));
                if remote(&dest_url) && !alone {
                    let text: String = alt.spans.iter().map(|s| s.content.as_ref()).collect();
                    image_chip(writer, &text, theme);
                } else {
                    image_card(writer, &dest_url, alt, doc_path, theme);
                }
            }
            Event::Start(tag) => {
                stack.push(style);
                match tag {
                    Tag::Strong => style = style.add_modifier(Modifier::BOLD),
                    Tag::Emphasis => style = style.add_modifier(Modifier::ITALIC),
                    Tag::Strikethrough => style = style.add_modifier(Modifier::CROSSED_OUT),
                    Tag::List(start) => {
                        // A list inside an item follows it closely.
                        if lists.is_empty() {
                            writer.blank();
                        } else if !writer.spans.is_empty() {
                            writer.newline();
                        }
                        lists.push(start);
                        indents.push(writer.indent);
                    }
                    // The next paragraph of an item starts its own row.
                    Tag::Paragraph if !lists.is_empty() && !fresh_item => {
                        if !writer.spans.is_empty() {
                            writer.newline();
                        }
                    }
                    Tag::Item => {
                        if !writer.spans.is_empty() {
                            writer.newline();
                        }
                        // Items written apart stay apart (not the first one,
                        // which the list's own blank row precedes).
                        let before = page.text[..range.start].trim_end_matches([' ', '\t']);
                        let apart = before.ends_with("\n\n") || before.ends_with("\n\r\n");
                        if apart && !first_item {
                            writer.blank();
                        }
                        writer.indent = 0;
                        // Under the text of the item it belongs to.
                        let indent = " ".repeat(indents.last().copied().unwrap_or(0));
                        let bullet = if let Some(Some(n)) = lists.last_mut() {
                            let s = format!("{n}. ");
                            *n += 1;
                            s
                        } else {
                            "• ".into()
                        };
                        let lead = format!("{indent}{bullet}");
                        let cells = Line::from(lead.as_str()).width();
                        writer.push(&lead, fg(theme.secondary));
                        // On a very narrow pane the text needs the room.
                        writer.indent = if cells * 3 <= writer.width { cells } else { 0 };
                    }
                    Tag::Link { dest_url, .. } => {
                        style = style.fg(theme.secondary).add_modifier(Modifier::UNDERLINED);
                        link_ids.push(meta.indices.get(dest_url.as_ref()).copied());
                    }
                    Tag::FootnoteDefinition(ref name) => {
                        writer.blank();
                        writer.push(&format!("[{name}] "), bold(theme.keyword));
                    }
                    _ => {}
                }
            }
            Event::End(tag) => {
                match tag {
                    TagEnd::Paragraph if lists.is_empty() => writer.blank(),
                    // (A list inside the item ended its row already.)
                    TagEnd::Item if writer.spans.is_empty() => {}
                    TagEnd::Item => writer.newline(),
                    TagEnd::List(_) => {
                        lists.pop();
                        writer.indent = indents.pop().unwrap_or(0);
                        if lists.is_empty() {
                            writer.blank();
                        } else if !writer.spans.is_empty() {
                            writer.newline();
                        }
                    }
                    TagEnd::Link => {
                        if let Some(Some(index)) = link_ids.pop() {
                            writer.piece(&format!(" [{index}]"), fg(theme.muted));
                        }
                    }
                    _ => {}
                }
                style = stack.pop().unwrap_or(fg(theme.text));
            }
            Event::Text(text) => prose(writer, &text, style),
            Event::Code(text) => {
                writer.piece(&format!(" {text} "), fg(theme.warm).bg(theme.raised));
            }
            Event::SoftBreak => prose(writer, " ", style),
            Event::HardBreak => writer.newline(),
            Event::Rule => {
                writer.blank();
                writer.row(Line::styled("─".repeat(writer.width), fg(theme.line)));
                writer.blank();
            }
            Event::TaskListMarker(done) => writer.push(
                if done { "[x] " } else { "[ ] " },
                fg(if done { theme.accent } else { theme.warm }),
            ),
            Event::Html(html) | Event::InlineHtml(html) => html_block(
                writer,
                &html,
                &mut style,
                &mut stack,
                &mut meta.stats.images,
                doc_path,
                theme,
            ),
            Event::FootnoteReference(name) => writer.push(&format!("[{name}]"), fg(theme.keyword)),
            _ => {}
        }
    }
}
