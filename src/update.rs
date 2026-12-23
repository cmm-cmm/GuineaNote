//! `guinea --check-update`, `guinea --update`, and what follows "Update
//! now" in the editor. All of it runs in the plain terminal, with the editor
//! closed.
use guinea_update::{Curl, Error, Install, NPM_UPDATE_EXIT, Step, Version};
use std::{
    io::{IsTerminal, Write},
    path::Path,
    process::ExitCode,
};

fn say(vi: bool, en: impl AsRef<str>, vi_text: impl AsRef<str>) {
    println!("{}", if vi { vi_text.as_ref() } else { en.as_ref() });
}

fn fail(vi: bool, error: &Error) -> ExitCode {
    eprintln!("Guinea Note: {}", error.describe(vi));
    ExitCode::FAILURE
}

/// `--check-update`: this version, the latest one and how to get it.
pub fn check(vi: bool) -> ExitCode {
    let install = guinea_update::detect();
    let current = Version::current();
    let latest = match guinea_update::latest(&install, &Curl) {
        Ok(latest) => latest,
        Err(error) => return fail(vi, &error),
    };
    if latest <= current {
        up_to_date(vi, current);
        return ExitCode::SUCCESS;
    }
    say(
        vi,
        format!("Guinea Note {latest} is out; this is {current}."),
        format!("Đã có Guinea Note {latest}; bản đang dùng là {current}."),
    );
    println!("{}", latest.page());
    if install.updates_itself() {
        say(
            vi,
            "Run `guinea --update` to update.",
            "Chạy `guinea --update` để cập nhật.",
        );
    } else {
        by_hand(vi, &install, latest);
    }
    ExitCode::SUCCESS
}

fn up_to_date(vi: bool, current: Version) {
    say(
        vi,
        format!("Guinea Note {current} is the latest version."),
        format!("Guinea Note {current} là bản mới nhất."),
    );
}

fn by_hand(vi: bool, install: &Install, latest: Version) {
    say(
        vi,
        format!("This copy ({}) is updated with:", install.name(false)),
        format!("Bản này ({}) cập nhật bằng:", install.name(true)),
    );
    println!("  {}", install.command(latest));
}

/// `--update`.
pub fn update(vi: bool) -> ExitCode {
    match guinea_update::detect() {
        Install::Archive(program) => match replace(vi, &program) {
            Ok(_) => ExitCode::SUCCESS,
            Err(error) => {
                let code = fail(vi, &error);
                download_page(vi);
                code
            }
        },
        install => {
            let current = Version::current();
            match guinea_update::latest(&install, &Curl) {
                Err(error) => fail(vi, &error),
                Ok(latest) if latest <= current => {
                    up_to_date(vi, current);
                    ExitCode::SUCCESS
                }
                // The launcher runs npm once this program has ended.
                Ok(latest) if install == Install::NpmGlobal => {
                    with_npm(vi, Some(latest));
                    ExitCode::from(NPM_UPDATE_EXIT)
                }
                Ok(latest) => {
                    by_hand(vi, &install, latest);
                    ExitCode::FAILURE
                }
            }
        }
    }
}

fn with_npm(vi: bool, latest: Option<Version>) {
    let version = latest.map(|v| format!(" {v}")).unwrap_or_default();
    say(
        vi,
        format!("Updating Guinea Note{version} with npm…"),
        format!("Đang cập nhật Guinea Note{version} bằng npm…"),
    );
}

fn download_page(vi: bool) {
    let page = format!("{}/releases/latest", guinea_update::REPOSITORY);
    say(
        vi,
        format!("To download it yourself: {page}"),
        format!("Muốn tự tải: {page}"),
    );
}

fn replace(vi: bool, program: &Path) -> Result<Version, Error> {
    let current = Version::current();
    let installed = guinea_update::update(program, &Curl, &mut |step| match step {
        Step::Downloading(version) => say(
            vi,
            format!("Downloading Guinea Note {version}…"),
            format!("Đang tải Guinea Note {version}…"),
        ),
        Step::Checking => say(
            vi,
            "Checking the download (SHA-256)…",
            "Đang kiểm tra bản tải về (SHA-256)…",
        ),
        Step::Replacing => say(vi, "Replacing the program…", "Đang thay file chương trình…"),
    })?;
    if installed == current {
        up_to_date(vi, current);
    } else {
        updated(vi, current, installed);
    }
    Ok(installed)
}

fn updated(vi: bool, before: Version, now: Version) {
    say(
        vi,
        format!("Updated Guinea Note {before} → {now}."),
        format!("Đã cập nhật Guinea Note {before} → {now}."),
    );
}

/// After "Update now": update, then open the editor again with the same
/// options. The result stays on screen until Enter, so a window that closes
/// with the program does not take it away.
pub fn after_editor(vi: bool) -> ExitCode {
    match guinea_update::detect() {
        Install::Archive(program) => {
            if let Err(error) = replace(vi, &program) {
                fail(vi, &error);
                download_page(vi);
            }
            wait_for_enter(vi);
            reopen(vi, &program)
        }
        Install::NpmGlobal => {
            with_npm(vi, None);
            ExitCode::from(NPM_UPDATE_EXIT)
        }
        _ => fail(vi, &Error::NotSupported),
    }
}

fn reopen(vi: bool, program: &Path) -> ExitCode {
    let status = std::process::Command::new(program)
        .args(std::env::args_os().skip(1))
        .env(guinea_tui::REOPEN, "1")
        .status();
    match status {
        Ok(status) => ExitCode::from(u8::try_from(status.code().unwrap_or(1)).unwrap_or(1)),
        Err(error) => fail(vi, &error.into()),
    }
}

/// `--npm-updated FROM` from the npm launcher, once npm has ended: what came
/// of it. The program that runs is the one npm left.
pub fn npm_finished(vi: bool, before: &str, reopens: bool) -> ExitCode {
    let now = Version::current();
    let before = Version::parse(before).unwrap_or(now);
    let done = now > before;
    if done {
        updated(vi, before, now);
    } else {
        eprintln!(
            "Guinea Note: {}",
            if vi {
                format!(
                    "npm chưa cập nhật được, vẫn là bản {now}. Đóng các cửa sổ Guinea Note khác rồi chạy: npm install -g guinea-note@latest"
                )
            } else {
                format!(
                    "npm did not update it; this is still {now}. Close other Guinea Note windows, then run: npm install -g guinea-note@latest"
                )
            }
        );
    }
    if reopens {
        wait_for_enter(vi);
    }
    if done || reopens {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn wait_for_enter(vi: bool) {
    if !std::io::stdin().is_terminal() {
        return;
    }
    print!(
        "{}",
        if vi {
            "Nhấn Enter để mở lại Guinea Note… "
        } else {
            "Press Enter to open Guinea Note again… "
        }
    );
    let _ = std::io::stdout().flush();
    let _ = std::io::stdin().read_line(&mut String::new());
}
