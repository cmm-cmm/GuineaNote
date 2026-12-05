//! Cached, read-only review. Parsing and wrapping never run in the input loop.
use crate::{
    i18n::Locale,
    render::{LinePaint, safe, styled_line},
    theme::Theme,
};
use guinea_core::Document;
use guinea_syntax::{BasicSyntax, Language, SyntaxProvider};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};
use unicode_segmentation::UnicodeSegmentation;

mod data;
mod diagram;
mod markdown;
mod media;
mod structured;
mod value;

const MAX_ROWS: usize = 100_000;
const MAX_RENDER_BYTES: usize = 16 * 1024 * 1024;
const MAX_PARSE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    #[default]
    Source,
    Split,
    Review,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum DataView {
    #[default]
    Primary,
    Tree,
    Table,
}

impl DataView {
    pub fn cycle(self, language: Language) -> Self {
        match language {
            Language::Json => match self {
                Self::Primary => Self::Tree,
                Self::Tree => Self::Table,
                Self::Table => Self::Primary,
            },
            Language::Csv | Language::Tsv | Language::Xml => match self {
                Self::Primary => Self::Tree,
                Self::Tree | Self::Table => Self::Primary,
            },
            _ => Self::Primary,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    id: u64,
    revision: u64,
    width: usize,
    language: Language,
    locale: Locale,
    column: usize,
    json_lines: bool,
    data_view: DataView,
}
#[derive(Default)]
pub struct OutlineEntry {
    pub level: usize,
    pub title: String,
    pub row: usize,
    pub column: Option<usize>,
}
#[derive(Default)]
pub struct MarkdownStats {
    pub words: usize,
    pub headings: usize,
    pub tasks: usize,
    pub completed_tasks: usize,
    pub code_blocks: usize,
    pub tables: usize,
    pub links: usize,
    pub images: usize,
    pub diagrams: usize,
}
struct Content {
    lines: Vec<Line<'static>>,
    outline: Vec<OutlineEntry>,
    stats: Option<MarkdownStats>,
}
struct Rendered {
    bytes: usize,
    key: Key,
    markdown_path: Option<PathBuf>,
    lines: Vec<Line<'static>>,
    error: bool,
    outline: Vec<OutlineEntry>,
    stats: Option<MarkdownStats>,
}

impl Rendered {
    fn matches(&self, key: Key, markdown_path: Option<&Path>) -> bool {
        self.key == key && self.markdown_path.as_deref() == markdown_path
    }
}

#[derive(Default)]
pub struct Review {
    pub mode: ViewMode,
    pub data_view: DataView,
    pub top: usize,
    pub width: usize,
    pub column: usize,
    pub outline_visible: bool,
    pub outline_focus: bool,
    pub outline_selected: usize,
    desired: Option<(Key, Instant)>,
    pending: Option<Receiver<Rendered>>,
    cached: Option<Rendered>,
}

fn review_path(document: &Document) -> Option<&Path> {
    document
        .path
        .as_deref()
        .or(document.recovery_source.as_deref())
}

fn json_lines(document: &Document) -> bool {
    review_path(document)
        .and_then(|p| p.extension())
        .and_then(|s| s.to_str())
        .is_some_and(|s| matches!(s.to_ascii_lowercase().as_str(), "jsonl" | "ndjson"))
}

fn markdown_path(document: &Document, language: Language) -> Option<&Path> {
    if language == Language::Markdown {
        review_path(document)
    } else {
        None
    }
}

impl Review {
    fn key(&self, document: &Document, locale: Locale) -> Key {
        Key {
            id: document.id,
            revision: document.revision(),
            width: self.width.max(1),
            language: crate::app::document_language(document),
            locale,
            column: self.column,
            json_lines: json_lines(document),
            data_view: self.data_view,
        }
    }

    pub fn suspend(&mut self) {
        self.desired = None;
        // A rendezvous channel has no queued payload to destroy on the UI.
        // Disconnect lets a completed inactive worker discard its own output.
        self.pending = None;
    }
    pub fn needs_poll(&self, document: &Document, locale: Locale) -> bool {
        self.busy()
            || (self.mode != ViewMode::Source
                && self.width > 0
                && self.cached.as_ref().is_none_or(|cache| {
                    let key = self.key(document, locale);
                    !cache.matches(key, markdown_path(document, key.language))
                }))
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some() || self.desired.is_some()
    }
    pub fn ready(&self) -> bool {
        self.cached.is_some()
    }
    pub fn error(&self) -> bool {
        self.cached.as_ref().is_some_and(|cache| cache.error)
    }
    pub fn outline(&self) -> &[OutlineEntry] {
        self.cached.as_ref().map_or(&[], |c| c.outline.as_slice())
    }
    pub fn stats(&self) -> Option<&MarkdownStats> {
        self.cached.as_ref().and_then(|c| c.stats.as_ref())
    }
    pub fn max_column(&self) -> Option<usize> {
        self.outline().iter().filter_map(|e| e.column).max()
    }
    pub fn jump_heading(&mut self) {
        if let Some(entry) = self.outline().get(self.outline_selected) {
            if let Some(col) = entry.column {
                self.column = col;
            } else {
                self.top = entry.row;
            }
        }
        self.outline_focus = false;
    }
    pub fn cycle_data_view(&mut self, language: Language) -> bool {
        let next = self.data_view.cycle(language);
        if next == self.data_view {
            return false;
        }
        self.data_view = next;
        self.top = 0;
        self.outline_selected = 0;
        self.outline_focus = false;
        true
    }
    pub fn cache_bytes(&self) -> usize {
        self.cached.as_ref().map_or(0, |c| c.bytes)
    }
    pub fn release_cache(&mut self) {
        if let Some(cache) = self.cached.take()
            && let Err(cache) = crate::work::reclaim(cache)
        {
            self.cached = Some(cache);
        }
    }
    pub fn lines(&self) -> &[Line<'static>] {
        self.cached
            .as_ref()
            .map_or(&[], |cache| cache.lines.as_slice())
    }
    pub fn scroll(&mut self, delta: isize, height: usize) {
        self.top = self
            .top
            .saturating_add_signed(delta)
            .min(self.lines().len().saturating_sub(height));
    }
    pub fn poll(&mut self, document: &Document, basic: bool, locale: Locale) -> bool {
        let mut redraw = false;
        let key = self.key(document, locale);
        let markdown_path = markdown_path(document, key.language);
        if let Some(receiver) = &self.pending {
            match receiver.try_recv() {
                Ok(rendered) => {
                    self.pending = None;
                    if rendered.matches(key, markdown_path) {
                        self.cached = Some(rendered);
                        redraw = true;
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.cached = Some(Rendered {
                        bytes: 256,
                        key,
                        markdown_path: markdown_path.map(Path::to_path_buf),
                        lines: vec![Line::from("Review worker failed; source retained")],
                        error: true,
                        outline: Vec::new(),
                        stats: None,
                    });
                    redraw = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.mode == ViewMode::Source || self.width == 0 {
            self.desired = None;
            return redraw;
        }
        if self
            .cached
            .as_ref()
            .is_some_and(|cache| cache.matches(key, markdown_path))
        {
            self.desired = None;
            return redraw;
        }
        if self.desired.is_none_or(|(old, _)| old != key) {
            self.desired = Some((key, Instant::now()));
        }
        let initial = self.cached.is_none();
        if self.pending.is_none()
            && (initial
                || self
                    .desired
                    .is_some_and(|(_, since)| since.elapsed() >= Duration::from_millis(40)))
        {
            let Some(permit) = crate::work::Permit::acquire() else {
                return redraw;
            };
            let buffer = document.snapshot_buffer();
            let path = review_path(document).map(Path::to_path_buf);
            let (sender, receiver) = mpsc::sync_channel(0);
            self.pending = Some(receiver);
            thread::spawn(move || {
                let _permit = permit;
                let text = if buffer.len_bytes() <= MAX_PARSE_BYTES {
                    buffer.text()
                } else {
                    String::new()
                };
                let result = if buffer.len_bytes() > MAX_PARSE_BYTES {
                    Err("Review input exceeds 16 MiB; source remains complete".into())
                } else {
                    render_content(
                        &text,
                        key.language,
                        path.as_deref(),
                        key.width,
                        Theme::new(basic),
                        locale,
                        key.column,
                        key.data_view,
                    )
                };
                let (content, error) = match result {
                    Ok(content) => (content, false),
                    Err(error) => (
                        Content {
                            lines: vec![Line::styled(
                                safe(&error),
                                Style::default().fg(Theme::new(basic).danger),
                            )],
                            outline: vec![],
                            stats: None,
                        },
                        true,
                    ),
                };
                let bytes = content
                    .lines
                    .iter()
                    .map(|line| {
                        std::mem::size_of_val(line)
                            + line
                                .spans
                                .iter()
                                .map(|s| std::mem::size_of_val(s) + s.content.len())
                                .sum::<usize>()
                    })
                    .sum();
                let _ = sender.send(Rendered {
                    bytes,
                    key,
                    markdown_path: path.filter(|_| key.language == Language::Markdown),
                    lines: content.lines,
                    error,
                    outline: content.outline,
                    stats: content.stats,
                });
            });
        }
        redraw
    }
}

/// Coalesces spans and bounds output; long paragraphs cannot allocate one span
/// per character. Terminal cells, rather than bytes, determine wrapping.
struct Writer {
    allocated: usize,
    lines: Vec<Line<'static>>,
    spans: Vec<Span<'static>>,
    cell: usize,
    width: usize,
    locale: Locale,
    outline: Vec<OutlineEntry>,
    stats: Option<MarkdownStats>,
    images: media::ImageBudget,
}
impl Writer {
    fn new(width: usize, locale: Locale) -> Self {
        Self {
            locale,
            allocated: 0,
            outline: vec![],
            stats: None,
            images: Default::default(),
            lines: vec![],
            spans: vec![],
            cell: 0,
            width: width.max(1),
        }
    }
    fn full(&self) -> bool {
        self.lines.len() >= MAX_ROWS || self.allocated >= MAX_RENDER_BYTES
    }
    fn newline(&mut self) {
        if self.full() {
            return;
        }
        self.allocated += std::mem::size_of::<Line>();
        self.lines.push(Line::from(std::mem::take(&mut self.spans)));
        self.cell = 0;
    }
    fn blank(&mut self) {
        if !self.spans.is_empty() {
            self.newline();
        }
        if self.lines.last().is_some_and(|l| !l.spans.is_empty()) {
            self.newline();
        }
    }
    fn push(&mut self, text: &str, style: Style) {
        for g in text.graphemes(true) {
            if self.full() {
                return;
            }
            self.allocated = self
                .allocated
                .saturating_add(g.len() + std::mem::size_of::<Span>());
            if self.full() {
                return;
            }
            if g == "\n" || g == "\r\n" {
                self.newline();
                continue;
            }
            let (display, cells) = guinea_core::coordinates::display_grapheme(g, self.cell, 4);
            if self.cell + cells > self.width && self.cell > 0 {
                self.newline();
            }
            if cells > self.width {
                continue;
            }
            if let Some(last) = self.spans.last_mut().filter(|span| span.style == style) {
                last.content.to_mut().push_str(&display);
            } else {
                self.spans.push(Span::styled(display, style));
            }
            self.cell += cells;
        }
    }
    fn row(&mut self, line: Line<'static>) {
        if !self.spans.is_empty() {
            self.newline();
        }
        self.allocated = self.allocated.saturating_add(
            std::mem::size_of::<Line>()
                + line
                    .spans
                    .iter()
                    .map(|s| s.content.len() + std::mem::size_of::<Span>())
                    .sum::<usize>(),
        );
        if !self.full() {
            self.lines.push(line);
        }
    }
    fn finish(mut self) -> Vec<Line<'static>> {
        if !self.spans.is_empty() {
            self.newline();
        }
        if self.full() {
            self.lines.push(Line::from(
                self.locale
                    .tr("… Review limited to 100,000 rows or 16 MiB of display budget; source is complete.")
                    .into_owned(),
            ));
        }
        self.lines
    }
}

fn code(writer: &mut Writer, text: &str, language: Language, theme: Theme) {
    for raw in text.lines() {
        if writer.full() {
            break;
        }
        // Bound lexical work for enormous individual lines, then wrap the tail.
        let end = raw
            .char_indices()
            .nth(8192)
            .map_or(raw.len(), |(byte, _)| byte);
        let prefix = &raw[..end];
        let highlights = BasicSyntax.highlight_line(language, prefix, 0);
        let line = styled_line(
            prefix,
            0,
            0..0,
            0,
            usize::MAX / 2,
            4,
            LinePaint {
                cell_start: 0,
                theme,
                highlights: &highlights.spans,
                marks: &[],
            },
        );
        for span in line.spans {
            writer.push(&span.content, span.style);
        }
        writer.push(&raw[end..], Style::default().fg(theme.text));
        writer.newline();
    }
}

#[allow(clippy::too_many_arguments)]
fn render_content(
    text: &str,
    language: Language,
    path: Option<&std::path::Path>,
    width: usize,
    theme: Theme,
    locale: Locale,
    column: usize,
    data_view: DataView,
) -> Result<Content, String> {
    let mut writer = Writer::new(width, locale);
    let title = Style::default()
        .fg(theme.accent)
        .add_modifier(Modifier::BOLD);
    match language {
        Language::Markdown => markdown(&mut writer, text, path, theme),
        Language::Json => {
            let extension = path
                .and_then(|p| p.extension())
                .and_then(|p| p.to_str())
                .unwrap_or("");
            let is_jsonl = matches!(extension.to_ascii_lowercase().as_str(), "jsonl" | "ndjson");
            structured::json(&mut writer, text, is_jsonl, theme, column, data_view)?;
        }
        Language::Xml => structured::xml(&mut writer, text, theme, data_view)?,
        Language::Csv | Language::Tsv => {
            structured::table(
                &mut writer,
                text,
                language == Language::Tsv,
                theme,
                column,
                data_view,
            )?;
        }
        Language::Toml => {
            let value: toml::Value = toml::from_str(text).map_err(|e| format!("TOML: {e}"))?;
            writer.push(&writer.locale.tr("TOML · formatted view\n\n"), title);
            code(
                &mut writer,
                &toml::to_string_pretty(&value).map_err(|e| e.to_string())?,
                Language::Toml,
                theme,
            );
        }
        Language::Yaml => data::yaml(&mut writer, text, theme)?,
        Language::Json5 => data::json5(&mut writer, text, theme)?,
        Language::Notebook => data::notebook(&mut writer, text, theme)?,
        Language::Ini | Language::Env | Language::Config | Language::Properties => {
            data::config(&mut writer, text, language, theme)?
        }
        _ => {
            writer.push(
                &format!(
                    "{} · {}\n\n",
                    language.label(),
                    if locale == Locale::Vi {
                        "bản xem mã nguồn"
                    } else {
                        "source review"
                    }
                ),
                title,
            );
            code(&mut writer, text, language, theme);
        }
    }
    let outline = if matches!(
        language,
        Language::Markdown | Language::Json | Language::Csv | Language::Tsv | Language::Xml
    ) {
        std::mem::take(&mut writer.outline)
    } else {
        vec![]
    };
    let stats = if language == Language::Markdown {
        writer.stats.take()
    } else {
        None
    };
    Ok(Content {
        lines: writer.finish(),
        outline,
        stats,
    })
}

#[cfg(test)]
fn render(
    text: &str,
    language: Language,
    path: Option<&std::path::Path>,
    width: usize,
    theme: Theme,
    locale: Locale,
    column: usize,
) -> Result<Vec<Line<'static>>, String> {
    render_content(
        text,
        language,
        path,
        width,
        theme,
        locale,
        column,
        DataView::Primary,
    )
    .map(|content| content.lines)
}
fn markdown(writer: &mut Writer, text: &str, path: Option<&std::path::Path>, theme: Theme) {
    markdown::render(writer, text, path, theme);
}

fn xml(writer: &mut Writer, text: &str, theme: Theme) -> Result<(), String> {
    structured::xml(writer, text, theme, DataView::Primary)
}

fn cell(text: &str, width: usize) -> String {
    let mut out = String::new();
    let mut used = 0;
    for g in text.graphemes(true) {
        let printable = if g.chars().any(char::is_control) {
            "↵".into()
        } else {
            safe(g)
        };
        let cells = Line::from(printable.as_str()).width();
        if used + cells > width {
            while used >= width && !out.is_empty() {
                let (byte, last) = out.grapheme_indices(true).next_back().unwrap();
                used -= Line::from(last).width();
                out.truncate(byte);
            }
            out.push('…');
            used += 1;
            break;
        }
        out.push_str(&printable);
        used += cells;
    }
    out.push_str(&" ".repeat(width.saturating_sub(used)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use guinea_core::TextBuffer;
    #[test]
    fn markdown_review_resolves_relative_images_again_after_save_as() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("original");
        let destination = dir.path().join("destination");
        std::fs::create_dir(&original).unwrap();
        std::fs::create_dir(&destination).unwrap();
        std::fs::write(
            destination.join("local.svg"),
            r#"<svg width="8" height="8"><rect width="8" height="8" fill="red"/></svg>"#,
        )
        .unwrap();
        let mut doc = Document::from_text("![Preview](local.svg)");
        doc.path = Some(original.join("note.md"));
        let mut review = Review {
            mode: ViewMode::Review,
            width: 60,
            ..Review::default()
        };
        let mut settle = |doc: &Document| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while review.needs_poll(doc, Locale::En) {
                review.poll(doc, false, Locale::En);
                assert!(Instant::now() < deadline, "review did not finish");
                thread::sleep(Duration::from_millis(2));
            }
            review
                .lines()
                .iter()
                .flat_map(|line| line.spans.iter().map(|span| span.content.as_ref()))
                .collect::<String>()
        };
        assert!(settle(&doc).contains("Local image file was not found"));
        let revision = doc.revision();
        guinea_io::save(&mut doc, &destination.join("note.md")).unwrap();
        assert_eq!(doc.revision(), revision);
        assert!(settle(&doc).contains("IMAGE · 8×8 · SVG"));
        assert_eq!(doc.text(), "![Preview](local.svg)");
    }

    #[test]
    fn rich_markdown_has_navigable_outline_cards_stats_and_bounded_unicode_tables() {
        let text = "# Title\n\n## Details\n\n- [x] done\n- [ ] todo\n\n> [!NOTE]\n> A useful note.\n\n```rust\nfn main() { let tên = \"Việt\"; }\n```\n\n| Name | Value |\n|---|---|\n| 界 | **bold** |\n\n[Read](https://example.com)\n";
        for width in [24, 50, 100] {
            let result = render_content(
                text,
                Language::Markdown,
                None,
                width,
                Theme::new(false),
                Locale::En,
                0,
                DataView::Primary,
            )
            .unwrap();
            let stats = result.stats.unwrap();
            assert_eq!(
                (
                    stats.headings,
                    stats.tasks,
                    stats.completed_tasks,
                    stats.code_blocks,
                    stats.tables,
                    stats.links
                ),
                (2, 2, 1, 1, 1, 1)
            );
            assert_eq!(result.outline[1].title, "Details");
            assert!(result.outline[1].row < result.lines.len());
            assert!(
                result.lines.iter().all(|line| line.width() <= width),
                "width {width}"
            );
            let output = result
                .lines
                .iter()
                .flat_map(|l| l.spans.iter().map(|s| s.content.as_ref()))
                .collect::<String>();
            for expected in ["DOCUMENT", "NOTE", "LINK REFERENCES", "Name", "Việt"] {
                assert!(output.contains(expected), "{expected}");
            }
        }
    }
    #[test]
    fn stale_results_locale_and_resize_never_replace_source() {
        let mut d = Document::from_text("{\"old\": 1}");
        d.path = Some("data.json".into());
        let mut review = Review {
            mode: ViewMode::Split,
            width: 60,
            ..Review::default()
        };
        review.poll(&d, false, Locale::En);
        d.replace_range(0..d.buffer().len_chars(), "{\"latest\": 42}")
            .unwrap();
        review.width = 33;
        let deadline = Instant::now() + Duration::from_secs(5);
        while review.needs_poll(&d, Locale::Vi) {
            review.poll(&d, false, Locale::Vi);
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(2));
        }
        let key = review.cached.as_ref().unwrap().key;
        assert_eq!(
            (key.revision, key.width, key.locale),
            (d.revision(), 33, Locale::Vi)
        );
        assert!(!review.error());
        let rendered = review
            .lines()
            .iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.as_ref()))
            .collect::<String>();
        assert!(rendered.contains("latest"));
        assert!(!rendered.contains("old"));
        assert!(rendered.contains("bản xem"));
        assert_eq!(d.text(), "{\"latest\": 42}");
    }
    #[test]
    fn switching_away_from_pending_reviews_does_not_strand_worker_permits() {
        let d = Document::from_text("# Draft\n\nViệt e\u{301} 👩‍💻");
        let mut reviews = Vec::new();
        for _ in 0..20 {
            let mut review = Review {
                mode: ViewMode::Review,
                width: 60,
                ..Review::default()
            };
            review.poll(&d, false, Locale::En);
            review.suspend();
            assert!(!review.busy());
            reviews.push(review);
        }
        let mut active = Review {
            mode: ViewMode::Review,
            width: 60,
            ..Review::default()
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        while !active.ready() {
            active.poll(&d, false, Locale::En);
            assert!(
                Instant::now() < deadline,
                "inactive results held all permits"
            );
            thread::sleep(Duration::from_millis(2));
        }
        assert!(!active.error());
        assert_eq!(d.text(), "# Draft\n\nViệt e\u{301} 👩‍💻");
    }
    #[test]
    fn table_cells_remain_aligned_and_later_columns_are_reachable() {
        assert_eq!(Line::from(cell("abcdef", 3)).width(), 3);
        assert_eq!(Line::from(cell("界界界", 3)).width(), 3);
        let lines = render(
            "first,second,third\na,b,c\n",
            Language::Csv,
            None,
            50,
            Theme::new(false),
            Locale::En,
            2,
        )
        .unwrap();
        let text = lines
            .iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.as_ref()))
            .collect::<String>();
        assert!(text.contains("third"));
        assert!(!text.contains("second"));
    }
    fn plain(text: &str, language: Language, path: &str) -> Result<String, String> {
        render(
            text,
            language,
            Some(std::path::Path::new(path)),
            100,
            Theme::new(false),
            Locale::En,
            0,
        )
        .map(|lines| {
            lines
                .iter()
                .map(|l| {
                    l.spans
                        .iter()
                        .map(|s| s.content.as_ref())
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
    }
    #[test]
    fn markdown_formats_blocks_and_never_emits_terminal_escape() {
        let rendered = plain("# Title\n\n**bold** and `code`\n\n- [x] done\n\n```rust\nlet x = 1;\n```\n\n[link](https://example.com)\n\n\u{1b}[31m", Language::Markdown, "x.md").unwrap();
        for expected in ["Title", "bold", "[x]", "let x = 1;", "https://example.com"] {
            assert!(rendered.contains(expected));
        }
        assert!(!rendered.contains("**"));
        assert!(!rendered.contains('\u{1b}'));
    }
    #[test]
    fn structured_formats_report_errors_and_preserve_source_semantics() {
        let text = r#"{"z":[1,true,null],"a":"Việt"}"#;
        let rendered = plain(text, Language::Json, "a.json").unwrap();
        assert!(rendered.contains("  \"z\": ["));
        assert!(rendered.find("\"z\"") < rendered.find("\"a\""));
        assert!(plain("{bad}", Language::Json, "x.json").is_err());
        assert!(
            plain("{}\n{bad}", Language::Json, "x.jsonl")
                .unwrap_err()
                .contains("record 2")
        );
        assert!(
            plain("<a><b/></a>", Language::Xml, "x.xml")
                .unwrap()
                .contains("  <b/>")
        );
        for invalid in ["<a><b></a>", "<a>", "<a/><b/>"] {
            assert!(plain(invalid, Language::Xml, "x.xml").is_err(), "{invalid}");
        }
        assert!(
            plain(
                "name,value\n\"Việt, Nam\",\"a\nb\"\n",
                Language::Csv,
                "x.csv"
            )
            .unwrap()
            .contains("1 data rows")
        );
        assert!(plain("a,b\n1,2,3\n", Language::Csv, "x.csv").is_err());
        assert!(
            plain("a\tb\n界\t2", Language::Tsv, "x.tsv")
                .unwrap()
                .contains("界")
        );
    }

    #[test]
    fn markdown_renders_local_png_svg_html_img_and_guards_remote_or_missing() {
        let dir = tempfile::tempdir().unwrap();
        let png_path = dir.path().join("sample.png");
        let mut img = image::RgbaImage::new(16, 8);
        for (x, y, px) in img.enumerate_pixels_mut() {
            *px = image::Rgba([
                (x * 15) as u8,
                (y * 30) as u8,
                180,
                if x < 2 { 0 } else { 255 },
            ]);
        }
        img.save(&png_path).unwrap();

        let svg_path = dir.path().join("shape.svg");
        std::fs::write(
            &svg_path,
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 10"><rect x="1" y="1" width="8" height="8" fill="#22c55e"/><circle cx="15" cy="5" r="4" fill="orange"/></svg>"##,
        )
        .unwrap();

        let doc_path = dir.path().join("doc.md");
        let md = concat!(
            "# Media\n\n",
            "![Local PNG](sample.png)\n\n",
            "![Local SVG](shape.svg)\n\n",
            "<img src=\"sample.png\" alt=\"HTML Logo\">\n\n",
            "![Remote](https://example.com/pic.png)\n\n",
            "![Missing](missing.png)\n",
        );

        for width in [24, 60, 100] {
            let content = render_content(
                md,
                Language::Markdown,
                Some(&doc_path),
                width,
                Theme::new(false),
                Locale::En,
                0,
                DataView::Primary,
            )
            .unwrap();
            assert!(
                content.lines.iter().all(|l| l.width() <= width),
                "width {width} overflowed"
            );
            let stats = content.stats.unwrap();
            assert_eq!(stats.images, 5);
            let flat: String = content
                .lines
                .iter()
                .flat_map(|l| l.spans.iter().map(|s| s.content.as_ref()))
                .collect();
            assert!(flat.contains("16×8 · PNG"), "PNG metadata missing");
            if width >= 50 {
                assert!(flat.contains("20×10 · SVG"), "SVG metadata missing");
                assert!(flat.contains("REMOTE"), "remote guard missing");
                assert!(flat.contains("NOT FOUND"), "missing file guard missing");
            } else {
                assert!(flat.contains("20×10"), "SVG dimensions missing");
            }
            assert!(flat.contains('▀'), "half-block image pixels missing");
            assert!(flat.contains("HTML Logo"), "HTML img alt missing");
        }

        // Basic / monochrome theme uses shade blocks and no Color::Rgb.
        let mono = render_content(
            "![Mono](sample.png)\n",
            Language::Markdown,
            Some(&doc_path),
            60,
            Theme::new(true),
            Locale::Vi,
            0,
            DataView::Primary,
        )
        .unwrap();
        let has_rgb = mono.lines.iter().any(|l| {
            l.spans.iter().any(|s| {
                matches!(s.style.fg, Some(ratatui::style::Color::Rgb(_, _, _)))
                    || matches!(s.style.bg, Some(ratatui::style::Color::Rgb(_, _, _)))
            })
        });
        assert!(!has_rgb, "basic theme must not emit RGB image cells");
        let flat_vi: String = mono
            .lines
            .iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.as_ref()))
            .collect();
        assert!(flat_vi.contains("ẢNH · 16×8 · PNG"));
    }

    #[test]
    fn markdown_renders_mermaid_dot_and_ascii_diagrams_within_width() {
        let md = concat!(
            "# Diagrams\n\n",
            "```mermaid\n",
            "flowchart TD\n",
            "  subgraph Core\n",
            "    A[Input] -->|parse| B{Valid?}\n",
            "  end\n",
            "  B -->|yes| C[(Save)]\n",
            "  B -.->|no| D((Err))\n",
            "```\n\n",
            "```mermaid\n",
            "flowchart LR\n",
            "  S(Start) --> M[Process] --> E((Done))\n",
            "```\n\n",
            "```mermaid\n",
            "sequenceDiagram\n",
            "  participant U as User\n",
            "  participant G as Guinea\n",
            "  U->>G: Press F8\n",
            "  G-->>U: Show Review\n",
            "```\n\n",
            "```mermaid\n",
            "stateDiagram-v2\n",
            "  [*] --> Idle\n",
            "  Idle --> Editing : type\n",
            "  Editing --> [*]\n",
            "```\n\n",
            "```mermaid\n",
            "pie title Usage\n",
            "  \"Rust\" : 70\n",
            "  \"Python\" : 30\n",
            "```\n\n",
            "```mermaid\n",
            "classDiagram\n",
            "  class Document {\n",
            "    +id: u64\n",
            "    +insert()\n",
            "  }\n",
            "  Document --> Rope\n",
            "```\n\n",
            "```mermaid\n",
            "erDiagram\n",
            "  USER ||--o{ NOTE : owns\n",
            "```\n\n",
            "```dot\n",
            "digraph G {\n",
            "  rankdir=LR;\n",
            "  A -> B [label=\"next\"];\n",
            "}\n",
            "```\n\n",
            "```diagram\n",
            "+-----+     +-----+\n",
            "| CLI | --> | TUI |\n",
            "+-----+     +-----+\n",
            "```\n",
        );

        for width in [24, 50, 100] {
            let content = render_content(
                md,
                Language::Markdown,
                None,
                width,
                Theme::new(false),
                Locale::En,
                0,
                DataView::Primary,
            )
            .unwrap();
            assert!(
                content.lines.iter().all(|l| l.width() <= width),
                "diagram width {width} overflowed"
            );
            let stats = content.stats.unwrap();
            assert_eq!(stats.diagrams, 9);
            assert_eq!(stats.code_blocks, 0);
            let flat: String = content
                .lines
                .iter()
                .flat_map(|l| l.spans.iter().map(|s| s.content.as_ref()))
                .collect();
            let expected_list: &[&str] = if width >= 50 {
                &[
                    "Mermaid TD",
                    "Mermaid LR",
                    "Mermaid Sequence",
                    "Mermaid State",
                    "Usage",
                    "Mermaid Class",
                    "Mermaid ER",
                    "DOT",
                    "DIAGRAM",
                    "Input",
                    "Guinea",
                    "70.0%",
                    "Document",
                    "USER",
                ]
            } else {
                &["DIAGRAM", "Input", "Guinea", "70.0%", "Document", "USER"]
            };
            for expected in expected_list {
                assert!(flat.contains(expected), "width {width}: missing {expected}");
            }
        }
    }

    #[test]
    fn json_review_supports_formatted_tree_table_jsonl_and_outline() {
        let array_json =
            r#"[{"id":1,"name":"Việt","active":true},{"id":2,"name":"Note","active":false}]"#;
        let formatted = render_content(
            array_json,
            Language::Json,
            Some(std::path::Path::new("items.json")),
            90,
            Theme::new(false),
            Locale::En,
            0,
            DataView::Primary,
        )
        .unwrap();
        assert_eq!(formatted.outline.len(), 2);
        assert!(formatted.outline[0].title.contains("Việt"));

        let tree = render_content(
            array_json,
            Language::Json,
            Some(std::path::Path::new("items.json")),
            90,
            Theme::new(false),
            Locale::En,
            0,
            DataView::Tree,
        )
        .unwrap();
        let tree_text: String = tree
            .lines
            .iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.as_ref()))
            .collect();
        assert!(tree_text.contains("├─") || tree_text.contains("└─"));
        assert!(tree_text.contains("tree view"));
        assert!(!tree.outline.is_empty());

        let table = render_content(
            array_json,
            Language::Json,
            Some(std::path::Path::new("items.json")),
            90,
            Theme::new(false),
            Locale::En,
            0,
            DataView::Table,
        )
        .unwrap();
        let table_text: String = table
            .lines
            .iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.as_ref()))
            .collect();
        assert!(table_text.contains("╭"));
        assert!(table_text.contains("int"));
        assert!(table_text.contains("bool"));
        assert_eq!(table.outline.len(), 3);
        assert_eq!(table.outline[2].column, Some(2));

        let jsonl = "{\"k\":1}\n{\"k\":2}\n";
        let jsonl_table = render_content(
            jsonl,
            Language::Json,
            Some(std::path::Path::new("events.jsonl")),
            80,
            Theme::new(false),
            Locale::Vi,
            0,
            DataView::Table,
        )
        .unwrap();
        let jl_text: String = jsonl_table
            .lines
            .iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.as_ref()))
            .collect();
        assert!(jl_text.contains("2 bản ghi"));
        assert!(jl_text.contains("╭"));
    }

    #[test]
    fn sparse_json_tables_keep_late_columns_and_rows_reachable() {
        let keys = (0..129)
            .map(|col| format!(r#""k{col:03}":"value{col:03}""#))
            .collect::<Vec<_>>()
            .join(",");
        let first = format!("{{{keys}}}");
        let last = r#"{"k127":"late"}"#;
        let overflow = r#"{"k127":"past-row-limit"}"#;
        let array = format!("[{first},{}{last},{overflow}]", "{},".repeat(9_998));
        let jsonl = format!("{first}\n{}{last}\n{overflow}", "{}\n".repeat(9_998));
        let object = format!(r#"{{"items":{array}}}"#);
        for (text, filename) in [
            (&array, "items.json"),
            (&jsonl, "items.jsonl"),
            (&object, "nested.json"),
        ] {
            let rendered = render_content(
                text,
                Language::Json,
                Some(std::path::Path::new(filename)),
                80,
                Theme::new(false),
                Locale::En,
                127,
                DataView::Table,
            )
            .unwrap();
            assert_eq!(rendered.outline.len(), 128);
            assert_eq!(rendered.outline[127].column, Some(127));
            let rows: Vec<String> = rendered
                .lines
                .iter()
                .map(|line| {
                    line.spans
                        .iter()
                        .map(|span| span.content.as_ref())
                        .collect()
                })
                .collect();
            assert!(rows.iter().any(|row| row.contains("value127")));
            assert!(rows.iter().any(|row| row.contains("│     2 │ ·")));
            assert!(rows.iter().any(|row| row.contains("│ 10000 │ late")));
            assert!(!rows.iter().any(|row| row.starts_with("│ 10001 │")));
        }
    }

    #[test]
    fn csv_review_infers_types_renders_boxed_table_cards_and_column_outline() {
        let csv = "id,name,score,ok,date,note\n1,An,9.5,true,2026-11-29,\"line one\nline two\"\n2,Bình,8,false,2026-12-01,\n";
        let table = render_content(
            csv,
            Language::Csv,
            Some(std::path::Path::new("scores.csv")),
            90,
            Theme::new(false),
            Locale::En,
            0,
            DataView::Primary,
        )
        .unwrap();
        assert_eq!(table.outline.len(), 6);
        assert_eq!(table.outline[0].column, Some(0));
        assert!(table.outline[0].title.contains("int"));
        assert!(table.outline[2].title.contains("num"));
        assert!(table.outline[3].title.contains("bool"));
        assert!(table.outline[4].title.contains("date"));
        let table_text: String = table
            .lines
            .iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.as_ref()))
            .collect();
        assert!(table_text.contains("╭"));
        assert!(table_text.contains("2 data rows"));
        assert!(table_text.contains('·'));

        let cards = render_content(
            csv,
            Language::Csv,
            Some(std::path::Path::new("scores.csv")),
            90,
            Theme::new(false),
            Locale::Vi,
            0,
            DataView::Tree,
        )
        .unwrap();
        assert_eq!(cards.outline.len(), 2);
        assert_eq!(cards.outline[0].column, None);
        let cards_text: String = cards
            .lines
            .iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.as_ref()))
            .collect();
        assert!(cards_text.contains("Bản ghi #1"));
        assert!(cards_text.contains("line one"));
        assert!(cards_text.contains("line two"));
    }

    #[test]
    fn xml_review_renders_summary_colorized_structure_tree_and_outline() {
        let xml = "<?xml version=\"1.0\"?>\n<?demo before?>\n<!-- demo -->\n<catalog xmlns:app=\"https://example.com\">\n  <book id=\"b1\"><title>Guinea</title><note><![CDATA[a < b]]>&amp;</note></book>\n  <empty/>\n</catalog>\n<!-- after --><?demo after?>";
        let structure = render_content(
            xml,
            Language::Xml,
            Some(std::path::Path::new("books.xml")),
            100,
            Theme::new(false),
            Locale::En,
            0,
            DataView::Primary,
        )
        .unwrap();
        let text: String = structure
            .lines
            .iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.as_ref()))
            .collect();
        assert!(text.contains("<catalog>"));
        assert!(text.contains("5 elements"));
        assert!(text.contains("1 ns"));
        assert!(text.contains("CDATA"));
        assert!(
            structure
                .outline
                .iter()
                .any(|e| e.title.contains("book id=\"b1\""))
        );

        let tree = render_content(
            xml,
            Language::Xml,
            Some(std::path::Path::new("books.xml")),
            100,
            Theme::new(false),
            Locale::Vi,
            0,
            DataView::Tree,
        )
        .unwrap();
        let tree_text: String = tree
            .lines
            .iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.as_ref()))
            .collect();
        assert!(tree_text.contains("5 phần tử"));
        assert!(tree_text.contains("├─ title: Guinea"));
        assert!(tree_text.contains("book [id=b1]"));
        assert!(tree_text.contains("CDATA: a < b"));
    }

    #[test]
    fn xml_review_rejects_content_outside_the_root() {
        for (xml, invalid_content) in [
            ("<![CDATA[outside]]><root/>", "CDATA"),
            ("<root/><![CDATA[]]>", "CDATA"),
            ("&#32;<root/>", "entity reference"),
            ("<root/>&amp;", "entity reference"),
            ("<root/>\u{a0}", "text"),
        ] {
            for view in [DataView::Primary, DataView::Tree] {
                let error = render_content(
                    xml,
                    Language::Xml,
                    None,
                    100,
                    Theme::new(false),
                    Locale::En,
                    0,
                    view,
                )
                .err()
                .expect("content outside the XML root must fail");
                assert_eq!(
                    error,
                    format!("XML: {invalid_content} outside the root element")
                );
            }
        }
    }
}
