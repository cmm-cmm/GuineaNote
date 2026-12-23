"""Local AI answers together with tabs, in a real terminal: a fake server on
127.0.0.1 streams an answer and can hold it halfway. An answer comes back as
the answer of its prompt, in the view it was read in (F8), after Ctrl+Q and
after a killed editor; closing it while it streams, alone or with other tabs,
asks first and stops the server only when it is really closed; closed tabs
stay closed at the next start. Only owned temporary files change. Run after
cargo build --release.
"""
import http.server
import json
import os
import re
import tempfile
import threading
import time
from pathlib import Path

from pty_recovery import crash
from pty_smoke import ROOT, Session

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")
CTRL_Q, CTRL_W, ESC, F8 = "\x11", "\x17", "\x1b", "\x1b[19~"
NEW_PROMPT, RUN_AI, TAB_1, TAB_2 = "\x1bP", "\x1bR", "\x1b1", "\x1b2"
ANSWER = ["# Answer\n\n"] + [f"- line **{n}** of it\n" for n in range(12)]


class Server:
    """Streams ANSWER; before part `hold` it waits for `go`."""

    def __init__(self, hold=None):
        self.go, self.cut = threading.Event(), threading.Event()
        outer = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                self.rfile.read(int(self.headers.get("Content-Length", 0)))
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.end_headers()
                try:
                    for index, part in enumerate(ANSWER):
                        while index == hold and not outer.go.wait(.05):
                            self.send(": waiting")
                        self.send("data: " + json.dumps({"choices": [{"delta": {"content": part}}]}))
                        time.sleep(.01)
                    self.send("data: [DONE]")
                except OSError:
                    outer.cut.set()

            def send(self, line):
                self.wfile.write(f"{line}\n\n".encode())
                self.wfile.flush()

            def log_message(self, *_):
                pass

        self.http = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.http.daemon_threads = True
        threading.Thread(target=self.http.serve_forever, daemon=True).start()


def text(ui):
    return "\n".join(ui.screen.display)


class Editor:
    def __init__(self, root, server):
        self.root, self.ui = root, None
        root.mkdir()
        self.config = root / "config.toml"
        self.config.write_text(
            f'[ai]\nenabled = true\nmodel = "fake"\nendpoint = "http://127.0.0.1:{server.http.server_port}/v1"\n',
            encoding="utf-8")

    def start(self, *files):
        self.ui = Session([str(BINARY), "--language", "en", "--config", str(self.config), *map(str, files)],
                          preferences_path=self.root / "preferences.toml", hot_exit=True)
        self.ui.resize(36, 120)
        self.ui.wait("Guinea Note v")
        self.ui.read(.3)
        return self.ui

    def quit(self):
        self.ui.send(CTRL_Q)
        self.ui.wait("CHILD_EXIT=0")
        self.close()

    def kill(self):
        # Changes of the last second or so are the ones at risk.
        self.ui.read(2.5)
        crash(self.ui, BINARY)
        self.ui = None

    def close(self):
        if self.ui:
            self.ui.close()
        self.ui = None


def ask(ui, until):
    ui.send(NEW_PROMPT)
    ui.wait("NEW AI PROMPT")
    ui.send("1")
    ui.wait("Copy prompt")
    ui.send("my question")
    ui.wait("my question")
    ui.send(RUN_AI)
    ui.wait(until)


def answer_comes_back(editor, _):
    ui = editor.start()
    ask(ui, "done in")
    editor.quit()
    ui = editor.start()
    ui.wait("line 11 of it")
    assert "**11**" not in text(ui), text(ui)
    ui.send(F8)
    ui.wait("**11**")
    editor.quit()
    ui = editor.start()
    ui.wait("**11**")
    ui.send(F8)
    ui.wait("line 11 of it")
    # Sent again from its view: the untouched answer is reused.
    ui.send(RUN_AI)
    ui.wait("done in")
    ui.wait("Tabs 2/2")
    editor.quit()


def killed_halfway(editor, _):
    ui = editor.start()
    ask(ui, "line 3 of it")
    editor.kill()
    ui = editor.start()
    ui.wait("Previous session reopened: 2")
    ui.send(TAB_2)
    ui.wait("line 3 of it")
    assert "AI IS" not in text(ui), text(ui)
    editor.quit()


def close_alone(editor, server):
    ui = editor.start()
    ask(ui, "line 3 of it")
    for keys in (CTRL_W, "\x1bW1"):
        ui.send(keys)
        ui.wait("Close “AI · prompt-1”?")
        ui.send(ESC)
        ui.wait_until(lambda rows: "Close “AI" not in "\n".join(rows))
        ui.read(.4)
        assert not server.cut.is_set(), "the answer goes on after Esc"
    ui.send(CTRL_W)
    ui.wait("Close “AI · prompt-1”?")
    ui.send("d")
    ui.wait("Tabs 1/1")
    assert server.cut.wait(3), "closing the tab stops the server"
    editor.quit()


def close_with_others(editor, server):
    note = editor.root / "note.txt"
    note.write_text("a saved note\n", encoding="utf-8")
    ui = editor.start(note)
    ask(ui, "line 3 of it")
    ui.send(TAB_1)
    ui.wait("a saved note")
    ui.command("close-others")
    ui.wait("Close 2 other tabs?")
    ui.wait("AI · prompt-1 (AI is answering)")
    ui.send(ESC)
    ui.wait_until(lambda rows: "other tabs?" not in "\n".join(rows))
    ui.wait("Tabs 1/3")
    ui.read(.4)
    assert not server.cut.is_set(), "the answer goes on after Esc"
    ui.command("close-others")
    ui.wait("Close 2 other tabs?")
    ui.send("d")
    ui.wait("Tabs 1/1")
    assert server.cut.wait(3), "closing the tab stops the server"
    editor.kill()
    ui = editor.start()
    ui.wait("a saved note")
    ui.read(.5)
    assert re.search(r"Tabs 1/1\b", text(ui)), f"closed tabs came back\n{text(ui)}"
    editor.quit()


def main():
    results = []
    with tempfile.TemporaryDirectory(prefix="guineanote-ai-tabs-") as directory:
        for case, hold in [(answer_comes_back, None), (killed_halfway, 5), (close_alone, 5), (close_with_others, 5)]:
            server = Server(hold)
            editor = Editor(Path(directory) / case.__name__, server)
            try:
                case(editor, server)
                results.append({"case": case.__name__, "ok": True})
            finally:
                editor.close()
                server.http.shutdown()
    print(json.dumps({"ai-tabs": results}, indent=2))


if __name__ == "__main__":
    main()
