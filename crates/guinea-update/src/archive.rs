//! Replaces the program of an unpacked release with the latest one.
use crate::{Error, Fetch, REPOSITORY, Version, unpack};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tempfile::TempPath;

/// The release archive this program came from.
const TARGET: Option<(&str, &str)> = if cfg!(all(windows, target_arch = "x86_64")) {
    Some(("x86_64-pc-windows-msvc", ".zip"))
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some(("x86_64-unknown-linux-musl", ".tar.gz"))
} else {
    None
};
const EXE: &str = std::env::consts::EXE_SUFFIX;
/// The end of a replaced program's name until it can be deleted.
const OLD: &str = ".old";
const MAX_ARCHIVE: u64 = 256 * 1024 * 1024;

/// What `release-manifest.json` says about one file.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    name: String,
    sha256: String,
}

#[derive(Debug, Clone)]
pub(crate) struct Manifest {
    pub version: Version,
    value: serde_json::Value,
}

fn sha(value: &serde_json::Value) -> Result<String, Error> {
    value["sha256"]
        .as_str()
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase)
        .ok_or(Error::BadAnswer("sha256"))
}

impl Manifest {
    fn parse(answer: &[u8]) -> Result<Self, Error> {
        let value: serde_json::Value =
            serde_json::from_slice(answer).map_err(|_| Error::BadAnswer("manifest"))?;
        if value["name"] != "guinea" {
            return Err(Error::BadAnswer("manifest name"));
        }
        let version = value["version"]
            .as_str()
            .and_then(Version::parse)
            .ok_or(Error::BadAnswer("manifest version"))?;
        Ok(Self { version, value })
    }

    /// The archive and the files in it for `target`.
    fn target(&self, target: &str, extension: &str) -> Result<(Entry, Vec<Entry>), Error> {
        let data = &self.value["targets"][target];
        if data.is_null() {
            return Err(Error::NoBuild);
        }
        // The name is made here, not taken from the answer: it goes into a URL.
        let name = format!("guinea-{}-{target}{extension}", self.version);
        if data["archive"] != name.as_str() {
            return Err(Error::BadAnswer("archive name"));
        }
        let files = data["contents"]
            .as_object()
            .ok_or(Error::BadAnswer("contents"))?
            .iter()
            .map(|(name, value)| {
                Ok(Entry {
                    name: name.clone(),
                    sha256: sha(value)?,
                })
            })
            .collect::<Result<Vec<_>, Error>>()?;
        Ok((
            Entry {
                name,
                sha256: sha(data)?,
            },
            files,
        ))
    }
}

pub(crate) fn manifest(fetch: &dyn Fetch) -> Result<Manifest, Error> {
    let url = format!("{REPOSITORY}/releases/latest/download/release-manifest.json");
    Manifest::parse(&fetch.get(&url, 1024 * 1024, false)?)
}

/// What an update is doing, for the terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Downloading(Version),
    Checking,
    Replacing,
}

/// Updates the unpacked release `program` belongs to. Files are written
/// only beside it, and it is either wholly the new version afterwards or
/// unchanged. Returns the version now installed (the current one when
/// nothing newer is out).
pub fn update(
    program: &Path,
    fetch: &dyn Fetch,
    say: &mut dyn FnMut(Step),
) -> Result<Version, Error> {
    let (target, extension) = TARGET.ok_or(Error::NoBuild)?;
    update_with(
        program,
        (target, extension),
        Version::current(),
        fetch,
        say,
        &printed_version,
    )
}

/// What `program --version` prints. A file just written can be busy for a
/// moment (a virus scanner, or a process forked meanwhile): try again.
fn printed_version(program: &Path) -> Result<String, Error> {
    let mut tries = 0;
    let output = loop {
        let result = Command::new(program)
            .arg("--version")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output();
        match result {
            Err(error)
                if tries < 20
                    && matches!(
                        error.kind(),
                        std::io::ErrorKind::ExecutableFileBusy | std::io::ErrorKind::ResourceBusy
                    ) =>
            {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            other => break other.map_err(|error| Error::DoesNotStart(error.to_string()))?,
        }
    };
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn update_with(
    program: &Path,
    (target, extension): (&str, &str),
    current: Version,
    fetch: &dyn Fetch,
    say: &mut dyn FnMut(Step),
    start: &dyn Fn(&Path) -> Result<String, Error>,
) -> Result<Version, Error> {
    let folder = program.parent().ok_or(Error::NotSupported)?;
    let manifest = manifest(fetch)?;
    let version = manifest.version;
    if version <= current {
        return Ok(current);
    }
    let (archive, contents) = manifest.target(target, extension)?;
    // Before the download: can this folder be written at all?
    drop(stage(folder, b"", None)?);
    say(Step::Downloading(version));
    let url = format!("{REPOSITORY}/releases/download/v{version}/{}", archive.name);
    let data = fetch.get(&url, MAX_ARCHIVE, true)?;
    say(Step::Checking);
    if digest(&data) != archive.sha256 {
        return Err(Error::Checksum(archive.name));
    }
    let root = format!("{}/", archive.name.trim_end_matches(extension));
    let mut files: BTreeMap<String, Vec<u8>> = unpack::files(&archive.name, &data)?
        .into_iter()
        .filter_map(|(path, bytes)| Some((path.strip_prefix(&root)?.to_string(), bytes)))
        .collect();
    drop(data);
    let main = format!("guinea{extension}", extension = exe_of(extension));
    let mut staged = Vec::new();
    for (name, to) in replaced(program, &main, &contents) {
        let bytes = files
            .remove(&name)
            .ok_or(Error::BadAnswer("a file is missing"))?;
        if contents
            .iter()
            .find(|entry| entry.name == name)
            .is_none_or(|entry| entry.sha256 != digest(&bytes))
        {
            return Err(Error::Checksum(name));
        }
        let mode = fs::metadata(&to).ok().map(|m| m.permissions());
        staged.push((stage(folder, &bytes, mode)?, to));
    }
    let (new, _) = staged.first().ok_or(Error::BadAnswer("no program"))?;
    let printed = start(new)?;
    if printed != format!("guinea {version}") {
        return Err(Error::DoesNotStart(format!("--version: {printed:?}")));
    }
    say(Step::Replacing);
    swap(staged, current)?;
    clean_up(program);
    Ok(version)
}

fn exe_of(extension: &str) -> &'static str {
    if extension == ".zip" { ".exe" } else { "" }
}

/// The archive's files to put in place and where, the program first. Its
/// Agent and MCP programs are replaced where they lie beside it (they speak
/// the editor's protocol), and the texts only in a folder that holds the
/// whole archive: elsewhere a `README.md` or `LICENSE` is not ours.
fn replaced(program: &Path, main: &str, contents: &[Entry]) -> Vec<(String, PathBuf)> {
    let folder = program.parent().unwrap_or(Path::new("."));
    let mut out = vec![(main.to_string(), program.to_path_buf())];
    let here = |name: &str| {
        let path = folder.join(name);
        let file = fs::symlink_metadata(&path).is_ok_and(|m| m.is_file());
        (file && path != program).then_some(path)
    };
    let others: Vec<&str> = contents
        .iter()
        .map(|entry| entry.name.as_str())
        .filter(|name| *name != main && !name.contains(['/', '\\']))
        .collect();
    let whole = others.iter().all(|name| here(name).is_some());
    for name in others {
        if (whole || name.starts_with("guineanote-"))
            && let Some(path) = here(name)
        {
            out.push((name.to_string(), path));
        }
    }
    out
}

/// A new file in `folder` under a temporary name, on disk and closed.
fn stage(folder: &Path, bytes: &[u8], mode: Option<fs::Permissions>) -> Result<TempPath, Error> {
    use std::io::ErrorKind::{PermissionDenied, ReadOnlyFilesystem};
    let mut file = tempfile::Builder::new()
        .prefix(".guinea-update-")
        .suffix(EXE)
        .tempfile_in(folder)
        .map_err(|error| match error.kind() {
            PermissionDenied | ReadOnlyFilesystem => Error::NotWritable(folder.to_path_buf()),
            _ => error.into(),
        })?;
    file.write_all(bytes)?;
    if let Some(mode) = mode.filter(|mode| !mode.readonly()) {
        fs::set_permissions(file.path(), mode)?;
    }
    file.as_file().sync_all()?;
    // Closed before the program is started: Linux refuses to run a file
    // that is open for writing.
    Ok(file.into_temp_path())
}

/// A name for the replaced `path` that nothing has yet. A running program
/// can be renamed on Windows, but not deleted or overwritten.
fn old_name(path: &Path, version: Version) -> PathBuf {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    (0..)
        .map(|n| {
            let count = if n == 0 {
                String::new()
            } else {
                format!("-{n}")
            };
            path.with_file_name(format!("{name}.{version}{count}{OLD}"))
        })
        .find(|old| fs::symlink_metadata(old).is_err())
        .expect("an unused name")
}

/// Puts every staged file in place, or none: when one step fails, the files
/// already replaced get their old content back.
fn swap(staged: Vec<(TempPath, PathBuf)>, current: Version) -> Result<(), Error> {
    let mut done: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (new, to) in staged {
        let old = old_name(&to, current);
        let result = fs::rename(&to, &old).and_then(|()| {
            done.push((old, to.clone()));
            new.persist(&to).map_err(|error| error.error)
        });
        if let Err(error) = result {
            for (old, to) in done.into_iter().rev() {
                let _ = fs::rename(old, to);
            }
            return Err(error.into());
        }
    }
    Ok(())
}

/// Deletes programs an update replaced. On Windows the one that ran the
/// update is still in use then, so the next start calls this again.
pub fn clean_up(program: &Path) {
    let (Some(folder), Some(program)) = (program.parent(), program.file_name()) else {
        return;
    };
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    let program = program.to_string_lossy();
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name();
        let Some(rest) = name.to_str().and_then(|name| name.strip_suffix(OLD)) else {
            continue;
        };
        let ours = [
            &*program,
            "guineanote-agent",
            "guineanote-agent.exe",
            "guineanote-mcp",
            "guineanote-mcp.exe",
            "README.md",
            "LICENSE",
            "THIRD_PARTY_NOTICES.txt",
        ]
        .iter()
        .filter_map(|name| rest.strip_prefix(name)?.strip_prefix('.'))
        .any(|version| {
            let (version, count) = version.split_once('-').unwrap_or((version, "0"));
            Version::parse(version).is_some() && count.bytes().all(|b| b.is_ascii_digit())
        });
        if ours {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const NEW: Version = Version(9, 8, 7);
    const OLD_VERSION: Version = Version(0, 4, 3);
    const TEXTS: [&str; 3] = ["LICENSE", "README.md", "THIRD_PARTY_NOTICES.txt"];

    fn deflate(bytes: &[u8]) -> Vec<u8> {
        let mut out = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
        out.write_all(bytes).unwrap();
        out.finish().unwrap()
    }

    /// A zip as Python's `zipfile` writes it, without the CRC (the SHA-256
    /// covers the content).
    fn pack_zip(files: &[(String, Vec<u8>)]) -> Vec<u8> {
        let (mut out, mut central) = (Vec::new(), Vec::new());
        for (name, bytes) in files {
            let packed = deflate(bytes);
            let at = out.len() as u32;
            let sizes = [
                0u32.to_le_bytes(),
                (packed.len() as u32).to_le_bytes(),
                (bytes.len() as u32).to_le_bytes(),
            ]
            .concat();
            let name_len = (name.len() as u16).to_le_bytes();
            out.extend(b"PK\x03\x04\x14\0\0\0\x08\0\0\0\0\0");
            out.extend(&sizes);
            out.extend(name_len);
            out.extend([0, 0]);
            out.extend(name.as_bytes());
            out.extend(&packed);
            central.extend(b"PK\x01\x02\x14\x03\x14\0\0\0\x08\0\0\0\0\0");
            central.extend(&sizes);
            central.extend(name_len);
            central.extend([0; 12]);
            central.extend(at.to_le_bytes());
            central.extend(name.as_bytes());
        }
        let (at, count) = (out.len() as u32, (files.len() as u16).to_le_bytes());
        out.extend(&central);
        out.extend(b"PK\x05\x06\0\0\0\0");
        out.extend([count, count].concat());
        out.extend((central.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    fn pack_tar_gz(folder: &str, files: &[(String, Vec<u8>)]) -> Vec<u8> {
        let mut tar = Vec::new();
        let mut member = |name: &str, kind: u8, bytes: &[u8]| {
            let mut header = [0u8; 512];
            header[..name.len()].copy_from_slice(name.as_bytes());
            header[124..135].copy_from_slice(format!("{:011o}", bytes.len()).as_bytes());
            header[156] = kind;
            header[257..263].copy_from_slice(b"ustar\0");
            tar.extend(header);
            tar.extend(bytes);
            tar.resize(tar.len().div_ceil(512) * 512, 0);
        };
        member(folder, b'5', b"");
        for (name, bytes) in files {
            member(name, b'0', bytes);
        }
        tar.extend([0; 1024]);
        let mut out = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        out.write_all(&tar).unwrap();
        out.finish().unwrap()
    }

    struct Release {
        manifest: String,
        archive: Vec<u8>,
        asked: RefCell<Vec<String>>,
    }

    impl Release {
        fn new(target: (&str, &str), change: impl Fn(&str, &mut Vec<u8>)) -> Self {
            let exe = exe_of(target.1);
            let folder = format!("guinea-{NEW}-{}", target.0);
            let names = ["guinea", "guineanote-agent", "guineanote-mcp"]
                .map(|n| format!("{n}{exe}"))
                .into_iter()
                .chain(TEXTS.map(String::from));
            let mut contents = serde_json::Map::new();
            let files: Vec<_> = names
                .map(|name| {
                    let mut bytes = format!("new {name} ").repeat(2000).into_bytes();
                    let sha = digest(&bytes);
                    contents.insert(name.clone(), serde_json::json!({"sha256": sha}));
                    change(&name, &mut bytes);
                    (format!("{folder}/{name}"), bytes)
                })
                .collect();
            let archive = if target.1 == ".zip" {
                pack_zip(&files)
            } else {
                pack_tar_gz(&folder, &files)
            };
            let manifest = serde_json::json!({
                "name": "guinea", "version": NEW.to_string(),
                "targets": {target.0: {
                    "archive": format!("{folder}{}", target.1),
                    "sha256": digest(&archive), "contents": contents,
                }},
            });
            Self {
                manifest: manifest.to_string(),
                archive,
                asked: RefCell::default(),
            }
        }
    }

    impl Fetch for Release {
        fn get(&self, url: &str, _: u64, _: bool) -> Result<Vec<u8>, Error> {
            self.asked.borrow_mut().push(url.to_string());
            Ok(if url.ends_with("release-manifest.json") {
                self.manifest.clone().into_bytes()
            } else {
                self.archive.clone()
            })
        }
    }

    const TARGETS: [(&str, &str); 2] = [
        ("x86_64-pc-windows-msvc", ".zip"),
        ("x86_64-unknown-linux-musl", ".tar.gz"),
    ];

    fn installed(folder: &Path, names: &[String]) {
        for name in names {
            fs::write(folder.join(name), format!("old {name}")).unwrap();
        }
    }

    fn all_names(exe: &str) -> Vec<String> {
        ["guinea", "guineanote-agent", "guineanote-mcp"]
            .map(|n| format!("{n}{exe}"))
            .into_iter()
            .chain(TEXTS.map(String::from))
            .collect()
    }

    fn run(program: &Path, target: (&str, &str), release: &Release) -> Result<Version, Error> {
        update_with(program, target, OLD_VERSION, release, &mut |_| {}, &|new| {
            assert!(fs::read(new).unwrap().starts_with(b"new guinea"));
            Ok(format!("guinea {NEW}"))
        })
    }

    /// Every file of `folder` by name.
    fn listing(folder: &Path) -> BTreeMap<String, String> {
        fs::read_dir(folder)
            .unwrap()
            .map(|e| {
                let e = e.unwrap();
                let text = fs::read_to_string(e.path()).unwrap();
                let text: String = text.chars().take(9).collect();
                (e.file_name().into_string().unwrap(), text)
            })
            .collect()
    }

    #[test]
    fn a_whole_release_folder_is_replaced_and_nothing_is_left_behind() {
        for target in TARGETS {
            let dir = tempfile::tempdir().unwrap();
            let names = all_names(exe_of(target.1));
            installed(dir.path(), &names);
            fs::write(dir.path().join("notes.md"), "mine").unwrap();
            let release = Release::new(target, |_, _| {});
            let program = dir.path().join(&names[0]);
            assert_eq!(run(&program, target, &release), Ok(NEW));
            let files = listing(dir.path());
            assert_eq!(files.len(), names.len() + 1, "{files:?}");
            assert!(names.iter().all(|n| files[n].starts_with("new ")));
            assert_eq!(files["notes.md"], "mine");
            assert_eq!(
                release.asked.borrow()[1],
                format!(
                    "{REPOSITORY}/releases/download/v9.8.7/guinea-9.8.7-{}{}",
                    target.0, target.1
                )
            );
        }
    }

    #[test]
    fn a_program_in_a_shared_folder_leaves_the_folders_texts_alone() {
        let target = TARGETS[1];
        let dir = tempfile::tempdir().unwrap();
        installed(
            dir.path(),
            &["gn", "guineanote-mcp", "README.md", "LICENSE"].map(String::from),
        );
        // The program may have another name.
        let release = Release::new(target, |_, _| {});
        assert_eq!(run(&dir.path().join("gn"), target, &release), Ok(NEW));
        let files = listing(dir.path());
        assert_eq!(files.len(), 4, "{files:?}");
        assert!(files["gn"].starts_with("new "));
        assert!(files["guineanote-mcp"].starts_with("new "));
        assert_eq!(files["README.md"], "old READM");
        assert_eq!(files["LICENSE"], "old LICEN");
    }

    #[test]
    fn a_damaged_download_or_a_program_that_does_not_start_changes_nothing() {
        for target in TARGETS {
            let dir = tempfile::tempdir().unwrap();
            let names = all_names(exe_of(target.1));
            installed(dir.path(), &names);
            let before = listing(dir.path());
            let program = dir.path().join(&names[0]);
            // The archive is not the one the manifest names.
            let mut release = Release::new(target, |_, _| {});
            *release.archive.last_mut().unwrap() ^= 1;
            assert!(matches!(
                run(&program, target, &release),
                Err(Error::Checksum(_))
            ));
            // One file in it is not the one the manifest names.
            let release = Release::new(target, |name, bytes| {
                if name.starts_with("guineanote-mcp") {
                    bytes[0] ^= 1;
                }
            });
            assert!(matches!(
                run(&program, target, &release),
                Err(Error::Checksum(name)) if name.starts_with("guineanote-mcp")
            ));
            let release = Release::new(target, |_, _| {});
            for printed in [Ok("guinea 1.0.0".to_string()), Err(Error::NoBuild)] {
                let result = update_with(
                    &program,
                    target,
                    OLD_VERSION,
                    &release,
                    &mut |_| {},
                    &|_| printed.clone(),
                );
                assert!(result.is_err());
            }
            assert_eq!(listing(dir.path()), before);
        }
    }

    #[test]
    fn nothing_is_downloaded_without_a_newer_version_or_a_build() {
        let target = TARGETS[0];
        let release = Release::new(target, |_, _| {});
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("guinea.exe");
        for current in [NEW, Version(10, 0, 0)] {
            let result = update_with(
                &program,
                target,
                current,
                &release,
                &mut |_| {},
                &|_| unreachable!(),
            );
            assert_eq!(result, Ok(current), "never a downgrade");
        }
        assert_eq!(
            run(&program, TARGETS[1], &release),
            Err(Error::NoBuild),
            "a Windows-only release"
        );
        assert_eq!(release.asked.borrow().len(), 3);
    }

    #[test]
    fn a_manifest_cannot_name_another_archive() {
        let bad = br#"{"name":"guinea","version":"9.8.7","targets":{"t":{
            "archive":"../../evil.zip","sha256":"00","contents":{}}}}"#;
        let manifest = Manifest::parse(bad).unwrap();
        assert_eq!(
            manifest.target("t", ".zip"),
            Err(Error::BadAnswer("archive name"))
        );
        assert!(Manifest::parse(b"<html>").is_err());
        assert!(Manifest::parse(br#"{"name":"other","version":"1.0.0"}"#).is_err());
    }

    #[test]
    fn a_failed_swap_puts_every_file_back() {
        let dir = tempfile::tempdir().unwrap();
        installed(dir.path(), &["a", "b"].map(String::from));
        let before = listing(dir.path());
        let first = stage(dir.path(), b"new a", None).unwrap();
        let second = stage(dir.path(), b"new b", None).unwrap();
        fs::remove_file(&second).unwrap();
        let result = swap(
            vec![
                (first, dir.path().join("a")),
                (second, dir.path().join("b")),
            ],
            OLD_VERSION,
        );
        assert!(matches!(result, Err(Error::Io(_))), "{result:?}");
        assert_eq!(listing(dir.path()), before);
    }

    #[test]
    fn a_running_program_is_replaced_and_cleaned_up_after_it_ends() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join(format!("guinea{EXE}"));
        let (source, args): (PathBuf, &[&str]) = if cfg!(windows) {
            let root = std::env::var_os("SystemRoot").unwrap();
            (
                Path::new(&root).join(r"System32\ping.exe"),
                &["-n", "60", "127.0.0.1"],
            )
        } else {
            ("/bin/sleep".into(), &["60"])
        };
        fs::copy(source, &program).unwrap();
        let mut child = (0..100)
            .find_map(|_| {
                // Busy while another test forks with this file still open.
                let child = Command::new(&program)
                    .args(args)
                    .stdout(Stdio::null())
                    .spawn();
                if child.is_err() {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                child.ok()
            })
            .expect("the copied program starts");
        let new = stage(dir.path(), b"new", None).unwrap();
        let result = swap(vec![(new, program.clone())], OLD_VERSION);
        clean_up(&program);
        let replaced = fs::read(&program).unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(result, Ok(()));
        assert_eq!(replaced, b"new");
        // Windows frees the file a moment after the process ends.
        for _ in 0..100 {
            clean_up(&program);
            if fs::read_dir(dir.path()).unwrap().count() == 1 {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!(
            "the replaced program stays: {:?}",
            fs::read_dir(dir.path()).unwrap().collect::<Vec<_>>()
        );
    }

    #[test]
    fn clean_up_deletes_only_what_an_update_left() {
        let dir = tempfile::tempdir().unwrap();
        let program = format!("guinea{EXE}");
        let left = [
            format!("{program}.0.4.3.old"),
            format!("{program}.0.4.3-2.old"),
            "README.md.0.4.3.old".into(),
        ];
        let kept = [
            program.clone(),
            format!("{program}.old"),
            format!("{program}.backup.old"),
            "notes.md.0.4.3.old".into(),
            "0.4.3.old".into(),
        ];
        installed(dir.path(), &left);
        installed(dir.path(), &kept);
        clean_up(&dir.path().join(program));
        let names: Vec<String> = listing(dir.path()).into_keys().collect();
        let mut kept = kept.to_vec();
        kept.sort();
        assert_eq!(names, kept);
    }

    #[cfg(unix)]
    #[test]
    fn the_new_program_keeps_its_mode_and_must_really_start() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let mode = fs::Permissions::from_mode(0o755);
        let script = format!("#!/bin/sh\necho guinea {NEW}\n");
        let new = stage(dir.path(), script.as_bytes(), Some(mode)).unwrap();
        assert_eq!(
            fs::metadata(&new).unwrap().permissions().mode() & 0o777,
            0o755
        );
        assert_eq!(printed_version(&new), Ok(format!("guinea {NEW}")));
        let broken = stage(
            dir.path(),
            b"\x7fELF",
            Some(fs::Permissions::from_mode(0o755)),
        )
        .unwrap();
        assert!(matches!(
            printed_version(&broken),
            Err(Error::DoesNotStart(_))
        ));
    }

    #[test]
    fn a_missing_folder_is_an_error_before_the_download() {
        let target = TARGETS[1];
        let release = Release::new(target, |_, _| {});
        let result = run(Path::new("/no/such/folder/guinea"), target, &release);
        assert!(result.is_err());
        assert_eq!(release.asked.borrow().len(), 1);
    }
}
