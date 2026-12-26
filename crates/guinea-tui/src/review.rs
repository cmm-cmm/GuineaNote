//! Cached, read-only review. Parsing and wrapping never run in the input loop.
use crate::{
    i18n::Locale,
    render::{LinePaint, safe, styled_line},
    theme::Theme,
};
use guinea_core::Document;
use guinea_syntax::{BasicSyntax, Language, LineState};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};
use unicode_segmentation::UnicodeSegmentation;

mod data;
mod diagnostic;
mod diagram;
pub mod grid;
pub mod grid_view;
mod growing;
mod json_pretty;
mod log;
mod markdown;
mod media;
mod sql;
mod structured;
mod value;

pub(crate) use sql::format_sql;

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
    /// Next view for `v`: delimited data alternates grid and record cards;
    /// JSON, XML and YAML go formatted/structure → tree → grid; TOML formatted ↔ grid.
    pub fn cycle(self, language: Language, as_table: bool) -> Self {
        if as_table || matches!(language, Language::Csv | Language::Tsv) {
            return match self {
                Self::Primary => Self::Tree,
                Self::Tree | Self::Table => Self::Primary,
            };
        }
        match language {
            Language::Json | Language::Xml | Language::Yaml => match self {
                Self::Primary => Self::Tree,
                Self::Tree => Self::Table,
                Self::Table => Self::Primary,
            },
            Language::Toml | Language::Sql => match self {
                Self::Primary => Self::Table,
                Self::Tree | Self::Table => Self::Primary,
            },
            _ => Self::Primary,
        }
    }
}

/// Whether a language/view pair shows the interactive data grid.
pub fn grid_view(language: Language, view: DataView, as_table: bool) -> bool {
    if as_table || matches!(language, Language::Csv | Language::Tsv) {
        return view != DataView::Tree;
    }
    view == DataView::Table
        && matches!(
            language,
            Language::Json | Language::Xml | Language::Yaml | Language::Toml | Language::Sql
        )
}

/// Languages whose review has its own structured header and outline, and
/// switches views with `v`.
pub fn structured(language: Language) -> bool {
    matches!(
        language,
        Language::Json
            | Language::Csv
            | Language::Tsv
            | Language::Xml
            | Language::Yaml
            | Language::Toml
            | Language::Sql
            | Language::Other("Log")
    )
}

/// How delimited text becomes a table.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct TableOptions {
    /// Review any text (logs, reports, `.txt`/`.dat` exports) as a table.
    pub as_table: bool,
    /// First row as header: detected (`None`) or forced with `h`.
    pub header: Option<bool>,
}

/// Cell cursor of the data grid, in view rows (after filter/sort).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub row: usize,
    pub col: usize,
    /// First visible column (the frame keeps the cursor column visible).
    pub left: usize,
}

/// Columns and rows of the grid drawn in the last frame, for mouse clicks.
#[derive(Debug, Default, Clone)]
pub struct GridHit {
    pub header: ratatui::layout::Rect,
    pub rows: ratatui::layout::Rect,
    /// Screen x range and grid column of each drawn column.
    pub columns: Vec<(u16, u16, usize)>,
}

static GENERATION: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, PartialEq, Eq)]
struct OrderKey {
    generation: u64,
    query: grid::Query,
}

struct Order {
    key: OrderKey,
    rows: Arc<Vec<u32>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    id: u64,
    revision: u64,
    width: usize,
    language: Language,
    locale: Locale,
    /// Rendered text carries colours, so a new palette renders again.
    theme: Theme,
    json_lines: bool,
    data_view: DataView,
    table: TableOptions,
    /// Markdown still arriving: only its settled part is rendered.
    growing: bool,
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
    /// Rows at the end that are not the text itself (Markdown's list of
    /// link addresses).
    appendix: usize,
    outline: Vec<OutlineEntry>,
    stats: Option<MarkdownStats>,
    grid: Option<grid::Grid>,
    source_map: Vec<(usize, usize)>,
}
struct Rendered {
    bytes: usize,
    key: Key,
    markdown_path: Option<PathBuf>,
    lines: Vec<Line<'static>>,
    error: bool,
    outline: Vec<OutlineEntry>,
    stats: Option<MarkdownStats>,
    grid: Option<Arc<grid::Grid>>,
    source_map: Vec<(usize, usize)>,
    generation: u64,
    /// How long it took to render.
    took: Duration,
    appendix: usize,
}

impl Rendered {
    fn matches(&self, key: Key, markdown_path: Option<&Path>) -> bool {
        self.key == key && self.markdown_path.as_deref() == markdown_path
    }
    /// An earlier revision of the same document, rendered the same way: it
    /// is shown while the newer text renders, so text that keeps changing
    /// (an AI answer streaming in) grows on screen instead of waiting.
    fn earlier(&self, key: Key, markdown_path: Option<&Path>) -> bool {
        self.key.revision < key.revision
            && Key {
                revision: key.revision,
                ..self.key
            } == key
            && self.markdown_path.as_deref() == markdown_path
    }
    /// Another text in the same view: only the words are behind, not the
    /// width, the colours or the kind of view.
    fn same_view(&self, key: Key) -> bool {
        Key {
            id: key.id,
            revision: key.revision,
            growing: key.growing,
            ..self.key
        } == key
    }
}

/// How long the view may lag behind the text before it says so: text that
/// changes all the time would otherwise flip the key hints to "Updating…"
/// and back at every render.
const LAG: Duration = Duration::from_millis(400);

#[derive(Default)]
pub struct Review {
    /// The palette of the last poll; part of the render key.
    theme: Theme,
    pub mode: ViewMode,
    pub data_view: DataView,
    pub top: usize,
    pub width: usize,
    pub outline_visible: bool,
    pub outline_focus: bool,
    pub outline_selected: usize,
    pub table: TableOptions,
    pub cursor: Cursor,
    pub query: grid::Query,
    /// Record panel beside the grid (Enter).
    pub detail: bool,
    /// Data rows the last frame showed (grid paging).
    pub grid_page: usize,
    /// Last editor viewport synced into Split view: `(doc_id, top, total, gen)`.
    synced_editor: Option<(u64, usize, usize, u64)>,
    /// The text is still arriving (a streaming AI answer).
    pub growing: bool,
    /// The view moves on when arriving text passes its last row. Off once
    /// the reader scrolls up, on again when they reach the end.
    follow: bool,
    /// Where [`Review::place`] left the view while the text was arriving. A
    /// different `top` means the reader scrolled.
    placed: Option<usize>,
    /// Split view: the editor position at which arriving text, not the
    /// editor, places the review.
    held_sync: Option<usize>,
    /// When the cached render first fell behind the text, and whether the
    /// view says so ([`Review::lagging`]).
    behind: Option<Instant>,
    lagging: bool,
    /// The key still to render, when it first went stale and when it last
    /// changed.
    desired: Option<(Key, Instant, Instant)>,
    pending: Option<Receiver<Rendered>>,
    cached: Option<Rendered>,
    order: Option<Order>,
    order_pending: Option<(OrderKey, Receiver<Vec<u32>>)>,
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
        let language = crate::app::document_language(document);
        Key {
            id: document.id,
            revision: document.revision(),
            // The grid is laid out per frame, so width changes reuse it.
            width: if grid_view(language, self.data_view, self.table.as_table) {
                0
            } else {
                self.width.max(1)
            },
            language,
            locale,
            theme: self.theme,
            json_lines: json_lines(document),
            data_view: self.data_view,
            table: self.table,
            growing: self.growing && language == Language::Markdown && !self.table.as_table,
        }
    }

    /// Starts (or starts over) showing text as it arrives.
    pub fn start_growing(&mut self) {
        self.release_cache();
        self.suspend();
        self.growing = true;
        self.follow = true;
        self.top = 0;
        self.placed = Some(0);
        self.outline_selected = 0;
        self.outline_focus = false;
        self.held_sync = None;
    }

    /// The text is complete: it renders once more, whole.
    pub fn stop_growing(&mut self) {
        self.growing = false;
        self.caught_up();
    }

    /// Places a text view of `height` rows before it is drawn.
    ///
    /// While text arrives, rows already on screen stay where they are: the
    /// view fills from the top, and when it is full it moves on by half a
    /// page at once instead of shifting every row for each new line. What is on
    /// screen then stays put when the text is complete, too.
    pub(crate) fn place(&mut self, height: usize) {
        let total = self.lines().len();
        let limit = total.saturating_sub(height);
        if self.growing || (self.placed.is_some() && self.follow) {
            let text = total - self.cached.as_ref().map_or(0, |c| c.appendix.min(total));
            let used = text
                - self.lines()[..text]
                    .iter()
                    .rev()
                    .take_while(|line| line.spans.iter().all(|s| s.content.trim().is_empty()))
                    .count();
            if let Some(placed) = self.placed
                && self.top != placed
            {
                self.follow = self.top > placed && self.top + height >= used;
            }
            if self.follow && used > self.top + height {
                let room = if self.growing { (height / 2).max(1) } else { 0 };
                self.top = (used + room).saturating_sub(height);
            }
            self.top = self.top.min(used.saturating_sub(1));
            self.placed = Some(self.top);
            // The whole text is in place: from here on only the reader
            // moves the view.
            if !self.growing && self.cached.as_ref().is_some_and(|c| !c.key.growing) {
                self.follow = false;
            }
        } else if self.placed == Some(self.top) && self.top > limit {
            self.top = self.top.min(total.saturating_sub(1));
        } else {
            self.placed = None;
            self.top = self.top.min(limit);
        }
    }

    /// The source line at the top of a complete text view of `lines` source
    /// lines, for showing the source at the same place.
    pub(crate) fn source_top(&self, lines: usize) -> Option<usize> {
        let cached = self.cached.as_ref().filter(|c| !c.key.growing)?;
        let rows: Vec<_> = cached.source_map.iter().map(|&(l, r)| (r, l)).collect();
        (!rows.is_empty()).then(|| {
            interpolate_source_map(&rows, self.top, cached.lines.len(), lines)
                .min(lines.saturating_sub(1))
        })
    }

    /// Moves a complete text view to source line `line` of `lines`.
    pub(crate) fn show_source_line(&mut self, line: usize, lines: usize) {
        if let Some(cached) = self.cached.as_ref().filter(|c| !c.key.growing)
            && !cached.source_map.is_empty()
        {
            let total = cached.lines.len();
            self.top = interpolate_source_map(&cached.source_map, line, lines, total);
        }
    }

    /// Whether the view has been behind the text long enough to say so.
    pub fn lagging(&self) -> bool {
        self.lagging
    }

    pub fn suspend(&mut self) {
        self.desired = None;
        self.synced_editor = None;
        // A rendezvous channel has no queued payload to destroy on the UI.
        // Disconnect lets a completed inactive worker discard its own output.
        self.pending = None;
        self.order_pending = None;
    }

    pub fn reset_sync(&mut self) {
        self.synced_editor = None;
        self.held_sync = None;
    }

    /// Synchronizes the Split review viewport to the editor's scroll position.
    /// Runs only when the editor viewport or rendered revision changes, so
    /// direct mouse-wheel scrolling over the review pane is preserved until
    /// the editor itself moves again.
    pub fn sync_to_editor(
        &mut self,
        doc_id: u64,
        editor_top: usize,
        editor_visible: usize,
        editor_total: usize,
        review_height: usize,
    ) {
        if self.mode != ViewMode::Split {
            return;
        }
        // Arriving text with the editor at its end: the review follows the
        // text by itself, and stays there when the text is complete, until
        // the editor moves.
        if self.growing && editor_top + editor_visible >= editor_total {
            if self.held_sync.is_none() {
                self.follow = true;
                self.placed = Some(self.top);
            }
            self.held_sync = Some(editor_top);
            self.synced_editor = None;
            return;
        }
        if self.growing || self.held_sync != Some(editor_top) {
            self.held_sync = None;
        }
        let Some(cached) = self.cached.as_ref() else {
            return;
        };
        let key = (doc_id, editor_top, editor_total, cached.generation);
        if self.held_sync.is_some() {
            self.synced_editor = Some(key);
            return;
        }
        if self.synced_editor == Some(key) {
            return;
        }
        self.synced_editor = Some(key);

        if let Some(grid) = cached.grid.as_ref() {
            let view_rows = self.view_rows();
            if view_rows == 0 {
                return;
            }
            let target = if self.query.filter.is_empty()
                && self.query.sort.is_none()
                && grid.delimiter.is_some()
            {
                editor_top
                    .saturating_sub(usize::from(grid.header_row == Some(true)))
                    .min(view_rows - 1)
            } else {
                let editor_max = editor_total.saturating_sub(editor_visible);
                if editor_top == 0 || editor_max == 0 {
                    0
                } else if editor_top >= editor_max {
                    view_rows - 1
                } else {
                    (editor_top * (view_rows - 1) + editor_max / 2) / editor_max
                }
            };
            let page = self.grid_page.max(1);
            self.cursor.row = target;
            self.top = target.min(view_rows.saturating_sub(page));
            return;
        }

        let review_total = cached.lines.len();
        let review_max = review_total.saturating_sub(review_height.max(1));
        if editor_top == 0 || review_max == 0 || editor_total <= editor_visible {
            self.top = 0;
            return;
        }
        let editor_max = editor_total.saturating_sub(editor_visible);
        if editor_top >= editor_max {
            self.top = review_max;
            return;
        }
        let mapped = if !cached.source_map.is_empty() {
            interpolate_source_map(&cached.source_map, editor_top, editor_total, review_total)
        } else {
            (editor_top * review_max + editor_max / 2) / editor_max
        };
        self.top = mapped.min(review_max);
    }
    pub fn needs_poll(&self, document: &Document, locale: Locale) -> bool {
        self.busy()
            || (self.mode != ViewMode::Source && self.order_needed())
            || (self.mode != ViewMode::Source
                && self.width > 0
                && self.cached.as_ref().is_none_or(|cache| {
                    let key = self.key(document, locale);
                    !cache.matches(key, markdown_path(document, key.language))
                }))
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some() || self.desired.is_some() || self.order_pending.is_some()
    }

    // ----- Data grid -------------------------------------------------------

    pub fn grid(&self) -> Option<&grid::Grid> {
        self.cached.as_ref().and_then(|c| c.grid.as_deref())
    }

    fn order_key(&self) -> Option<OrderKey> {
        let cache = self.cached.as_ref()?;
        cache.grid.as_ref()?;
        Some(OrderKey {
            generation: cache.generation,
            query: self.query.clone(),
        })
    }

    fn order_needed(&self) -> bool {
        !self.query.identity()
            && self
                .order_key()
                .is_some_and(|key| self.order.as_ref().is_none_or(|o| o.key != key))
    }

    /// Filter/sort result is still being computed for the current grid.
    pub fn ordering(&self) -> bool {
        self.order_needed()
    }

    fn current_order(&self) -> Option<&[u32]> {
        if self.query.identity() {
            return None;
        }
        let key = self.order_key()?;
        self.order
            .as_ref()
            .filter(|o| o.key == key)
            .map(|o| o.rows.as_slice())
    }

    /// Rows shown after filtering (all rows until a filter result arrives).
    pub fn view_rows(&self) -> usize {
        match (self.current_order(), self.grid()) {
            (Some(order), _) => order.len(),
            (None, Some(grid)) => grid.rows(),
            _ => 0,
        }
    }

    /// The grid rows in view order (filtered and sorted), at most `limit`.
    pub fn view_row_list(&self, limit: usize) -> Vec<usize> {
        (0..self.view_rows().min(limit))
            .map(|i| self.view_row(i))
            .collect()
    }

    /// Grid row shown at view position `index`.
    pub fn view_row(&self, index: usize) -> usize {
        self.current_order()
            .and_then(|o| o.get(index))
            .map_or(index, |&r| r as usize)
    }

    fn clamp_cursor(&mut self) {
        // Text views keep their scroll position across renders (the frame
        // clamps it); only the data grid has a cell cursor to keep in view.
        if self.grid().is_none() && self.current_order().is_none() {
            return;
        }
        let rows = self.view_rows();
        let cols = self.grid().map_or(0, grid::Grid::cols);
        self.cursor.row = self.cursor.row.min(rows.saturating_sub(1));
        self.cursor.col = self.cursor.col.min(cols.saturating_sub(1));
        let page = self.grid_page.max(1);
        if self.cursor.row < self.top {
            self.top = self.cursor.row;
        } else if self.cursor.row >= self.top + page {
            self.top = self.cursor.row + 1 - page;
        }
        self.top = self.top.min(rows.saturating_sub(page));
    }

    /// Moves the cell cursor; the view follows it.
    pub fn grid_move(&mut self, rows: isize, cols: isize) {
        self.cursor.row = self.cursor.row.saturating_add_signed(rows);
        self.cursor.col = self.cursor.col.saturating_add_signed(cols);
        self.clamp_cursor();
    }

    pub fn grid_home(&mut self) {
        self.cursor.row = 0;
        self.clamp_cursor();
    }

    pub fn grid_end(&mut self) {
        self.cursor.row = usize::MAX;
        self.clamp_cursor();
    }

    pub fn grid_select(&mut self, row: usize, col: usize) {
        self.cursor.row = row;
        self.cursor.col = col;
        self.clamp_cursor();
    }

    /// Ascending → descending → unsorted for the cursor column.
    pub fn toggle_sort(&mut self) {
        let col = self.cursor.col;
        self.query.sort = match self.query.sort {
            Some((c, false)) if c == col => Some((col, true)),
            Some((c, true)) if c == col => None,
            _ => Some((col, false)),
        };
    }

    pub fn set_filter(&mut self, filter: &str) {
        self.query.filter = filter.trim().to_string();
        self.cursor.row = 0;
        self.top = 0;
    }

    /// Text of the cursor cell, or of its whole row as TSV.
    pub fn copy_text(&self, row: bool) -> Option<String> {
        let grid = self.grid()?;
        if grid.rows() == 0 || self.view_rows() == 0 {
            return None;
        }
        let source = self.view_row(self.cursor.row);
        Some(if row {
            grid.row_tsv(source)
        } else {
            grid.cell(source, self.cursor.col.min(grid.cols() - 1))
                .to_string()
        })
    }

    fn poll_order(&mut self) -> bool {
        let mut redraw = false;
        if let Some((key, receiver)) = &self.order_pending {
            match receiver.try_recv() {
                Ok(rows) => {
                    if self.order_key().as_ref() == Some(key) {
                        self.order = Some(Order {
                            key: key.clone(),
                            rows: Arc::new(rows),
                        });
                        self.clamp_cursor();
                        redraw = true;
                    }
                    self.order_pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.order_pending = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if !self.order_needed() {
            return redraw;
        }
        let Some(key) = self.order_key() else {
            return redraw;
        };
        if self.order_pending.as_ref().is_some_and(|(k, _)| *k == key) {
            return redraw;
        }
        let Some(permit) = crate::work::Permit::acquire() else {
            return redraw;
        };
        let Some(grid) = self.cached.as_ref().and_then(|c| c.grid.clone()) else {
            return redraw;
        };
        let (sender, receiver) = mpsc::sync_channel(1);
        let query = key.query.clone();
        self.order_pending = Some((key, receiver));
        thread::spawn(move || {
            let _permit = permit;
            let _ = sender.send(grid::order(&grid, &query));
        });
        redraw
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
    pub fn jump_heading(&mut self) {
        if let Some(entry) = self.outline().get(self.outline_selected) {
            if let Some(col) = entry.column {
                self.cursor.col = col;
                self.clamp_cursor();
            } else {
                self.top = entry.row;
            }
        }
        self.outline_focus = false;
    }

    /// Scrolls to the next (or previous) heading of the outline after (or
    /// before) the top row, and selects it there. False when there is none.
    pub fn step_heading(&mut self, forward: bool, height: usize) -> bool {
        let top = self.top;
        let target = if forward {
            self.outline()
                .iter()
                .position(|entry| entry.column.is_none() && entry.row > top)
        } else {
            self.outline()
                .iter()
                .rposition(|entry| entry.column.is_none() && entry.row < top)
        };
        let Some(index) = target else {
            return false;
        };
        self.outline_selected = index;
        let row = self.outline()[index].row;
        self.top = row.min(self.lines().len().saturating_sub(height));
        // A heading near the end may not reach the top; stepping again must
        // still move on rather than find the same one.
        if forward && self.top < row {
            self.top = row.min(self.lines().len().saturating_sub(1));
        }
        true
    }
    pub fn cycle_data_view(&mut self, language: Language) -> bool {
        let next = self.data_view.cycle(language, self.table.as_table);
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
        let (total, height) = if self.grid().is_some() {
            (self.view_rows(), self.grid_page.max(1))
        } else {
            (self.lines().len(), height)
        };
        // A view resting below its last full page (text that was arriving)
        // is not pulled back by scrolling down.
        self.top = self
            .top
            .saturating_add_signed(delta)
            .min(total.saturating_sub(height).max(self.top));
    }
    pub fn poll(&mut self, document: &Document, theme: Theme, locale: Locale) -> bool {
        let mut redraw = false;
        self.theme = theme;
        if self.mode != ViewMode::Source {
            redraw |= self.poll_order();
        }
        let key = self.key(document, locale);
        let markdown_path = markdown_path(document, key.language);
        if let Some(receiver) = &self.pending {
            match receiver.try_recv() {
                Ok(rendered) => {
                    self.pending = None;
                    if rendered.matches(key, markdown_path) || rendered.earlier(key, markdown_path)
                    {
                        self.cached = Some(rendered);
                        self.clamp_cursor();
                        self.caught_up();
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
                        grid: None,
                        source_map: Vec::new(),
                        generation: 0,
                        took: Duration::ZERO,
                        appendix: 0,
                    });
                    redraw = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.mode == ViewMode::Source || self.width == 0 {
            self.desired = None;
            self.caught_up();
            return redraw;
        }
        if self
            .cached
            .as_ref()
            .is_some_and(|cache| cache.matches(key, markdown_path))
        {
            self.desired = None;
            self.caught_up();
            return redraw;
        }
        let now = Instant::now();
        // A new width or kind of view says at once that it is on its way;
        // new words only when they take long.
        let since = *self.behind.get_or_insert(now);
        if !self.lagging
            && !key.growing
            && (now.duration_since(since) >= LAG
                || self.cached.as_ref().is_some_and(|c| !c.same_view(key)))
        {
            self.lagging = true;
            redraw = true;
        }
        match &mut self.desired {
            Some((old, _, last)) if *old != key => {
                *old = key;
                *last = now;
            }
            Some(_) => {}
            None => self.desired = Some((key, now, now)),
        }
        let initial = self.cached.is_none();
        // Waits for a pause in the edits (40 ms), but never longer than
        // 200 ms after the first one: text that keeps changing, like an AI
        // answer streaming in, is still shown as it grows.
        if self.pending.is_none()
            && (initial
                || self.desired.is_some_and(|(_, first, last)| {
                    if key.growing {
                        return first.elapsed() >= self.growing_pause();
                    }
                    last.elapsed() >= Duration::from_millis(40)
                        || first.elapsed() >= Duration::from_millis(200)
                }))
        {
            let Some(permit) = crate::work::Permit::acquire() else {
                return redraw;
            };
            let buffer = document.snapshot_buffer();
            let path = review_path(document).map(Path::to_path_buf);
            let (sender, receiver) = mpsc::sync_channel(0);
            self.pending = Some(receiver);
            // Text that changes again while this renders waits for its own
            // pause, or 200 ms from now.
            if let Some((_, first, _)) = &mut self.desired {
                *first = Instant::now();
            }
            thread::spawn(move || {
                let _permit = permit;
                let started = Instant::now();
                let text = if buffer.len_bytes() <= MAX_PARSE_BYTES {
                    buffer.text()
                } else {
                    String::new()
                };
                let result = if buffer.len_bytes() > MAX_PARSE_BYTES {
                    Err("Review input exceeds 16 MiB; source remains complete".into())
                } else if key.growing {
                    Ok(render_growing(&text, key.width, theme, locale))
                } else {
                    render_content(
                        &text,
                        key.language,
                        path.as_deref(),
                        key.width,
                        theme,
                        locale,
                        key.table,
                        key.data_view,
                    )
                };
                let (content, error) = match result {
                    Ok(content) => (content, false),
                    Err(error) => (
                        diagnostic::error_content(
                            &text,
                            key.language,
                            &error,
                            key.width,
                            theme,
                            locale,
                        ),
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
                    .sum::<usize>()
                    + content.grid.as_ref().map_or(0, grid::Grid::bytes);
                let _ = sender.send(Rendered {
                    bytes,
                    key,
                    markdown_path: path.filter(|_| key.language == Language::Markdown),
                    lines: content.lines,
                    error,
                    outline: content.outline,
                    stats: content.stats,
                    grid: content.grid.map(Arc::new),
                    source_map: content.source_map,
                    generation: GENERATION.fetch_add(1, Ordering::Relaxed),
                    took: started.elapsed(),
                    appendix: content.appendix,
                });
            });
        }
        redraw
    }

    fn caught_up(&mut self) {
        self.behind = None;
        self.lagging = false;
    }

    /// The pause between two renders of arriving text: 80 ms, longer as the
    /// text grows, so rendering it again and again takes at most about a
    /// tenth of one core.
    fn growing_pause(&self) -> Duration {
        let took = self.cached.as_ref().map_or(Duration::ZERO, |c| c.took);
        (took * 10).clamp(Duration::from_millis(80), Duration::from_secs(3))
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
    source_map: Vec<(usize, usize)>,
    /// The text is still arriving: nothing is drawn that the next words
    /// would move or replace.
    growing: bool,
    /// The rows of the text itself, when a list of links follows it.
    text_rows: Option<usize>,
    /// Blank cells every row of prose starts with: what a list item says
    /// stays under its first word, not under its bullet.
    indent: usize,
    /// Where the row may be broken: just after its last space, as (spans,
    /// bytes of the last one, cells).
    soft: Option<(usize, usize, usize)>,
}
impl Writer {
    fn new(width: usize, locale: Locale) -> Self {
        Self {
            locale,
            allocated: 0,
            outline: vec![],
            stats: None,
            images: Default::default(),
            source_map: vec![],
            growing: false,
            text_rows: None,
            indent: 0,
            soft: None,
            lines: vec![],
            spans: vec![],
            cell: 0,
            width: width.max(1),
        }
    }
    fn mark_source(&mut self, source_line: usize) {
        if self.source_map.len() >= 50_000 {
            return;
        }
        let row = self.lines.len();
        match self.source_map.last_mut() {
            Some((last_line, _)) if *last_line == source_line => {}
            Some((last_line, _)) if *last_line > source_line => {}
            _ => self.source_map.push((source_line, row)),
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
        self.soft = None;
    }
    /// Starts a row of prose under the text above it.
    fn lead(&mut self) {
        if self.cell == 0 && self.indent > 0 {
            self.push(&" ".repeat(self.indent), Style::default());
        }
    }
    /// Whether nothing but the indent is on this row.
    fn row_is_empty(&self) -> bool {
        self.cell <= self.indent
            && self
                .spans
                .iter()
                .all(|span| span.content.chars().all(|c| c == ' '))
    }
    /// A space between words: the row may be broken here. One that does not
    /// fit any more is dropped, so no row starts with it.
    fn space(&mut self, text: &str, style: Style) {
        if self.row_is_empty() {
            return;
        }
        let cells = Line::from(text).width();
        if self.cell + cells <= self.width {
            self.push(text, style);
        }
        let last = self.spans.last().map_or(0, |span| span.content.len());
        self.soft = Some((self.spans.len(), last, self.cell));
    }
    /// Text that stays in one piece (a word with its punctuation, a code
    /// chip) while a row can hold it. When it does not fit and nothing but a
    /// change of style parts it from the words before it ("**bold**," …),
    /// they go to the next row together.
    fn piece(&mut self, text: &str, style: Style) {
        self.lead();
        let cells = Line::from(text).width();
        let room = self.width.saturating_sub(self.indent);
        if self.cell + cells > self.width && !self.row_is_empty() && cells <= room {
            let glued = self
                .soft
                .filter(|&(_, _, at)| at < self.cell && self.cell - at + cells <= room);
            if let Some((count, bytes, at)) = glued {
                let mut tail = self.spans.split_off(count);
                if let Some(last) = self.spans.last_mut()
                    && last.content.len() > bytes
                {
                    let rest = last.content.to_mut().split_off(bytes);
                    tail.insert(0, Span::styled(rest, last.style));
                }
                let kept = self.cell - at;
                self.newline();
                self.lead();
                self.spans.extend(tail);
                self.cell += kept;
            } else {
                self.newline();
                self.lead();
            }
        }
        self.push(text, style);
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
        let mut rest = text;
        while !rest.is_empty() {
            // Printable ASCII is one cell per byte and its own grapheme, so a
            // run of it is taken a row at a time instead of byte by byte.
            let mut ascii = rest
                .bytes()
                .position(|b| !(b' '..=b'~').contains(&b))
                .unwrap_or(rest.len());
            // A combining mark or joiner after the run belongs to its last
            // character, which then goes with it through segmentation.
            if ascii > 0
                && rest[ascii..]
                    .chars()
                    .next()
                    .is_some_and(|ch| !ch.is_ascii() && !guinea_core::coordinates::standalone(ch))
            {
                ascii -= 1;
            }
            if ascii > 0 {
                if !self.push_ascii(&rest[..ascii], style) {
                    return;
                }
                rest = &rest[ascii..];
                continue;
            }
            // One grapheme (or CRLF) of anything else.
            let end = guinea_core::coordinates::clusters(rest)
                .nth(1)
                .map_or(rest.len(), |(at, _)| at);
            self.push_clusters(&rest[..end], style);
            if self.full() {
                return;
            }
            rest = &rest[end..];
        }
    }
    /// Pushes prose: a word (up to and with a space, `/` or `\\`) that
    /// would cross the right edge starts the next row instead of being cut
    /// ("nguyên vă|n"); only a word wider than a row is still split.
    fn push_words(&mut self, text: &str, style: Style) {
        let mut start = 0;
        for (at, ch) in text.char_indices() {
            if self.full() {
                return;
            }
            if matches!(ch, ' ' | '/' | '\\' | '\n') {
                let end = at + ch.len_utf8();
                self.push_word(&text[start..end], style);
                start = end;
            }
        }
        if start < text.len() {
            self.push_word(&text[start..], style);
        }
    }
    fn push_word(&mut self, word: &str, style: Style) {
        use unicode_width::UnicodeWidthStr;
        let body = word.trim_end_matches(' ');
        let cells = body.trim_end_matches('\n').width();
        if self.cell > 0 && self.cell + cells > self.width && cells <= self.width {
            self.newline();
        }
        self.push(body, style);
        // A space that would hang past the edge is dropped rather than
        // starting the next row; the next word then wraps.
        let spaces = word.len() - body.len();
        if spaces > 0 && self.cell + spaces <= self.width {
            self.push(&word[body.len()..], style);
        }
    }
    /// Pushes printable ASCII exactly as `push_clusters` would, one row at a
    /// time; returns false once the display budget is spent.
    fn push_ascii(&mut self, mut run: &str, style: Style) -> bool {
        let cost = 1 + std::mem::size_of::<Span>();
        while !run.is_empty() {
            if self.full() {
                return false;
            }
            if self.cell >= self.width {
                // The next character wraps: the slow path keeps the order of
                // budget checks around the new row.
                self.push_clusters(&run[..1], style);
                run = &run[1..];
                continue;
            }
            let room = (self.width - self.cell).min(run.len());
            let fits = (MAX_RENDER_BYTES - 1 - self.allocated) / cost;
            let take = room.min(fits);
            if take > 0 {
                self.allocated += take * cost;
                if let Some(last) = self.spans.last_mut().filter(|span| span.style == style) {
                    last.content.to_mut().push_str(&run[..take]);
                } else {
                    self.spans.push(Span::styled(run[..take].to_owned(), style));
                }
                self.cell += take;
                run = &run[take..];
            }
            if take < room {
                // The next character would spend the budget.
                self.allocated += cost;
                return false;
            }
        }
        true
    }
    fn push_clusters(&mut self, text: &str, style: Style) {
        for (_, g) in guinea_core::coordinates::clusters(text) {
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
            // A lone standalone scalar shows as itself in one cell; only the
            // rest needs `display_grapheme` and its allocation.
            let mut scalars = g.chars();
            let (display, cells) = match (scalars.next(), scalars.next()) {
                (Some(ch), None) if guinea_core::coordinates::standalone(ch) => {
                    (std::borrow::Cow::Borrowed(g), 1)
                }
                _ => {
                    let (display, cells) =
                        guinea_core::coordinates::display_grapheme(g, self.cell, 4);
                    (std::borrow::Cow::Owned(display), cells)
                }
            };
            if self.cell + cells > self.width && self.cell > 0 {
                self.newline();
            }
            if cells > self.width {
                continue;
            }
            if let Some(last) = self.spans.last_mut().filter(|span| span.style == style) {
                last.content.to_mut().push_str(&display);
            } else {
                self.spans.push(Span::styled(display.into_owned(), style));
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
    let mut state = LineState::Normal;
    for raw in text.lines() {
        if writer.full() {
            break;
        }
        state = code_line(writer, raw, language, theme, state);
    }
}

/// One highlighted source line starting in `state`; returns its end state so
/// block scalars, multi-line strings and tags keep their colours.
fn code_line(
    writer: &mut Writer,
    raw: &str,
    language: Language,
    theme: Theme,
    state: LineState,
) -> LineState {
    // Bound lexical work for enormous individual lines, then wrap the tail.
    let end = raw
        .char_indices()
        .nth(8192)
        .map_or(raw.len(), |(byte, _)| byte);
    let prefix = &raw[..end];
    let (highlights, next) = BasicSyntax.highlight_line_from(language, prefix, 0, state);
    if !prefix.contains('\t') {
        // Push each token's text with its colour: the writer maps graphemes
        // to cells itself, so building a styled line first only copied it.
        let plain = Style::default().fg(theme.text);
        let mut chars = prefix.char_indices();
        let (mut byte, mut scalar) = (0, 0);
        for span in &highlights.spans {
            for (to_scalar, style) in [
                (span.chars.start, plain),
                (span.chars.end, crate::render::token_style(span.kind, theme)),
            ] {
                if to_scalar > scalar {
                    for _ in scalar..to_scalar {
                        chars.next();
                    }
                    scalar = to_scalar;
                    let to = chars.offset();
                    writer.push(&prefix[byte..to], style);
                    byte = to;
                }
            }
        }
        writer.push(&prefix[byte..], plain);
        writer.push(&raw[end..], plain);
        writer.newline();
    } else {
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
                tint: None,
            },
        );
        for span in line.spans {
            writer.push(&span.content, span.style);
        }
        writer.push(&raw[end..], Style::default().fg(theme.text));
        writer.newline();
    }
    if end < raw.len() {
        LineState::Normal
    } else {
        next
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
    table: TableOptions,
    data_view: DataView,
) -> Result<Content, String> {
    let mut writer = Writer::new(width, locale);
    let title = Style::default()
        .fg(theme.accent)
        .add_modifier(Modifier::BOLD);
    let mut grid = None;
    let delimited = table.as_table || matches!(language, Language::Csv | Language::Tsv);
    match language {
        _ if delimited => {
            let (format, delim) = match language {
                // A .csv / .tsv file stays CSV / TSV in the data grid too.
                Language::Tsv => ("TSV", grid::Delim::Tab),
                Language::Csv => ("CSV", grid::sniff(text, grid::CSV_DELIMS)),
                _ => ("Text", grid::sniff(text, grid::TEXT_DELIMS)),
            };
            let built = grid::delimited(text, format, delim, table.header)?;
            if data_view == DataView::Tree {
                structured::cards(&mut writer, &built, theme);
            } else {
                grid = Some(built);
            }
        }
        Language::Markdown => markdown(&mut writer, text, path, theme),
        Language::Json => {
            let extension = path
                .and_then(|p| p.extension())
                .and_then(|p| p.to_str())
                .unwrap_or("");
            let is_jsonl = matches!(extension.to_ascii_lowercase().as_str(), "jsonl" | "ndjson");
            grid = structured::json(&mut writer, text, is_jsonl, theme, data_view)?;
        }
        Language::Xml => grid = structured::xml(&mut writer, text, theme, data_view)?,
        Language::Toml => {
            let value: toml::Value = toml::from_str(text).map_err(|e| format!("TOML: {e}"))?;
            if data_view == DataView::Table {
                grid = data::table(&mut writer, "TOML", &data::toml_json(&value), theme);
            } else {
                writer.push(&writer.locale.tr("TOML · formatted view\n\n"), title);
                code(
                    &mut writer,
                    &toml::to_string_pretty(&value).map_err(|e| e.to_string())?,
                    Language::Toml,
                    theme,
                );
            }
        }
        Language::Yaml => grid = data::yaml(&mut writer, text, theme, data_view)?,
        Language::Sql => grid = sql::render(&mut writer, text, theme, data_view)?,
        Language::Other("Log") => log::render(&mut writer, text, theme),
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
            let mut state = LineState::Normal;
            for (line_idx, raw) in text.lines().enumerate() {
                if writer.full() {
                    break;
                }
                writer.mark_source(line_idx);
                state = code_line(&mut writer, raw, language, theme, state);
            }
        }
    }
    if let Some(grid) = &grid {
        for (idx, name) in grid
            .headers
            .iter()
            .enumerate()
            .take(structured::MAX_OUTLINE)
        {
            writer.outline.push(OutlineEntry {
                level: 1,
                title: crate::workspace_render::clipped(
                    &format!(
                        "{}. {} ({})",
                        idx + 1,
                        safe(name),
                        grid.columns[idx].kind.tag()
                    ),
                    120,
                ),
                row: 0,
                column: Some(idx),
            });
        }
    }
    let outline = if delimited || language == Language::Markdown || structured(language) {
        std::mem::take(&mut writer.outline)
    } else {
        vec![]
    };
    let stats = if language == Language::Markdown && !delimited {
        writer.stats.take()
    } else {
        None
    };
    let source_map = std::mem::take(&mut writer.source_map);
    let text_rows = writer.text_rows;
    let lines = writer.finish();
    Ok(Content {
        appendix: text_rows.map_or(0, |rows| lines.len() - rows),
        lines,
        outline,
        stats,
        grid,
        source_map,
    })
}

/// Markdown that is still arriving, as far as it is settled.
fn render_growing(text: &str, width: usize, theme: Theme, locale: Locale) -> Content {
    let mut writer = Writer::new(width, locale);
    writer.growing = true;
    markdown(&mut writer, &growing::settled(text), None, theme);
    Content {
        outline: std::mem::take(&mut writer.outline),
        stats: writer.stats.take(),
        grid: None,
        source_map: std::mem::take(&mut writer.source_map),
        appendix: 0,
        lines: writer.finish(),
    }
}

/// Piecewise-linear interpolation on monotonic `(source_line, review_row)` anchors.
fn interpolate_source_map(
    anchors: &[(usize, usize)],
    source_line: usize,
    source_total: usize,
    review_total: usize,
) -> usize {
    let idx = anchors.partition_point(|&(src, _)| src <= source_line);
    let (s0, r0) = if idx == 0 { (0, 0) } else { anchors[idx - 1] };
    if s0 == source_line {
        return r0;
    }
    let (s1, r1) = anchors
        .get(idx)
        .copied()
        .unwrap_or((source_total.max(s0 + 1), review_total));
    let ds = s1.saturating_sub(s0).max(1);
    let dr = r1.saturating_sub(r0);
    r0.saturating_add(source_line.saturating_sub(s0).saturating_mul(dr) / ds)
}

/// Review lines rendered for `text`, for the work profile.
#[cfg(test)]
pub(crate) fn profile_render(text: &str, language: Language, width: usize) -> usize {
    render_content(
        text,
        language,
        None,
        width,
        Theme::new(false),
        Locale::En,
        TableOptions::default(),
        DataView::Primary,
    )
    .map_or(0, |content| content.lines.len())
}

#[cfg(test)]
fn render(
    text: &str,
    language: Language,
    path: Option<&std::path::Path>,
    width: usize,
    theme: Theme,
    locale: Locale,
) -> Result<Vec<Line<'static>>, String> {
    render_content(
        text,
        language,
        path,
        width,
        theme,
        locale,
        TableOptions::default(),
        DataView::Primary,
    )
    .map(|content| content.lines)
}
fn markdown(writer: &mut Writer, text: &str, path: Option<&std::path::Path>, theme: Theme) {
    markdown::render(writer, text, path, theme);
}

fn xml(writer: &mut Writer, text: &str, theme: Theme) -> Result<(), String> {
    structured::xml(writer, text, theme, DataView::Primary).map(|_| ())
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

    fn rows(writer: Writer) -> Vec<String> {
        writer
            .finish()
            .iter()
            .map(|line| line.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect()
    }

    #[test]
    fn formatted_toml_keeps_the_order_of_the_file() {
        let text = "[package]\nname = \"demo\"\n\n[dependencies]\nserde = \"1\"\n\n[[bin]]\nname = \"a\"\n";
        let lines = render(
            text,
            Language::Toml,
            None,
            80,
            Theme::new(false),
            Locale::En,
        )
        .unwrap();
        let rows: Vec<String> = lines
            .iter()
            .map(|line| line.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect();
        let at = |needle: &str| rows.iter().position(|r| r.trim() == needle).unwrap();
        assert!(at("[package]") < at("[dependencies]"), "{rows:?}");
        assert!(at("[dependencies]") < at("[[bin]]"), "{rows:?}");
    }

    fn markdown(text: &str, width: usize) -> Vec<String> {
        render(
            text,
            Language::Markdown,
            None,
            width,
            Theme::new(false),
            Locale::En,
        )
        .unwrap()
        .iter()
        .map(|line| {
            let row: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
            row.trim_end().to_string()
        })
        .collect()
    }

    /// The shape AI answers take most: numbered points with a bold title,
    /// an explanation in its own paragraph and a list inside.
    #[test]
    fn list_items_keep_their_paragraphs_apart_and_hang_under_their_text() {
        let text = "1. **Chuẩn bị**\n\n   Mở file và đọc hết một lượt.\n\n   - Dữ liệu thô\n   - Ghi chú\n\n2. **Chạy**\n\nXong.\n";
        assert_eq!(
            markdown(text, 24),
            [
                "1. Chuẩn bị",
                "   Mở file và đọc hết",
                "   một lượt.",
                "   • Dữ liệu thô",
                "   • Ghi chú",
                "",
                "2. Chạy",
                "",
                "Xong.",
                "",
            ]
        );
        let rows = markdown("- [ ] một việc dài hơn một dòng\n- hai\n", 18);
        assert_eq!(rows, ["• [ ] một việc dài", "  hơn một dòng", "• hai", ""]);
    }

    #[test]
    fn a_quote_keeps_its_paragraphs_and_lists_and_a_heading_its_words() {
        let text = "### Tiêu đề khá dài không cắt giữa một từ\n\n> **Lưu ý:** đoạn một.\n>\n> Đoạn hai.\n>\n> - mục một\n> - mục hai\n>\n>> lồng nhau\n";
        assert_eq!(
            markdown(text, 30),
            [
                "H3  Tiêu đề khá dài không cắt",
                "    giữa một từ",
                "",
                "╭─ QUOTE ────────────────────╮",
                "│ Lưu ý: đoạn một.           │",
                "│                            │",
                "│ Đoạn hai.                  │",
                "│                            │",
                "│ • mục một                  │",
                "│ • mục hai                  │",
                "│                            │",
                "│ ╭─ QUOTE ────────────────╮ │",
                "│ │ lồng nhau              │ │",
                "│ ╰────────────────────────╯ │",
                "╰────────────────────────────╯",
                "",
            ]
        );
        // Quotes in quotes without end stay within bounds.
        let deep = format!("{} sâu\n", ">".repeat(200));
        assert!(markdown(&deep, 40).iter().any(|row| row.contains("sâu")));
    }

    #[test]
    fn a_front_matter_is_a_small_card_and_rules_stay_rules() {
        let rows = markdown("---\nname: dich\ncontext: translate\n---\n# Việc\n", 30);
        assert_eq!(
            rows[..5],
            [
                "╭─ ABOUT THIS FILE ──────────╮",
                "│ name: dich                 │",
                "│ context: translate         │",
                "╰────────────────────────────╯",
                "",
            ]
        );
        assert!(rows.iter().any(|row| row.contains("Việc")));
        for text in [
            "---\nlời dẫn\n---\n",
            "---\nname: chưa đóng\n",
            "a\n\n---\nb: c\n\n---\n",
        ] {
            let rows = markdown(text, 30);
            assert!(!rows.iter().any(|r| r.contains("ABOUT")), "{rows:#?}");
        }
    }

    #[test]
    fn any_markdown_fits_its_width_and_keeps_its_words() {
        const PIECES: &[&str] = &[
            "từ ",
            "nghiêng",
            "**đậm**",
            "*x*, ",
            "`mã lệnh`",
            " ",
            "\n",
            "\n\n",
            "- ",
            "  - ",
            "1. ",
            "   ",
            "> ",
            ">> ",
            "# ",
            "### ",
            "---\n",
            "name: a\n",
            "| a | b |\n",
            "| --- | --- |\n",
            "```\n",
            "中文字",
            "，",
            "e\u{301}",
            "👩\u{200d}💻",
            "(",
            ").",
            "https://example.com/a/b?c=d",
            "[liên kết](u)",
            "<b>",
            "</b>",
            "<br>",
            "- [x] ",
            "[^1]",
            "\t",
            "\r\n",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        ];
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        for _ in 0..4000 {
            let text: String = (0..1 + next(30))
                .map(|_| PIECES[next(PIECES.len())])
                .collect();
            let width = 22 + next(60);
            for row in markdown(&text, width) {
                assert!(
                    Line::from(row.as_str()).width() <= width,
                    "{width}: {row:?}\n{text:?}"
                );
            }
        }
    }

    #[test]
    fn no_row_starts_with_a_space_or_the_punctuation_of_the_row_before() {
        let text =
            "Một câu có **chữ đậm**, `mã`, (ngoặc) và \"trích dẫn\"; rồi *nghiêng*. Hết câu!";
        for width in 8..60 {
            let rows = markdown(text, width);
            for row in &rows {
                assert!(
                    !row.starts_with([' ', ',', '.', ';', ')', '!']) || row.starts_with(" mã "),
                    "{width}: {rows:#?}"
                );
                assert!(Line::from(row.as_str()).width() <= width, "{width}: {row}");
            }
            let words = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
            assert_eq!(
                words(&rows.join(" ")).replace("mã ,", "mã,"),
                "Một câu có chữ đậm, mã, (ngoặc) và \"trích dẫn\"; rồi nghiêng. Hết câu!",
                "{width}: nothing lost"
            );
        }
        // Text without spaces still fills the row.
        let rows = markdown(&"中文字，".repeat(12), 20);
        assert!(Line::from(rows[0].as_str()).width() >= 18, "{rows:#?}");
        assert!(rows.iter().all(|r| !r.starts_with('，')), "{rows:#?}");
    }

    #[test]
    fn prose_wraps_between_words_and_after_slashes() {
        let mut writer = Writer::new(20, Locale::Vi);
        writer.push_words("ENV · 5 trường · giá trị nguyên văn", Style::default());
        writer.newline();
        writer.push("API_URL = ", Style::default());
        writer.push_words("https://example.com/api", Style::default());
        writer.newline();
        writer.push_words("x".repeat(25).as_str(), Style::default());
        assert_eq!(
            rows(writer),
            [
                "ENV · 5 trường · giá",
                "trị nguyên văn",
                "API_URL = https://",
                "example.com/api",
                "xxxxxxxxxxxxxxxxxxxx",
                "xxxxx",
            ]
        );
    }

    /// The ASCII fast path must leave the writer exactly as pushing one
    /// grapheme at a time does, including at wraps and the display budget.
    #[test]
    fn writer_fast_paths_match_grapheme_pushes() {
        const PIECES: &[&str] = &[
            "a",
            "Hello",
            " ",
            "~",
            "e\u{301}",
            "n\u{303}x",
            "a\u{200d}b",
            "\u{1f469}\u{200d}\u{1f4bb}",
            "\u{4e2d}\u{6587}",
            "Vi\u{1ec7}t",
            "\t",
            "\u{7}",
            "\n",
            "\r\n",
            "\r",
            "x\u{94d}",
            "\u{1f1fb}\u{1f1f3}",
            "\u{a9}",
            "1234567890",
            "k\u{fe0f}",
            "\u{e01}\u{e33}",
        ];
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let snapshot = |w: &Writer| {
            let show = |spans: &[Span]| {
                spans
                    .iter()
                    .map(|s| (s.content.to_string(), s.style))
                    .collect::<Vec<_>>()
            };
            (
                w.lines.iter().map(|l| show(&l.spans)).collect::<Vec<_>>(),
                show(&w.spans),
                w.cell,
                w.allocated,
            )
        };
        let styles = [
            Style::default(),
            Style::default().fg(ratatui::style::Color::Red),
        ];
        for case in 0..3000 {
            let width = 1 + (next() % 20) as usize;
            let mut fast = Writer::new(width, Locale::En);
            let mut slow = Writer::new(width, Locale::En);
            // Some cases start just under the budget so it runs out mid-text.
            if case % 3 == 0 {
                let start = MAX_RENDER_BYTES - (next() % 400) as usize;
                fast.allocated = start;
                slow.allocated = start;
            }
            for _ in 0..(1 + next() % 12) {
                let text: String = (0..(1 + next() % 6))
                    .map(|_| PIECES[(next() % PIECES.len() as u64) as usize])
                    .collect();
                let style = styles[(next() % 2) as usize];
                fast.push(&text, style);
                slow.push_clusters(&text, style);
                assert_eq!(
                    snapshot(&fast),
                    snapshot(&slow),
                    "width {width}, text {text:?}"
                );
            }
        }
    }

    /// Without tabs, code lines skip building a styled line but must show
    /// the same text in the same colours.
    #[test]
    fn code_lines_without_tabs_match_styled_lines() {
        let theme = Theme::new(false);
        let samples = [
            (
                Language::Rust,
                "fn main() {\n    let s = \"chào thế giới\"; // ghi chú\n    let n = 0x1f_u8 as usize + 3;\n    /* khối\n còn tiếp */ println!(\"{s} {n}\");\n}\n",
            ),
            (
                Language::Json,
                "{\"tên\": \"Min\", \"số\": [1, 2.5e3, -4], \"ok\": true, \"không\": null}\n",
            ),
            (
                Language::Python,
                "def f(x):\n    \"\"\"chuỗi\n    nhiều dòng\"\"\"\n    return x * 2  # nhân đôi\n",
            ),
            (
                Language::Yaml,
                "khóa: giá trị\nlist:\n  - a\n  - \"b\"\nblock: |\n  dòng một\n  dòng hai\n",
            ),
            (Language::Markdown, "# Tiêu đề\n\n- mục **đậm** và `mã`\n"),
            (
                Language::Html,
                "<div class=\"a\">Xin chào <!-- chú thích\n còn --> <b>đậm</b></div>\n",
            ),
        ];
        for width in [3, 8, 17, 40, 200] {
            for (language, text) in samples {
                let mut fast = Writer::new(width, Locale::En);
                code(&mut fast, text, language, theme);
                let mut slow = Writer::new(width, Locale::En);
                let mut state = LineState::Normal;
                for raw in text.lines() {
                    let (highlights, next) =
                        BasicSyntax.highlight_line_from(language, raw, 0, state);
                    let line = styled_line(
                        raw,
                        0,
                        0..0,
                        0,
                        usize::MAX / 2,
                        4,
                        crate::render::LinePaint {
                            cell_start: 0,
                            theme,
                            highlights: &highlights.spans,
                            marks: &[],
                            tint: None,
                        },
                    );
                    for span in line.spans {
                        slow.push(&span.content, span.style);
                    }
                    slow.newline();
                    state = next;
                }
                let flat = |w: &Writer| {
                    w.lines
                        .iter()
                        .map(|l| {
                            l.spans
                                .iter()
                                .map(|s| (s.content.to_string(), s.style))
                                .collect::<Vec<_>>()
                        })
                        .collect::<Vec<_>>()
                };
                assert_eq!(flat(&fast), flat(&slow), "{language:?} at width {width}");
            }
        }
    }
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
                review.poll(doc, Theme::new(false), Locale::En);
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
                TableOptions::default(),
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
    fn a_new_theme_renders_the_review_again_in_its_colours() {
        use crate::theme::ThemeName;
        let mut d = Document::from_text("# Title\n\nSome *text*.\n");
        d.path = Some("notes.md".into());
        let mut review = Review {
            mode: ViewMode::Split,
            width: 60,
            ..Review::default()
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        let navy = Theme::new(false);
        review.poll(&d, navy, Locale::En);
        while review.needs_poll(&d, Locale::En) {
            review.poll(&d, navy, Locale::En);
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(2));
        }
        let light = Theme::of(ThemeName::Light, false);
        review.poll(&d, light, Locale::En);
        while review.needs_poll(&d, Locale::En) {
            review.poll(&d, light, Locale::En);
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(review.cached.as_ref().unwrap().key.theme, light);
        let colours: Vec<_> = review
            .lines()
            .iter()
            .flat_map(|l| l.spans.iter().filter_map(|s| s.style.fg))
            .collect();
        assert!(
            colours.contains(&light.accent),
            "heading uses the light accent"
        );
        assert!(!colours.contains(&navy.accent));
    }

    #[test]
    fn text_that_keeps_growing_is_shown_while_it_grows() {
        // An AI answer streams a few characters every few milliseconds; the
        // review must not wait for a pause that never comes.
        let mut d = Document::from_text("");
        d.name_hint = Some("answer.md".into());
        let mut review = Review {
            mode: ViewMode::Review,
            width: 60,
            ..Review::default()
        };
        let theme = Theme::new(false);
        let start = Instant::now();
        let mut shown_while_growing = 0;
        let mut i = 0;
        while start.elapsed() < Duration::from_millis(1500) {
            let end = d.buffer().len_chars();
            d.replace_range(end..end, &format!("word{i} ")).unwrap();
            if i % 40 == 39 {
                let end = d.buffer().len_chars();
                d.replace_range(end..end, "\n\n").unwrap();
            }
            i += 1;
            review.poll(&d, theme, Locale::En);
            let lines = review.lines().len();
            if lines > shown_while_growing {
                shown_while_growing = lines;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(
            shown_while_growing > 3,
            "the review showed {shown_while_growing} line(s) while the text grew"
        );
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
        review.poll(&d, Theme::new(false), Locale::En);
        d.replace_range(0..d.buffer().len_chars(), "{\"latest\": 42}")
            .unwrap();
        review.width = 33;
        let deadline = Instant::now() + Duration::from_secs(5);
        while review.needs_poll(&d, Locale::Vi) {
            review.poll(&d, Theme::new(false), Locale::Vi);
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
            review.poll(&d, Theme::new(false), Locale::En);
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
            active.poll(&d, Theme::new(false), Locale::En);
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
    fn table_cells_remain_aligned_and_csv_becomes_a_grid() {
        assert_eq!(Line::from(cell("abcdef", 3)).width(), 3);
        assert_eq!(Line::from(cell("界界界", 3)).width(), 3);
        let content = render_content(
            "first,second,third\na,b,c\n",
            Language::Csv,
            None,
            50,
            Theme::new(false),
            Locale::En,
            TableOptions::default(),
            DataView::Primary,
        )
        .unwrap();
        let grid = content.grid.unwrap();
        assert_eq!(grid.headers, ["first", "second", "third"]);
        assert_eq!(grid.cell(0, 2), "c");
        assert_eq!(content.outline.len(), 3);
    }
    fn plain(text: &str, language: Language, path: &str) -> Result<String, String> {
        render(
            text,
            language,
            Some(std::path::Path::new(path)),
            100,
            Theme::new(false),
            Locale::En,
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
    fn markdown_tables_follow_gfm_alignment_and_right_align_numbers() {
        let text = "| Left | Mid | Price |\n|:-----|:---:|------|\n| a | b | 5 |\n| long text | c | 120 |\n";
        let rendered = plain(text, Language::Markdown, "t.md").unwrap();
        let rows: Vec<&str> = rendered.lines().filter(|l| l.starts_with('│')).collect();
        assert!(rows[1].contains("│ a         │"), "{rendered}");
        assert!(rows[1].contains("│  b  │"), "{rendered}");
        assert!(rows[1].contains("│     5 │"), "{rendered}");
        assert!(rows[2].contains("│   120 │"), "{rendered}");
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
    /// Whether some span with exactly `text` is drawn in `colour`.
    fn painted(lines: &[Line<'_>], text: &str, colour: ratatui::style::Color) -> bool {
        lines.iter().any(|line| {
            line.spans
                .iter()
                .any(|span| span.content.trim() == text && span.style.fg == Some(colour))
        })
    }

    #[test]
    fn data_reviews_colour_keys_apart_from_values() {
        let theme = Theme::new(false);
        let view = |text: &str, language, data_view| {
            render_content(
                text,
                language,
                None,
                100,
                theme,
                Locale::Vi,
                TableOptions::default(),
                data_view,
            )
            .unwrap()
            .lines
        };
        // JSON tree: keys blue, strings green, numbers and literals amber.
        let tree = view(
            r#"{"tên":"Việt","n":2,"ok":true}"#,
            Language::Json,
            DataView::Tree,
        );
        assert!(painted(&tree, "tên", theme.key));
        assert!(painted(&tree, "\"Việt\"", theme.accent));
        assert!(painted(&tree, "2", theme.warm));
        assert!(painted(&tree, "true", theme.warm));
        // XML structure and tree: tag names, attribute keys and values.
        let text = r#"<a id="1"><b lang="vi">x</b></a>"#;
        for data_view in [DataView::Primary, DataView::Tree] {
            let lines = view(text, Language::Xml, data_view);
            assert!(painted(&lines, "id", theme.key), "{data_view:?}");
            assert!(painted(&lines, "lang", theme.key), "{data_view:?}");
        }
        assert!(painted(
            &view(text, Language::Xml, DataView::Tree),
            "vi",
            theme.accent
        ));
        // INI fields: typed values.
        let ini = view(
            "[s]\nport = 8080\nname = Guinea\non = true\n",
            Language::Ini,
            DataView::Primary,
        );
        assert!(painted(&ini, "port", theme.key));
        assert!(painted(&ini, "8080", theme.warm));
        assert!(painted(&ini, "Guinea", theme.accent));
        assert!(painted(&ini, "true", theme.warm));
        // Formatted TOML keeps multi-line string state across lines.
        let toml = view(
            "s = \"\"\"\nkey = not\n\"\"\"\nn = 1\n",
            Language::Toml,
            DataView::Primary,
        );
        assert!(painted(&toml, "key = not", theme.accent));
        assert!(painted(&toml, "n", theme.key));
        // SQL source review carries a block comment across lines.
        let sql = view(
            "/* a\nSELECT */ SELECT 'x'\n",
            Language::Sql,
            DataView::Primary,
        );
        assert!(painted(&sql, "SELECT */", theme.muted));
        assert!(painted(&sql, "SELECT", theme.keyword));
        assert!(painted(&sql, "'x'", theme.accent));
        // Compose interpolation in the YAML review.
        let compose = view(
            "image: \"nginx:${TAG}\"\n",
            Language::Yaml,
            DataView::Primary,
        );
        assert!(painted(&compose, "${TAG}", theme.keyword));
        // YAML formatted view: keys blue, scalars typed.
        let yaml = view("tên: Việt\nn: 3\n", Language::Yaml, DataView::Primary);
        assert!(painted(&yaml, "tên", theme.key));
        assert!(painted(&yaml, "Việt", theme.accent));
        assert!(painted(&yaml, "3", theme.warm));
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
        let grid = |text: &str, language| {
            render_content(
                text,
                language,
                None,
                80,
                Theme::new(false),
                Locale::En,
                TableOptions::default(),
                DataView::Primary,
            )
            .unwrap()
            .grid
            .unwrap()
        };
        let quoted = grid("name,value\n\"Việt, Nam\",\"a\nb\"\n", Language::Csv);
        assert_eq!((quoted.rows(), quoted.cell(0, 0)), (1, "Việt, Nam"));
        assert_eq!(quoted.cell(0, 1), "a\nb");
        // Ragged rows are shown and counted instead of failing the review.
        let ragged = grid("a,b\n1,2,3\n", Language::Csv);
        assert_eq!((ragged.ragged, ragged.cols()), (1, 3));
        assert_eq!(grid("a\tb\n界\t2", Language::Tsv).cell(0, 0), "界");
        let semicolons = grid("a;b\n1,5;2\n", Language::Csv);
        assert_eq!(semicolons.delimiter, Some(grid::Delim::Semicolon));
        assert_eq!(semicolons.cell(0, 0), "1,5");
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
            "![Missing](missing.png)\n\n",
            "[![CI passing](https://img.shields.io/ci.svg)](https://ci.example.com) ",
            "![npm](https://img.shields.io/npm.svg)\n\n",
            "<p align=\"center\"><img src=\"https://img.shields.io/x.svg\" alt=\"MIT\"></p>\n",
        );

        for width in [24, 60, 100] {
            let content = render_content(
                md,
                Language::Markdown,
                Some(&doc_path),
                width,
                Theme::new(false),
                Locale::En,
                TableOptions::default(),
                DataView::Primary,
            )
            .unwrap();
            assert!(
                content.lines.iter().all(|l| l.width() <= width),
                "width {width} overflowed"
            );
            let stats = content.stats.unwrap();
            assert_eq!(stats.images, 8);
            let badges = content
                .lines
                .iter()
                .flat_map(|l| l.spans.iter())
                .filter(|s| matches!(s.content.as_ref(), " CI passing " | " npm " | " MIT "))
                .count();
            assert_eq!(badges, 3, "badges are one chip each");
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
            assert!(!flat.contains("<p"), "layout HTML is not shown");
            assert!(
                flat.matches("REMOTE").count() <= 1,
                "badges get no remote card"
            );
        }

        // Basic / monochrome theme uses shade blocks and no Color::Rgb.
        let mono = render_content(
            "![Mono](sample.png)\n",
            Language::Markdown,
            Some(&doc_path),
            60,
            Theme::new(true),
            Locale::Vi,
            TableOptions::default(),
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
                TableOptions::default(),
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
            TableOptions::default(),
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
            TableOptions::default(),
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
            TableOptions::default(),
            DataView::Table,
        )
        .unwrap();
        let grid = table.grid.as_ref().unwrap();
        assert_eq!(grid.headers, ["id", "name", "active"]);
        assert_eq!(grid.columns[0].kind, grid::Kind::Integer);
        assert_eq!(grid.columns[2].kind, grid::Kind::Boolean);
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
            TableOptions::default(),
            DataView::Table,
        )
        .unwrap();
        let grid = jsonl_table.grid.unwrap();
        assert_eq!(grid.format, "JSONL");
        assert_eq!(grid.rows(), 2);
        assert_eq!(grid.cell(1, 0), "2");
    }

    #[test]
    fn sparse_json_tables_keep_late_columns_and_rows_reachable() {
        let keys = (0..129)
            .map(|col| format!(r#""k{col:03}":"value{col:03}""#))
            .collect::<Vec<_>>()
            .join(",");
        let first = format!("{{{keys}}}");
        let last = r#"{"k127":"late"}"#;
        let array = format!("[{first},{}{last}]", "{},".repeat(10_498));
        let jsonl = format!("{first}\n{}{last}", "{}\n".repeat(10_498));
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
                TableOptions::default(),
                DataView::Table,
            )
            .unwrap();
            assert_eq!(rendered.outline.len(), 129);
            assert_eq!(rendered.outline[127].column, Some(127));
            let grid = rendered.grid.unwrap();
            assert_eq!(grid.cols(), 129);
            assert_eq!(grid.rows(), 10_500);
            assert_eq!(grid.cell(0, 127), "value127");
            assert_eq!(grid.cell(1, 0), "");
            assert_eq!(grid.cell(10_499, 127), "late");
            assert!(!grid.truncated());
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
            TableOptions::default(),
            DataView::Primary,
        )
        .unwrap();
        assert_eq!(table.outline.len(), 6);
        assert_eq!(table.outline[0].column, Some(0));
        assert!(table.outline[0].title.contains("int"));
        assert!(table.outline[2].title.contains("num"));
        assert!(table.outline[3].title.contains("bool"));
        assert!(table.outline[4].title.contains("date"));
        let grid = table.grid.unwrap();
        assert_eq!(grid.rows(), 2);
        assert_eq!(grid.cell(0, 5), "line one\nline two");
        assert_eq!(grid.cell(1, 5), "");

        let cards = render_content(
            csv,
            Language::Csv,
            Some(std::path::Path::new("scores.csv")),
            90,
            Theme::new(false),
            Locale::Vi,
            TableOptions::default(),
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
            TableOptions::default(),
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
            TableOptions::default(),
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
    fn xml_table_uses_the_repeated_element_attributes_and_children() {
        let xml = "<lib><meta v=\"1\"/><book id=\"1\"><title>A &amp; B</title><author>X</author><author>Y</author><info><year>2020</year></info></book><book id=\"2\"><title>C</title></book></lib>";
        let content = render_content(
            xml,
            Language::Xml,
            None,
            80,
            Theme::new(false),
            Locale::En,
            TableOptions::default(),
            DataView::Table,
        )
        .unwrap();
        let grid = content.grid.unwrap();
        assert_eq!(grid.format, "XML <book>");
        assert_eq!(grid.headers, ["@id", "title", "author", "info/year"]);
        assert_eq!(grid.cell(0, 1), "A & B");
        assert_eq!(grid.cell(0, 2), "X; Y");
        assert_eq!(grid.cell(0, 3), "2020");
        assert_eq!(grid.cell(1, 1), "C");
        assert_eq!(grid.columns[0].kind, grid::Kind::Integer);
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
                    TableOptions::default(),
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

    #[test]
    fn yaml_review_supports_formatted_tree_grid_multidoc_and_outline() {
        let yaml = "---\nservices:\n  - name: api\n    port: 8080\n    tls: true\n  - name: web\n    port: 443\n    tls: false\n---\nratio: .nan\nlimit: .inf\n";
        assert_eq!(
            DataView::Primary.cycle(Language::Yaml, false),
            DataView::Tree
        );
        assert_eq!(DataView::Tree.cycle(Language::Yaml, false), DataView::Table);
        assert_eq!(
            DataView::Table.cycle(Language::Yaml, false),
            DataView::Primary
        );
        for width in [36, 90] {
            for view in [DataView::Primary, DataView::Tree] {
                let content = render_content(
                    yaml,
                    Language::Yaml,
                    Some(std::path::Path::new("stack.yaml")),
                    width,
                    Theme::new(false),
                    Locale::En,
                    TableOptions::default(),
                    view,
                )
                .unwrap();
                assert!(
                    content.lines.iter().all(|l| l.width() <= width),
                    "YAML {view:?} overflowed width {width}"
                );
                assert!(!content.outline.is_empty(), "YAML {view:?} needs outline");
                let flat: String = content
                    .lines
                    .iter()
                    .flat_map(|l| l.spans.iter().map(|s| s.content.as_ref()))
                    .collect();
                assert!(flat.contains("document 1"), "{view:?}: {flat}");
                assert!(flat.contains("document 2"), "{view:?}: {flat}");
                if view == DataView::Tree {
                    assert!(flat.contains("tree view"));
                    assert!(flat.contains("├─") || flat.contains("└─"));
                    assert!(flat.contains(".nan") && flat.contains(".inf"));
                } else {
                    assert!(flat.contains("formatted view"));
                }
            }
        }
        // Table view uses v0.1.9 interactive Data Grid.
        let single_yaml =
            "services:\n  - name: api\n    port: 8080\n  - name: web\n    port: 443\n";
        let grid_content = render_content(
            single_yaml,
            Language::Yaml,
            Some(std::path::Path::new("stack.yaml")),
            90,
            Theme::new(false),
            Locale::En,
            TableOptions::default(),
            DataView::Table,
        )
        .unwrap();
        let grid = grid_content.grid.expect("YAML table view builds Grid");
        assert_eq!(grid.format, "YAML · services");
        assert_eq!(grid.rows(), 2);
        assert_eq!(grid.cell(0, 0), "api");
        assert_eq!(grid.cell(0, 1), "8080");
    }

    #[test]
    fn xml_tree_uses_true_last_child_connectors() {
        let xml = "<root><first>a</first><second><leaf>b</leaf></second></root>";
        let tree = render_content(
            xml,
            Language::Xml,
            Some(std::path::Path::new("tree.xml")),
            80,
            Theme::new(false),
            Locale::En,
            TableOptions::default(),
            DataView::Tree,
        )
        .unwrap();
        let rows: Vec<String> = tree
            .lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect();
        assert!(rows.iter().any(|r| r.contains("├─ first: a")), "{rows:?}");
        assert!(rows.iter().any(|r| r.contains("└─ second")), "{rows:?}");
        assert!(
            rows.iter().any(|r| r.starts_with("   └─ leaf: b")),
            "last-child branch should indent with spaces, not stray pipe: {rows:?}"
        );
    }
}
