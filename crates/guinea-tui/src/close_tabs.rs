//! Closing several tabs at once: the others, those to the left or right,
//! those with nothing unsaved, or all of them; and the menu that offers it
//! (right-click a tab, Alt+Shift+W). Nothing closes before the question
//! about unsaved tabs is answered.
use super::*;

/// Which tabs to close, seen from one tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseSet {
    Others,
    Left,
    Right,
    /// Every tab with nothing unsaved, this one too.
    Saved,
    All,
}

impl CloseSet {
    /// The set an action id names.
    pub(crate) fn of(command: &str) -> Option<Self> {
        Some(match command {
            "close-others" => Self::Others,
            "close-left" => Self::Left,
            "close-right" => Self::Right,
            "close-saved" => Self::Saved,
            "close-all" => Self::All,
            _ => return None,
        })
    }
    /// Why nothing happens when the set is empty.
    fn empty(self) -> &'static str {
        match self {
            Self::Others => "No other tabs to close",
            Self::Left => "No tabs to close on the left",
            Self::Right => "No tabs to close on the right",
            Self::Saved => "No saved tabs to close",
            Self::All => "No tabs to close",
        }
    }
}

/// The tabs one command closes, by [`Tab::id`]: indexes may move while the
/// question about them is on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloseMany {
    pub set: CloseSet,
    pub tabs: Vec<u64>,
    /// Those of `tabs` the question names as unsaved.
    pub unsaved: Vec<u64>,
    /// The tab the command was given from: it is active afterwards when the
    /// active one closed.
    pub from: u64,
}

/// The menu of one tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabMenu {
    pub tab: u64,
    pub selected: usize,
    /// Where it was right-clicked.
    pub at: Option<(u16, u16)>,
}

pub(crate) const MENU_CLICKS: [&str; 6] = [
    "tabmenu-0",
    "tabmenu-1",
    "tabmenu-2",
    "tabmenu-3",
    "tabmenu-4",
    "tabmenu-5",
];
/// The rows of the menu after "Close tab".
const MENU_SETS: [CloseSet; 5] = [
    CloseSet::Others,
    CloseSet::Left,
    CloseSet::Right,
    CloseSet::Saved,
    CloseSet::All,
];

/// One row of the menu: how many tabs it closes and how many of them are
/// unsaved. A row that closes nothing cannot be chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MenuRow {
    pub en: &'static str,
    pub vi: &'static str,
    pub count: usize,
    pub unsaved: usize,
}

impl App {
    /// Whether closing tab `index` would lose text: unsaved edits, or an AI
    /// answer still arriving. A review tab only shows its source.
    pub(crate) fn unsaved_tab(&self, index: usize) -> bool {
        let tab = &self.tabs[index];
        tab.review_source.is_none() && (tab.document.is_dirty() || tab.ai_running())
    }

    /// The tabs `set` names from tab `from`. Tabs an AI Agent works in stay
    /// out of it, as does the source of the review tab the command came from
    /// (a review closes with its source).
    fn tabs_in(&self, set: CloseSet, from: usize) -> Vec<usize> {
        let source = self.tabs[from].review_source;
        let is_source = |index: usize, id: Option<u64>| {
            self.tabs[index].review_source.is_none() && Some(self.tabs[index].document.id) == id
        };
        // Documents with unsaved text: their review tabs stay with them.
        let unsaved: Vec<u64> = (0..self.tabs.len())
            .filter(|&index| set == CloseSet::Saved && self.unsaved_tab(index))
            .map(|index| self.tabs[index].document.id)
            .collect();
        (0..self.tabs.len())
            .filter(|&index| match set {
                CloseSet::Others => index != from && !is_source(index, source),
                CloseSet::Left => index < from && !is_source(index, source),
                CloseSet::Right => index > from && !is_source(index, source),
                CloseSet::Saved => {
                    let tab = &self.tabs[index];
                    !unsaved.contains(&tab.review_source.unwrap_or(tab.document.id))
                }
                CloseSet::All => true,
            })
            .filter(|&index| self.tabs[index].ai_action.is_none())
            .collect()
    }

    /// Why a bulk close cannot run from the active tab.
    pub(super) fn close_set_unavailable(&self, command: &str) -> Option<&'static str> {
        let set = CloseSet::of(command)?;
        self.tabs_in(set, self.active)
            .is_empty()
            .then_some(set.empty())
    }

    /// Closes the tabs `set` names from tab `from`; asks first when any of
    /// them is unsaved, before the first one closes.
    pub(super) fn close_set(&mut self, set: CloseSet, from: usize) {
        if from >= self.tabs.len() {
            return;
        }
        self.redraw = true;
        let indexes = self.tabs_in(set, from);
        if indexes.is_empty() {
            self.message = set.empty().into();
            return;
        }
        if self.busy() {
            self.message = "Background operation in progress; retry when complete".into();
            return;
        }
        let ids = |indexes: &[usize]| indexes.iter().map(|&i| self.tabs[i].id).collect();
        let unsaved: Vec<usize> = indexes
            .iter()
            .copied()
            .filter(|&i| self.unsaved_tab(i))
            .collect();
        let many = CloseMany {
            set,
            tabs: ids(&indexes),
            unsaved: ids(&unsaved),
            from: self.tabs[from].id,
        };
        if many.unsaved.is_empty() {
            self.close_many(&many, false);
        } else {
            self.modal = Some(self.confirm_modal(Action::CloseMany(many), String::new()));
        }
    }

    /// Whether "Save & close" can save every unsaved tab without asking for
    /// a name.
    pub(super) fn can_save_many(&self, many: &CloseMany) -> bool {
        self.tabs
            .iter()
            .filter(|tab| many.unsaved.contains(&tab.id))
            .all(|tab| {
                tab.document.path.is_some()
                    && !tab.document.readonly
                    && tab.ai_action.is_none()
                    && !tab.ai_running()
            })
    }

    /// Closes the tabs of `many`. With `discard`, the unsaved ones the
    /// question named go too; any other unsaved tab stays, also one that
    /// changed while the question was open.
    pub(super) fn close_many(&mut self, many: &CloseMany, discard: bool) {
        self.redraw = true;
        if self.busy() {
            self.message = "Background operation in progress; retry when complete".into();
            return;
        }
        let mut closing = Vec::new();
        let mut kept = 0;
        for (index, tab) in self.tabs.iter().enumerate() {
            if !many.tabs.contains(&tab.id) || tab.ai_action.is_some() {
                continue;
            }
            if self.unsaved_tab(index) && !(discard && many.unsaved.contains(&tab.id)) {
                kept += 1;
            } else {
                closing.push(tab.id);
            }
        }
        // A review only shows its source, so it closes with it.
        let sources: Vec<u64> = self
            .tabs
            .iter()
            .filter(|t| t.review_source.is_none() && closing.contains(&t.id))
            .map(|t| t.document.id)
            .collect();
        let goes = |tab: &Tab| {
            closing.contains(&tab.id) || tab.review_source.is_some_and(|id| sources.contains(&id))
        };
        if self
            .ai_job
            .as_ref()
            .is_some_and(|job| closing.iter().any(|id| job.answers(*id)))
        {
            self.cancel_ai();
        }
        // The active tab stays when it can, else the one the command came
        // from, else the nearest one left.
        let position = |id: u64| self.tabs.iter().position(|t| t.id == id && !goes(t));
        let next = position(self.tabs[self.active].id)
            .or_else(|| position(many.from))
            .or_else(|| (self.active..self.tabs.len()).find(|&i| !goes(&self.tabs[i])))
            .or_else(|| (0..self.active).rev().find(|&i| !goes(&self.tabs[i])))
            .map(|index| self.tabs[index].id);
        let before = self.tabs.len();
        self.tabs.retain(|tab| !goes(tab));
        let closed = before - self.tabs.len();
        self.active = next
            .and_then(|id| self.tabs.iter().position(|t| t.id == id))
            .unwrap_or(0);
        if self.tabs.is_empty() {
            self.new_blank();
        }
        self.message = closed_note(closed, kept, self.config.language);
    }

    /// "Save & close": saves the next unsaved tab and comes back here when
    /// it is saved; closes them all once none is left.
    pub(super) fn save_then_close_many(&mut self, many: CloseMany) {
        let next = self.tabs.iter().position(|tab| {
            many.unsaved.contains(&tab.id)
                && tab.review_source.is_none()
                && tab.document.is_dirty()
                && tab.document.path.is_some()
        });
        let Some(index) = next else {
            if let Some(back) = self.closing.take().map(|(_, active)| active)
                && let Some(index) = self.tabs.iter().position(|t| t.id == back)
            {
                self.active = index;
            }
            self.close_many(&many, false);
            return;
        };
        // Saving works on the active tab; the one in use comes back after.
        let back = self
            .closing
            .take()
            .map_or(self.tabs[self.active].id, |(_, active)| active);
        self.active = index;
        let path = self.tabs[index]
            .document
            .path
            .clone()
            .expect("checked above");
        self.start_save(path);
        if self.saving {
            self.closing = Some((many, back));
            self.queue_after_save(AfterSave::SaveAllClose);
        }
    }

    /// The rows of the menu of tab `index`.
    pub(crate) fn tab_menu_rows(&self, id: u64) -> Option<[MenuRow; 6]> {
        let from = self.tabs.iter().position(|t| t.id == id)?;
        let row = |en, vi, indexes: Vec<usize>| MenuRow {
            en,
            vi,
            count: indexes.len(),
            unsaved: indexes.iter().filter(|&&i| self.unsaved_tab(i)).count(),
        };
        let own = if self.tabs[from].ai_action.is_none() {
            vec![from]
        } else {
            Vec::new()
        };
        let set = |set| self.tabs_in(set, from);
        Some([
            row("Close this tab", "Đóng thẻ này", own),
            row("Close other tabs", "Đóng các thẻ khác", set(MENU_SETS[0])),
            row(
                "Close tabs to the left",
                "Đóng các thẻ bên trái",
                set(MENU_SETS[1]),
            ),
            row(
                "Close tabs to the right",
                "Đóng các thẻ bên phải",
                set(MENU_SETS[2]),
            ),
            row("Close saved tabs", "Đóng các thẻ đã lưu", set(MENU_SETS[3])),
            row("Close all tabs", "Đóng tất cả thẻ", set(MENU_SETS[4])),
        ])
    }

    /// Opens the menu of tab `index`: under the pointer after a right click
    /// (`at`), else under the tab.
    pub(super) fn open_tab_menu(&mut self, index: usize, at: Option<(u16, u16)>) {
        let Some(tab) = self.tabs.get(index).map(|t| t.id) else {
            return;
        };
        let rows = self.tab_menu_rows(tab).expect("the tab is open");
        // From the keyboard Ctrl+W already closes this tab, so the first
        // row for several tabs is chosen.
        let first = usize::from(at.is_none());
        let selected = (first..rows.len())
            .chain(0..first)
            .find(|&row| rows[row].count > 0)
            .unwrap_or(0);
        self.modal = Some(Modal::TabMenu(TabMenu { tab, selected, at }));
        self.redraw = true;
    }

    pub(super) fn tab_menu_key(&mut self, mut menu: TabMenu, key: KeyEvent) {
        self.redraw = true;
        let Some(rows) = self.tab_menu_rows(menu.tab) else {
            return;
        };
        let count = rows.len();
        let step = |from: usize, by: usize| {
            (1..=count)
                .map(|n| (from + n * by) % count)
                .find(|&row| rows[row].count > 0)
                .unwrap_or(from)
        };
        let plain = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        match key.code {
            KeyCode::Esc => return,
            // The key that opened the menu closes it.
            _ if crate::commands::lookup(key, true, false) == Some("close-tabs") => return,
            KeyCode::Down | KeyCode::Tab => menu.selected = step(menu.selected, 1),
            KeyCode::Up | KeyCode::BackTab => menu.selected = step(menu.selected, count - 1),
            KeyCode::Home => menu.selected = step(count - 1, 1),
            KeyCode::End => menu.selected = step(0, count - 1),
            KeyCode::Enter | KeyCode::Char(' ') if plain => {
                return self.tab_menu_choose(menu, menu.selected);
            }
            KeyCode::Char(digit @ '1'..='6') if plain => {
                return self.tab_menu_choose(menu, digit as usize - '1' as usize);
            }
            _ => {}
        }
        self.modal = Some(Modal::TabMenu(menu));
    }

    /// Runs a row of the menu; a row that closes nothing leaves it open.
    pub(super) fn tab_menu_choose(&mut self, menu: TabMenu, row: usize) {
        self.redraw = true;
        let Some(rows) = self.tab_menu_rows(menu.tab) else {
            self.modal = None;
            return;
        };
        if rows.get(row).is_none_or(|row| row.count == 0) {
            self.modal = Some(Modal::TabMenu(menu));
            return;
        }
        self.modal = None;
        let index = self
            .tabs
            .iter()
            .position(|t| t.id == menu.tab)
            .expect("its rows were listed");
        match row.checked_sub(1) {
            None => self.request_close_tab(index),
            Some(set) => self.close_set(MENU_SETS[set], index),
        }
    }

    /// Mouse in the menu: moving chooses a row, a click runs it, a click
    /// elsewhere closes the menu (a right click on a tab opens that tab's).
    pub(super) fn tab_menu_mouse(&mut self, mut menu: TabMenu, mouse: MouseEvent) {
        let point = (mouse.column, mouse.row).into();
        let row = self
            .hits
            .modal_actions
            .iter()
            .find(|(rect, _)| rect.contains(point))
            .and_then(|(_, id)| MENU_CLICKS.iter().position(|click| click == id));
        match mouse.kind {
            MouseEventKind::Moved | MouseEventKind::Drag(_) => {
                if let Some(row) = row
                    && self
                        .tab_menu_rows(menu.tab)
                        .is_some_and(|rows| rows[row].count > 0)
                {
                    menu.selected = row;
                }
            }
            MouseEventKind::Down(MouseButton::Left) if row.is_some() => {
                return self.tab_menu_choose(menu, row.expect("checked"));
            }
            MouseEventKind::Down(button) if !self.hits.modal.contains(point) => {
                self.modal = None;
                if button == MouseButton::Right {
                    self.right_click_tab(mouse.column, mouse.row);
                }
                return;
            }
            _ => {}
        }
        self.modal = Some(Modal::TabMenu(menu));
    }

    /// A right click on the tab strip opens the menu of the tab under it.
    pub(super) fn right_click_tab(&mut self, column: u16, row: u16) {
        let point = (column, row).into();
        let hit = self.hits.tabs.iter().find(|(rect, _)| rect.contains(point));
        if let Some(index) = hit.map(|(_, index)| *index) {
            self.open_tab_menu(index, Some((column, row)));
        }
    }

    /// The unsaved tabs a question about closing `many` names.
    pub(crate) fn unsaved_names(&self, many: &CloseMany) -> Vec<String> {
        let vi = self.config.language == Locale::Vi;
        self.tabs
            .iter()
            .filter(|tab| many.unsaved.contains(&tab.id))
            .map(|tab| {
                let title = tab.title(self.config.language);
                match (tab.ai_running(), vi) {
                    (false, _) => title,
                    (true, true) => format!("{title} (AI đang trả lời)"),
                    (true, false) => format!("{title} (AI is answering)"),
                }
            })
            .collect()
    }
}

/// What the status line says after closing several tabs.
fn closed_note(closed: usize, kept: usize, locale: Locale) -> String {
    let vi = locale == Locale::Vi;
    let mut text = if vi {
        format!("Đã đóng {closed} thẻ")
    } else {
        format!("Closed {}", plural(closed, "tab"))
    };
    if kept > 0 {
        text.push_str(&if vi {
            format!(" · giữ lại {kept} thẻ chưa lưu")
        } else {
            format!(" · kept {kept} unsaved")
        });
    }
    text
}

#[cfg(test)]
#[path = "close_tabs_tests.rs"]
mod tests;
