//! Find in Files: the form, the background search and the results tab.
use super::*;
use crate::find_files::{self, Form, FormCommand, Job, OpenText, Request, Results};

/// A result to show once its file finished opening.
#[derive(Debug, Clone)]
pub(crate) struct Jump {
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
    pub len: usize,
    /// `(document id, revision)` the result was found in, if open.
    pub found_in: Option<(u64, u64)>,
    pub query: String,
    pub options: guinea_core::SearchOptions,
}

impl App {
    pub(super) fn open_find_files(&mut self) {
        let range = self.document().selection().range();
        if !range.is_empty() && range.len() <= 256 {
            let value = self.document().selected_text();
            if !value.contains(['\r', '\n']) {
                self.search = value;
            }
        }
        // The active file's folder, else the last folder, else the cwd.
        let folder = self
            .document()
            .path
            .as_ref()
            .and_then(|p| p.parent())
            .filter(|p| !p.as_os_str().is_empty())
            .map(crate::paths::text)
            .or_else(|| self.find_folder.clone())
            .or_else(|| std::env::current_dir().ok().map(|p| crate::paths::text(&p)))
            .unwrap_or_default();
        self.modal = Some(Modal::FindFiles(Box::new(Form::new(
            self.search.clone(),
            folder,
            self.find_filters.clone(),
            self.search_options,
        ))));
    }

    pub(super) fn find_files_key(&mut self, mut form: Box<Form>, key: KeyEvent) {
        match form.key(key) {
            FormCommand::Close => {
                self.message = "Cancelled".into();
                return;
            }
            FormCommand::Search => {
                if self.start_find_files(&mut form) {
                    return;
                }
            }
            FormCommand::None => {}
        }
        self.search_options = form.options;
        self.modal = Some(Modal::FindFiles(form));
    }

    pub(super) fn find_files_action(&mut self, action: &str) {
        let Some(Modal::FindFiles(mut form)) = self.modal.take() else {
            return;
        };
        match action {
            "files-query" => form.focus = find_files::QUERY,
            "files-folder" => form.focus = find_files::FOLDER,
            "files-filters" => form.focus = find_files::FILTERS,
            "files-case" => form.options.ignore_case = !form.options.ignore_case,
            "files-word" => form.options.whole_word = !form.options.whole_word,
            "files-regex" => form.options.regex = !form.options.regex,
            "files-go" if self.start_find_files(&mut form) => return,
            _ => {}
        }
        self.search_options = form.options;
        self.modal = Some(Modal::FindFiles(form));
    }

    /// Start the search; `false` keeps the form open with the reason.
    fn start_find_files(&mut self, form: &mut Form) -> bool {
        if self.find_job.is_some() {
            form.error = Some("A Find in Files search is running; Esc cancels it".into());
            return false;
        }
        let query = form.fields[find_files::QUERY].clone();
        let root =
            match find_files::validate(&query, form.options, &form.fields[find_files::FOLDER]) {
                Ok(root) => root,
                Err(error) => {
                    form.error = Some(error);
                    return false;
                }
            };
        self.search = query.clone();
        self.search_options = form.options;
        self.find_folder = Some(form.fields[find_files::FOLDER].trim().to_string());
        self.find_filters = form.fields[find_files::FILTERS].clone();
        let open = self
            .tabs
            .iter()
            .filter(|t| t.review_source.is_none() && t.find.is_none())
            .filter_map(|t| {
                Some(OpenText {
                    path: t.document.path.clone()?,
                    id: t.document.id,
                    revision: t.document.revision(),
                    text: t.document.snapshot_buffer(),
                })
            })
            .collect();
        self.find_job = Some(Job::start(Request {
            query,
            options: form.options,
            root,
            filters: self.find_filters.clone(),
            open,
        }));
        self.find_progress = (usize::MAX, 0);
        self.message = "Searching files… Esc cancels".into();
        true
    }

    pub(super) fn cancel_find_files(&mut self) -> bool {
        match &self.find_job {
            Some(job) => {
                job.cancel();
                self.message = "Cancelling Find in Files…".into();
                true
            }
            None => false,
        }
    }

    pub(super) fn poll_find_files(&mut self) {
        let Some(job) = &self.find_job else {
            return;
        };
        let progress = (
            job.scanned.load(std::sync::atomic::Ordering::Relaxed),
            job.found.load(std::sync::atomic::Ordering::Relaxed),
        );
        let result = job.poll();
        match result {
            None => {
                if progress != self.find_progress {
                    self.find_progress = progress;
                    self.message = self.config.language.render(Msg::FindFilesProgress {
                        files: progress.0,
                        matches: progress.1,
                    });
                    self.redraw = true;
                }
            }
            Some(Err(())) => {
                self.find_job = None;
                self.message = "Find in Files failed".into();
                self.redraw = true;
            }
            Some(Ok(outcome)) => {
                self.find_job = None;
                self.show_find_results(outcome);
                self.redraw = true;
            }
        }
    }

    fn show_find_results(&mut self, outcome: find_files::Outcome) {
        let locale = self.config.language;
        let (matches, files, searched, cancelled) = (
            outcome.matches,
            outcome.files.len(),
            outcome.searched,
            outcome.cancelled,
        );
        let (query, options) = (outcome.query.clone(), outcome.options);
        let (text, results) = Results::build(outcome, locale);
        let first = results.step(0, true);
        let mut document = Document::from_text(&text);
        document.readonly = true;
        if let Some(line) = first
            && let Ok(at) = document.buffer().line_to_char(line)
        {
            let _ = document.select(at, at);
        }
        let mut tab = Tab::new(document);
        tab.title_override = Some(match locale {
            Locale::Vi => format!("Tìm: {query}"),
            Locale::En => format!("Find: {query}"),
        });
        tab.mark = Some((query, options));
        tab.find = Some(Box::new(results));
        // One results tab, reused by every search (like the Notepad++ panel).
        if let Some(index) = self.tabs.iter().position(|t| t.find.is_some()) {
            self.tabs[index] = tab;
            self.active = index;
        } else {
            self.tabs.push(tab);
            self.active = self.tabs.len() - 1;
        }
        self.message = self.config.language.render(Msg::FindFilesDone {
            matches,
            files,
            searched,
            cancelled,
        });
    }

    /// Enter in the results tab: open the file of the caret line's result.
    pub(super) fn open_find_result(&mut self) -> bool {
        let tab = &self.tabs[self.active];
        let Some(results) = tab.find.as_deref() else {
            return false;
        };
        let line = tab.document.cursor_line();
        let Some((file, hit)) = results.target(line) else {
            self.message = "Move to a result line, then press Enter".into();
            return true;
        };
        let jump = Jump {
            path: file.path.clone(),
            line: hit.line,
            column: hit.column,
            len: hit.len,
            found_in: file.open,
            query: results.outcome.query.clone(),
            options: results.outcome.options,
        };
        if let Some(index) = self.tabs.iter().position(|t| {
            t.review_source.is_none()
                && t.find.is_none()
                && t.document
                    .path
                    .as_deref()
                    .is_some_and(|p| find_files::same_path(p, &jump.path))
        }) {
            self.active = index;
            self.tabs[index].review.mode = ViewMode::Source;
            self.apply_jump(&jump);
        } else {
            self.find_jump = Some(jump.clone());
            self.start_open(jump.path, None, self.config.large_file_warning_bytes);
        }
        true
    }

    /// F2 next-result / previous-result: move to the next result line of
    /// the results tab and open it.
    pub(super) fn step_find_result(&mut self, forward: bool) {
        let Some(index) = self.tabs.iter().position(|t| t.find.is_some()) else {
            self.message = "No Find in Files results".into();
            return;
        };
        self.active = index;
        let tab = &mut self.tabs[index];
        let line = tab.document.cursor_line();
        let next = tab.find.as_deref().and_then(|r| r.step(line, forward));
        match next.and_then(|l| tab.document.buffer().line_to_char(l).ok()) {
            Some(at) => {
                let _ = tab.document.select(at, at);
                tab.follow_cursor = true;
                self.open_find_result();
            }
            None => {
                self.message = if forward {
                    "Last result"
                } else {
                    "First result"
                }
                .into();
            }
        }
    }

    /// A file just opened: show the result that asked for it.
    pub(super) fn finish_find_jump(&mut self) {
        let Some(jump) = self.find_jump.take() else {
            return;
        };
        let matches = self
            .document()
            .path
            .as_deref()
            .is_some_and(|p| find_files::same_path(p, &jump.path));
        if matches {
            self.apply_jump(&jump);
        }
    }

    /// Select the match, re-finding it on its line when the text changed.
    fn apply_jump(&mut self, jump: &Jump) {
        let (query, options) = (jump.query.as_str(), jump.options);
        let tab = &mut self.tabs[self.active];
        let document = &mut tab.document;
        let unchanged = jump
            .found_in
            .is_some_and(|(id, revision)| document.id == id && document.revision() == revision);
        let lines = document.buffer().len_lines();
        let line = jump.line.min(lines.saturating_sub(1));
        let Ok(start) = document.buffer().line_to_char(line) else {
            return;
        };
        let end = document
            .buffer()
            .line_to_char(line + 1)
            .unwrap_or_else(|_| document.buffer().len_chars());
        let text = document.buffer().slice(start..end).unwrap_or_default();
        let expected = start + jump.column..start + jump.column + jump.len;
        let at_place = expected.end <= end && {
            let byte = |c: usize| text.char_indices().nth(c).map_or(text.len(), |(b, _)| b);
            let (from, to) = (byte(jump.column), byte(jump.column + jump.len));
            guinea_core::search::find_matches(&text, query, options)
                .any(|r| r.start == from && r.end == to)
        };
        let target = if unchanged || at_place {
            Some(expected)
        } else {
            guinea_core::search::find_matches(&text, query, options)
                .next()
                .map(|r| {
                    start + text[..r.start].chars().count()..start + text[..r.end].chars().count()
                })
        };
        let found = target.is_some();
        let range = target.unwrap_or(start..start);
        let _ = document.select(range.start, range.end);
        tab.follow_cursor = true;
        if !found {
            self.message = "The file changed since the search; moved to the line".into();
        }
    }
}
