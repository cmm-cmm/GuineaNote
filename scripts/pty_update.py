"""Update Guinea Note for real: needs the internet, and downloads the latest
release from GitHub (about 9 MB). Not part of the sequential suites.

    # A build of an older version (its Cargo.toml version lowered), as the
    # release workflow builds it, and one of the latest version:
    GUINEANOTE_OFFICIAL_BUILD=1 cargo build --release --bin guinea
    python -X utf8 scripts/pty_update.py --old OLD/guinea --new NEW/guinea

1. An unpacked release: "Update now" with an unsaved tab open quits,
   downloads, checks and replaces the program and the files beside it, and
   the editor opens again with the tabs, the unsaved text too.
2. `--update` and `--check-update` say what they do; a folder that cannot be
   written is refused before the download (not as root).
3. npm: a global install from a local registry updates itself through
   the launcher, from the editor and with `--update`; `npx` and a project's
   node_modules are only told the command. The version check itself still
   asks the public registry, so NEW must be the version npm has.
4. npm on Windows while another Guinea Note runs (as an MCP server): npm
   cannot replace the program then; the old version must stay usable.
Everything happens in temporary folders.
"""
import argparse
import base64
import hashlib
import http.server
import json
import os
import re
import shutil
import subprocess
import tarfile
import tempfile
import threading
import time
from pathlib import Path

from pty_smoke import ROOT, Session

EXE = ".exe" if os.name == "nt" else ""
NPM = shutil.which("npm") or "npm"
NPX = shutil.which("npx") or "npx"
SUFFIX = "win32-x64" if os.name == "nt" else "linux-x64"
CTRL_Q = "\x11"
MCP = f"guineanote-mcp{EXE}"


def version(binary, *before):
    out = subprocess.run([*before, str(binary), "--version"], capture_output=True, text=True, check=True).stdout
    return out.split()[-1]


def run(command, env=None, **options):
    result = subprocess.run([str(c) for c in command], capture_output=True, text=True, encoding="utf-8",
                            env={**os.environ, **(env or {})}, **options)
    return result.returncode, result.stdout + result.stderr


def update_in_editor(command, folder, new, before_enter, keeps_tabs=True):
    """Unsaved tab + saved file, F2 check-update, Enter, Enter: all back."""
    note = folder / "ghi chú.txt"
    note.write_text("đã lưu\n", encoding="utf-8")
    prefs = folder / "preferences.toml"
    prefs.write_text('language = "vi"\n', encoding="utf-8")
    ui = Session([*map(str, command), str(note)], preferences_path=prefs, hot_exit=True,
                 env={"GUINEANOTE_UPDATE_CHECK": "0", **before_enter})
    try:
        ui.wait("đã lưu")
        ui.write("\x0e")
        ui.write("chưa lưu 漢字")
        ui.write("\x1bOQcheck-update\r")
        ui.wait(f"{new} · đã có bản mới", 30)
        ui.write("\r")
        ui.wait("Nhấn Enter để mở lại", 180)
        log = "\n".join(ui.screen.display)
        assert f"→ {new}" in log, log
        ui.write("\r")
        ui.wait("1 chưa lưu", 20)
        if keeps_tabs:
            ui.wait("2/2")
        else:
            ui.write("\x1b[17~")  # F6: 0.4.3 opens on the file named again.
        ui.wait("chưa lưu 漢字")
        ui.write(CTRL_Q)
        ui.wait("CHILD_EXIT=0")
        # npm changes two console modes on Windows and leaves them so, as any
        # `npm install` does: escape-sequence output on (4), mouse input off
        # (16; the editor turns it on itself). The rest must be as before.
        changed = re.search(rb"TERM_STATE_MISMATCH \[(\d+), (\d+)\] \[(\d+), (\d+)\]", ui.output)
        if changed:
            before_in, before_out, after_in, after_out = map(int, changed.groups())
            assert before_in & ~16 == after_in & ~16 and before_out | 4 == after_out | 4, changed[0]
        else:
            assert b"TERM_STATE_OK" in ui.output, ui.output[-300:]
    finally:
        (ROOT / "target" / "pty-update.log").write_bytes(ui.output)
        ui.close()
    assert note.read_text(encoding="utf-8") == "đã lưu\n"


def archive(old, new, results):
    with tempfile.TemporaryDirectory(prefix="guinea update ") as directory:
        folder = Path(directory) / "bản tải về"
        folder.mkdir()
        program = folder / f"guinea{EXE}"
        shutil.copy2(old, program)
        shutil.copy2(old, folder / MCP)
        (folder / "README.md").write_text("mine", encoding="utf-8")
        data = Path(directory) / "data"
        data.mkdir()
        update_in_editor([program], data, new, {}, keeps_tabs=new != "0.4.3")
        assert version(program) == new
        assert version(folder / MCP) == new
        assert (folder / "README.md").read_text(encoding="utf-8") == "mine"
        left = sorted(p.name for p in folder.iterdir() if not p.name.endswith(".old"))
        assert left == sorted([program.name, MCP, "README.md"]), left
        if os.name != "nt":
            assert not list(folder.glob("*.old"))
        results.append({"case": "archive-from-editor", "ok": True})

        shutil.copy2(old, program)
        english = {"GUINEANOTE_PREFERENCES": str(data / "en" / "preferences.toml")}
        code, out = run([program, "--check-update"], english)
        assert code == 0 and f"Guinea Note {new} is out" in out and "guinea --update" in out, out
        if os.name != "nt" and os.geteuid() != 0:
            folder.chmod(0o555)
            code, out = run([program, "--update"], english)
            folder.chmod(0o755)
            assert code == 1 and "cannot be written" in out and "Downloading" not in out, out
        code, out = run([program, "--update"], english)
        assert code == 0 and f"→ {new}" in out, out
        assert version(program) == new
        results.append({"case": "archive-command-line", "ok": True})


def tarball(path, manifest, files):
    with tempfile.TemporaryDirectory() as directory:
        package = Path(directory) / "package"
        for name, source in files.items():
            (package / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(source, package / name)
        (package / "package.json").write_text(json.dumps(manifest), encoding="utf-8")
        with tarfile.open(path, "w:gz") as archive:
            archive.add(package, "package")


def registry(folder, builds):
    """The three packages at each version, as scripts/release/npm.py makes
    them, behind a local npm registry; the last version is `latest`."""
    launcher = ROOT / "packaging/npm/guinea-note/bin/guinea.js"
    platform = f"@cmm_cmm/guinea-note-{SUFFIX}"
    system, cpu = SUFFIX.split("-")
    packages = {"guinea-note": {}, platform: {}}
    for number, binary in builds.items():
        for name, manifest, files in [
            (platform, {"os": [system], "cpu": [cpu]}, {f"bin/guinea{EXE}": binary}),
            ("guinea-note", {"bin": {"guinea": "bin/guinea.js"}, "optionalDependencies": {platform: number}},
             {"bin/guinea.js": launcher}),
        ]:
            packages[name][number] = {"name": name, "version": number, **manifest}
            tarball(folder / f"{name.split('/')[-1]}-{number}.tgz", packages[name][number], files)

    class Handler(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            path = self.path.lstrip("/").replace("%2f", "/").replace("%2F", "/")
            base = f"http://127.0.0.1:{self.server.server_port}"
            if path.endswith(".tgz"):
                body = (folder / path).read_bytes()
            elif path in packages:
                body = json.dumps({"name": path, "dist-tags": {"latest": list(builds)[-1]}, "versions": {
                    number: {**manifest, "dist": {
                        "tarball": f"{base}/{path.split('/')[-1]}-{number}.tgz",
                        "integrity": "sha512-" + base64.b64encode(hashlib.sha512(
                            (folder / f"{path.split('/')[-1]}-{number}.tgz").read_bytes()).digest()).decode()}}
                    for number, manifest in packages[path].items()}}).encode()
            else:
                self.send_error(404)
                return
            self.send_response(200)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_):
            pass

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


def npm(old, new, builds, results):
    with tempfile.TemporaryDirectory(prefix="guinea npm ") as directory:
        root = Path(directory)
        packages, prefix, data, project = (root / n for n in ["registry", "my prefix", "data", "project"])
        for folder in [packages, data, project]:
            folder.mkdir()
        server = registry(packages, builds)
        env = {"npm_config_registry": f"http://127.0.0.1:{server.server_port}/",
               "npm_config_cache": str(root / "cache"), "npm_config_userconfig": str(root / "npmrc"),
               # A prefix of the user's own must not send the update elsewhere.
               "NPM_CONFIG_PREFIX": str(root / "elsewhere"),
               "no_proxy": "127.0.0.1", "GUINEANOTE_PREFERENCES": str(data / "en.toml")}
        install = [NPM, "install", "--global", "--prefix", prefix, f"guinea-note@{old}"]
        program = prefix / "guinea.cmd" if os.name == "nt" else prefix / "bin" / "guinea"
        code, out = run(install, env, cwd=root)
        assert code == 0 and version(program) == old, out
        editor = {k: v for k, v in env.items() if k != "GUINEANOTE_PREFERENCES"}
        update_in_editor([program], data, new, editor)
        assert version(program) == new
        results.append({"case": "npm-from-editor", "ok": True})

        code, out = run(install, env, cwd=root)
        assert code == 0 and version(program) == old, out
        code, out = run([program, "--update"], env, cwd=root)
        assert code == 0 and f"Updated Guinea Note {old} → {new}" in out, out
        assert version(program) == new
        code, out = run([program, "--update"], env, cwd=root)
        assert code == 0 and "is the latest version" in out, out
        results.append({"case": "npm-command-line", "ok": True})

        # npm fails: the old version stays and the message says what to do.
        run(install, env, cwd=root)
        code, out = run([program, "--update"], {**env, "npm_config_registry": "http://127.0.0.1:1/",
                                                "npm_config_fetch_retries": "0"}, cwd=root)
        assert code == 1 and "npm did not update it" in out and version(program) == old, out
        results.append({"case": "npm-failure", "ok": True})

        if os.name == "nt":
            server_process = subprocess.Popen([str(program), "--mcp"], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL)
            time.sleep(2)
            code, out = run([program, "--update"], env, cwd=root)
            print(out)
            server_process.stdin.close()
            server_process.wait(timeout=20)
            assert version(program) == (new if code == 0 else old), out
            results.append({"case": "npm-while-running", "ok": True, "updated": code == 0})

        run([NPM, "init", "-y"], env, cwd=project)
        run([NPM, "install", f"guinea-note@{old}"], env, cwd=project)
        code, out = run([project / "node_modules/.bin" / ("guinea.cmd" if os.name == "nt" else "guinea"), "--update"], env, cwd=project)
        assert code == 1 and "npm install guinea-note@latest" in out, out
        code, out = run([NPX, "--yes", f"guinea-note@{old}", "--check-update"], env, cwd=root)
        assert code == 0 and "npx guinea-note@latest" in out, out
        results.append({"case": "npm-project-and-npx", "ok": True})
        server.shutdown()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--old", type=Path, required=True)
    parser.add_argument("--new", type=Path, help="also check npm, with this build as the new version")
    args = parser.parse_args()
    old = version(args.old)
    code, out = run([args.old, "--check-update"], {"GUINEANOTE_PREFERENCES": str(ROOT / "target" / "none.toml")})
    found = re.search(r"Guinea Note (\S+) is out", out)
    assert code == 0 and found, f"--old must be older than the latest release: {out}"
    results = []
    archive(args.old.resolve(), found[1], results)
    if args.new:
        new = version(args.new)
        npm(old, new, {old: args.old.resolve(), new: args.new.resolve()}, results)
    print(json.dumps(results, indent=2))


if __name__ == "__main__":
    main()
