//! Action dispatch (keymap v1 ids), availability reasons, clipboard and
//! typing helpers shared by key handling and the F2 action list.
use super::*;

/// Block edits touching more scalars than this run on the compute worker
/// (about 1 MiB of text: a few milliseconds at most on the input thread).
pub(super) const OFFLOAD_SCALARS: usize = 1 << 20;
const BUSY_REASON: &str = "Background operation in progress; retry when complete";

impl App {
    /// Why an action cannot run now, shared by the dispatcher and F2.
    pub fn unavailable(&self, command: &str) -> Option<&'static str> {
        // Line/case/comment operations change text like the other edits.
        const LINE_OPS: &[&str] = &[
            "format-document",
            "minify-json",
            "sort-lines",
            "sort-lines-desc",
            "remove-duplicate-lines",
            "remove-empty-lines",
            "trim-trailing",
            "reverse-lines",
            "join-lines",
            "tabs-to-spaces",
            "leading-spaces-to-tabs",
            "eol-lf",
            "eol-crlf",
            "upper-case",
            "lower-case",
            "title-case",
            "toggle-comment",
            "bookmark-remove-lines",
        ];
        const CHANGES: &[&str] = &[
            "save",
            "save-as",
            "save-as-path",
            "close",
            "reload",
            "undo",
            "redo",
            "cut",
            "paste",
            "replace",
            "find",
            "find-next",
            "duplicate",
            "move-line-up",
            "move-line-down",
            "indent",
            "outdent",
            "delete-word-left",
            "delete-word-right",
            "complete-word",
        ];
        const REVIEW_BLOCKED: &[&str] = &[
            "mark-all",
            "mark-bookmark",
            "save",
            "save-as",
            "save-as-path",
            "reload",
            "find",
            "find-next",
            "replace",
            "undo",
            "redo",
            "cut",
            "paste",
            "duplicate",
            "move-line-up",
            "move-line-down",
            "indent",
            "outdent",
            "delete-word-left",
            "delete-word-right",
            "complete-word",
        ];
        const BUSY_BLOCKED: &[&str] = &[
            "mark-bookmark",
            "save",
            "save-as",
            "save-as-path",
            "open",
            "reload",
            "close",
            "close-others",
            "close-left",
            "close-right",
            "close-saved",
            "close-all",
            "quit",
            "find",
            "find-next",
            "replace",
        ];
        const EDITS: &[&str] = &[
            "undo",
            "redo",
            "cut",
            "paste",
            "duplicate",
            "move-line-up",
            "move-line-down",
            "indent",
            "outdent",
            "delete-word-left",
            "delete-word-right",
            "complete-word",
        ];
        if let Some(reason) = self.close_set_unavailable(command) {
            return Some(reason);
        }
        let tab = &self.tabs[self.active];
        if (command == "quit" && !self.agent_leases.is_empty())
            || (tab.ai_action.is_some()
                && (CHANGES.contains(&command) || LINE_OPS.contains(&command)))
        {
            return Some("AI is working in this tab; read-only until it finishes");
        }
        if tab.review_source.is_some()
            && (REVIEW_BLOCKED.contains(&command) || LINE_OPS.contains(&command))
        {
            return Some("Review tab is read-only; return to source to edit or save");
        }
        if self.busy() && BUSY_BLOCKED.contains(&command) {
            return Some(BUSY_REASON);
        }
        if tab.document.readonly && (EDITS.contains(&command) || LINE_OPS.contains(&command)) {
            return Some("Document is read-only");
        }
        // Prompt commands work in a prompt tab (`*.prompt.md`); elsewhere
        // Copy prompt read any `{{…}}` (templates, format strings) as
        // variables and copied the file as a prompt.
        if matches!(
            command,
            "copy-prompt" | "prompt-variables" | "prompt-insert" | "prompt-template"
        ) && !self.is_prompt_tab(self.active)
        {
            return Some("Not a prompt tab (*.prompt.md) · Alt+Shift+P starts one");
        }
        None
    }

    pub fn command(&mut self, command: &str) {
        let command = crate::commands::canonical(command);
        if let Some(reason) = self.unavailable(command) {
            // Only the running save stands in the way: wait for it.
            if self.saving && matches!(command, "quit" | "close") && reason == BUSY_REASON {
                let tab = &self.tabs[self.active];
                let action = if command == "quit" {
                    AfterSave::Quit
                } else {
                    AfterSave::Close(tab.document.id, tab.review_source.is_some())
                };
                self.queue_after_save(action);
                return;
            }
            self.message = reason.into();
            self.redraw = true;
            return;
        }
        // With several carets, these act at every caret; any other edit or
        // move works on the main caret and drops the rest.
        if self.document().has_carets() && self.caret_command(command) {
            self.redraw = true;
            return;
        }
        match command {
            "add-next-occurrence" => {
                if self.edit_ok() && !self.document_mut().add_next_occurrence() {
                    self.message = "No other occurrence".into();
                }
                self.note_carets();
            }
            "select-all-occurrences" => {
                if self.edit_ok() && self.document_mut().select_all_occurrences() == 0 {
                    self.message = "No word at the caret".into();
                }
                self.note_carets();
            }
            "add-caret-above" | "add-caret-below" => {
                let down = command == "add-caret-below";
                if self.edit_ok() && !self.document_mut().add_caret_vertical(down) {
                    self.message = "No line there".into();
                }
                self.note_carets();
            }
            "single-caret" => {
                self.document_mut().clear_carets();
                self.tabs[self.active].block = None;
            }
            "language" | "language-vi" | "language-en" => {
                self.config.language = match command {
                    "language-vi" => crate::i18n::Locale::Vi,
                    "language-en" => crate::i18n::Locale::En,
                    _ => self.config.language.toggle(),
                };
            }
            "goto" => {
                self.source_tab();
                self.tabs[self.active].review.mode = ViewMode::Source;
                self.prompt(InputKind::GoToLine);
            }
            "focus-mode" => {
                self.focus_mode = !self.focus_mode;
            }
            "word-wrap" => self.toggle_wrap(),
            "scroll-up" => self.scroll_rows(-1),
            "scroll-down" => self.scroll_rows(1),
            "scroll-left" => {
                let step = self.half_width();
                self.scroll_columns(-step);
            }
            "scroll-right" => {
                let step = self.half_width();
                self.scroll_columns(step);
            }
            "settings" => self.open_settings(None),
            "ai-settings" => self.open_settings(Some(SettingsForm::AI_ENABLED)),
            "ai-run" => self.ai_run(),
            "ai-run-with" => self.ai_run_with(),
            "ai-thinking" => self.show_ai_thinking(),
            "ai-apply" => self.ai_apply(),
            "edit-ai-contexts" => self.edit_ai_contexts(),
            "ai-cancel" => {
                if self.ai_job.is_some() {
                    self.cancel_ai()
                } else {
                    self.message = self
                        .config
                        .language
                        .tr("No AI answer is running")
                        .into_owned();
                }
            }
            "tabs" => {
                let mut manager = TabManager::new(&self.tabs, self.active, self.config.language);
                // Open on the tab used before this one, so Ctrl+P, Enter
                // goes back to it, as quick switching does in other editors.
                if let Some(previous) = self.previous_tab() {
                    manager.selected = previous;
                }
                self.modal = Some(Modal::Tabs(manager))
            }
            "info" | "file-info" => {
                self.modal = Some(Modal::FileInfo(FileInfo::new(
                    self.document(),
                    self.config.language,
                )))
            }
            // F8 in an AI answer switches between its view and its raw text
            // on the tab itself; elsewhere it asks which layout to show.
            "preview" if self.tabs[self.active].ai_answer() => {
                let view = self.tabs[self.active].review.mode != ViewMode::Review;
                self.show_answer_view(view);
            }
            "answer-view" => self.show_answer_view(true),
            "answer-raw" => self.show_answer_view(false),
            "preview" => self.modal = Some(Modal::ReviewOptions { selected: 0 }),
            "encoding" => self.open_encoding_dialog(),
            "review" | "review-tab" => self.open_review_tab(),
            "review-table" => {
                let enable = if self.tabs[self.active].review.mode == ViewMode::Source {
                    self.open_review_tab();
                    true
                } else {
                    !self.tabs[self.active].review.table.as_table
                };
                let review = &mut self.tabs[self.active].review;
                review.table = crate::review::TableOptions {
                    as_table: enable,
                    header: None,
                };
                review.data_view = crate::review::DataView::Primary;
                review.query = Default::default();
                review.cursor = Default::default();
                review.detail = false;
                review.top = 0;
                review.outline_selected = 0;
                self.message = if enable {
                    "Reviewing as a table; F2 › Review as table again returns"
                } else {
                    "Table review off"
                }
                .into();
            }
            "source" => {
                self.source_tab();
                let review = &mut self.tabs[self.active].review;
                review.mode = ViewMode::Source;
                review.reset_sync();
            }
            "split" => {
                self.source_tab();
                let review = &mut self.tabs[self.active].review;
                review.mode = ViewMode::Split;
                review.reset_sync();
            }
            "new" => self.new_blank(),
            "open" => {
                let root = self
                    .document()
                    .path
                    .as_ref()
                    .and_then(|p| p.parent())
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(PathBuf::from)
                    .unwrap_or_else(|| self.root.clone());
                self.modal = Some(Modal::FilePicker(Box::new(FilePicker::new(
                    root,
                    self.recent.files().to_vec(),
                ))));
            }
            "open-recent" => {
                let root = self
                    .document()
                    .path
                    .as_ref()
                    .and_then(|p| p.parent())
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(PathBuf::from)
                    .unwrap_or_else(|| self.root.clone());
                self.modal = Some(Modal::FilePicker(Box::new(FilePicker::recent(
                    root,
                    self.recent.files().to_vec(),
                ))));
            }
            "open-path" => self.prompt(InputKind::Open),
            // Browse to a folder and type the name (F2 save-as-path types
            // a whole path instead).
            "save-as" => self.open_save_picker(SaveMode::SaveAs),
            "save-as-path" => {
                // Starts from the current path, ready to change the name
                // (Ctrl+W removes the last part, Ctrl+U the whole path).
                let current = self
                    .document()
                    .path
                    .as_deref()
                    .map(|p| crate::paths::display(p).to_string_lossy().into_owned());
                self.prompt(InputKind::SaveAs);
                if let (Some(current), Some(Modal::Input { value, .. })) =
                    (current, self.modal.as_mut())
                {
                    *value = current;
                }
            }
            "save" => {
                if let Some(path) = self.document().path.clone() {
                    self.start_save(path);
                } else {
                    self.open_save_picker(SaveMode::SaveAs);
                }
            }
            "close"
                if self.tabs[self.active].review_source.is_none() && self.document().is_dirty() =>
            {
                self.modal = Some(self.confirm_modal(Action::Close, String::new()))
            }
            "close" => self.close(),
            "close-tabs" => self.open_tab_menu(self.active, None),
            "close-others" | "close-left" | "close-right" | "close-saved" | "close-all" => {
                if let Some(set) = close_tabs::CloseSet::of(command) {
                    self.close_set(set, self.active);
                }
            }
            "quit"
                if self
                    .tabs
                    .iter()
                    .any(|t| t.review_source.is_none() && t.document.is_dirty()) =>
            {
                if self.can_keep_unsaved() {
                    self.quit_keeping_unsaved();
                } else {
                    self.modal = Some(self.confirm_modal(Action::Quit, String::new()))
                }
            }
            "quit" => self.request_quit(),
            "reload" if self.document().path.is_some() => {
                self.modal = Some(self.confirm_modal(Action::Reload, String::new()))
            }
            "reload" => self.message = "Untitled buffer has no file to reload".into(),
            "tab-last" => self.active = self.tabs.len() - 1,
            tab if tab.starts_with("tab-") && tab.len() == 5 => {
                let index = tab.as_bytes()[4].wrapping_sub(b'1') as usize;
                if index < self.tabs.len() {
                    self.active = index;
                } else {
                    self.message = match self.config.language {
                        Locale::Vi => format!("Chỉ có {} thẻ", self.tabs.len()),
                        Locale::En => format!("Only {} tabs are open", self.tabs.len()),
                    };
                }
            }
            "next" | "prev" => {
                let count = self.tabs.len();
                let forward = command == "next";
                let edge = if forward {
                    self.active + 1 == count
                } else {
                    self.active == 0
                };
                if count > 1 && edge && !self.config.tab_wrap {
                    self.message = if forward {
                        "Last tab · F9 Settings can wrap to the first"
                    } else {
                        "First tab · F9 Settings can wrap to the last"
                    }
                    .into();
                } else if forward {
                    self.active = (self.active + 1) % count;
                } else {
                    self.active = (self.active + count - 1) % count;
                }
            }
            "help" => {
                self.help_scroll = 0;
                self.modal = Some(Modal::Help);
            }
            "find" => self.open_search(),
            "find-next" => self.find_next(),
            "replace" => self.open_search(),
            "undo" => self.edit(|d| d.undo().map(|_| ())),
            "redo" => self.edit(|d| d.redo().map(|_| ())),
            "select-all" => self.document_mut().select_all(),
            "copy" => self.copy_selection(),
            "cut" if self.document().selection().is_empty() => {
                let mut text = None;
                self.edit(|d| d.cut_line().map(|cut| text = Some(cut)));
                if let Some(text) = text {
                    self.copy_text(text);
                }
            }
            "cut" => {
                self.copy_selection();
                self.edit(|d| d.insert(""));
            }
            "paste" => self.paste(),
            "commands" => self.prompt(InputKind::Command),
            "outline" => {
                // The last frame's review is too narrow for the panel: say so
                // instead of toggling something unseen.
                if self.hits.outline_room == Some(false) {
                    self.message = self
                        .config
                        .language
                        .tr("Contents need a review 94 columns wide; widen the window")
                        .into_owned();
                } else {
                    let review = &mut self.tabs[self.active].review;
                    review.outline_visible = !review.outline_visible;
                    review.outline_focus = false;
                }
            }
            "duplicate" => self.edit(Document::duplicate),
            "move-line-up" => self.edit(|d| d.move_lines(false)),
            "move-line-down" => self.edit(|d| d.move_lines(true)),
            "indent" | "outdent" => {
                let tab = self.config.tab_width;
                let unit = self.document().indent_unit(tab);
                if command == "indent" && !self.document().selection_spans_lines() {
                    self.edit(|d| d.type_text(&unit));
                } else {
                    self.edit(|d| d.indent_lines(&unit, tab, command == "outdent"));
                }
            }
            "word-left" | "word-right" | "select-word-left" | "select-word-right" => {
                let movement = if command.ends_with("left") {
                    Movement::WordLeft
                } else {
                    Movement::WordRight
                };
                self.document_mut()
                    .move_cursor(movement, command.starts_with("select"));
                self.tabs[self.active].follow_cursor = true;
            }
            "sort-lines"
            | "sort-lines-desc"
            | "remove-duplicate-lines"
            | "remove-empty-lines"
            | "trim-trailing"
            | "reverse-lines"
            | "tabs-to-spaces"
            | "leading-spaces-to-tabs" => {
                use guinea_core::LineOperation as Op;
                let tab = self.config.tab_width.max(1);
                let operation = match command {
                    "sort-lines" => Op::SortAscending,
                    "sort-lines-desc" => Op::SortDescending,
                    "remove-duplicate-lines" => Op::RemoveDuplicates,
                    "remove-empty-lines" => Op::RemoveEmpty,
                    "reverse-lines" => Op::Reverse,
                    "tabs-to-spaces" => Op::TabsToSpaces(tab),
                    "leading-spaces-to-tabs" => Op::LeadingSpacesToTabs(tab),
                    _ => Op::TrimTrailing,
                };
                let document = self.document();
                let scope = if document.selection_spans_lines() {
                    document.selection().range().len()
                } else {
                    document.buffer().len_chars()
                };
                let label = if matches!(operation, Op::SortAscending | Op::SortDescending) {
                    "Sorting lines"
                } else {
                    "Updating lines"
                };
                self.edit_scoped(label, scope, move |d| d.apply_line_operation(operation));
            }
            "join-lines" => {
                // Without a selection: the caret line and the next one.
                let document = self.document();
                let scope = if document.selection().is_empty() {
                    let line = document.cursor_line();
                    let start = document.line_bounds(line).map_or(0, |l| l.start);
                    let end = document
                        .line_bounds(line + 1)
                        .map_or_else(|_| document.buffer().len_chars(), |l| l.end);
                    end.saturating_sub(start)
                } else {
                    document.selection().range().len()
                };
                self.edit_scoped("Updating lines", scope, |d| d.join_lines());
            }
            "eol-lf" | "eol-crlf" => {
                let target = if command == "eol-lf" {
                    guinea_core::LineEnding::Lf
                } else {
                    guinea_core::LineEnding::CrLf
                };
                let scope = self.document().buffer().len_chars();
                self.edit_scoped("Converting line endings", scope, move |d| {
                    d.convert_line_endings(target)
                });
            }
            "upper-case" | "lower-case" | "title-case" => {
                use guinea_core::CaseConversion as Case;
                let conversion = match command {
                    "upper-case" => Case::Upper,
                    "lower-case" => Case::Lower,
                    _ => Case::Title,
                };
                let scope = self.caret_line_or_selection_scope();
                self.edit_scoped("Changing case", scope, move |d| d.convert_case(conversion));
            }
            "go-to-section" => self.open_symbols(),
            "new-prompt" => self.new_prompt(),
            "prompt-template" => self.insert_prompt_template(),
            "mcp-setup" => self.open_mcp_setup(None),
            "check-update" => self.open_update(None),
            "copy-prompt" => self.copy_prompt(),
            "prompt-variables" => self.open_prompt_vars(false),
            "prompt-insert" => self.open_prompt_insert(),
            "split-editor" => self.toggle_split(),
            "edit-keybindings" | "edit-theme" => self.edit_settings_file(command == "edit-theme"),
            "focus-other-pane" => self.focus_other_pane(),
            "next-section" | "prev-section" => self.step_symbol(command == "next-section"),
            "format-document" | "minify-json" => {
                let mode = if command == "minify-json" {
                    crate::format::Mode::Minify
                } else {
                    crate::format::Mode::Pretty
                };
                self.format_document(mode);
            }
            "toggle-comment" => match document_language(self.document()).line_comment() {
                Some(prefix) => {
                    let scope = self.caret_line_or_selection_scope();
                    self.edit_scoped("Updating lines", scope, move |d| {
                        d.toggle_line_comment(prefix)
                    });
                }
                None => self.message = "This file type has no line comment".into(),
            },
            "goto-bracket" | "select-to-bracket" => {
                let extend = command == "select-to-bracket";
                if self.document_mut().goto_matching_bracket(extend) {
                    self.tabs[self.active].follow_cursor = true;
                } else {
                    self.message = "No matching bracket at the cursor".into();
                }
            }
            "bookmark-toggle" => {
                let line = self.document().cursor_line();
                self.toggle_bookmark(line);
            }
            "bookmark-next" | "bookmark-prev" => {
                let forward = command == "bookmark-next";
                if self.document_mut().goto_bookmark(forward) {
                    self.tabs[self.active].follow_cursor = true;
                } else {
                    self.message = "No bookmarks".into();
                }
            }
            "find-in-files" => self.open_find_files(),
            "complete-word" => self.complete_word(),
            "compare-tabs" => self.compare_tabs(),
            "compare-next" | "compare-prev" => self.step_compare(command == "compare-next"),
            "result-next" | "result-prev" => self.step_find_result(command == "result-next"),
            "change-next" | "change-prev" => {
                if !self.config.change_history {
                    self.message = "Change history is off (change_history = false)".into();
                } else if self.document_mut().goto_change(command == "change-next") {
                    self.tabs[self.active].follow_cursor = true;
                } else {
                    self.message = "No changes since the file was opened".into();
                }
            }
            "bookmark-copy" => {
                let text = self.document().bookmarked_text();
                if text.is_empty() {
                    self.message = "No bookmarks".into();
                } else {
                    self.copy_text(text);
                }
            }
            "bookmark-remove-lines" => {
                if self.document().bookmarks().next().is_none() {
                    self.message = "No bookmarks".into();
                } else {
                    self.edit(|d| d.remove_bookmarked_lines().map(|_| ()));
                }
            }
            "bookmark-clear" => {
                self.document_mut().clear_bookmarks();
                self.message = "Bookmarks cleared".into();
            }
            "mark-all" => {
                // Selected text and the caret word are literal text; only
                // the Find query keeps regex mode.
                let literal = guinea_core::SearchOptions {
                    regex: false,
                    ..self.search_options
                };
                let target = self
                    .document()
                    .mark_target()
                    .map(|text| (text, literal))
                    .or_else(|| {
                        (!self.search.is_empty())
                            .then(|| (self.search.clone(), self.search_options))
                    })
                    .filter(|(text, options)| {
                        guinea_core::search::validate(text, *options).is_ok()
                    });
                match target {
                    Some((text, options)) => {
                        self.message = self.config.language.render(Msg::Marked(&text));
                        self.tabs[self.active].mark = Some((text, options));
                    }
                    None => {
                        self.message =
                            "Nothing to mark: select text, put the caret on a word or set a Find query"
                                .into();
                    }
                }
            }
            "mark-clear" => {
                self.tabs[self.active].mark = None;
                self.message = "Marks cleared".into();
            }
            "mark-bookmark" => match self.tabs[self.active].mark.clone() {
                Some((needle, options)) => {
                    let language = self.config.language;
                    self.start_compute_with("Bookmarking marked lines", true, move |d| {
                        let (lines, limited) = d.bookmark_matches(&needle, options);
                        Ok(language.render(Msg::MarkBookmarked { lines, limited }))
                    });
                }
                None => self.message = "No marks: use mark-all first".into(),
            },
            "delete-word-left" => self.edit(Document::delete_word_left),
            "delete-word-right" => self.edit(Document::delete_word_right),
            _ => self.message = self.config.language.render(Msg::UnknownCommand(command)),
        }
        self.redraw = true;
    }

    /// Enter keeps the caret line's indentation. A newline followed by more
    /// input in the same burst is a paste delivered as key events (ConPTY);
    /// its own indentation arrives with it, so auto-indent is cancelled then.
    ///
    /// On top of that (see [`smart_enter`]): Markdown and plain-text lists
    /// continue with the next bullet or number and end on an empty item;
    /// in code, a line ending with an opening bracket (or `:` in Python and
    /// YAML) indents one more level, and Enter between a bracket pair puts
    /// the closer on its own line.
    pub(super) fn newline(&mut self) {
        let document = self.document();
        let selection = document.selection().range();
        let line = document.cursor_line();
        let start = document
            .line_bounds(line)
            .map_or(document.cursor(), |bounds| bounds.start);
        let caret = document.cursor();
        let buffer = document.buffer();
        let before: String = buffer
            .slice(start.max(caret.saturating_sub(1024))..caret)
            .map(|slice| slice.chars().collect())
            .unwrap_or_default();
        let after: String = document
            .line_bounds(line)
            .ok()
            .and_then(|bounds| buffer.slice(caret..bounds.end.min(caret + 256)).ok())
            .map(|slice| slice.chars().collect())
            .unwrap_or_default();
        let smart = if selection.is_empty() {
            smart_enter(
                crate::app::document_language(document),
                &before,
                &after,
                &document.indent_unit(self.config.tab_width),
            )
        } else {
            SmartEnter::Indent(document.caret_indentation(), None)
        };
        let newline = self.document().line_ending().newline();
        let revision = self.document().revision();
        self.edit(|d| d.type_text(newline));
        let pending = match smart {
            SmartEnter::Indent(indent, None) if indent.is_empty() => return,
            SmartEnter::Indent(indent, closer) => {
                SmartEnter::Indent(indent, closer.map(|indent| format!("{newline}{indent}")))
            }
            SmartEnter::EndList(_) => SmartEnter::EndList(start),
        };
        if self.document().revision() == revision {
            return;
        }
        self.pending_indent = Some((self.document().id, self.document().revision(), pending));
        if !self.input_batch {
            self.end_input(true);
        }
    }

    /// Called by the event loop before handling a burst of input events.
    pub fn begin_input(&mut self) {
        self.input_batch = true;
    }

    /// Called after a burst. `drained` is true when no further input was queued.
    pub fn end_input(&mut self, drained: bool) {
        self.input_batch = false;
        if !drained {
            return;
        }
        if let Some((id, revision, pending)) = self.pending_indent.take()
            && self.document().id == id
            && self.document().revision() == revision
        {
            self.edit(|d| match pending {
                SmartEnter::Indent(indent, closer) => {
                    d.type_text(&indent)?;
                    if let Some(closer) = closer {
                        let caret = d.cursor();
                        d.replace_range(caret..caret, &closer)?;
                        d.select(caret, caret)?;
                    }
                    Ok(())
                }
                // The empty item's marker and the newline go: the list ends.
                SmartEnter::EndList(start) => {
                    d.break_typing();
                    d.replace_range(start..d.cursor(), "")
                }
            });
            self.redraw = true;
        }
    }

    /// Scalars a selection-or-caret-line command touches.
    fn caret_line_or_selection_scope(&self) -> usize {
        let document = self.document();
        let selection = document.selection().range();
        if selection.is_empty() {
            document
                .line_bounds(document.cursor_line())
                .map_or(0, |line| line.len())
        } else {
            selection.len()
        }
    }

    /// Run a whole-block edit (line tools, case, comment) that returns whether
    /// it changed anything. Up to [`OFFLOAD_SCALARS`] it runs here; larger
    /// scopes run on the compute worker so the UI keeps drawing, with edits
    /// paused and the result committed as one Undo step when it is ready.
    fn edit_scoped(
        &mut self,
        label: &'static str,
        scope: usize,
        op: impl FnOnce(&mut Document) -> Result<bool, guinea_core::EditError> + Send + 'static,
    ) {
        if scope < OFFLOAD_SCALARS {
            let mut changed = None;
            self.edit(|d| op(d).map(|c| changed = Some(c)));
            if changed == Some(false) {
                self.message = "Nothing to change".into();
            }
            return;
        }
        // The guards `edit` applies before touching the document.
        if self.tabs[self.active].ai_action.is_some() {
            self.message = "AI is working in this tab; read-only until it finishes".into();
            return;
        }
        if self.reading() {
            self.message = "Review is read-only; F8 or Esc returns to source".into();
            return;
        }
        self.start_compute(label, move |d| {
            op(d).map(|changed| if changed { "Done" } else { "Nothing to change" }.into())
        });
    }

    /// Open `keybindings.toml` or `theme.toml`, writing a commented
    /// template first when it does not exist yet.
    fn edit_settings_file(&mut self, theme: bool) {
        let folder = self.preferences.path.as_deref();
        let path = if theme {
            crate::keymap::theme_path(folder)
        } else {
            crate::keymap::keybindings_path(folder)
        };
        let Some(path) = path else {
            self.message = self
                .config
                .language
                .tr("No settings folder; set APPDATA, XDG_CONFIG_HOME or HOME")
                .into_owned();
            self.redraw = true;
            return;
        };
        if !path.exists() {
            let template = if theme {
                crate::keymap::theme_template(self.config.theme)
            } else {
                crate::keymap::keybindings_template()
            };
            let written = path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&path, template));
            if let Err(error) = written {
                self.fail(format!("{}: {error}", path.display()));
                self.redraw = true;
                return;
            }
        }
        self.start_open(path, None, self.config.large_file_warning_bytes);
        self.redraw = true;
    }

    /// F2 `edit-ai-contexts`: open `ai-contexts.toml`, writing a commented
    /// template first when it does not exist yet.
    pub(super) fn edit_ai_contexts(&mut self) {
        let Some(path) = crate::ai_context::path(self.preferences.path.as_deref()) else {
            self.message = self
                .config
                .language
                .tr("No settings folder; set APPDATA, XDG_CONFIG_HOME or HOME")
                .into_owned();
            self.redraw = true;
            return;
        };
        if !path.exists() {
            let written = path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| {
                    std::fs::write(&path, crate::ai_context::template(self.config.language))
                });
            if let Err(error) = written {
                self.fail(format!("{}: {error}", path.display()));
                self.redraw = true;
                return;
            }
        }
        self.start_open(path, None, self.config.large_file_warning_bytes);
        self.redraw = true;
    }

    /// After a save: a saved keybindings, theme or AI contexts file
    /// applies at once.
    pub(super) fn settings_file_saved(&mut self, path: &std::path::Path) {
        let folder = self.preferences.path.as_deref();
        // The saved path is the one the open resolved (on Windows a
        // `\\?\C:\…` path), not always the settings path as written, so
        // compare resolved paths once the file names match.
        let same = |settings: Option<std::path::PathBuf>| {
            settings.is_some_and(|settings| {
                settings == path
                    || (settings.file_name() == path.file_name()
                        && settings.canonicalize().ok().is_some_and(|settings| {
                            path.canonicalize().is_ok_and(|path| path == settings)
                        }))
            })
        };
        let keys = same(crate::keymap::keybindings_path(folder));
        let theme = same(crate::keymap::theme_path(folder));
        if same(crate::ai_context::path(folder)) {
            self.ai_contexts_saved(path);
            return;
        }
        if !keys && !theme {
            return;
        }
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        let result = if keys {
            crate::keymap::apply_keybindings(&text)
        } else {
            crate::keymap::apply_theme(&text)
        };
        let locale = self.config.language;
        self.message = match result {
            Ok(report) => {
                if theme {
                    self.config.theme = crate::theme::ThemeName::Custom;
                    self.save_view();
                }
                locale.render(Msg::SettingsFileApplied {
                    theme,
                    applied: report.applied,
                    skipped: &report.skipped.join("; "),
                })
            }
            Err(error) => locale.render(Msg::SettingsFileInvalid(&error)),
        };
        self.redraw = true;
    }

    fn ai_contexts_saved(&mut self, path: &std::path::Path) {
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        let vi = self.config.language == Locale::Vi;
        self.message = match crate::ai_context::parse(&text) {
            Ok((own, skipped)) => {
                let count = own.len();
                self.ai_contexts = own;
                match (skipped.is_empty(), vi) {
                    (true, true) => {
                        format!("Đã áp dụng ai-contexts.toml: {count} ngữ cảnh của bạn")
                    }
                    (true, false) => {
                        format!("ai-contexts.toml applied: {count} context(s) of yours")
                    }
                    (false, true) => format!(
                        "Đã áp dụng ai-contexts.toml: {count} ngữ cảnh; bỏ qua: {}",
                        skipped.join("; ")
                    ),
                    (false, false) => format!(
                        "ai-contexts.toml applied: {count} context(s); skipped: {}",
                        skipped.join("; ")
                    ),
                }
            }
            Err(error) => {
                if vi {
                    format!("ai-contexts.toml chưa áp dụng: {error}")
                } else {
                    format!("ai-contexts.toml not applied: {error}")
                }
            }
        };
        self.redraw = true;
    }

    /// Split the editor into the active tab and the tab used before it (or
    /// the next one); close the split when it is open.
    fn toggle_split(&mut self) {
        self.redraw = true;
        if self.split.take().is_some() {
            self.message = self.config.language.tr("Split closed").into_owned();
            return;
        }
        let editable = |tab: &Tab| tab.review_source.is_none();
        let candidates: Vec<usize> = (0..self.tabs.len())
            .filter(|&i| i != self.active && editable(&self.tabs[i]))
            .collect();
        let Some(&first) = candidates.first() else {
            self.message = self
                .config
                .language
                .tr("Open a second tab to split the editor")
                .into_owned();
            return;
        };
        let other = self
            .previous_tab()
            .filter(|i| candidates.contains(i))
            .or_else(|| candidates.iter().copied().find(|&i| i > self.active))
            .unwrap_or(first);
        self.split = Some(crate::app::SplitPanes {
            other: self.tabs[other].id,
            other_left: false,
            last_active: self.tabs[self.active].id,
        });
        self.message = self
            .config
            .language
            .tr("Split · Alt+W other side · split-editor again closes")
            .into_owned();
    }

    /// Focus the other pane of the split editor.
    pub(super) fn focus_other_pane(&mut self) {
        self.normalize_split();
        let Some(split) = self.split else {
            self.message = self
                .config
                .language
                .tr("The editor is not split; F2 split-editor splits it")
                .into_owned();
            self.redraw = true;
            return;
        };
        if let Some(index) = self.tabs.iter().position(|t| t.id == split.other) {
            let current = self.tabs[self.active].id;
            self.active = index;
            self.split = Some(crate::app::SplitPanes {
                other: current,
                other_left: !split.other_left,
                last_active: self.tabs[index].id,
            });
            self.tabs[index].follow_cursor = true;
        }
        self.redraw = true;
    }

    /// Keep the split consistent with the tabs: switching the focused pane
    /// to the tab shown in the other pane moves the focus there, and a
    /// closed tab is replaced by the one used before (or ends the split).
    pub(crate) fn normalize_split(&mut self) {
        let Some(mut split) = self.split else {
            return;
        };
        let active = self.tabs[self.active].id;
        let usable = |id: u64| {
            id != active
                && self
                    .tabs
                    .iter()
                    .any(|t| t.id == id && t.review_source.is_none())
        };
        if split.other == active {
            split.other = split.last_active;
            split.other_left = !split.other_left;
        }
        if !usable(split.other) {
            if usable(split.last_active) {
                split.other = split.last_active;
            } else {
                self.split = None;
                return;
            }
        }
        split.last_active = active;
        self.split = Some(split);
    }

    /// The document's symbols, or a message when its language has none.
    fn document_symbols(&mut self) -> Option<(Vec<crate::symbols::Symbol>, bool)> {
        let language = document_language(self.document());
        if !crate::symbols::supports(language) {
            self.message = self
                .config
                .language
                .render(Msg::NoSymbols(language.label()));
            self.redraw = true;
            return None;
        }
        let text = self.document().text();
        let symbols = crate::symbols::scan(language, text.lines());
        let truncated = self.document().buffer().len_lines() > crate::symbols::MAX_LINES;
        if symbols.is_empty() {
            self.message = self
                .config
                .language
                .render(Msg::NoSymbols(language.label()));
            self.redraw = true;
            return None;
        }
        Some((symbols, truncated))
    }

    fn open_symbols(&mut self) {
        if let Some((symbols, truncated)) = self.document_symbols() {
            let line = self.document().cursor_line();
            self.modal = Some(Modal::Symbols(Box::new(crate::symbols::Picker::new(
                symbols, line, truncated,
            ))));
            self.redraw = true;
        }
    }

    /// Select a symbol's name and bring it into view.
    pub(super) fn jump_to_symbol(&mut self, symbol: &crate::symbols::Symbol) {
        let document = self.document();
        let Ok(start) = document.buffer().line_to_char(symbol.line) else {
            return;
        };
        let at = (start + symbol.column).min(document.buffer().len_chars());
        let end = (at + symbol.name.chars().count()).min(document.buffer().len_chars());
        if self.document_mut().select(at, end).is_ok() {
            self.tabs[self.active].follow_cursor = true;
        }
        self.message = format!("{} {}", symbol.kind, symbol.name);
        self.redraw = true;
    }

    /// The next (or previous) symbol after the caret line.
    fn step_symbol(&mut self, forward: bool) {
        let Some((symbols, _)) = self.document_symbols() else {
            return;
        };
        let line = self.document().cursor_line();
        let target = if forward {
            symbols.iter().find(|s| s.line > line)
        } else {
            symbols.iter().rev().find(|s| s.line < line)
        };
        match target {
            Some(symbol) => {
                let symbol = symbol.clone();
                self.jump_to_symbol(&symbol);
            }
            None => {
                self.message = self
                    .config
                    .language
                    .tr(if forward {
                        "No section below"
                    } else {
                        "No section above"
                    })
                    .into_owned();
                self.redraw = true;
            }
        }
    }

    /// Format or minify the selection, or the whole document without one.
    /// Large texts are formatted on the compute worker.
    fn format_document(&mut self, mode: crate::format::Mode) {
        let locale = self.config.language;
        let language = document_language(self.document());
        if !crate::format::supports(language, mode) {
            self.message =
                locale.render(Msg::FormatUnsupported(mode == crate::format::Mode::Minify));
            self.redraw = true;
            return;
        }
        let document = self.document();
        let tab = self.config.tab_width.max(1);
        let unit = match document.indent_unit(tab) {
            // A file with no indentation yet: spaces, as most JSON uses.
            unit if unit == "\t" && !document.indents_with_tabs() => " ".repeat(tab),
            unit => unit,
        };
        let selection = document.selection().range();
        let scope = if selection.is_empty() {
            document.buffer().len_chars()
        } else {
            selection.len()
        };
        let op = move |d: &mut Document| format_in(d, language, &unit, mode, locale);
        if scope < OFFLOAD_SCALARS {
            let mut message = None;
            self.edit(|d| op(d).map(|m| message = Some(m)));
            if let Some(message) = message {
                self.message = message;
            }
            self.tabs[self.active].follow_cursor = true;
            self.redraw = true;
            return;
        }
        if self.tabs[self.active].ai_action.is_some() {
            self.message = "AI is working in this tab; read-only until it finishes".into();
            return;
        }
        if self.reading() {
            self.message = "Review is read-only; F8 or Esc returns to source".into();
            return;
        }
        self.start_compute("Formatting", op);
    }

    /// Toggle the bookmark on `line` (keyboard Ctrl+F2 or a gutter click).
    pub(super) fn toggle_bookmark(&mut self, line: usize) {
        if self.tabs[self.active].review_source.is_some() {
            self.message = "Review tab is read-only; return to source to edit or save".into();
            return;
        }
        self.message = if self.document_mut().toggle_bookmark(line) {
            "Bookmark set"
        } else {
            "Bookmark removed"
        }
        .into();
        self.redraw = true;
    }

    /// Commands that act at every caret while there are several: copy, cut,
    /// paste, and the word moves. False for the others.
    fn caret_command(&mut self, command: &str) -> bool {
        match command {
            "copy" => {
                let text = self.document().carets_text();
                self.copy_text(text);
            }
            "cut" => {
                let text = self.document().carets_text();
                self.copy_text(text);
                self.edit(|d| d.edit_carets(MultiEdit::Insert("")).map(|_| ()));
            }
            "word-left" | "word-right" | "select-word-left" | "select-word-right" => {
                let movement = if command.ends_with("left") {
                    Movement::WordLeft
                } else {
                    Movement::WordRight
                };
                self.document_mut()
                    .move_carets(movement, command.starts_with("select"));
                self.tabs[self.active].follow_cursor = true;
            }
            "indent" if !self.document().selection_spans_lines() => {
                let unit = self.document().indent_unit(self.config.tab_width);
                self.insert_text(&unit);
            }
            _ => return false,
        }
        true
    }

    /// Whether the active tab accepts edits now (says why not otherwise).
    pub(super) fn edit_ok(&mut self) -> bool {
        if self.tabs[self.active].ai_action.is_some() {
            self.message = "AI is working in this tab; read-only until it finishes".into();
            false
        } else if self.reading() {
            self.message = "Review is read-only; F8 or Esc returns to source".into();
            false
        } else {
            true
        }
    }

    /// The status line after the caret count changed.
    pub(super) fn note_carets(&mut self) {
        let count = self.document().carets().len();
        if count > 1 {
            self.message = self.config.language.render(Msg::Carets(count));
        }
        self.tabs[self.active].follow_cursor = true;
    }

    /// Types or pastes `text` at the caret, or at every caret: a paste of as
    /// many lines as there are carets puts one line at each.
    pub(super) fn insert_text(&mut self, text: &str) {
        if !self.document().has_carets() {
            self.edit(|d| d.insert(text));
            return;
        }
        let count = self.document().carets().len();
        let lines: Vec<String> = text
            .strip_suffix("\r\n")
            .or_else(|| text.strip_suffix('\n'))
            .unwrap_or(text)
            .split('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line).to_string())
            .collect();
        if lines.len() == count && count > 1 {
            self.edit(|d| d.edit_carets(MultiEdit::InsertEach(&lines)).map(|_| ()));
        } else {
            self.edit(|d| d.edit_carets(MultiEdit::Insert(text)).map(|_| ()));
        }
    }

    /// Copy the selection, or the whole caret line when nothing is selected.
    pub(super) fn copy_selection(&mut self) {
        let text = if self.document().selection().is_empty() {
            self.document().current_line_text()
        } else {
            self.document().selected_text()
        };
        self.copy_text(text);
    }

    pub(super) fn copy_text(&mut self, text: String) {
        use crate::clipboard::Copied;
        self.message = match self.clipboard.copy(text) {
            Copied::System => "Copied to clipboard",
            Copied::Osc52 => "Copied through the terminal (OSC 52)",
            Copied::Internal => "Copied to internal clipboard",
            Copied::TooLargeForOsc52 => {
                "Selection too large for OSC 52; copied to internal clipboard"
            }
        }
        .into();
    }

    pub(super) fn paste(&mut self) {
        match self.clipboard.paste() {
            crate::clipboard::Paste::Ready(text) => self.insert_text(&text),
            crate::clipboard::Paste::Pending => {
                self.paste_target = Some(self.document().id);
                self.message = "Pasting from system clipboard…".into();
            }
        }
    }

    pub(super) fn poll_clipboard(&mut self) {
        for event in self.clipboard.poll() {
            self.redraw = true;
            let (text, fallback) = match event {
                crate::clipboard::Event::CopyFailed(error) => {
                    self.message = self.config.language.render(Msg::CopyFailed(&error));
                    continue;
                }
                crate::clipboard::Event::CopyFellBack(error) => {
                    self.message = self.config.language.render(Msg::CopyFellBack(&error));
                    continue;
                }
                crate::clipboard::Event::Pasted(text) => (text, None),
                crate::clipboard::Event::PasteFallback(text, error) => (text, Some(error)),
            };
            let target = self.paste_target.take();
            if target != Some(self.document().id) || self.modal.is_some() {
                self.message = "Paste cancelled: the active tab changed".into();
            } else if text.is_empty() {
                self.message = "Clipboard is empty".into();
            } else {
                self.insert_text(&text);
                self.tabs[self.active].follow_cursor = true;
                if let Some(error) = fallback {
                    self.message = self.config.language.render(Msg::PasteFallback(&error));
                }
            }
        }
    }
}

/// What Enter adds after the newline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SmartEnter {
    /// Text before the caret on the new line, and the indentation of a line
    /// to insert after it (the closer of a bracket pair).
    Indent(String, Option<String>),
    /// Enter on an empty list item: remove its marker (from this char
    /// index, once known) instead of adding a line.
    EndList(usize),
}

/// Decides what Enter adds, from the text of the caret line before and
/// after the caret.
pub(super) fn smart_enter(
    language: guinea_syntax::Language,
    before: &str,
    after: &str,
    unit: &str,
) -> SmartEnter {
    use guinea_syntax::Language;
    let indent: String = before
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    if matches!(language, Language::Markdown | Language::Plain) {
        if let Some((marker, body)) = list_item(&before[indent.len()..]) {
            if body.trim().is_empty() && after.trim().is_empty() {
                return SmartEnter::EndList(0);
            }
            return SmartEnter::Indent(format!("{indent}{marker}"), None);
        }
        return SmartEnter::Indent(indent, None);
    }
    let last = before.trim_end().chars().last();
    let opens = matches!(last, Some('{' | '(' | '['))
        || (last == Some(':') && matches!(language, Language::Python | Language::Yaml));
    if !opens {
        return SmartEnter::Indent(indent, None);
    }
    let closer = match (last, after.trim_start().chars().next()) {
        (Some('{'), Some('}')) | (Some('('), Some(')')) | (Some('['), Some(']')) => {
            Some(indent.clone())
        }
        _ => None,
    };
    SmartEnter::Indent(format!("{indent}{unit}"), closer)
}

/// A list item at the start of `text` (after its indentation): the marker
/// for the next item and the item's text. Bullets `-`, `*`, `+`, numbers
/// `1.` / `1)` (the next one is counted up), with an optional `[ ]` / `[x]`
/// task box (the next one starts unchecked).
fn list_item(text: &str) -> Option<(String, &str)> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let (next, rest) = if digits > 0 {
        if digits > 9 {
            return None;
        }
        let delimiter = text[digits..].chars().next()?;
        if !matches!(delimiter, '.' | ')') {
            return None;
        }
        let number: u64 = text[..digits].parse().ok()?;
        (format!("{}{delimiter}", number + 1), &text[digits + 1..])
    } else {
        let bullet = text.chars().next()?;
        if !matches!(bullet, '-' | '*' | '+') {
            return None;
        }
        (bullet.to_string(), &text[1..])
    };
    let rest = rest.strip_prefix(' ')?;
    for task in ["[ ] ", "[x] ", "[X] "] {
        if let Some(body) = rest.strip_prefix(task) {
            return Some((format!("{next} [ ] "), body));
        }
    }
    Some((format!("{next} "), rest))
}

/// Format the selection (or the whole text) of `d`; the message to show.
fn format_in(
    d: &mut Document,
    language: guinea_syntax::Language,
    unit: &str,
    mode: crate::format::Mode,
    locale: crate::i18n::Locale,
) -> Result<String, guinea_core::EditError> {
    use crate::format::{self, Problem};
    let selection = d.selection().range();
    let whole = selection.is_empty();
    let range = if whole {
        0..d.buffer().len_chars()
    } else {
        selection
    };
    let text = d.buffer().slice(range.clone())?;
    let first_line = d.buffer().char_to_line(range.start)?;
    let formatted = match format::format(language, &text, unit, mode) {
        Ok(Some(formatted)) => formatted,
        Ok(None) => return Ok(locale.render(Msg::FormatUnchanged)),
        Err(Problem::Invalid { line, column, what }) => {
            return Ok(locale.render(Msg::FormatInvalid {
                line: line + first_line,
                column,
                what,
            }));
        }
        Err(Problem::LineComments) => return Ok(locale.render(Msg::MinifyComments)),
        Err(Problem::Unsupported) => {
            return Ok(locale.render(Msg::FormatUnsupported(mode == format::Mode::Minify)));
        }
        Err(Problem::Unsafe) => return Ok(locale.render(Msg::FormatUnsafe)),
    };
    let newline = d.line_ending().newline();
    let mut out = String::with_capacity(formatted.len() + 64);
    if whole {
        out.push_str(&formatted);
        if text.ends_with('\n') {
            out.push('\n');
        }
    } else {
        // A selection keeps the space around it and the indentation of
        // the line it starts on.
        let line_start = d.buffer().line_to_char(first_line).unwrap_or(range.start);
        let before = d.buffer().slice(line_start..range.start)?;
        let base: String = before
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        let lead = &text[..text.len() - text.trim_start().len()];
        let trail = &text[text.trim_end().len()..];
        out.push_str(lead);
        out.push_str(&formatted.replace('\n', &format!("\n{base}")));
        out.push_str(trail);
    }
    if newline != "\n" {
        out = out.replace('\n', newline);
    }
    let caret = d.cursor().clamp(range.start, range.end) - range.start;
    let caret = range.start + format::map_caret(&text, caret, &out);
    let lines = out.lines().count().max(1);
    let length = out.chars().count();
    d.replace_range(range.clone(), &out)?;
    if whole {
        d.select(caret, caret)?;
    } else {
        d.select(range.start, range.start + length)?;
    }
    Ok(locale.render(Msg::Formatted(lines)))
}

#[cfg(test)]
mod smart_enter_tests {
    use super::*;
    use guinea_syntax::Language;

    fn enter(language: Language, before: &str, after: &str) -> SmartEnter {
        smart_enter(language, before, after, "    ")
    }

    #[test]
    fn lists_continue_and_end_on_an_empty_item() {
        let md = Language::Markdown;
        let next = |s: &str| SmartEnter::Indent(s.into(), None);
        assert_eq!(enter(md, "- milk", ""), next("- "));
        assert_eq!(enter(md, "  * eggs", ""), next("  * "));
        assert_eq!(enter(md, "9. nine", ""), next("10. "));
        assert_eq!(enter(md, "3) three", ""), next("4) "));
        assert_eq!(enter(md, "- [x] done", ""), next("- [ ] "));
        assert_eq!(enter(Language::Plain, "+ item", ""), next("+ "));
        assert_eq!(enter(md, "- ", ""), SmartEnter::EndList(0));
        assert_eq!(enter(md, "  1. ", ""), SmartEnter::EndList(0));
        assert_eq!(enter(md, "- [ ] ", ""), SmartEnter::EndList(0));
        // Text after the caret moves to a new item instead.
        assert_eq!(enter(md, "- ", "rest"), next("- "));
        // Not lists: rules, emphasis, plain numbers, a dash without space.
        for line in ["---", "**bold**", "2026 was", "-dash", "  plain"] {
            assert_eq!(
                enter(md, line, ""),
                next(&line[..line.len() - line.trim_start().len()]),
                "{line}"
            );
        }
    }

    #[test]
    fn code_indents_after_openers_and_splits_bracket_pairs() {
        let rust = Language::Rust;
        assert_eq!(
            enter(rust, "fn main() {", ""),
            SmartEnter::Indent("    ".into(), None)
        );
        assert_eq!(
            enter(rust, "    let v = vec![", "];"),
            SmartEnter::Indent("        ".into(), Some("    ".into()))
        );
        assert_eq!(
            enter(rust, "    call(", ")"),
            SmartEnter::Indent("        ".into(), Some("    ".into()))
        );
        assert_eq!(
            enter(rust, "    x = 1;", ""),
            SmartEnter::Indent("    ".into(), None)
        );
        // ':' opens a block only in Python and YAML; lists are prose only.
        assert_eq!(
            enter(Language::Python, "def f():", ""),
            SmartEnter::Indent("    ".into(), None)
        );
        assert_eq!(
            enter(rust, "match x:", ""),
            SmartEnter::Indent(String::new(), None)
        );
        assert_eq!(
            enter(rust, "- item", ""),
            SmartEnter::Indent(String::new(), None)
        );
    }
}
