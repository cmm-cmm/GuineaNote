//! Keyboard input inside dialogs and prompt submission.
use super::*;

impl App {
    pub(super) fn modal_key(&mut self, key: KeyEvent) {
        let modal = self.modal.take().expect("modal exists");
        match modal {
            Modal::Search(search) => self.search_key(search, key),
            Modal::TabMenu(menu) => self.tab_menu_key(menu, key),
            Modal::FindFiles(form) => self.find_files_key(form, key),
            Modal::PromptVars(vars) => self.prompt_vars_key(vars, key),
            Modal::AiQuick(quick) => self.quick_action_key(quick, key),
            Modal::PromptInsert(insert) => self.prompt_insert_key(insert, key),
            Modal::SendRows(send) => self.send_rows_key(send, key),
            Modal::PromptTemplates(list) => self.prompt_templates_key(list, key),
            Modal::Update(dialog) => self.update_key(dialog, key),
            Modal::McpSetup(mut setup) => {
                let count = crate::mcp_setup::CLIENTS.len();
                match key.code {
                    KeyCode::Esc | KeyCode::F(9) => {
                        if let Some(form) = setup.settings {
                            self.modal = Some(Modal::Settings(form));
                        }
                        self.redraw = true;
                        return;
                    }
                    KeyCode::Right | KeyCode::Tab | KeyCode::Down => {
                        setup.client = (setup.client + 1) % count
                    }
                    KeyCode::Left | KeyCode::BackTab | KeyCode::Up => {
                        setup.client = (setup.client + count - 1) % count
                    }
                    KeyCode::Char(digit @ '1'..='5') => {
                        setup.client = digit as usize - '1' as usize
                    }
                    KeyCode::Enter | KeyCode::Char('c' | 'C') => self.copy_mcp_snippet(&setup),
                    _ => {}
                }
                self.modal = Some(Modal::McpSetup(setup));
                self.redraw = true;
            }
            Modal::Symbols(mut picker) => {
                let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
                match key.code {
                    KeyCode::Esc => return,
                    KeyCode::Char('r') if ctrl => return,
                    KeyCode::Enter => {
                        if let Some(symbol) = picker.current().cloned() {
                            self.jump_to_symbol(&symbol);
                        }
                        return;
                    }
                    KeyCode::Up => picker.move_by(-1),
                    KeyCode::Down => picker.move_by(1),
                    KeyCode::PageUp => picker.move_by(-(picker.height as isize)),
                    KeyCode::PageDown => picker.move_by(picker.height as isize),
                    KeyCode::Home => picker.selected = 0,
                    KeyCode::End => picker.selected = picker.filtered.len().saturating_sub(1),
                    KeyCode::Backspace => picker.backspace(),
                    KeyCode::Char('u') if ctrl => {
                        picker.query.clear();
                        picker.filter();
                    }
                    KeyCode::Char(ch)
                        if !key
                            .modifiers
                            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                    {
                        picker.paste(&ch.to_string())
                    }
                    _ => {}
                }
                self.modal = Some(Modal::Symbols(picker));
            }
            Modal::Tabs(mut manager) => {
                let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
                match key.code {
                    KeyCode::Esc => return,
                    KeyCode::Char('p') if ctrl => return,
                    KeyCode::F(12) => return,
                    KeyCode::Char('n' | 't') if ctrl => {
                        self.command("new");
                        return;
                    }
                    KeyCode::Char('s') if ctrl => {
                        if let Some(index) = manager.current() {
                            self.active = index;
                            self.command("save");
                            return;
                        }
                    }
                    KeyCode::Char('w') if ctrl => {
                        if let Some(index) = manager.current() {
                            self.request_close_tab(index);
                            return;
                        }
                    }
                    // The menu of the chosen tab: close the others, left …
                    _ if crate::commands::lookup(key, true, false) == Some("close-tabs") => {
                        if let Some(index) = manager.current() {
                            self.open_tab_menu(index, None);
                            return;
                        }
                    }
                    KeyCode::Char('d') if ctrl => {
                        if let Some(index) = manager.current() {
                            self.compare_with(Some(index));
                            return;
                        }
                    }
                    KeyCode::Enter => {
                        if let Some(index) = manager.current() {
                            self.active = index;
                            return;
                        }
                    }
                    KeyCode::Up => manager.move_by(-1),
                    KeyCode::Down => manager.move_by(1),
                    KeyCode::Tab | KeyCode::BackTab => manager.move_by(
                        if key.code == KeyCode::BackTab
                            || key.modifiers.contains(KeyModifiers::SHIFT)
                        {
                            -1
                        } else {
                            1
                        },
                    ),
                    _ if crate::keyboard::tab_command(key) == Some("next") => manager.move_by(1),
                    _ if crate::keyboard::tab_command(key) == Some("prev") => manager.move_by(-1),
                    KeyCode::PageUp => manager.move_by(-(manager.height as isize)),
                    KeyCode::PageDown => manager.move_by(manager.height as isize),
                    KeyCode::Home => manager.selected = 0,
                    KeyCode::End => manager.selected = manager.filtered.len().saturating_sub(1),
                    KeyCode::Backspace => manager.backspace(),
                    KeyCode::Char('u') if ctrl => {
                        manager.query.clear();
                        manager.filter();
                    }
                    KeyCode::Char(ch)
                        if !key
                            .modifiers
                            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                    {
                        manager.paste(&ch.to_string())
                    }
                    _ => {}
                }
                self.modal = Some(Modal::Tabs(manager));
            }
            Modal::Settings(mut form) => {
                let mut open = true;
                let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
                let alt = key.modifiers.contains(KeyModifiers::ALT);
                if let Some(mut text) = form.editing.take() {
                    // Typing a server address (A on the Server row).
                    match key.code {
                        KeyCode::Esc => {}
                        KeyCode::Enter => match guinea_llm::Endpoint::parse(&text) {
                            Ok(endpoint) => {
                                form.ai.endpoint = endpoint.to_string();
                                form.ai_note = None;
                                form.probing = true;
                                self.start_ai_probe(&form.ai.endpoint);
                            }
                            Err(error) => {
                                form.ai_note = Some((
                                    error.describe(self.config.language == Locale::Vi),
                                    false,
                                ));
                                form.editing = Some(text);
                            }
                        },
                        KeyCode::Backspace => {
                            text.pop();
                            form.editing = Some(text);
                        }
                        KeyCode::Char('u') if ctrl => form.editing = Some(String::new()),
                        KeyCode::Char(ch) if !ctrl && !alt => {
                            if text.len() < 256 {
                                text.push(ch);
                            }
                            form.editing = Some(text);
                        }
                        _ => form.editing = Some(text),
                    }
                    self.modal = Some(Modal::Settings(form));
                    self.redraw = true;
                    return;
                }
                let ai_row = SettingsForm::section_of(form.focus) == 3;
                match key.code {
                    KeyCode::Esc | KeyCode::F(9) => {
                        open = false;
                        self.message = "Cancelled".into();
                    }
                    // Up/Down choose a row, Tab or PageUp/PageDown a
                    // section, Left/Right or Space change it; Enter applies
                    // them all at once.
                    KeyCode::Down => form.focus = (form.focus + 1) % SettingsForm::ROWS,
                    KeyCode::Up => {
                        form.focus = (form.focus + SettingsForm::ROWS - 1) % SettingsForm::ROWS
                    }
                    KeyCode::Tab | KeyCode::PageDown => form.next_section(true),
                    KeyCode::BackTab | KeyCode::PageUp => form.next_section(false),
                    KeyCode::Home => form.focus = 0,
                    KeyCode::End => form.focus = SettingsForm::ROWS - 1,
                    KeyCode::Left => form.change(false),
                    KeyCode::Right | KeyCode::Char(' ') if form.focus == SettingsForm::MCP => {
                        self.open_mcp_setup(Some(form));
                        return;
                    }
                    KeyCode::Right | KeyCode::Char(' ') if form.focus == SettingsForm::ABOUT => {
                        self.open_update(Some(form));
                        return;
                    }
                    KeyCode::Char('u' | 'U') if !ctrl && !alt => {
                        self.open_update(Some(form));
                        return;
                    }
                    KeyCode::Right | KeyCode::Char(' ') => form.change(true),
                    KeyCode::Char('v' | 'V') if !ai_row => {
                        (form.language, form.focus) = (Locale::Vi, SettingsForm::LANGUAGE)
                    }
                    KeyCode::Char('e' | 'E') if !ai_row => {
                        (form.language, form.focus) = (Locale::En, SettingsForm::LANGUAGE)
                    }
                    KeyCode::Char('d' | 'D') => form.reset(),
                    KeyCode::Char('m' | 'M') => {
                        self.open_mcp_setup(Some(form));
                        return;
                    }
                    KeyCode::Char('r' | 'R') if ai_row => {
                        form.probing = true;
                        form.ai_note = None;
                        self.start_ai_probe(&form.ai.endpoint);
                    }
                    KeyCode::Char('t' | 'T') if ai_row => {
                        form.ai_note = Some((
                            self.config
                                .language
                                .tr("Asking the model for a short answer…")
                                .into_owned(),
                            true,
                        ));
                        let ai = form.ai.clone();
                        self.start_ai_test(&ai);
                    }
                    KeyCode::Char('a' | 'A') if ai_row => {
                        form.focus = SettingsForm::AI_SERVER;
                        form.editing = Some(form.ai.endpoint.clone());
                    }
                    KeyCode::Char('e' | 'E') if ai_row => {
                        // Keep what was chosen here, then open the file.
                        self.apply_settings(form.clone());
                        self.command("edit-ai-contexts");
                        return;
                    }
                    KeyCode::Char(digit @ '1'..='6') => {
                        form.go_section((digit as u8 - b'1') as usize);
                    }
                    KeyCode::Enter => {
                        open = false;
                        self.apply_settings(form.clone());
                    }
                    _ => {}
                }
                if open {
                    self.modal = Some(Modal::Settings(form));
                }
            }
            Modal::Encoding(mut form) => {
                let count = crate::app::ENCODING_CHOICES.len();
                let mut open = true;
                match key.code {
                    KeyCode::Esc => {
                        open = false;
                        self.message = "Cancelled".into();
                    }
                    KeyCode::Down => form.selected = (form.selected + 1) % count,
                    KeyCode::Up => form.selected = (form.selected + count - 1) % count,
                    KeyCode::Home => form.selected = 0,
                    KeyCode::End => form.selected = count - 1,
                    KeyCode::Tab | KeyCode::BackTab | KeyCode::Left | KeyCode::Right => {
                        form.reopen = !form.reopen
                    }
                    KeyCode::Char('r' | 'R') => form.reopen = true,
                    KeyCode::Char('s' | 'S') => form.reopen = false,
                    KeyCode::Enter => {
                        open = false;
                        self.apply_encoding(form);
                    }
                    _ => {}
                }
                if open {
                    self.modal = Some(Modal::Encoding(form));
                }
            }
            Modal::ReviewOptions { mut selected } => {
                let can_close = self.tabs[self.active].review.mode != ViewMode::Source;
                let count = if can_close { 3 } else { 2 };
                match key.code {
                    KeyCode::Esc | KeyCode::F(8) => self.message = "Cancelled".into(),
                    KeyCode::Down | KeyCode::Right | KeyCode::Tab => {
                        selected = (selected + 1) % count;
                        self.modal = Some(Modal::ReviewOptions { selected });
                    }
                    KeyCode::Up | KeyCode::Left | KeyCode::BackTab => {
                        selected = (selected + count - 1) % count;
                        self.modal = Some(Modal::ReviewOptions { selected });
                    }
                    KeyCode::Char('1') => self.command("split"),
                    KeyCode::Char('2') => self.command("review-tab"),
                    KeyCode::Char('3' | '0') if can_close => self.command("source"),
                    KeyCode::Enter => self.command(match selected {
                        0 => "split",
                        1 => "review-tab",
                        _ => "source",
                    }),
                    _ => self.modal = Some(Modal::ReviewOptions { selected }),
                }
            }
            Modal::FilePicker(mut picker) => {
                let action = picker.key(key);
                self.picker_action(action, picker);
            }
            Modal::FileInfo(mut info) => {
                match key.code {
                    KeyCode::Esc | KeyCode::F(10) | KeyCode::Enter => return,
                    KeyCode::Up => info.scroll(-1),
                    KeyCode::Down => info.scroll(1),
                    KeyCode::PageUp => info.scroll(-(info.height as isize)),
                    KeyCode::PageDown => info.scroll(info.height as isize),
                    KeyCode::Home => info.top = 0,
                    KeyCode::End => info.scroll(isize::MAX),
                    _ => {}
                }
                self.modal = Some(Modal::FileInfo(info));
            }
            Modal::Help => {
                match key.code {
                    KeyCode::Esc | KeyCode::F(1) | KeyCode::Enter => return,
                    KeyCode::Up => self.help_scroll = self.help_scroll.saturating_sub(1),
                    KeyCode::Down => self.help_scroll = self.help_scroll.saturating_add(1),
                    KeyCode::PageUp => {
                        self.help_scroll = self.help_scroll.saturating_sub(self.help_height)
                    }
                    KeyCode::PageDown => {
                        self.help_scroll = self.help_scroll.saturating_add(self.help_height)
                    }
                    KeyCode::Home => self.help_scroll = 0,
                    KeyCode::End => self.help_scroll = self.help_rows,
                    _ => {}
                }
                self.help_scroll = self
                    .help_scroll
                    .min(self.help_rows.saturating_sub(self.help_height));
                self.modal = Some(Modal::Help);
            }
            Modal::Confirm {
                action,
                message,
                mut selected,
                choices,
            } => {
                let plain = !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
                let chosen = match key.code {
                    // Y (and D, "don't save") performs the action itself.
                    KeyCode::Char('y' | 'Y' | 'd' | 'D') if plain => Some(Choice::Accept),
                    KeyCode::Char('v' | 'V') if plain && choices.contains(&Choice::View) => {
                        Some(Choice::View)
                    }
                    KeyCode::Char('k' | 'K') if plain && choices.contains(&Choice::Keep) => {
                        Some(Choice::Keep)
                    }
                    KeyCode::Char('s' | 'S') if plain && choices.contains(&Choice::Save) => {
                        Some(Choice::Save)
                    }
                    KeyCode::Esc | KeyCode::Char('n' | 'N') => Some(Choice::Cancel),
                    KeyCode::Enter | KeyCode::Char(' ') => choices.get(selected).copied(),
                    KeyCode::Tab | KeyCode::Right if plain => {
                        selected = (selected + 1) % choices.len();
                        None
                    }
                    KeyCode::BackTab | KeyCode::Left if plain => {
                        selected = (selected + choices.len() - 1) % choices.len();
                        None
                    }
                    _ => None,
                };
                match chosen {
                    Some(choice) => self.confirm_choice(action, choice),
                    None => {
                        self.modal = Some(Modal::Confirm {
                            action,
                            message,
                            selected,
                            choices,
                        })
                    }
                }
            }
            Modal::Input { kind, mut value } => {
                if matches!(kind, InputKind::Command) {
                    let commands = crate::commands::suggestions(&value, self.config.language);
                    match key.code {
                        KeyCode::Up => self.palette_index = self.palette_index.saturating_sub(1),
                        KeyCode::Down => {
                            self.palette_index =
                                (self.palette_index + 1).min(commands.len().saturating_sub(1))
                        }
                        KeyCode::Tab => {
                            if let Some(command) = commands.get(self.palette_index) {
                                value = command.id.into();
                            }
                            self.palette_index = 0;
                        }
                        // Enter runs the highlighted row. A typed name ranks
                        // first, so it runs unless the arrows chose another;
                        // text that matches no row (unlisted aliases such
                        // as open-path) runs as typed.
                        KeyCode::Enter => {
                            if let Some(command) = commands.get(self.palette_index) {
                                value = command.id.into();
                            }
                        }
                        KeyCode::Char(_) | KeyCode::Backspace => self.palette_index = 0,
                        _ => {}
                    }
                }
                match key.code {
                    KeyCode::Esc => {
                        self.message = "Cancelled".into();
                        return;
                    }
                    KeyCode::Enter => {
                        self.submit(kind, value);
                        return;
                    }
                    KeyCode::Backspace => {
                        if let Some((byte, _)) = value.grapheme_indices(true).next_back() {
                            value.truncate(byte);
                        }
                    }
                    KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        value.clear()
                    }
                    // Ctrl+W: a path's last part (names may hold spaces),
                    // else the last word.
                    KeyCode::Char('w') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        let separators: &[char] = if value.contains(['\\', '/']) {
                            &['\\', '/']
                        } else {
                            &[' ']
                        };
                        let kept = value.trim_end_matches(separators).len();
                        let cut = value[..kept].rfind(separators).map_or(0, |at| at + 1);
                        value.truncate(cut);
                    }
                    KeyCode::Char(ch)
                        if !key
                            .modifiers
                            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                    {
                        if value.len() + ch.len_utf8() <= 4096 {
                            value.push(ch);
                        } else {
                            self.message = "Input is limited to 4096 UTF-8 bytes".into();
                        }
                    }
                    _ => {}
                }
                self.modal = Some(Modal::Input { kind, value });
            }
        }
    }

    pub(super) fn submit(&mut self, kind: InputKind, value: String) {
        match kind {
            // A folder path opens the file picker there to choose a file.
            InputKind::Open if !value.is_empty() && PathBuf::from(&value).is_dir() => {
                self.modal = Some(Modal::FilePicker(Box::new(FilePicker::new(
                    PathBuf::from(value),
                    self.recent.files().to_vec(),
                ))));
            }
            InputKind::Open if !value.is_empty() => self.start_open(
                PathBuf::from(value),
                None,
                self.config.large_file_warning_bytes,
            ),
            InputKind::SaveAs if !value.is_empty() => self.start_save(PathBuf::from(value)),
            InputKind::SaveAsThenClose(id) if !value.is_empty() => {
                self.start_save(PathBuf::from(value));
                if self.saving {
                    self.queue_after_save(AfterSave::Close(id, false));
                }
            }
            InputKind::Command => self.command(value.trim()),
            InputKind::ReviewFilter => {
                let review = &mut self.tabs[self.active].review;
                review.set_filter(&value);
                self.message = if review.query.filter.is_empty() {
                    "Filter cleared"
                } else {
                    "Filtering rows; Esc clears the filter"
                }
                .into();
            }
            InputKind::LargeFind => self.large_find(value),
            InputKind::GoToLine => {
                let coordinates = value
                    .split(':')
                    .map(str::trim)
                    .map(str::parse::<usize>)
                    .collect::<Result<Vec<_>, _>>();
                let Ok(coordinates) = coordinates else {
                    self.message = "Invalid line or column".into();
                    return;
                };
                if coordinates.is_empty() || coordinates.len() > 2 || coordinates.contains(&0) {
                    self.message = "Invalid line or column".into();
                    return;
                }
                if self.large_go_to(coordinates[0]) {
                    return;
                }
                let line = coordinates[0] - 1;
                let column = coordinates.get(1).copied().unwrap_or(1) - 1;
                match grapheme_column_to_char(self.document(), line, column) {
                    Some(at) if self.document_mut().select(at, at).is_ok() => {
                        self.tabs[self.active].follow_cursor = true;
                        self.message = "Moved to line".into();
                    }
                    _ => self.message = "Invalid line or column".into(),
                }
            }
            _ => {
                self.message = "Empty input; cancelled".into();
            }
        }
    }
}

/// Scalar index of 0-based grapheme `column` on `line`, reading only a bounded
/// prefix of the line (doubled until the column is reached), so going to a
/// multi-MiB line never copies or segments the whole line. Grapheme starts
/// before the prefix's last cluster do not depend on text beyond the prefix;
/// the prefix end itself only counts at the true line end.
pub(super) fn grapheme_column_to_char(
    document: &Document,
    line: usize,
    column: usize,
) -> Option<usize> {
    use guinea_core::TextBuffer;
    let bounds = document.line_bounds(line).ok()?;
    let mut length = column.saturating_mul(4).saturating_add(64);
    loop {
        let end = bounds.start.saturating_add(length).min(bounds.end);
        let text = document.buffer().slice(bounds.start..end).ok()?;
        let complete = end == bounds.end;
        let mut starts = text
            .grapheme_indices(true)
            .map(|(byte, _)| byte)
            .collect::<Vec<_>>();
        if complete {
            starts.push(text.len());
        } else {
            // The last cluster may continue past the prefix.
            starts.pop();
        }
        if let Some(&byte) = starts.get(column) {
            return Some(bounds.start + text[..byte].chars().count());
        }
        if complete {
            return None;
        }
        length = length.saturating_mul(2);
    }
}

#[cfg(test)]
mod tests {
    use super::grapheme_column_to_char;
    use guinea_core::Document;
    use unicode_segmentation::UnicodeSegmentation;

    #[test]
    fn bounded_goto_matches_full_segmentation_across_prefix_growth() {
        let line = "e\u{301}👩\u{200d}💻x".repeat(500);
        let text = format!("first\r\n{line}\r\nlast");
        let document = Document::from_text(&text);
        let starts: Vec<usize> = line
            .grapheme_indices(true)
            .map(|(byte, _)| line[..byte].chars().count())
            .chain(std::iter::once(line.chars().count()))
            .collect();
        let origin = "first\r\n".chars().count();
        for column in [0, 1, 2, 63, 64, 65, 200, 1499, 1500] {
            assert_eq!(
                grapheme_column_to_char(&document, 1, column),
                starts.get(column).map(|chars| origin + chars),
                "column {column}"
            );
        }
        assert_eq!(grapheme_column_to_char(&document, 1, 1501), None);
        assert_eq!(grapheme_column_to_char(&document, 9, 0), None);
    }
}
