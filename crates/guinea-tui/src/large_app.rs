//! The read-only view of a very large file in a tab: keys, mouse, search
//! and copy. The view itself lives in [`crate::large_view`].
use crate::app::{App, InputKind, Tab};
use crate::i18n::Locale;
use crate::large_view::{Found, LargeView};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
use guinea_core::Document;
use std::path::PathBuf;

/// The most text one copy takes from the view.
pub(crate) const COPY_LIMIT: usize = 32 << 20;

impl App {
    /// Shows `path` read-only, reading only the lines on screen.
    pub(crate) fn open_large_view(&mut self, path: PathBuf, replace: Option<u64>) {
        let view = match LargeView::open(path.clone()) {
            Ok(view) => view,
            Err(error) => {
                self.message = format!("{}: {error}", crate::paths::text(&path));
                return;
            }
        };
        let mut document = Document::from_text("");
        document.readonly = true;
        let mut tab = Tab::new(document);
        tab.title_override = Some(
            path.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| crate::paths::text(&path)),
        );
        tab.large = Some(Box::new(view));
        let replace = replace
            .and_then(|id| self.tabs.iter().position(|t| t.document.id == id))
            .or_else(|| self.welcome().then_some(0));
        match replace {
            Some(index) => {
                self.tabs[index] = tab;
                self.active = index;
            }
            None => {
                self.tabs.push(tab);
                self.active = self.tabs.len() - 1;
            }
        }
        self.modal = None;
        self.message = match self.config.language {
            Locale::Vi => "Xem chỉ đọc: chỉ đọc các dòng trên màn hình · Ctrl+F tìm · Ctrl+G tới dòng · Ctrl+C chép dòng",
            Locale::En => "Read-only view: only the lines on screen are read · Ctrl+F find · Ctrl+G go to line · Ctrl+C copy line",
        }
        .into();
        self.redraw = true;
    }

    pub(crate) fn is_large(&self) -> bool {
        self.tabs[self.active].large.is_some()
    }

    /// Whether a large view of any tab still indexes or searches.
    pub(crate) fn large_busy(&self) -> bool {
        self.tabs
            .iter()
            .any(|t| t.large.as_ref().is_some_and(|v| v.busy()))
    }

    /// Indexing progress and finished searches; called every loop.
    pub(crate) fn poll_large(&mut self) {
        let height = self.page_height;
        let vi = self.config.language == Locale::Vi;
        for index in 0..self.tabs.len() {
            let active = index == self.active;
            let Some(view) = self.tabs[index].large.as_deref_mut() else {
                continue;
            };
            if view.take_indexed() || (view.busy() && active) {
                // Line count and percentages move while the workers run,
                // and the final count shows once indexing ends.
                self.redraw = true;
            }
            let Some(found) = view.poll_search(height) else {
                continue;
            };
            self.redraw = true;
            if !active {
                continue;
            }
            self.message = match found {
                Found::Hit(hit) => {
                    if vi {
                        format!(
                            "Tìm thấy ở dòng {}",
                            crate::app::group_digits(hit.line as usize + 1, true)
                        )
                    } else {
                        format!(
                            "Found on line {}",
                            crate::app::group_digits(hit.line as usize + 1, false)
                        )
                    }
                }
                Found::None => {
                    if vi {
                        format!("Không tìm thấy “{}”", view.query)
                    } else {
                        format!("“{}” not found", view.query)
                    }
                }
                Found::Failed(error) => error,
            };
        }
    }

    /// Keys of a large view tab; false leaves the key to the usual handling
    /// (tab switching, quitting, the command list…).
    pub(crate) fn large_key(&mut self, key: KeyEvent) -> bool {
        let height = self.page_height.max(1);
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let vi = self.config.language == Locale::Vi;
        let Some(view) = self.tabs[self.active].large.as_deref_mut() else {
            return false;
        };
        let page = height as i64 - 1;
        let lines = view.lines();
        let moved = |view: &mut LargeView, to: u64| {
            if shift {
                view.anchor.get_or_insert(view.line);
            } else {
                view.anchor = None;
            }
            view.go_to(to, height);
        };
        match key.code {
            KeyCode::Up if !ctrl && !alt => moved(view, view.line.saturating_sub(1)),
            KeyCode::Down if !ctrl && !alt => moved(view, view.line + 1),
            KeyCode::Up if ctrl => view.scroll(-1, height),
            KeyCode::Down if ctrl => view.scroll(1, height),
            // A page turns the screen and moves the line with it.
            KeyCode::PageUp => {
                let to = view.line.saturating_sub(page.max(1) as u64);
                view.scroll(-page.max(1), height);
                moved(view, to);
            }
            KeyCode::PageDown => {
                let to = view.line + page.max(1) as u64;
                view.scroll(page.max(1), height);
                moved(view, to);
            }
            KeyCode::Home if ctrl => moved(view, 0),
            KeyCode::End if ctrl => moved(view, lines.saturating_sub(1)),
            KeyCode::Home => view.left = 0,
            KeyCode::Left => view.left = view.left.saturating_sub(if ctrl { 32 } else { 4 }),
            KeyCode::Right => view.left = view.left.saturating_add(if ctrl { 32 } else { 4 }),
            KeyCode::End => {
                let width = self.pane_width as usize;
                if let Ok((text, _)) = view.current_text() {
                    let cells =
                        crate::large_view::cells_to(&text, text.len(), self.config.tab_width);
                    view.left = cells.saturating_sub(width.saturating_sub(12));
                }
            }
            KeyCode::Esc => {
                if view.cancel_search() {
                    self.message = if vi {
                        "Đã dừng tìm"
                    } else {
                        "Search stopped"
                    }
                    .into();
                } else {
                    view.anchor = None;
                    view.hit = None;
                }
            }
            KeyCode::F(3) | KeyCode::Char('n' | 'N') if !ctrl && !alt => {
                let forward = !shift && key.code != KeyCode::Char('N');
                if view.query.is_empty() {
                    self.prompt(InputKind::LargeFind);
                } else {
                    let query = view.query.clone();
                    view.search(&query, forward);
                    self.message = if vi { "Đang tìm…" } else { "Searching…" }.into();
                }
            }
            KeyCode::Char('f' | 'F') if ctrl => {
                let query = view.query.clone();
                self.prompt(InputKind::LargeFind);
                if let Some(crate::app::Modal::Input { value, .. }) = self.modal.as_mut() {
                    *value = query;
                }
            }
            KeyCode::Char('g' | 'G') if ctrl => self.prompt(InputKind::GoToLine),
            KeyCode::Char('a' | 'A') if ctrl => {
                self.message = if vi {
                    "File quá lớn để chọn hết; Shift+mũi tên chọn một đoạn dòng"
                } else {
                    "Too large to select all; Shift+arrows select a range of lines"
                }
                .into();
            }
            KeyCode::Char('c' | 'C') | KeyCode::Insert if ctrl => self.copy_large(),
            KeyCode::Char(_)
            | KeyCode::Enter
            | KeyCode::Backspace
            | KeyCode::Delete
            | KeyCode::Tab
                if !ctrl && !alt =>
            {
                self.message = if vi {
                    "Chế độ xem chỉ đọc: file không được nạp nên không sửa được"
                } else {
                    "Read-only view: the file is not loaded, so it cannot be edited"
                }
                .into();
            }
            _ => return false,
        }
        self.redraw = true;
        true
    }

    /// Ctrl+C: the selected lines (or the highlighted one) to the clipboard.
    fn copy_large(&mut self) {
        let vi = self.config.language == Locale::Vi;
        let Some(view) = self.tabs[self.active].large.as_deref() else {
            return;
        };
        let (first, last) = view.range();
        match view.text_of(first, last, COPY_LIMIT) {
            Ok((text, short)) => {
                self.copy_text(text);
                if short {
                    self.message = if vi {
                        "Đã chép, nhưng phần quá dài đã bị cắt (tối đa 32 MiB, 64 KiB mỗi dòng)"
                    } else {
                        "Copied, but cut where too long (32 MiB at most, 64 KiB per line)"
                    }
                    .into();
                } else if last > first {
                    let count = last - first + 1;
                    self.message = if vi {
                        format!(
                            "Đã chép {} dòng",
                            crate::app::group_digits(count as usize, true)
                        )
                    } else {
                        format!(
                            "Copied {} lines",
                            crate::app::group_digits(count as usize, false)
                        )
                    };
                }
            }
            Err(error) => self.message = error.to_string(),
        }
    }

    /// Enter in the Ctrl+F box of a large view.
    pub(crate) fn large_find(&mut self, query: String) {
        let vi = self.config.language == Locale::Vi;
        if let Some(view) = self.tabs[self.active].large.as_deref_mut() {
            view.search(&query, true);
            if !query.is_empty() {
                self.message = if vi {
                    "Đang tìm… Esc dừng"
                } else {
                    "Searching… Esc stops"
                }
                .into();
            }
        }
    }

    /// Go to line in a large view; false when the tab is not one.
    pub(crate) fn large_go_to(&mut self, line: usize) -> bool {
        let height = self.page_height;
        let vi = self.config.language == Locale::Vi;
        let Some(view) = self.tabs[self.active].large.as_deref_mut() else {
            return false;
        };
        let progress = view.progress();
        view.anchor = None;
        view.go_to(line.saturating_sub(1) as u64, height);
        self.message = if (line as u64) > progress.lines && !progress.done {
            if vi {
                "Dòng này chưa được lập chỉ mục; đã tới dòng xa nhất hiện có".into()
            } else {
                "That line is not indexed yet; moved as far as indexed".into()
            }
        } else if vi {
            "Đã tới dòng".into()
        } else {
            "Moved to line".into()
        };
        true
    }

    /// Mouse in a large view: the wheel scrolls, a click picks a line.
    pub(crate) fn large_mouse(&mut self, mouse: MouseEvent) -> bool {
        let area = self.hits.editor;
        if !self.is_large() || !area.contains((mouse.column, mouse.row).into()) {
            return false;
        }
        let height = self.page_height;
        let view = self.tabs[self.active].large.as_deref_mut().expect("large");
        match mouse.kind {
            MouseEventKind::ScrollUp => view.scroll(-3, height),
            MouseEventKind::ScrollDown => view.scroll(3, height),
            MouseEventKind::ScrollLeft => view.left = view.left.saturating_sub(4),
            MouseEventKind::ScrollRight => view.left += 4,
            MouseEventKind::Down(_) => {
                let row = (mouse.row - area.y) as u64;
                if mouse.modifiers.contains(KeyModifiers::SHIFT) {
                    view.anchor.get_or_insert(view.line);
                } else {
                    view.anchor = None;
                }
                view.go_to(view.top + row, height);
            }
            _ => return false,
        }
        self.redraw = true;
        true
    }
}
