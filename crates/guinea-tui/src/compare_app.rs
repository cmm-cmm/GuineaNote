//! Compare two tabs: F2 `compare-tabs` compares the active tab with the tab
//! that was active before it, on a worker, into one read-only compare tab.
use super::*;
use crate::compare::{self, Side};

impl App {
    /// Tabs that hold text of their own (not review, results or compare tabs).
    fn comparable(&self, index: usize) -> bool {
        self.tabs.get(index).is_some_and(|tab| {
            tab.review_source.is_none()
                && tab.find.is_none()
                && tab.compare.is_none()
                && tab.large.is_none()
        })
    }

    /// Remembers the previous text tab whenever another one becomes active.
    pub(super) fn note_active(&mut self) {
        if !self.comparable(self.active) {
            return;
        }
        let id = self.tabs[self.active].document.id;
        if self.current_doc != Some(id) {
            self.previous_doc = self.current_doc.or(self.previous_doc);
            self.current_doc = Some(id);
        }
    }

    /// The text tab that was active before the current one, if still open.
    pub(super) fn previous_tab(&self) -> Option<usize> {
        let current = self.tabs.get(self.active)?.document.id;
        let id = if self.current_doc == Some(current) {
            self.previous_doc?
        } else {
            self.current_doc?
        };
        self.tabs
            .iter()
            .position(|t| t.document.id == id)
            .filter(|&i| i != self.active)
    }

    pub(super) fn compare_tabs(&mut self) {
        self.compare_with(None);
    }

    /// Compares the active tab with `other` (or the previous text tab).
    pub(super) fn compare_with(&mut self, other: Option<usize>) {
        if self.compare_job.is_some() {
            self.message = "Compare is already running; Esc cancels".into();
            return;
        }
        if !self.comparable(self.active) {
            self.message = "Switch to a file tab to compare it".into();
            return;
        }
        if let Some(index) = other
            && (index == self.active || !self.comparable(index))
        {
            self.message = "Choose another file tab to compare with".into();
            return;
        }
        let previous = other.or_else(|| {
            self.previous_doc
                .and_then(|id| self.tabs.iter().position(|t| t.document.id == id))
                .filter(|&i| i != self.active && self.comparable(i))
        });
        // Else the nearest text tab: before this one, then after it.
        let other = previous.or_else(|| {
            (0..self.active)
                .rev()
                .chain(self.active + 1..self.tabs.len())
                .find(|&i| self.comparable(i))
        });
        let Some(other) = other else {
            self.message = "Open a second tab to compare with".into();
            return;
        };
        let locale = self.config.language;
        let side = |tab: &Tab| {
            (
                Side {
                    id: tab.document.id,
                    revision: tab.document.revision(),
                    name: tab.title(locale),
                },
                tab.document.snapshot_buffer(),
            )
        };
        let (a, b) = (side(&self.tabs[other]), side(&self.tabs[self.active]));
        if a.1.len_bytes() > compare::MAX_BYTES || b.1.len_bytes() > compare::MAX_BYTES {
            self.message = "Too large to compare (32 MiB per tab at most)".into();
            return;
        }
        self.compare_job = Some(compare::Job::start(compare::Request { a, b, locale }));
        self.message = "Comparing… Esc cancels".into();
        self.redraw = true;
    }

    /// Esc while comparing: stop the worker.
    pub(super) fn cancel_compare(&mut self) -> bool {
        if self.compare_job.take().is_none() {
            return false;
        }
        self.message = "Compare cancelled".into();
        true
    }

    pub(super) fn poll_compare(&mut self) {
        let Some(result) = self.compare_job.as_ref().and_then(|job| job.poll()) else {
            return;
        };
        self.compare_job = None;
        self.redraw = true;
        let Ok(outcome) = result else {
            self.message = "Compare failed".into();
            return;
        };
        let locale = self.config.language;
        let diff = outcome.diff;
        let mut document = Document::from_text(&outcome.text);
        document.readonly = true;
        if let Some(&line) = diff.hunks.first()
            && let Ok(at) = document.buffer().line_to_char(line)
        {
            let _ = document.select(at, at);
        }
        let mut tab = Tab::new(document);
        tab.title_override = Some(match locale {
            Locale::Vi => format!("So sánh: {} ↔ {}", diff.a.name, diff.b.name),
            Locale::En => format!("Compare: {} ↔ {}", diff.a.name, diff.b.name),
        });
        let (changes, removed, added) = (diff.changes, diff.removed, diff.added);
        tab.compare = Some(Box::new(diff));
        // One compare tab, reused by every comparison.
        if let Some(index) = self.tabs.iter().position(|t| t.compare.is_some()) {
            self.tabs[index] = tab;
            self.active = index;
        } else {
            self.tabs.push(tab);
            self.active = self.tabs.len() - 1;
        }
        self.message = match (locale, changes) {
            (Locale::Vi, 0) => "Hai thẻ giống nhau".into(),
            (Locale::Vi, n) => format!("{n} chỗ khác (−{removed} +{added} dòng) · n / p để chuyển"),
            (Locale::En, 0) => "The tabs are identical".into(),
            (Locale::En, 1) => format!("1 change (−{removed} +{added} lines) · n / p to move"),
            (Locale::En, n) => format!("{n} changes (−{removed} +{added} lines) · n / p to move"),
        };
    }

    /// Enter in the compare tab: the caret line in its own tab.
    pub(super) fn open_compare_line(&mut self) -> bool {
        let tab = &self.tabs[self.active];
        let Some(diff) = tab.compare.as_deref() else {
            return false;
        };
        let Some((new, line)) = diff.target(tab.document.cursor_line()) else {
            self.message = "Move to a changed or unchanged line, then press Enter".into();
            return true;
        };
        let side = if new { &diff.b } else { &diff.a };
        let (id, revision) = (side.id, side.revision);
        let Some(index) = self.tabs.iter().position(|t| t.document.id == id) else {
            self.message = "The compared tab was closed".into();
            return true;
        };
        self.active = index;
        let document = self.document_mut();
        let line = line.min(document.buffer().len_lines().saturating_sub(1));
        if let Ok(at) = document.buffer().line_to_char(line) {
            let _ = document.select(at, at);
        }
        self.tabs[index].follow_cursor = true;
        self.message = if self.document().revision() != revision {
            "This tab changed since the compare; lines may have moved".into()
        } else {
            String::new()
        };
        true
    }

    /// n / p and F2 compare-next / compare-prev in the compare tab.
    pub(super) fn step_compare(&mut self, forward: bool) {
        let tab = &self.tabs[self.active];
        let Some(diff) = tab.compare.as_deref() else {
            self.message = "Run F2 compare-tabs first, then move in the compare tab".into();
            return;
        };
        let Some(line) = diff.step(tab.document.cursor_line(), forward) else {
            self.message = "The tabs are identical".into();
            return;
        };
        let document = self.document_mut();
        if let Ok(at) = document.buffer().line_to_char(line) {
            let _ = document.select(at, at);
        }
        self.tabs[self.active].follow_cursor = true;
        if self.compare_stale() {
            self.message = "Press r to compare again with the current text".into();
        }
    }

    /// Either compared tab changed since the compare ran.
    pub(super) fn compare_stale(&self) -> bool {
        let Some(diff) = self.tabs[self.active].compare.as_deref() else {
            return false;
        };
        [&diff.a, &diff.b].into_iter().any(|side| {
            self.tabs
                .iter()
                .find(|t| t.document.id == side.id)
                .is_some_and(|t| t.document.revision() != side.revision)
        })
    }

    /// `r` in the compare tab: the same two tabs again, as they are now.
    pub(super) fn recompare(&mut self) {
        let Some(diff) = self.tabs[self.active].compare.as_deref() else {
            return;
        };
        let find = |id: u64| self.tabs.iter().position(|t| t.document.id == id);
        let (Some(a), Some(b)) = (find(diff.a.id), find(diff.b.id)) else {
            self.message = "The compared tabs are closed".into();
            return;
        };
        // compare_with compares the active tab (new side) with `other`.
        let compare_tab = self.active;
        self.active = b;
        self.compare_with(Some(a));
        if self.compare_job.is_none() {
            self.active = compare_tab;
        }
    }
}
