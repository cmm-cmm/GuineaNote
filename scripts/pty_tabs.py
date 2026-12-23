"""Native tab controls, overflow picker, saves, close safety and UI latency.
Only owned temporary files/preferences change. Run after cargo build --release.
"""
import json
import os
from pathlib import Path
import tempfile
from pty_smoke import ROOT, Session
from pty_responsiveness import action, RESULTS
from tui_preview import snapshot

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")


def click(session, label, row_text):
    row, line = next((i, line) for i, line in enumerate(session.screen.display) if row_text in line)
    column = line.index(label) + 1
    return f"\x1b[<0;{column+1};{row+1}M\x1b[<0;{column+1};{row+1}m"


def close_label(session, name):
    mark = " x "
    header = next(i for i, line in enumerate(session.screen.display) if "Tabs " in line)
    row = header + 2
    line = session.screen.display[row]
    column = line.index(mark, line.index(name)) + 1
    return f"\x1b[<0;{column+1};{row+1}M\x1b[<0;{column+1};{row+1}m"


def capture(session, name):
    session.read(.12)
    snapshot(session, name)


def right_click(session, name):
    header = next(i for i, line in enumerate(session.screen.display) if "Tabs " in line)
    row = header + 2
    column = session.screen.display[row].index(name) + 1
    return f"\x1b[<2;{column+1};{row+1}M\x1b[<2;{column+1};{row+1}m"


def close_several(root):
    """The tab menu (right-click, Alt+Shift+W) and closing several tabs."""
    paths = [root / f"many{i}.txt" for i in range(1, 8)]
    for path in paths:
        path.write_text(path.stem, encoding="utf-8")
    session = Session([str(BINARY), *map(str, paths)], colors=True)
    try:
        session.resize(42, 148)
        session.wait("Tabs 7/7")
        session.wait("many7")
        action(session, "tabs:menu-right-click", right_click(session, "many5.txt"), "Close tabs to the right")
        capture(session, "tab-menu")
        action(session, "tabs:close-right", "4", "Tabs 5/5")
        session.wait("Closed 2 tabs")
        # Two unsaved tabs: the question comes before anything closes.
        for tab in "24":
            session.send(f"\x1b{tab}")
            session.wait(f"Tabs {tab}/5")
            session.send("dirty ")
            session.wait("MODIFIED")
        session.send("\x1b5")
        session.wait("Tabs 5/5")
        action(session, "tabs:menu-key", "\x1bW", "4 tabs · 2 unsaved")
        action(session, "tabs:close-left-asks", "3", "Close 4 tabs to the left?")
        capture(session, "tab-close-several")
        session.send("\x1b")
        session.wait_until(lambda lines: "UNSAVED CHANGES" not in "\n".join(lines))
        assert "Tabs 5/5" in "\n".join(session.screen.display)
        session.command("close-left")
        session.wait("Close 4 tabs to the left?")
        action(session, "tabs:close-left-keep", "k", "Tabs 3/3")
        session.wait("kept 2 unsaved")
        session.command("close-others")
        session.wait("Close 2 other tabs?")
        session.send("s")
        session.wait("Tabs 1/1")
        session.wait("many5")
        session.command("close-all")
        session.wait("New buffer")
        session.send("\x11")
        session.wait("CHILD_EXIT=0")
        for path in paths:
            edited = path.stem in ("many2", "many4")
            assert path.read_text(encoding="utf-8") == ("dirty " if edited else "") + path.stem
    finally:
        (ROOT / "target/pty-close-several.log").write_bytes(session.output)


def main():
    with tempfile.TemporaryDirectory(prefix="guineanote-tabs-") as directory:
        root = Path(directory)
        paths = [root / name for name in ["alpha.txt", "beta.txt"] + [f"file{i:02}.txt" for i in range(2, 12)]]
        originals = {path: f"original-{path.stem}" for path in paths}
        for path, content in originals.items():
            path.write_bytes(content.encode())
        session = Session([str(BINARY), *map(str, paths)], colors=True)
        try:
            session.resize(42, 148)
            session.wait("Tabs 12/12")
            session.wait("original-file11")
            capture(session, "tab-toolbar-overflow")
            action(session, "tabs:mouse-new", click(session, " + New ", "Tabs "), "Tabs 13/13")
            session.send("draft Việt 👩‍💻")
            session.wait("MODIFIED")
            capture(session, "tab-dirty-document")
            action(session, "tabs:mouse-save-prompt", click(session, " Save ", "Tabs "), "File name ›")
            saved = root / "draft.txt"
            action(session, "tabs:save-feedback", "\x15"+str(saved)+"\r", lambda s: "Saving " in s or "● Saved" in s)
            session.wait_file(saved, "draft Việt 👩‍💻")
            session.wait("● Saved")
            action(session, "tabs:mouse-previous", click(session, " < ", "Tabs "), "Tabs 12/13")
            action(session, "tabs:mouse-next", click(session, " > ", "Tabs "), "Tabs 13/13")
            action(session, "tabs:individual-close", close_label(session, "draft.txt"), "Tabs 12/12")
            assert saved.read_bytes() == "draft Việt 👩‍💻".encode()

            action(session, "tabs:mouse-all", click(session, " All F12 ", "Tabs "), "OPEN TABS · Ctrl+P")
            capture(session, "tab-manager-all")
            action(session, "tabs:filter-alpha", "alpha", "› alpha│")
            action(session, "tabs:activate-alpha", "\r", "Tabs 1/12")
            session.send("dirty ")
            session.wait("MODIFIED")
            session.send("\x10")
            session.wait("OPEN TABS")
            session.send("beta\r")
            session.wait("Tabs 2/12")
            action(session, "tabs:inactive-dirty-close", close_label(session, "alpha.txt"), "If you don't save")
            capture(session, "tab-close-confirmation")
            action(session, "tabs:cancel-dirty-close", "n", lambda s: "UNSAVED CHANGES" not in s)
            assert "Tabs 2/12" in "\n".join(session.screen.display)
            assert paths[0].read_text(encoding="utf-8") == originals[paths[0]]
            session.send(close_label(session, "alpha.txt"))
            session.wait("If you don't save")
            action(session, "tabs:confirm-inactive-close", "y", "Tabs 1/11")

            action(session, "tabs:manager-open", "\x10", "OPEN TABS · Ctrl+P")
            action(session, "tabs:filter-hidden-tab", "file10", "› file10│")
            capture(session, "tab-manager-filtered")
            action(session, "tabs:mouse-switch-hidden", click(session, " Switch ", " Switch "), "Tabs 10/11")
            session.wait("original-file10")
            session.command("review-tab")
            session.wait("Tabs 12/12")
            session.send("\x10")
            session.wait("OPEN TABS")
            session.send("[Review]")
            session.wait("1 matching")
            action(session, "tabs:close-review-from-list", "\x17", "Tabs 10/11")
            session.wait("original-file10")
            # Closing the active linked review returns to its source.
            for count in range(11, 1, -1):
                action(session, f"tabs:close-clean-{count}", "\x17", lambda s, count=count: f"/{count-1}" in next(line for line in s.splitlines() if "Tabs " in line))
            session.send("\x17")
            session.wait("Tabs 1/1")
            session.wait("New buffer")
            session.send("\x1b[20~")
            session.wait("SETTINGS")
            session.send("v\r")
            session.wait("Thẻ 1/1")
            session.send("\x10")
            session.wait("QUẢN LÝ THẺ · Ctrl+P")
            capture(session, "tab-manager-vi")
            session.send("\x1b")
            session.wait_until(lambda lines: "QUẢN LÝ THẺ" not in "\n".join(lines))
            session.send("\x11")
            session.wait("TERM_STATE_OK")
            session.wait("CHILD_EXIT=0")
            for path, content in originals.items():
                assert path.read_bytes() == content.encode()
            close_several(root)
            report = {"sample_count": len(RESULTS), "max_ms": max(r["ms"] for r in RESULTS), "samples": RESULTS, "failures": [r for r in RESULTS if r["ms"] > 50]}
            (ROOT / "target/tab-responsiveness.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
            print(json.dumps({k:v for k,v in report.items() if k != "samples"}, indent=2))
            assert not report["failures"], "Tab response budget exceeded"
            print("PASS: mouse new/save/switch/close, overflow filter, dirty cancel, review close, last blank, tab menu, close several with unsaved kept or saved, VI/EN, disk integrity")
        finally:
            (ROOT / "target/pty-tabs.log").write_bytes(session.output)
            session.close()


if __name__ == "__main__":
    main()
