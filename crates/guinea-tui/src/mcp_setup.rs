//! How to connect AI apps to `guinea --mcp` (F9 Settings › M, or F2
//! `mcp-setup`): the server command, the prompt library and a ready line or
//! config for each common client, copied with Enter.
use std::path::{Path, PathBuf};

use crate::app::SettingsForm;

/// The clients shown, in order; the last one is the generic JSON shape most
/// other clients (Claude Desktop, Cursor, Windsurf …) read. Antigravity CLI
/// (`agy`, the successor of Gemini CLI) writes the config file the
/// Antigravity app reads too.
pub const CLIENTS: [&str; 5] = [
    "Claude Code",
    "Codex",
    "Antigravity CLI",
    "opencode",
    "JSON",
];

#[derive(Debug, Clone)]
pub struct McpSetup {
    pub client: usize,
    /// The program clients start: `guinea` when that name on PATH is this
    /// program, else its full path.
    pub program: String,
    pub library: Option<PathBuf>,
    /// Prompts in the library now.
    pub prompts: usize,
    /// Settings to go back to on Esc, when opened from F9.
    pub settings: Option<SettingsForm>,
}

impl McpSetup {
    pub fn new(library: Option<PathBuf>, settings: Option<SettingsForm>) -> Self {
        let prompts = library.as_deref().map_or(0, count_prompts);
        Self {
            client: 0,
            program: program(),
            library,
            prompts,
            settings,
        }
    }

    /// The line to run, or the config to paste, for the chosen client.
    pub fn snippet(&self) -> String {
        snippet(self.client, &self.program)
    }

    /// What the client then shows, for the chosen client.
    pub fn note(&self, vi: bool) -> &'static str {
        match (self.client, vi) {
            (0, true) => "Chạy trong terminal; prompt hiện thành lệnh /mcp__guinea-note__TÊN",
            (0, false) => "Run it in a terminal; prompts show as /mcp__guinea-note__NAME",
            (1, true) => "Chạy trong terminal một lần; khởi động lại Codex",
            (1, false) => "Run it once in a terminal; restart Codex",
            (2, true) => "Chạy một lần; ứng dụng Antigravity dùng chung cấu hình này",
            (2, false) => "Run it once; the Antigravity app shares this config",
            (3, true) => "Dán vào opencode.json (dự án hoặc ~/.config/opencode/)",
            (3, false) => "Paste into opencode.json (project or ~/.config/opencode/)",
            (_, true) => "Dán vào mcpServers của Claude Desktop, Cursor, Windsurf…",
            (_, false) => "Paste into mcpServers of Claude Desktop, Cursor, Windsurf…",
        }
    }
}

impl crate::app::App {
    pub(crate) fn open_mcp_setup(&mut self, settings: Option<SettingsForm>) {
        let library = self.prompt_library();
        self.modal = Some(crate::app::Modal::McpSetup(Box::new(McpSetup::new(
            library, settings,
        ))));
        self.redraw = true;
    }

    pub(crate) fn copy_mcp_snippet(&mut self, setup: &McpSetup) {
        let vi = self.config.language == crate::i18n::Locale::Vi;
        let how = match self.clipboard.copy_out(setup.snippet()) {
            crate::clipboard::Copied::System => {
                if vi {
                    "bộ nhớ tạm"
                } else {
                    "the clipboard"
                }
            }
            crate::clipboard::Copied::Osc52 => "terminal (OSC 52)",
            _ => {
                if vi {
                    "bộ nhớ nội bộ"
                } else {
                    "the internal clipboard"
                }
            }
        };
        self.message = if vi {
            format!("Đã chép cấu hình {} vào {how}", CLIENTS[setup.client])
        } else {
            format!("Copied the {} setup to {how}", CLIENTS[setup.client])
        };
        self.redraw = true;
    }
}

pub(crate) fn count_prompts(folder: &Path) -> usize {
    std::fs::read_dir(folder).map_or(0, |entries| {
        entries
            .filter_map(Result::ok)
            .filter(|e| guinea_prompt::is_prompt_path(&e.path()))
            .take(10_000)
            .count()
    })
}

/// `guinea` when the first `guinea` on PATH is this program (so the line
/// keeps working after an update), else this program's full path. On
/// Windows only a `guinea.exe` counts: the npm install puts a `guinea.cmd`
/// on PATH, which Claude Code, Codex and other apps that start programs
/// directly cannot run ("file not found"), so they get the real program.
pub(crate) fn program() -> String {
    let Ok(me) = std::env::current_exe() else {
        return "guinea".into();
    };
    let me_real = std::fs::canonicalize(&me).unwrap_or_else(|_| me.clone());
    let name = if cfg!(windows) {
        "guinea.exe"
    } else {
        "guinea"
    };
    let on_path = std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|dir| dir.join(name))
            .find(|candidate| candidate.is_file())
    });
    if on_path
        .and_then(|found| std::fs::canonicalize(found).ok())
        .is_some_and(|found| found == me_real)
    {
        return "guinea".into();
    }
    crate::paths::display(&me).to_string_lossy().into_owned()
}

/// A shell word: quoted when it holds a space.
fn word(program: &str) -> String {
    if program.contains(' ') {
        format!("\"{program}\"")
    } else {
        program.to_string()
    }
}

fn snippet(client: usize, program: &str) -> String {
    let json = serde_json::to_string(program).unwrap_or_else(|_| format!("\"{program}\""));
    match client {
        0 => format!(
            "claude mcp add --scope user guinea-note -- {} --mcp",
            word(program)
        ),
        1 => format!("codex mcp add guinea-note -- {} --mcp", word(program)),
        // `--` so `--mcp` reaches the server instead of agy's flag parser.
        2 => format!("agy mcp add guinea-note -- {} --mcp", word(program)),
        3 => format!(
            "{{\n  \"mcp\": {{\n    \"guinea-note\": {{\n      \"type\": \"local\",\n      \"command\": [{json}, \"--mcp\"],\n      \"enabled\": true\n    }}\n  }}\n}}"
        ),
        _ => format!(
            "{{\n  \"mcpServers\": {{\n    \"guinea-note\": {{ \"command\": {json}, \"args\": [\"--mcp\"] }}\n  }}\n}}"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippets_quote_paths_with_spaces_and_escape_json() {
        let program = r"C:\Program Files\Guinea Note\guinea.exe";
        assert_eq!(
            snippet(0, program),
            r#"claude mcp add --scope user guinea-note -- "C:\Program Files\Guinea Note\guinea.exe" --mcp"#
        );
        assert_eq!(
            snippet(1, "guinea"),
            "codex mcp add guinea-note -- guinea --mcp"
        );
        assert_eq!(
            snippet(2, program),
            r#"agy mcp add guinea-note -- "C:\Program Files\Guinea Note\guinea.exe" --mcp"#
        );
        let json = snippet(4, program);
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["mcpServers"]["guinea-note"]["command"], program);
        assert_eq!(value["mcpServers"]["guinea-note"]["args"][0], "--mcp");
        let open: serde_json::Value = serde_json::from_str(&snippet(3, program)).unwrap();
        assert_eq!(open["mcp"]["guinea-note"]["command"][1], "--mcp");
    }
}

#[cfg(test)]
mod app_tests {
    use crate::app::{App, Modal};
    use crate::config::Config;
    use crate::i18n::Locale;
    use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    use ratatui::{Terminal, backend::TestBackend};

    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn screen(app: &mut App, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|f| crate::render::draw(f, app)).unwrap();
        let buffer = terminal.backend().buffer();
        (0..height)
            .map(|y| {
                (0..width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn settings_show_the_mcp_setup_and_copy_a_client_line() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = App::new(Vec::new(), false, Config::default());
        a.config.language = Locale::Vi;
        a.preferences.path = Some(dir.path().join("preferences.toml"));
        a.handle(key(KeyCode::F(9)));
        a.handle(key(KeyCode::Char('5')));
        let settings = screen(&mut a, 100, 30);
        assert!(settings.contains("Kết nối MCP"), "{settings}");
        assert!(
            settings.contains("guinea --mcp") || settings.contains("--mcp"),
            "{settings}"
        );
        assert!(settings.contains("Xem cách kết nối"), "{settings}");
        a.handle(key(KeyCode::Char('m')));
        assert!(matches!(a.modal, Some(Modal::McpSetup(_))));
        let shown = screen(&mut a, 100, 30);
        assert!(shown.contains("KẾT NỐI ỨNG DỤNG AI"), "{shown}");
        assert!(
            shown.contains("claude mcp add --scope user guinea-note"),
            "{shown}"
        );
        // The JSON shape, then copy it.
        a.handle(key(KeyCode::Char('5')));
        a.handle(key(KeyCode::Enter));
        let copied = a.clipboard.internal_text();
        let value: serde_json::Value = serde_json::from_str(copied).unwrap();
        assert_eq!(value["mcpServers"]["guinea-note"]["args"][0], "--mcp");
        assert!(
            a.message.starts_with("Đã chép cấu hình JSON"),
            "{}",
            a.message
        );
        // Esc goes back to the settings as they were.
        a.handle(key(KeyCode::Esc));
        assert!(matches!(a.modal, Some(Modal::Settings(_))));
        // Also from F2, and on a small screen.
        a.modal = None;
        a.command("mcp-setup");
        let small = screen(&mut a, 44, 16);
        assert!(small.contains("MCP"), "{small}");
    }
}
