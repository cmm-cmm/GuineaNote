mod update;

use clap::Parser;
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "guinea",
    version,
    about = "Unicode-aware terminal text editor",
    after_help = "Open files with: guinea a.txt b.txt\nMissing paths become new buffers; Ctrl+O opens the file picker."
)]
struct Args {
    /// Files to open. Missing file paths become unsaved buffers; folders are rejected.
    files: Vec<PathBuf>,
    /// Disable document edits and saves.
    #[arg(long)]
    readonly: bool,
    /// Read editor configuration from a TOML file.
    #[arg(long, value_name = "PATH")]
    config: Option<PathBuf>,
    /// Interface language: Vietnamese or English (F9 opens Settings).
    #[arg(long, value_parser = ["vi", "en"])]
    language: Option<String>,
    /// Enable local Agent access to this workspace and unsaved buffers.
    #[arg(long)]
    agent: bool,
    /// Grant Agent patch/save/new/close capabilities for this session.
    #[arg(long, requires = "agent", conflicts_with = "readonly")]
    agent_write: bool,
    /// Explicitly allow Agent reads of sensitive paths such as .env.
    #[arg(long, requires = "agent")]
    agent_secrets: bool,
    /// Run as an MCP server on stdin/stdout that gives AI clients the prompts
    /// of the prompt library and of the workspace (read-only).
    #[arg(long, conflicts_with_all = ["files", "agent", "readonly"])]
    mcp: bool,
    /// With --mcp: the workspace folder searched for *.prompt.md files
    /// (default: the current folder).
    #[arg(long, value_name = "DIR", requires = "mcp")]
    root: Option<PathBuf>,
    /// Say whether a newer version of Guinea Note is out, and end.
    #[arg(long, conflicts_with_all = ["files", "agent", "readonly", "mcp"])]
    check_update: bool,
    /// Update Guinea Note to the latest version, and end.
    #[arg(long, conflicts_with_all = ["files", "agent", "readonly", "mcp", "check_update"])]
    update: bool,
    /// From the npm launcher: npm has ended, the version was VERSION.
    #[arg(long, hide = true, value_name = "VERSION", conflicts_with_all = ["files", "mcp", "update"])]
    npm_updated: Option<String>,
    /// With --npm-updated: the editor opens again after it.
    #[arg(long, hide = true, requires = "npm_updated")]
    reopens: bool,
}

fn main() -> std::process::ExitCode {
    let args = Args::parse();
    if args.mcp {
        let workspace = args.root.or_else(|| std::env::current_dir().ok());
        return match guinea_agent::prompts::serve_stdio(workspace) {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("Guinea Note MCP: {error}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    let vi = || guinea_tui::vietnamese(args.config.as_deref(), args.language.as_deref());
    if args.check_update {
        return update::check(vi());
    }
    if args.update {
        return update::update(vi());
    }
    if let Some(before) = &args.npm_updated {
        return update::npm_finished(vi(), before, args.reopens);
    }
    match guinea_tui::run_with_agent(
        args.files,
        args.readonly,
        args.config.clone(),
        args.language.as_deref(),
        guinea_tui::AgentOptions {
            enabled: args.agent,
            write: args.agent_write,
            secrets: args.agent_secrets,
        },
    ) {
        Ok(guinea_tui::Exit::Quit) => std::process::ExitCode::SUCCESS,
        // The language may have changed in Settings: read it again.
        Ok(guinea_tui::Exit::Update) => update::after_editor(guinea_tui::vietnamese(
            args.config.as_deref(),
            args.language.as_deref(),
        )),
        Err(error) => {
            eprintln!("Guinea Note: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
