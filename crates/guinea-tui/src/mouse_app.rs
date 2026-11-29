//! Mouse input: tree/tab/toolbar hits, caret placement and dialog clicks.
use super::*;

impl App {
    pub(super) fn mouse(&mut self, mouse: MouseEvent) {
        let position = (mouse.column, mouse.row).into();
        if mouse.kind == MouseEventKind::Up(MouseButton::Left) {
            self.mouse_selecting = None;
            self.scroll_drag = None;
            return;
        }
        if mouse.kind == MouseEventKind::Drag(MouseButton::Left)
            && let Some(drag) = self.scroll_drag
        {
            self.drag_view(drag, mouse.column, mouse.row);
            return;
        }
        if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
            // Scrollbars sit on the editor border; the map inside the panel.
            let drag = [
                (self.hits.vscroll, ScrollDrag::Vertical),
                (self.hits.hscroll, ScrollDrag::Horizontal),
                (self.hits.page_map, ScrollDrag::Map),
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
            if self.mouse_selecting == Some(self.document().id)
                && self.hits.editor.contains(position)
            {
                self.place_cursor(mouse.column, mouse.row, true);
                self.redraw = true;
            }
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
        if self.hits.review.contains(position) {
            let height = self.page_height;
            match mouse.kind {
                MouseEventKind::ScrollDown => self.tabs[self.active].review.scroll(3, height),
                MouseEventKind::ScrollUp => self.tabs[self.active].review.scroll(-3, height),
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
                None if mouse.kind == MouseEventKind::ScrollUp => self.scroll_rows(-3),
                None => self.scroll_rows(3),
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
                self.place_cursor(
                    mouse.column,
                    mouse.row,
                    mouse.modifiers.contains(KeyModifiers::SHIFT),
                );
                self.mouse_selecting = Some(self.document().id);
                self.redraw = true;
            }
        }
    }

    pub(super) fn modal_mouse(&mut self, mouse: MouseEvent) {
        self.redraw = true;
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
                "confirm-accept" => {
                    if let Some(Modal::Confirm { action, .. }) = self.modal.take() {
                        self.confirm(action);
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
                "tabs-switch" | "tabs-save" | "tabs-close" => {
                    if let Some(Modal::Tabs(manager)) = self.modal.take() {
                        if let Some(index) = manager.current() {
                            if action == "tabs-close" {
                                self.request_close_tab(index);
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
                "settings-vi" | "settings-en" | "settings-wrap" | "settings-map" => {
                    if let Some(Modal::Settings {
                        selected,
                        wrap,
                        page_map,
                        focus,
                    }) = &mut self.modal
                    {
                        match action {
                            "settings-vi" => (*selected, *focus) = (Locale::Vi, 0),
                            "settings-en" => (*selected, *focus) = (Locale::En, 0),
                            "settings-wrap" => (*wrap, *focus) = (!*wrap, 1),
                            _ => (*page_map, *focus) = (!*page_map, 2),
                        }
                    }
                }
                "settings-apply" => {
                    if let Some(Modal::Settings {
                        selected,
                        wrap,
                        page_map,
                        ..
                    }) = self.modal.take()
                    {
                        self.apply_settings(selected, wrap, page_map);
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

    /// Move the view to follow a drag (or click) on a scrollbar or the map.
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
                self.scroll_to_line(along(row, track.y, track.height, span), false);
            }
            ScrollDrag::Horizontal => {
                let track = self.hits.hscroll;
                let span = self.content_cells.saturating_sub(self.text_width);
                let tab = &mut self.tabs[self.active];
                tab.left = along(column, track.x, track.width, span);
                tab.follow_cursor = false;
                self.redraw = true;
            }
            ScrollDrag::Map => {
                let area = self.hits.page_map;
                let map_row = row
                    .saturating_sub(area.y)
                    .min(area.height.saturating_sub(1));
                if let Some(line) = self.tabs[self.active]
                    .page_map
                    .as_ref()
                    .map(|map| map.line_at(map_row as usize))
                {
                    self.scroll_to_line(line, true);
                }
            }
        }
    }

    pub(super) fn place_cursor(&mut self, column: u16, row: u16, extend: bool) {
        let rect = self.hits.editor_text;
        if rect.height == 0 || row < rect.y || row >= rect.bottom() {
            return;
        }
        if self.caret_layout_pending() {
            // The visible caret line is an approximation until indexed.
            self.message = "Indexing long line… click again when it finishes".into();
            return;
        }
        // The rows of the last frame map the click, with or without wrap.
        let Some(hit) = self.hits.rows.get((row - rect.y) as usize) else {
            return;
        };
        if !hit.clickable {
            self.message = "Indexing long line… click again when it finishes".into();
            return;
        }
        let target = hit.left + column.saturating_sub(rect.x) as usize;
        let tab_width = self.config.tab_width;
        let at = crate::wrap::char_at_cell(&hit.window, target, tab_width, true, hit.last);
        let anchor = if extend {
            self.document().selection().anchor
        } else {
            at
        };
        let _ = self.document_mut().select(anchor, at);
        self.tabs[self.active].follow_cursor = true;
    }
}
