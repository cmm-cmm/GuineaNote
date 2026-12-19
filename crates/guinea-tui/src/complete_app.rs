//! Word completion in the editor: Ctrl+Space (F2 `complete-word`) opens a
//! popup of words from the open tabs that complete the word at the caret.
use super::*;
use crate::complete::{self, Pending, Popup};
use std::sync::Arc;

/// The active tab's words count this many times more in the ranking.
const ACTIVE_WEIGHT: u32 = 4;

impl App {
    /// Ctrl+Space: open the popup, or move to the next word when it is open.
    pub(super) fn complete_word(&mut self) {
        if let Some(popup) = &mut self.completion {
            popup.step(1);
            return;
        }
        let document = self.document();
        let server = document.path.as_deref().is_some_and(|path| {
            self.lsp
                .can(document_language(document), path, "completionProvider")
        });
        let (start, prefix) = match complete::prefix(document) {
            Some(found) => found,
            // With a language server: also after `.` or before any word.
            None if server && document.selection().is_empty() => (document.cursor(), String::new()),
            None => {
                self.message = "Type the start of a word, then Ctrl+Space".into();
                return;
            }
        };
        let mut sources = Vec::new();
        let mut pending = Vec::new();
        let mut open = std::collections::HashSet::new();
        for (index, tab) in self.tabs.iter().enumerate() {
            // Review tabs repeat their source; result tabs list other text.
            if tab.review_source.is_some() || tab.find.is_some() {
                continue;
            }
            let document = &tab.document;
            open.insert(document.id);
            let weight = if index == self.active {
                ACTIVE_WEIGHT
            } else {
                1
            };
            match self.word_indexes.get(&document.id) {
                Some((revision, index)) if *revision == document.revision() => {
                    sources.push((index.clone(), weight));
                }
                _ => pending.push(Pending {
                    id: document.id,
                    revision: document.revision(),
                    weight,
                    text: document.snapshot_buffer(),
                }),
            }
        }
        // Closed tabs' indexes go.
        self.word_indexes.retain(|id, _| open.contains(id));
        let mut popup = Popup {
            doc: self.document().id,
            start,
            prefix,
            items: Vec::new(),
            selected: 0,
            top: 0,
            sources,
            job: (!pending.is_empty()).then(|| complete::Job::start(pending)),
            server: Vec::new(),
            waiting_server: false,
        };
        popup.waiting_server = server && self.lsp_complete(start);
        if popup.job.is_none() {
            popup.refilter();
            if popup.items.is_empty() && !popup.waiting_server {
                self.message = self.no_completion(&popup.prefix);
                return;
            }
        }
        self.completion = Some(popup);
    }

    fn no_completion(&self, prefix: &str) -> String {
        match self.config.language {
            crate::i18n::Locale::Vi => format!("Không có từ nào bắt đầu bằng \"{prefix}\""),
            crate::i18n::Locale::En => format!("No word starts with \"{prefix}\""),
        }
    }

    /// Indexes built on the worker join the popup and the cache.
    pub(super) fn poll_completion(&mut self) {
        let Some(result) = self
            .completion
            .as_ref()
            .and_then(|popup| popup.job.as_ref())
            .and_then(|job| job.poll())
        else {
            return;
        };
        self.redraw = true;
        let Ok(built) = result else {
            self.completion = None;
            self.message = "Word completion failed".into();
            return;
        };
        let popup = self.completion.as_mut().expect("polled popup");
        popup.job = None;
        for (id, revision, weight, index) in built {
            popup.sources.push((index.clone(), weight));
            self.word_indexes.insert(id, (revision, index));
        }
        popup.refilter();
        if popup.items.is_empty() && !popup.waiting_server {
            let prefix = popup.prefix.clone();
            self.completion = None;
            self.message = self.no_completion(&prefix);
        }
    }

    /// Keys while the popup is open. Returns whether the key was used here;
    /// typing a word character or Backspace edits as usual and refilters.
    pub(super) fn completion_key(&mut self, key: KeyEvent) -> bool {
        let Some(popup) = &mut self.completion else {
            return false;
        };
        let plain = key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT;
        let ready = popup.job.is_none() && !popup.items.is_empty();
        match key.code {
            KeyCode::Esc if key.modifiers.is_empty() => {
                self.completion = None;
                true
            }
            KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown
                if key.modifiers.is_empty() && ready =>
            {
                let delta = match key.code {
                    KeyCode::Up => -1,
                    KeyCode::Down => 1,
                    KeyCode::PageUp => -(complete::SHOWN as isize),
                    _ => complete::SHOWN as isize,
                };
                popup.step(delta);
                true
            }
            KeyCode::Enter | KeyCode::Tab if key.modifiers.is_empty() && ready => {
                self.accept_completion();
                true
            }
            // Typing goes on; `refresh_completion` follows the word.
            KeyCode::Char(c) if plain && complete::word_char(c) => false,
            KeyCode::Backspace if key.modifiers.is_empty() => false,
            KeyCode::Char(' ') if key.modifiers == KeyModifiers::CONTROL => false,
            _ => {
                self.completion = None;
                false
            }
        }
    }

    /// Replace the word before the caret with the selected word, as one
    /// Undo step. Checked again against the text, which may have changed.
    fn accept_completion(&mut self) {
        let Some(popup) = self.completion.take() else {
            return;
        };
        let Some(word) = popup.items.get(popup.selected).cloned() else {
            return;
        };
        if let Some(reason) = self.unavailable("complete-word") {
            self.message = reason.into();
            return;
        }
        let caret = self.document().cursor();
        let start = match complete::prefix(self.document()) {
            Some((start, _)) => Some(start),
            None if popup.prefix.is_empty() && caret == popup.start => Some(caret),
            None => None,
        };
        match start {
            Some(start) if self.document().id == popup.doc && start == popup.start => {
                self.edit(|d| d.replace_range(start..caret, &word));
            }
            _ => self.message = "The text changed; word completion closed".into(),
        }
    }

    /// After every event: follow the word being typed, or close the popup
    /// when the caret left it, the tab changed or a dialog opened.
    pub(super) fn refresh_completion(&mut self) {
        let Some(popup) = &self.completion else {
            return;
        };
        let document = self.document();
        let current = (self.modal.is_none() && !self.reading() && document.id == popup.doc)
            .then(|| complete::prefix(document))
            .flatten();
        // An empty word (after `.`, from a language server) stays open
        // while the caret has not moved.
        if current.is_none()
            && popup.prefix.is_empty()
            && document.id == popup.doc
            && document.cursor() == popup.start
            && self.modal.is_none()
        {
            return;
        }
        match current {
            Some((start, prefix)) if start == popup.start => {
                if prefix != popup.prefix {
                    let popup = self.completion.as_mut().expect("open popup");
                    popup.prefix = prefix;
                    if popup.job.is_none() {
                        popup.refilter();
                        if popup.items.is_empty() && !popup.waiting_server {
                            self.completion = None;
                        }
                    }
                }
            }
            _ => self.completion = None,
        }
    }
}

/// Indexes of the open documents, by id: (revision, index).
pub(super) type WordIndexes = std::collections::HashMap<u64, (u64, Arc<complete::Index>)>;
