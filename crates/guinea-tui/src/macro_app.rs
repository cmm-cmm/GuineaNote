//! Macros (Notepad++ Macro menu): Alt+Shift+R records the keys typed and
//! the F2 actions run while no dialog is open; Alt+Shift+P plays them back,
//! F2 `macro-repeat` plays them N times. Each document a replay changes gets
//! one Undo step. Replay stops at a failed step (an action that is
//! unavailable, an edit refused, Find without a match), when a dialog opens,
//! when a whole run changes nothing (no edit, no caret move), before a run
//! would start at the end of the document, or on Esc.
use super::*;
use guinea_core::HistoryMark;
use std::collections::HashMap;

/// Recording limits: steps, and pasted bytes.
const MAX_STEPS: usize = 10_000;
const MAX_PASTE_BYTES: usize = 1 << 20;
/// Most runs one replay may make.
pub(super) const MAX_RUNS: usize = 10_000;
/// Steps replayed per event-loop pass, so a long replay stays responsive.
const STEPS_PER_PASS: usize = 512;
/// Message of Find when nothing matches (a failed macro step).
pub(super) const NOT_FOUND: &str = "No grapheme-aligned match";

#[derive(Debug, Clone)]
pub(crate) enum Step {
    Key(KeyEvent),
    Paste(String),
    Command(&'static str),
}

#[derive(Default)]
pub(crate) struct Recording {
    steps: Vec<Step>,
    bytes: usize,
}

pub(crate) struct Player {
    steps: Vec<Step>,
    index: usize,
    run: usize,
    runs: usize,
    /// History mark of each document before the replay first touched it.
    marks: HashMap<u64, HistoryMark>,
    /// (document, revision, caret) when the current run started.
    start: (u64, u64, usize),
}

#[derive(Default)]
pub(crate) struct Macros {
    pub(crate) steps: Vec<Step>,
    pub(crate) recording: Option<Recording>,
    pub(crate) player: Option<Player>,
    /// Set by a step that failed while replaying.
    pub(crate) failed: bool,
}

const MACRO_COMMANDS: &[&str] = &["macro-record", "macro-play", "macro-repeat"];

impl App {
    /// Whether this event is recorded: a key press or paste in the main
    /// window, not one of the macro keys.
    pub(super) fn macro_recordable(&self, event: &Event) -> bool {
        if self.macros.recording.is_none() || self.macros.player.is_some() || self.modal.is_some() {
            return false;
        }
        match event {
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                !crate::commands::lookup(*key, true, false)
                    .or_else(|| crate::commands::lookup(*key, false, false))
                    .is_some_and(|id| MACRO_COMMANDS.contains(&id))
            }
            Event::Paste(_) => true,
            _ => false,
        }
    }

    /// Records an event that left no dialog open.
    pub(super) fn macro_record_event(&mut self, event: Event) {
        let step = match event {
            Event::Key(key) => Step::Key(key),
            Event::Paste(text) => Step::Paste(text),
            _ => return,
        };
        self.macro_push(step);
    }

    /// Records an F2 action that ran without leaving a dialog open.
    pub(super) fn macro_record_command(&mut self, id: &str) {
        if self.macros.recording.is_none() || self.modal.is_some() {
            return;
        }
        if let Some(command) = crate::commands::find(id)
            && !MACRO_COMMANDS.contains(&command.id)
        {
            self.macro_push(Step::Command(command.id));
        }
    }

    fn macro_push(&mut self, step: Step) {
        let Some(recording) = &mut self.macros.recording else {
            return;
        };
        let bytes = match &step {
            Step::Paste(text) => text.len(),
            _ => 0,
        };
        if recording.steps.len() >= MAX_STEPS || recording.bytes + bytes > MAX_PASTE_BYTES {
            let steps = std::mem::take(&mut recording.steps);
            self.macros.recording = None;
            self.macros.steps = steps;
            self.message =
                "Macro recording stopped at its limit (10,000 steps, 1 MiB pasted)".into();
            return;
        }
        recording.bytes += bytes;
        recording.steps.push(step);
    }

    pub(super) fn macro_record(&mut self) {
        if self.macros.player.is_some() {
            self.message = "A macro is playing; Esc stops it".into();
            return;
        }
        let locale = self.config.language;
        match self.macros.recording.take() {
            None => {
                self.macros.recording = Some(Recording::default());
                self.message = "Recording a macro… Alt+Shift+R stops".into();
            }
            Some(recording) if recording.steps.is_empty() => {
                self.message = "Nothing was recorded; the previous macro is kept".into();
            }
            Some(recording) => {
                let count = recording.steps.len();
                self.macros.steps = recording.steps;
                self.message = match locale {
                    Locale::Vi => format!("Đã ghi macro: {count} bước · Alt+Shift+P để phát"),
                    Locale::En => format!("Macro recorded: {count} steps · Alt+Shift+P plays it"),
                };
            }
        }
    }

    fn macro_progress(&self) -> (u64, u64, usize) {
        let document = self.document();
        (document.id, document.revision(), document.cursor())
    }

    pub(super) fn macro_play(&mut self, runs: usize) {
        if self.macros.recording.is_some() {
            self.message = "Stop recording first (Alt+Shift+R)".into();
            return;
        }
        if self.macros.player.is_some() {
            self.message = "A macro is playing; Esc stops it".into();
            return;
        }
        if self.macros.steps.is_empty() {
            self.message = "No macro recorded yet; Alt+Shift+R starts recording".into();
            return;
        }
        self.macros.failed = false;
        self.macros.player = Some(Player {
            steps: self.macros.steps.clone(),
            index: 0,
            run: 0,
            runs: runs.clamp(1, MAX_RUNS),
            marks: HashMap::new(),
            start: self.macro_progress(),
        });
        self.step_macro();
    }

    /// Whether replay waits for work a step started (Find, an open, a
    /// completion index, a compare).
    fn macro_waiting(&self) -> bool {
        self.pending.is_some()
            || self.find_job.is_some()
            || self.compare_job.is_some()
            || self.completion.as_ref().is_some_and(|p| p.job.is_some())
    }

    /// Replays steps until the macro ends, waits for a step's background
    /// work, or this pass has replayed its share.
    pub(super) fn step_macro(&mut self) {
        let mut budget = STEPS_PER_PASS;
        loop {
            let Some(player) = &self.macros.player else {
                return;
            };
            if self.macro_waiting() {
                return;
            }
            if self.macros.failed {
                return self.finish_macro(Some("a step failed"));
            }
            if self.modal.is_some() {
                self.modal = None;
                return self.finish_macro(Some("a dialog opened"));
            }
            if budget == 0 {
                self.redraw = true;
                return;
            }
            if player.index == player.steps.len() {
                let now = self.macro_progress();
                let at_end = self.document().cursor() == self.document().buffer().len_chars();
                let player = self.macros.player.as_mut().expect("playing");
                player.run += 1;
                if player.run >= player.runs {
                    return self.finish_macro(None);
                }
                if now == player.start {
                    return self.finish_macro(Some("a run changed nothing"));
                }
                if at_end {
                    return self.finish_macro(Some("reached the end of the file"));
                }
                player.start = now;
                player.index = 0;
                continue;
            }
            let step = player.steps[player.index].clone();
            let (id, mark) = (self.document().id, self.document().history_mark());
            let player = self.macros.player.as_mut().expect("playing");
            player.index += 1;
            player.marks.entry(id).or_insert(mark);
            budget -= 1;
            match step {
                Step::Key(key) => self.handle_now(Event::Key(key)),
                Step::Paste(text) => self.handle_now(Event::Paste(text)),
                Step::Command(id) => self.command(id),
            }
            self.refresh_completion();
        }
    }

    /// Ends the replay: one Undo step per changed document, and the outcome.
    pub(super) fn finish_macro(&mut self, stopped: Option<&str>) {
        let Some(player) = self.macros.player.take() else {
            return;
        };
        for (id, mark) in player.marks {
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.document.id == id) {
                tab.document.group_since(mark);
            }
        }
        let locale = self.config.language;
        let (done, runs) = (player.run, player.runs);
        self.redraw = true;
        self.message = match (stopped, locale) {
            (None, Locale::Vi) => format!("Đã phát macro {runs} lần"),
            (None, Locale::En) if runs == 1 => "Macro played".into(),
            (None, Locale::En) => format!("Macro played {runs} times"),
            (Some(reason), Locale::Vi) => {
                let reason = match reason {
                    "a step failed" => "một bước thất bại",
                    "a dialog opened" => "một hộp thoại mở ra",
                    "a run changed nothing" => "một lượt không thay đổi gì",
                    "reached the end of the file" => "đã tới cuối file",
                    _ => "đã bấm Esc",
                };
                format!("Macro dừng sau {done}/{runs} lượt: {reason}")
            }
            (Some(reason), Locale::En) => {
                format!("Macro stopped after {done} of {runs} runs: {reason}")
            }
        };
    }
}
