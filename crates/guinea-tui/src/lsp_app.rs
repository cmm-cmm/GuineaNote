//! Language servers in the editor: syncing open documents, problems (Alt+E
//! / Alt+Shift+E), hover (Ctrl+K), go to definition (Ctrl+B) and server
//! completions in the Ctrl+Space popup.
use super::*;
use crate::lsp::{self, Answer};

/// Text shown by Ctrl+K, near the caret, until the next key.
pub struct HoverBox {
    pub doc: u64,
    pub lines: Vec<String>,
}

impl App {
    /// Drain server events, apply answers and keep documents in sync.
    pub(super) fn poll_lsp(&mut self) {
        if !self.lsp.enabled {
            return;
        }
        let generation = self.lsp.generation;
        if self.lsp.poll() || self.lsp.generation != generation {
            self.redraw = true;
        }
        for note in std::mem::take(&mut self.lsp.notes) {
            self.message = note;
            self.redraw = true;
        }
        for answer in std::mem::take(&mut self.lsp.answers) {
            self.lsp_answer(answer);
            self.redraw = true;
        }
        self.sync_lsp();
        self.note_caret_problem();
    }

    fn sync_lsp(&mut self) {
        let texts: Vec<_> = self
            .tabs
            .iter()
            .filter(|tab| {
                tab.review_source.is_none() && tab.find.is_none() && tab.compare.is_none()
            })
            .filter_map(|tab| {
                let path = tab.document.path.as_deref()?;
                let language = document_language(&tab.document);
                lsp::family(language)?;
                Some((tab, path, language))
            })
            .collect();
        let closures: Vec<Box<dyn Fn() -> String + '_>> = texts
            .iter()
            .map(|(tab, _, _)| {
                let document = &tab.document;
                Box::new(move || document.text()) as Box<dyn Fn() -> String>
            })
            .collect();
        let docs: Vec<lsp::Doc<'_>> = texts
            .iter()
            .zip(&closures)
            .map(|((tab, path, language), text)| lsp::Doc {
                path,
                language: *language,
                revision: tab.document.revision(),
                bytes: tab.document.buffer().len_bytes(),
                text: text.as_ref(),
            })
            .collect();
        self.lsp.sync(&docs, Instant::now());
    }

    /// When the caret moves onto a line with a problem, say what it is.
    fn note_caret_problem(&mut self) {
        let document = self.document();
        let Some(path) = document.path.clone() else {
            return;
        };
        let line = document.cursor_line();
        let key = (document.id, line, self.lsp.generation);
        if self.lsp_noted == Some(key) {
            return;
        }
        let moved = self
            .lsp_noted
            .is_none_or(|(id, noted, _)| id != key.0 || noted != line);
        self.lsp_noted = Some(key);
        if !moved {
            return;
        }
        if let Some(problem) = self
            .lsp
            .diagnostics_of(&path)
            .iter()
            .filter(|d| d.line == line)
            .min_by_key(|d| d.severity)
        {
            self.message = problem.text();
            self.redraw = true;
        }
    }

    /// The caret's line, its text and the caret's scalar column on it.
    fn caret_position(&self) -> Option<(usize, String, usize)> {
        let document = self.document();
        let caret = document.cursor();
        let line = document.buffer().char_to_line(caret).ok()?;
        let start = document.buffer().line_to_char(line).ok()?;
        let text = document.buffer().line(line)?;
        Some((line, text, caret - start))
    }

    fn no_server(&mut self) {
        self.message = self.config.language.render(Msg::NoLanguageServer(
            document_language(self.document()).label(),
        ));
        self.redraw = true;
    }

    /// Ctrl+K: what the server knows about the symbol at the caret.
    pub(super) fn lsp_hover(&mut self) {
        let document = self.document();
        let (Some(path), language) = (document.path.clone(), document_language(document)) else {
            return self.no_server();
        };
        let Some((line, text, column)) = self.caret_position() else {
            return;
        };
        let id = self.document().id;
        if !self.lsp.can(language, &path, "hoverProvider")
            || !self.lsp.hover(id, language, &path, line, &text, column)
        {
            return self.no_server();
        }
        self.message = self
            .config
            .language
            .tr("Asking the language server…")
            .into_owned();
        self.redraw = true;
    }

    /// Ctrl+B: go to where the symbol at the caret is defined.
    pub(super) fn lsp_definition(&mut self) {
        let document = self.document();
        let (Some(path), language) = (document.path.clone(), document_language(document)) else {
            return self.no_server();
        };
        let Some((line, text, column)) = self.caret_position() else {
            return;
        };
        let id = self.document().id;
        if !self.lsp.can(language, &path, "definitionProvider")
            || !self
                .lsp
                .definition(id, language, &path, line, &text, column)
        {
            return self.no_server();
        }
        self.message = self
            .config
            .language
            .tr("Asking the language server…")
            .into_owned();
        self.redraw = true;
    }

    /// Ask the server for completions too when the popup opens; true when
    /// a request went out.
    pub(super) fn lsp_complete(&mut self, start: usize) -> bool {
        let document = self.document();
        let Some(path) = document.path.clone() else {
            return false;
        };
        let language = document_language(document);
        if !self.lsp.can(language, &path, "completionProvider") {
            return false;
        }
        let Some((line, text, column)) = self.caret_position() else {
            return false;
        };
        let id = self.document().id;
        self.lsp
            .complete(id, start, language, &path, line, &text, column)
    }

    fn lsp_answer(&mut self, answer: Answer) {
        let current = self.document().id;
        match answer {
            Answer::Hover { doc, text } if doc == current => {
                let lines: Vec<String> = text.lines().map(str::to_string).take(40).collect();
                self.hover = Some(HoverBox { doc, lines });
                self.message = self
                    .config
                    .language
                    .tr("Any key closes the language server's note")
                    .into_owned();
            }
            Answer::Definition { doc, locations } if doc == current => {
                if let Some(location) = locations.into_iter().next() {
                    self.go_to_location(location);
                }
            }
            Answer::Completion { doc, start, items } => {
                if let Some(popup) = &mut self.completion
                    && popup.doc == doc
                    && popup.start == start
                {
                    popup.server = items;
                    popup.waiting_server = false;
                    popup.refilter();
                    if popup.items.is_empty() && popup.job.is_none() {
                        self.completion = None;
                    }
                }
            }
            Answer::Nothing { what } => {
                if let Some(popup) = &mut self.completion
                    && what == "completion"
                {
                    popup.waiting_server = false;
                }
                self.message = self
                    .config
                    .language
                    .tr(match what {
                        "hover" => "Nothing to show here",
                        _ => "No definition found",
                    })
                    .into_owned();
            }
            _ => {}
        }
    }

    /// Open (or switch to) the file of `location` and put the caret there.
    fn go_to_location(&mut self, location: lsp::Location) {
        if let Some(index) = self.tabs.iter().position(|t| {
            t.review_source.is_none()
                && t.document
                    .path
                    .as_deref()
                    .is_some_and(|p| crate::find_files::same_path(p, &location.path))
        }) {
            self.active = index;
            self.apply_location(&location);
        } else {
            let path = location.path.clone();
            self.lsp_jump = Some(location);
            self.start_open(path, None, self.config.large_file_warning_bytes);
        }
    }

    pub(super) fn apply_location(&mut self, location: &lsp::Location) {
        let document = self.document();
        let line = location
            .line
            .min(document.buffer().len_lines().saturating_sub(1));
        let Some(text) = document.buffer().line(line) else {
            return;
        };
        let Ok(start) = document.buffer().line_to_char(line) else {
            return;
        };
        let at = start + lsp::decode_column(&text, location.column, location.utf8);
        if self.document_mut().select(at, at).is_ok() {
            self.tabs[self.active].follow_cursor = true;
            self.message = self
                .config
                .language
                .render(Msg::MovedToDefinition(line + 1));
        }
    }

    /// After an open: the definition it was opened for.
    pub(super) fn finish_lsp_jump(&mut self) {
        let Some(location) = self.lsp_jump.take() else {
            return;
        };
        let matches = self
            .document()
            .path
            .as_deref()
            .is_some_and(|p| crate::find_files::same_path(p, &location.path));
        if matches {
            self.apply_location(&location);
        }
    }

    /// Alt+E / Alt+Shift+E: the next or previous problem in this file.
    pub(super) fn step_problem(&mut self, forward: bool) {
        let document = self.document();
        let Some(path) = document.path.as_deref() else {
            return self.no_problems();
        };
        let problems = self.lsp.diagnostics_of(path);
        if problems.is_empty() {
            return self.no_problems();
        }
        let line = document.cursor_line();
        let target = if forward {
            problems
                .iter()
                .find(|d| d.line > line)
                .or_else(|| problems.first())
        } else {
            problems
                .iter()
                .rev()
                .find(|d| d.line < line)
                .or_else(|| problems.last())
        }
        .cloned();
        if let Some(problem) = target {
            let location = lsp::Location {
                path: path.to_path_buf(),
                line: problem.line,
                column: problem.column,
                utf8: problem.utf8,
            };
            self.apply_location(&location);
            self.message = problem.text();
            // The note for this line is already shown.
            self.lsp_noted = Some((self.document().id, problem.line, self.lsp.generation));
        }
        self.redraw = true;
    }

    fn no_problems(&mut self) {
        self.message = self
            .config
            .language
            .tr("No problems reported in this file")
            .into_owned();
        self.redraw = true;
    }

    /// Open `lsp.toml`, writing a commented template the first time.
    pub(super) fn edit_language_servers(&mut self) {
        let Some(path) = lsp::config_path(self.preferences.path.as_deref()) else {
            self.message = self
                .config
                .language
                .tr("No settings folder; set APPDATA, XDG_CONFIG_HOME or HOME")
                .into_owned();
            return;
        };
        if !path.exists() {
            let written = path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&path, lsp::template()));
            if let Err(error) = written {
                self.message = format!("{}: {error}", path.display());
                return;
            }
        }
        self.start_open(path, None, self.config.large_file_warning_bytes);
    }

    /// After a save: tell the server; a saved lsp.toml restarts servers.
    pub(super) fn lsp_saved(&mut self, path: &std::path::Path) {
        self.lsp.saved(path);
        if lsp::config_path(self.preferences.path.as_deref()).is_some_and(|p| p == path) {
            match std::fs::read_to_string(path)
                .map_err(|e| e.to_string())
                .and_then(|text| self.lsp.configure(&text))
            {
                Ok(_) => {
                    self.lsp.restart();
                    self.message = self
                        .config
                        .language
                        .tr("Language servers restarted with lsp.toml")
                        .into_owned();
                }
                Err(error) => {
                    self.message = self
                        .config
                        .language
                        .render(Msg::SettingsFileInvalid(&error));
                }
            }
        }
    }
}
