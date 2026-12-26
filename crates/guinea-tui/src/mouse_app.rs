//! Mouse input: tree/tab/toolbar hits, caret placement and dialog clicks.
use super::*;

/// F9 Settings clicks handled by `settings_click` (Apply and MCP have
/// their own arms).
const SETTINGS_CLICKS: [&str; 112] = [
    "settings-section-0",
    "settings-section-1",
    "settings-section-2",
    "settings-section-3",
    "settings-section-4",
    "settings-section-5",
    "settings-row-0",
    "settings-row-1",
    "settings-row-2",
    "settings-row-3",
    "settings-row-4",
    "settings-row-5",
    "settings-row-6",
    "settings-row-7",
    "settings-row-8",
    "settings-row-9",
    "settings-row-10",
    "settings-row-11",
    "settings-row-12",
    "settings-row-13",
    "settings-row-14",
    "settings-row-15",
    "settings-row-16",
    "settings-row-17",
    "settings-row-18",
    "settings-row-19",
    "settings-row-20",
    "settings-row-21",
    "settings-updates-on",
    "settings-updates-off",
    "settings-theme-navy",
    "settings-theme-graphite",
    "settings-theme-light",
    "settings-theme-contrast",
    "settings-theme-custom",
    "settings-en",
    "settings-vi",
    "settings-syntax-on",
    "settings-syntax-off",
    "settings-mouse-on",
    "settings-mouse-off",
    "settings-wrap-on",
    "settings-wrap-off",
    "settings-history-on",
    "settings-history-off",
    "settings-pair-on",
    "settings-pair-off",
    "settings-tabwrap-on",
    "settings-tabwrap-off",
    "settings-hotexit-on",
    "settings-hotexit-off",
    "settings-recovery-on",
    "settings-recovery-off",
    "settings-session-on",
    "settings-session-off",
    "settings-ai-on",
    "settings-ai-off",
    "settings-thinking-on",
    "settings-thinking-off",
    "settings-tabwidth-2",
    "settings-tabwidth-4",
    "settings-tabwidth-8",
    "settings-tabwidth-other",
    "settings-large-0",
    "settings-large-1",
    "settings-large-2",
    "settings-large-3",
    "settings-large-other",
    "settings-clip-auto",
    "settings-clip-system",
    "settings-clip-osc52",
    "settings-clip-internal",
    "settings-server-0",
    "settings-server-1",
    "settings-server-2",
    "settings-server-3",
    "settings-server-4",
    "settings-server-5",
    "settings-server-6",
    "settings-model-0",
    "settings-model-1",
    "settings-model-2",
    "settings-model-3",
    "settings-model-4",
    "settings-model-5",
    "settings-model-6",
    "settings-model-7",
    "settings-model-8",
    "settings-model-9",
    "settings-model-10",
    "settings-model-11",
    "settings-model-12",
    "settings-context-0",
    "settings-context-1",
    "settings-context-2",
    "settings-context-3",
    "settings-context-4",
    "settings-context-5",
    "settings-context-6",
    "settings-context-7",
    "settings-context-8",
    "settings-context-9",
    "settings-context-10",
    "settings-context-11",
    "settings-context-12",
    "settings-context-13",
    "settings-context-14",
    "settings-context-15",
    "settings-ai-probe",
    "settings-ai-test",
    "settings-ai-edit",
    "settings-defaults",
];
/// Local AI quick-action clicks.
const QUICK_CLICKS: [&str; 18] = [
    "aiquick-0",
    "aiquick-1",
    "aiquick-2",
    "aiquick-3",
    "aiquick-4",
    "aiquick-5",
    "aiquick-6",
    "aiquick-7",
    "aiquick-8",
    "aiquick-9",
    "aiquick-10",
    "aiquick-11",
    "aiquick-12",
    "aiquick-13",
    "aiquick-14",
    "aiquick-15",
    "aiquick-run",
    "aiquick-choose",
];

const SELECTION_SCROLL_INTERVAL: Duration = Duration::from_millis(50);
const SELECTION_SCROLL_CELLS: usize = 4;

impl App {
    pub(super) fn mouse(&mut self, mouse: MouseEvent) {
        let position = (mouse.column, mouse.row).into();
        if self.large_mouse(mouse) {
            return;
        }
        // The unfocused side of a split editor: a click focuses it, the
        // wheel scrolls it.
        if self.modal.is_none()
            && self.hits.other_pane.contains(position)
            && let Some(split) = self.split
            && let Some(other) = self.tabs.iter().position(|t| t.id == split.other)
        {
            match mouse.kind {
                MouseEventKind::Down(MouseButton::Left) => self.focus_other_pane(),
                MouseEventKind::ScrollDown | MouseEventKind::ScrollUp => {
                    let tab = &mut self.tabs[other];
                    let lines = tab.document.buffer().len_lines();
                    tab.follow_cursor = false;
                    tab.top_row = 0;
                    tab.top = if mouse.kind == MouseEventKind::ScrollDown {
                        (tab.top + 3).min(lines.saturating_sub(1))
                    } else {
                        tab.top.saturating_sub(3)
                    };
                    self.redraw = true;
                }
                _ => {}
            }
            return;
        }
        if mouse.kind == MouseEventKind::Up(MouseButton::Left) {
            self.mouse_selecting = None;
            self.scroll_drag = None;
            // Alt+click without a drag adds (or removes) a caret there.
            if let Some((_, (column, row), false)) = self.alt_drag.take()
                && let Some(at) = self.char_at_click(column, row)
                && self.edit_ok()
            {
                self.tabs[self.active].block = None;
                self.document_mut().toggle_caret(at);
                self.note_carets();
                self.redraw = true;
            }
            return;
        }
        // Alt+drag selects a block, as in Notepad++.
        if mouse.kind == MouseEventKind::Drag(MouseButton::Left)
            && let Some((start, origin, _)) = self.alt_drag
        {
            if let Some(head) = self.block_point(mouse.column, mouse.row)
                && self.edit_ok()
            {
                let tab_width = self.config.tab_width;
                let tab = &mut self.tabs[self.active];
                if tab.document.select_block(start, head, tab_width) {
                    tab.block = Some((start, head));
                    self.alt_drag = Some((start, origin, true));
                    self.note_carets();
                }
                self.redraw = true;
            }
            return;
        }
        if mouse.kind == MouseEventKind::Drag(MouseButton::Left)
            && let Some(drag) = self.scroll_drag
        {
            self.drag_view(drag, mouse.column, mouse.row);
            return;
        }
        if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
            // Scrollbars sit on the editor border.
            let drag = [
                (self.hits.vscroll, ScrollDrag::Vertical),
                (self.hits.hscroll, ScrollDrag::Horizontal),
            ]
            .into_iter()
            .find(|(rect, _)| rect.contains(position))
            .map(|(_, drag)| drag);
            if let Some(drag) = drag {
                self.mouse_selecting = None;
                self.last_modal_click = None;
                self.scroll_drag = Some(drag);
                self.drag_view(drag, mouse.column, mouse.row);
                return;
            }
        }
        if mouse.kind == MouseEventKind::Drag(MouseButton::Left) {
            if self.mouse_selecting == Some(self.document().id) {
                let text = self.hits.editor_text;
                let right = mouse.column >= text.right().saturating_sub(1);
                let left = mouse.column <= text.x;
                if !self.config.wrap
                    && text.width > 1
                    && (text.y..text.bottom()).contains(&mouse.row)
                    && (left || right)
                {
                    if !self
                        .selection_scroll
                        .is_some_and(|drag| drag.right == right && drag.row == mouse.row)
                    {
                        self.selection_scroll = Some(SelectionScroll {
                            row: mouse.row,
                            right,
                            next_tick: Instant::now(),
                        });
                    }
                    return;
                }
                if self.hits.editor.contains(position) {
                    self.place_cursor(mouse.column, mouse.row, true);
                    self.redraw = true;
                }
            }
            self.selection_scroll = None;
            return;
        }
        if matches!(mouse.kind, MouseEventKind::Down(_)) {
            self.mouse_selecting = None;
            self.last_modal_click = None;
        }
        if self.hits.tab_strip.contains(position) {
            match mouse.kind {
                MouseEventKind::Down(MouseButton::Middle) => {
                    if let Some((_, index)) =
                        self.hits.tabs.iter().find(|(r, _)| r.contains(position))
                    {
                        self.request_close_tab(*index);
                        self.redraw = true;
                    }
                    return;
                }
                MouseEventKind::Down(MouseButton::Right) => {
                    self.right_click_tab(mouse.column, mouse.row);
                    return;
                }
                MouseEventKind::ScrollDown => {
                    self.command("next");
                    return;
                }
                MouseEventKind::ScrollUp => {
                    self.command("prev");
                    return;
                }
                MouseEventKind::Down(MouseButton::Left) => {
                    if let Some((_, index)) = self
                        .hits
                        .tab_closes
                        .iter()
                        .find(|(rect, _)| rect.contains(position))
                    {
                        self.request_close_tab(*index);
                        self.redraw = true;
                        return;
                    }
                }
                _ => {}
            }
        }
        if self.hits.outline.contains(position) {
            let rect = self.hits.outline;
            let review = &mut self.tabs[self.active].review;
            // The wheel moves the outline selection without jumping.
            let last = review.outline().len().saturating_sub(1);
            match mouse.kind {
                MouseEventKind::ScrollDown => {
                    review.outline_selected = (review.outline_selected + 3).min(last);
                    self.redraw = true;
                    return;
                }
                MouseEventKind::ScrollUp => {
                    review.outline_selected = review.outline_selected.saturating_sub(3);
                    self.redraw = true;
                    return;
                }
                _ => {}
            }
            if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
                let top = review
                    .outline_selected
                    .saturating_sub(rect.height as usize / 2)
                    .min(review.outline().len().saturating_sub(rect.height as usize));
                review.outline_selected = (top + mouse.row.saturating_sub(rect.y) as usize)
                    .min(review.outline().len().saturating_sub(1));
                review.jump_heading();
                self.redraw = true;
            }
            return;
        }
        if let Some(grid) = self.hits.grid.clone()
            && (grid.rows.contains(position) || grid.header.contains(position))
            && mouse.kind == MouseEventKind::Down(MouseButton::Left)
        {
            // Click a cell to select it; click a header to sort by it.
            let review = &mut self.tabs[self.active].review;
            if let Some(&(_, _, col)) = grid
                .columns
                .iter()
                .find(|(x, w, _)| (*x..x + w).contains(&mouse.column))
            {
                if grid.header.contains(position) {
                    review.grid_select(review.cursor.row, col);
                    review.toggle_sort();
                } else {
                    let row = review.top + (mouse.row - grid.rows.y) as usize;
                    review.grid_select(row, col);
                }
            } else if grid.rows.contains(position) {
                let row = review.top + (mouse.row - grid.rows.y) as usize;
                let col = review.cursor.col;
                review.grid_select(row, col);
            }
            self.redraw = true;
            return;
        }
        if self.hits.review.contains(position) {
            let height = self.page_height;
            let step = match mouse.kind {
                MouseEventKind::ScrollDown => self.wheel_rows(true, mouse.modifiers),
                MouseEventKind::ScrollUp => self.wheel_rows(false, mouse.modifiers),
                _ => 0,
            };
            let review = &mut self.tabs[self.active].review;
            match mouse.kind {
                MouseEventKind::ScrollDown | MouseEventKind::ScrollUp => {
                    review.scroll(step, height)
                }
                MouseEventKind::ScrollRight if review.grid().is_some() => review.grid_move(0, 1),
                MouseEventKind::ScrollLeft if review.grid().is_some() => review.grid_move(0, -1),
                _ => {}
            }
            self.redraw = true;
        } else if (self.hits.editor.contains(position)
            || self.hits.vscroll.contains(position)
            || self.hits.hscroll.contains(position))
            && matches!(
                mouse.kind,
                MouseEventKind::ScrollUp
                    | MouseEventKind::ScrollDown
                    | MouseEventKind::ScrollLeft
                    | MouseEventKind::ScrollRight
            )
        {
            let shift = mouse.modifiers.contains(KeyModifiers::SHIFT);
            // Sideways: horizontal wheel or Shift+wheel; ignored with word
            // wrap, where every row already fits the window.
            let sideways = match mouse.kind {
                MouseEventKind::ScrollLeft => Some(-12),
                MouseEventKind::ScrollRight => Some(12),
                MouseEventKind::ScrollUp if shift => Some(-12),
                MouseEventKind::ScrollDown if shift => Some(12),
                _ => None,
            };
            match sideways {
                Some(cells) if !self.config.wrap => self.scroll_columns(cells),
                Some(_) => {}
                None => {
                    let rows =
                        self.wheel_rows(mouse.kind == MouseEventKind::ScrollDown, mouse.modifiers);
                    self.scroll_rows(rows)
                }
            }
            self.redraw = true;
        } else if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
            if let Some((_, index)) = self
                .hits
                .tabs
                .iter()
                .find(|(rect, _)| rect.contains(position))
            {
                self.active = *index;
                self.redraw = true;
            } else if let Some((_, action)) = self
                .hits
                .actions
                .iter()
                .find(|(rect, _)| rect.contains(position))
            {
                self.command(action);
            } else if self.hits.editor.contains(position)
                && position.x < self.hits.editor_text.x
                && (self.hits.editor_text.y..self.hits.editor_text.bottom()).contains(&position.y)
            {
                // Clicking the line-number gutter toggles a bookmark (Notepad++).
                let index = (position.y - self.hits.editor_text.y) as usize;
                if let Some(line) = self.hits.rows.get(index).map(|row| row.line) {
                    self.toggle_bookmark(line);
                }
            } else if self.hits.editor.contains(position) {
                if mouse.modifiers.contains(KeyModifiers::ALT)
                    && let Some(start) = self.block_point(mouse.column, mouse.row)
                {
                    self.alt_drag = Some((start, (mouse.column, mouse.row), false));
                    return;
                }
                let shift = mouse.modifiers.contains(KeyModifiers::SHIFT);
                let clicks = if shift {
                    self.editor_clicks = None;
                    1
                } else {
                    self.count_editor_click(mouse.column, mouse.row)
                };
                match (clicks, self.char_at_click(mouse.column, mouse.row)) {
                    // Double-click selects a word, triple-click the line.
                    (2, Some(at)) => {
                        let _ = self.document_mut().select_word_at(at);
                        self.tabs[self.active].follow_cursor = true;
                        self.mouse_selecting = None;
                    }
                    (3, Some(at)) => {
                        let _ = self.document_mut().select_line_at(at);
                        self.tabs[self.active].follow_cursor = true;
                        self.mouse_selecting = None;
                    }
                    _ => {
                        self.place_cursor(mouse.column, mouse.row, shift);
                        self.mouse_selecting = Some(self.document().id);
                    }
                }
                self.redraw = true;
            }
        }
    }

    pub(super) fn modal_mouse(&mut self, mouse: MouseEvent) {
        self.redraw = true;
        if let Some(Modal::TabMenu(menu)) = self.modal {
            self.tab_menu_mouse(menu, mouse);
            return;
        }
        let point = (mouse.column, mouse.row).into();
        if mouse.kind == MouseEventKind::Down(MouseButton::Left)
            && self
                .hits
                .modal_actions
                .iter()
                .any(|(r, a)| *a == "cancel" && r.contains(point))
        {
            let search = matches!(&self.modal, Some(Modal::Search(_)));
            self.modal = None;
            self.last_modal_click = None;
            self.message = if search { "Search closed" } else { "Cancelled" }.into();
            return;
        }
        if mouse.kind == MouseEventKind::Down(MouseButton::Left)
            && matches!(
                &self.modal,
                Some(Modal::Input {
                    kind: InputKind::Command,
                    ..
                })
            )
            && let Some(command) = self
                .hits
                .commands
                .iter()
                .find(|(r, _)| r.contains(point))
                .map(|(_, c)| *c)
        {
            self.modal = None;
            self.command(command);
            return;
        }
        if matches!(&self.modal, Some(Modal::Search(_))) {
            let Some(Modal::Search(mut search)) = self.modal.take() else {
                unreachable!()
            };
            let mut go = false;
            if search.list.contains(point) && search.ready() {
                match mouse.kind {
                    MouseEventKind::ScrollUp => search.navigate(true),
                    MouseEventKind::ScrollDown => search.navigate(false),
                    MouseEventKind::Down(MouseButton::Left) => {
                        let at = search.top() + mouse.row.saturating_sub(search.list.y) as usize;
                        if let Some(found) = search.entries.get(at) {
                            go = self.double_click(ModalClick::Search(
                                self.document().id,
                                found.range.start,
                            ));
                            search.selected = at;
                            search.focus = 2;
                        }
                    }
                    _ => {}
                }
            }
            self.modal = Some(Modal::Search(search));
            self.search_action(if go { "search-go" } else { "search-select" });
            if go {
                return;
            }
        }
        if matches!(&self.modal, Some(Modal::Symbols(_))) {
            let Some(Modal::Symbols(mut picker)) = self.modal.take() else {
                unreachable!()
            };
            match mouse.kind {
                MouseEventKind::ScrollUp if picker.list.contains(point) => picker.move_by(-3),
                MouseEventKind::ScrollDown if picker.list.contains(point) => picker.move_by(3),
                MouseEventKind::Down(MouseButton::Left) if picker.list.contains(point) => {
                    let row = picker.top + (mouse.row - picker.list.y) as usize;
                    if row < picker.filtered.len() {
                        picker.selected = row;
                        let symbol = picker.current().cloned();
                        if let Some(symbol) = symbol
                            && self.double_click(ModalClick::Symbol(symbol.line))
                        {
                            self.jump_to_symbol(&symbol);
                            return;
                        }
                    }
                }
                _ => {}
            }
            self.modal = Some(Modal::Symbols(picker));
        }
        if matches!(&self.modal, Some(Modal::Tabs(_))) {
            let Some(Modal::Tabs(mut manager)) = self.modal.take() else {
                unreachable!()
            };
            match mouse.kind {
                MouseEventKind::ScrollUp if manager.list.contains(point) => manager.move_by(-3),
                MouseEventKind::ScrollDown if manager.list.contains(point) => manager.move_by(3),
                MouseEventKind::Down(MouseButton::Left) if manager.list.contains(point) => {
                    let row = manager.top + (mouse.row - manager.list.y) as usize;
                    if let Some(&entry) = manager.filtered.get(row) {
                        manager.selected = row;
                        let index = manager.entries[entry].index;
                        if self.double_click(ModalClick::Tab(self.tabs[index].id)) {
                            self.active = index;
                            return;
                        }
                    }
                }
                // The menu of that tab: close the others, left, right …
                MouseEventKind::Down(MouseButton::Right) if manager.list.contains(point) => {
                    let row = manager.top + (mouse.row - manager.list.y) as usize;
                    if let Some(&entry) = manager.filtered.get(row) {
                        let index = manager.entries[entry].index;
                        self.open_tab_menu(index, Some((mouse.column, mouse.row)));
                        return;
                    }
                }
                _ => {}
            }
            self.modal = Some(Modal::Tabs(manager));
        }
        if matches!(&self.modal, Some(Modal::FilePicker(_))) {
            let Some(Modal::FilePicker(mut picker)) = self.modal.take() else {
                unreachable!()
            };
            let point = (mouse.column, mouse.row).into();
            let mut action = PickerAction::Keep;
            match mouse.kind {
                MouseEventKind::ScrollUp if picker.hits.list.contains(point) => picker.move_by(-3),
                MouseEventKind::ScrollDown if picker.hits.list.contains(point) => picker.move_by(3),
                MouseEventKind::Down(MouseButton::Left) if picker.hits.list.contains(point) => {
                    let row = picker.top + mouse.row.saturating_sub(picker.hits.list.y) as usize;
                    if let Some(&entry) = picker.filtered.get(row) {
                        picker.selected = row;
                        picker.list_focus = true;
                        if self.double_click(ModalClick::File(picker.entries[entry].path.clone())) {
                            action = picker.activate();
                        }
                    }
                }
                MouseEventKind::Down(MouseButton::Left) if picker.hits.parent.contains(point) => {
                    picker.parent()
                }
                MouseEventKind::Down(MouseButton::Left) if picker.hits.open.contains(point) => {
                    action = picker.activate()
                }
                MouseEventKind::Down(MouseButton::Left) if picker.hits.cancel.contains(point) => {
                    action = PickerAction::Cancel
                }
                _ => {}
            }
            self.picker_action(action, picker);
            return;
        }
        if let Some(Modal::FileInfo(info)) = &mut self.modal {
            match mouse.kind {
                MouseEventKind::ScrollDown if self.hits.modal.contains(point) => info.scroll(3),
                MouseEventKind::ScrollUp if self.hits.modal.contains(point) => info.scroll(-3),
                _ => {}
            }
        }
        if mouse.kind == MouseEventKind::Down(MouseButton::Left)
            && let Some(action) = self
                .hits
                .modal_actions
                .iter()
                .find(|(r, _)| r.contains((mouse.column, mouse.row).into()))
                .map(|(_, a)| *a)
        {
            match action {
                action if action.starts_with("search-") => self.search_action(action),
                action if action.starts_with("files-") => self.find_files_action(action),
                id @ ("confirm-accept" | "confirm-save" | "confirm-view" | "confirm-keep") => {
                    if let Some(Modal::Confirm { action, .. }) = self.modal.take() {
                        let choice = match id {
                            "confirm-save" => Choice::Save,
                            "confirm-view" => Choice::View,
                            "confirm-keep" => Choice::Keep,
                            _ => Choice::Accept,
                        };
                        self.confirm_choice(action, choice);
                    }
                }
                "input-submit" => {
                    if let Some(Modal::Input { kind, value }) = self.modal.take() {
                        self.submit(kind, value);
                    }
                }
                "tabs-new" => {
                    self.modal = None;
                    self.command("new");
                }
                "tabs-switch" | "tabs-save" | "tabs-close" | "tabs-more" | "tabs-compare" => {
                    if let Some(Modal::Tabs(manager)) = self.modal.take() {
                        if let Some(index) = manager.current() {
                            if action == "tabs-close" {
                                self.request_close_tab(index);
                            } else if action == "tabs-more" {
                                self.open_tab_menu(index, None);
                            } else if action == "tabs-compare" {
                                self.compare_with(Some(index));
                            } else {
                                self.active = index;
                                if action == "tabs-save" {
                                    self.command("save");
                                }
                            }
                        } else {
                            self.modal = Some(Modal::Tabs(manager));
                        }
                    }
                }
                "cancel" => {
                    self.modal = None;
                    self.message = "Cancelled".into();
                }
                name if SETTINGS_CLICKS.contains(&name) => self.settings_click(name),
                name if QUICK_CLICKS.contains(&name) => self.quick_click(name),
                "settings-mcp" => {
                    if let Some(Modal::Settings(form)) = self.modal.take() {
                        self.open_mcp_setup(Some(form));
                    }
                }
                "settings-update" => {
                    if let Some(Modal::Settings(form)) = self.modal.take() {
                        self.open_update(Some(form));
                    }
                }
                action if action.starts_with("update-") => self.update_click(action),
                "mcp-copy" => {
                    if let Some(Modal::McpSetup(setup)) = &self.modal {
                        let setup = setup.clone();
                        self.copy_mcp_snippet(&setup);
                    }
                }
                client if client.starts_with("mcp-client-") => {
                    if let Some(Modal::McpSetup(setup)) = &mut self.modal
                        && let Some(n) = client
                            .strip_prefix("mcp-client-")
                            .and_then(|n| n.parse::<usize>().ok())
                    {
                        setup.client = n.min(crate::mcp_setup::CLIENTS.len() - 1);
                    }
                }
                "settings-apply" => {
                    if let Some(Modal::Settings(form)) = self.modal.take() {
                        if form.editing.is_some() {
                            self.modal = Some(Modal::Settings(form));
                        } else {
                            self.apply_settings(form);
                        }
                    }
                }
                "encoding-reopen" | "encoding-save" => {
                    if let Some(Modal::Encoding(form)) = &mut self.modal {
                        let reopen = action == "encoding-reopen";
                        if form.reopen == reopen {
                            // A second click on the chosen action applies it.
                            let form = *form;
                            self.modal = None;
                            self.apply_encoding(form);
                        } else {
                            form.reopen = reopen;
                        }
                    }
                }
                row if row.starts_with("encoding-row-") => {
                    if let Some(Modal::Encoding(form)) = &mut self.modal
                        && let Some(index) = row
                            .strip_prefix("encoding-row-")
                            .and_then(|n| n.parse::<usize>().ok())
                    {
                        if form.selected == index {
                            let form = *form;
                            self.modal = None;
                            self.apply_encoding(form);
                        } else {
                            form.selected = index;
                        }
                    }
                }
                "review-split" => {
                    self.modal = None;
                    self.command("split");
                }
                "review-tab" => {
                    self.modal = None;
                    self.command("review-tab");
                }
                "review-close" => {
                    self.modal = None;
                    self.command("source");
                }
                _ => {}
            }
        }
    }

    pub(super) fn double_click(&mut self, target: ModalClick) -> bool {
        let now = std::time::Instant::now();
        let double = self
            .last_modal_click
            .take()
            .is_some_and(|(time, previous)| {
                previous == target
                    && now.duration_since(time) < std::time::Duration::from_millis(450)
            });
        if !double {
            self.last_modal_click = Some((now, target));
        }
        double
    }

    pub(crate) fn selection_scroll_delay(&self, now: Instant) -> Duration {
        self.selection_scroll.map_or(Duration::MAX, |drag| {
            drag.next_tick.saturating_duration_since(now)
        })
    }

    pub(crate) fn poll_selection_scroll(&mut self, now: Instant) {
        let Some(drag) = self.selection_scroll.filter(|drag| drag.next_tick <= now) else {
            return;
        };
        self.selection_scroll = None;
        let text = self.hits.editor_text;
        if self.config.wrap
            || self.modal.is_some()
            || self.reading()
            || self.input_paused()
            || self.mouse_selecting != Some(self.document().id)
            || !(text.y..text.bottom()).contains(&drag.row)
        {
            return;
        }
        let Some(hit) = self
            .hits
            .rows
            .get(usize::from(drag.row - text.y))
            .filter(|hit| hit.clickable)
        else {
            return;
        };
        // The live caret makes the ordinary viewport follow the selection.
        // Choose a cell just beyond the edge without scanning a long line.
        let tab_width = self.config.tab_width;
        let step = SELECTION_SCROLL_CELLS.max(tab_width);
        let cell = if drag.right {
            hit.left.saturating_add(usize::from(text.width) + step - 1)
        } else {
            hit.left.saturating_sub(step)
        };
        let line = hit.line;
        let document = &mut self.tabs[self.active].document;
        if document.layout_pending(line, tab_width, cell, SELECTION_SCROLL_CELLS) {
            self.layout.request(document, line, tab_width);
            self.redraw = true;
        } else {
            let Ok(window) = document.line_window(line, cell, SELECTION_SCROLL_CELLS, tab_width)
            else {
                return;
            };
            let head = crate::wrap::char_at_cell(&window, cell, tab_width, drag.right, true);
            if head == document.cursor()
                || document.select(document.selection().anchor, head).is_err()
            {
                return;
            }
            self.tabs[self.active].follow_cursor = true;
            self.redraw = true;
        }
        self.selection_scroll = Some(SelectionScroll {
            next_tick: now + SELECTION_SCROLL_INTERVAL,
            ..drag
        });
    }

    /// Move the view to follow a drag (or click) on a scrollbar.
    fn drag_view(&mut self, drag: ScrollDrag, column: u16, row: u16) {
        // Position along a track of `length` cells, scaled to `span`.
        let along = |at: u16, start: u16, length: u16, span: usize| {
            let steps = length.saturating_sub(1).max(1) as usize;
            let at = at.saturating_sub(start).min(length.saturating_sub(1)) as usize;
            (at * span + steps / 2) / steps
        };
        match drag {
            ScrollDrag::Vertical => {
                let track = self.hits.vscroll;
                let lines = self.document().buffer().len_lines();
                let span = lines.saturating_sub(self.visible_lines);
                self.scroll_to_line(along(row, track.y, track.height, span));
            }
            ScrollDrag::Horizontal => {
                let track = self.hits.hscroll;
                let span = self.content_cells.saturating_sub(self.text_width);
                let tab = &mut self.tabs[self.active];
                tab.left = along(column, track.x, track.width, span);
                tab.follow_cursor = false;
                self.redraw = true;
            }
        }
    }

    /// Counts a left click in the editor as the first, second or third of a
    /// quick series on the same cell (450 ms apart at most); a fourth starts
    /// over.
    fn count_editor_click(&mut self, column: u16, row: u16) -> u8 {
        let now = Instant::now();
        let id = self.document().id;
        let count = match self.editor_clicks {
            Some(click)
                if click.document == id
                    && click.column == column
                    && click.row == row
                    && now.duration_since(click.at) < Duration::from_millis(450) =>
            {
                click.count % 3 + 1
            }
            _ => 1,
        };
        self.editor_clicks = Some(EditorClick {
            at: now,
            column,
            row,
            count,
            document: id,
        });
        count
    }

    /// The line and display cell of a click in the editor text (past the
    /// end of a line too), for block selection.
    fn block_point(&self, column: u16, row: u16) -> Option<guinea_core::BlockPoint> {
        let rect = self.hits.editor_text;
        if rect.height == 0 || row < rect.y || row >= rect.bottom() {
            return None;
        }
        let hit = self.hits.rows.get((row - rect.y) as usize)?;
        Some(guinea_core::BlockPoint {
            line: hit.line,
            cell: hit.left + column.saturating_sub(rect.x) as usize,
        })
    }

    /// The character a click at this cell lands on, from the last frame's
    /// rows; `None` (with a status message) while a long line is indexed.
    fn char_at_click(&mut self, column: u16, row: u16) -> Option<usize> {
        let rect = self.hits.editor_text;
        if rect.height == 0 || row < rect.y || row >= rect.bottom() {
            return None;
        }
        if self.caret_layout_pending() {
            // The visible caret line is an approximation until indexed.
            self.message = "Indexing long line… click again when it finishes".into();
            return None;
        }
        // The rows of the last frame map the click, with or without wrap.
        let hit = self.hits.rows.get((row - rect.y) as usize)?;
        if !hit.clickable {
            self.message = "Indexing long line… click again when it finishes".into();
            return None;
        }
        let target = hit.left + column.saturating_sub(rect.x) as usize;
        let tab_width = self.config.tab_width;
        Some(crate::wrap::char_at_cell(
            &hit.window,
            target,
            tab_width,
            true,
            hit.last,
        ))
    }

    pub(super) fn place_cursor(&mut self, column: u16, row: u16, extend: bool) {
        let Some(at) = self.char_at_click(column, row) else {
            return;
        };
        let anchor = if extend {
            self.document().selection().anchor
        } else {
            at
        };
        let _ = self.document_mut().select(anchor, at);
        self.tabs[self.active].follow_cursor = true;
    }
}

impl App {
    /// Rows one wheel notch scrolls: 3, rising to 6 and 9 while notches
    /// keep coming within 60 ms the same way (a fast flick travels
    /// further); Alt+wheel scrolls a page.
    pub(crate) fn wheel_rows(&mut self, down: bool, modifiers: KeyModifiers) -> isize {
        let sign = if down { 1 } else { -1 };
        if modifiers.contains(KeyModifiers::ALT) {
            self.wheel = None;
            return sign * self.page_height.max(1) as isize;
        }
        let now = std::time::Instant::now();
        let streak = match self.wheel {
            Some((at, way, streak))
                if way == down && now.duration_since(at) < std::time::Duration::from_millis(60) =>
            {
                streak.saturating_add(1)
            }
            _ => 0,
        };
        self.wheel = Some((now, down, streak));
        sign * (3 + 3 * (streak / 4).min(2) as isize)
    }
}
