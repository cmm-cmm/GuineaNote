"""Type-ahead and cancel during background jobs (research 09, P1/P5): keys typed while a
~9 MiB file opens, and while a whole-file sort runs on the worker, must all
land in order instead of being dropped; Ctrl+Q behind Ctrl+S waits for the
save. Saves and checks exact bytes.
Only owned temporary files/preferences change. Run after cargo build --release.
"""
import json
import os
from pathlib import Path
import tempfile
import time
from pty_smoke import ROOT, Session

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")
F2 = "\x1bOQ"
CTRL_S, CTRL_Q, END = "\x13", "\x11", "\x1b[F"
QUEUED = "typing is queued"
QUITS = "Quits when"


def watch(ui, *texts):
    """Record which status texts ever appear on the rendered screen.

    Ratatui writes only the cells that changed, so a message sharing
    characters with the previous status line (here the opened path) is
    never contiguous in the raw byte stream. Check every rendered state
    instead of searching ui.output."""
    seen = set()
    feed = ui.stream.feed

    def tracked(data):
        feed(data)
        screen = "\n".join(ui.screen.display)
        seen.update(text for text in texts if text in screen)

    ui.stream.feed = tracked
    return seen


def saved(ui, path, expected):
    ui.send(CTRL_S)
    # The disk commit precedes the editor's save receipt, so the file is read
    # only after it: on Windows, reading while the save replaces the file is
    # refused (access denied) and could make the replace itself fail. Quit is
    # accepted only once the editor owns the receipt (as in pty_recovery.py).
    ui.wait("● Saved", timeout=20)
    data = path.read_bytes()
    assert data == expected, f"saved {len(data)} bytes, head {data[:80]!r}"


def quit(ui):
    ui.send(CTRL_Q)
    ui.wait("TERM_STATE_OK", timeout=20)
    ui.wait("CHILD_EXIT=0")
    ui.close()


def during_open(root, round_):
    path = root / f"open-{round_}.txt"
    body = "dòng é 👩‍💻\r\n" * 380_000  # ~9 MiB, below the prompt
    path.write_bytes(body.encode())
    typed = f"Việt{round_}+ok "
    ui = Session([str(BINARY), str(path)], preferences_path=root / "preferences.toml")
    seen = watch(ui, QUEUED)
    try:
        # Sent before the editor has even finished opening the file.
        ui.send(typed)
        ui.wait("MODIFIED", timeout=30)
        saved(ui, path, (typed + body).encode())
        queued = QUEUED in seen
        quit(ui)
        return queued
    except BaseException:
        ui.close()
        raise


def during_sort(root):
    path = root / "sort.txt"
    lines = [f"line {n:06} ✓" for n in range(150_000, 0, -1)]
    path.write_bytes("\r\n".join(lines).encode())
    ui = Session([str(BINARY), str(path)], preferences_path=root / "preferences.toml")
    seen = watch(ui, QUEUED)
    try:
        ui.wait("line 150000")
        ui.send(F2)
        ui.wait("Command (")
        # The sort runs on the worker; the keys after it arrive mid-job. A
        # whole-document sort leaves the caret (here at the start), then End
        # and the text follow in order.
        ui.send("sort-lines\r" + "head " + END + "+tail Việt")
        ui.wait("MODIFIED", timeout=30)
        rows = sorted(lines)
        rows[0] = "head " + rows[0] + "+tail Việt"
        expected = "\r\n".join(rows)
        saved(ui, path, expected.encode())
        queued = QUEUED in seen
        quit(ui)
        return queued
    except BaseException:
        ui.close()
        raise


def cancel_sort(root, round_):
    """Esc during a large sort frees the UI and leaves the file unchanged.
    Returns False when the sort finished before Esc arrived (then it must be
    a normal, complete sort)."""
    path = root / f"cancel-{round_}.txt"
    lines = [f"dòng {n:06} ✓" for n in range(500_000, 0, -1)]
    original = "\r\n".join(lines).encode()
    path.write_bytes(original)
    ui = Session([str(BINARY), str(path)], preferences_path=root / "preferences.toml")
    try:
        ui.wait("dòng 500000")
        ui.send(F2)
        ui.wait("Command (")
        ui.send("sort-lines\r")
        ui.wait("Esc cancels")
        ui.send("\x1b")
        ui.wait_until(lambda rows: any("Cancelled" in r or "Done" in r for r in rows), timeout=30)
        cancelled = any("Cancelled; the document is unchanged" in r for r in ui.screen.display)
        if cancelled:
            ui.read(1.0)  # the discarded result arrives meanwhile
            assert not any("MODIFIED" in r for r in ui.screen.display)
            assert path.read_bytes() == original
        if cancelled:
            quit(ui)
        else:
            ui.send(CTRL_S)
            ui.wait("● Saved")
            assert path.read_bytes() == "\r\n".join(sorted(lines)).encode()
            quit(ui)
        return cancelled
    except BaseException:
        ui.close()
        raise


def quit_during_save(root, round_):
    """Ctrl+Q right behind Ctrl+S on a ~9 MiB file waits for the save and
    then exits cleanly with the new bytes on disk. Returns whether the Quit
    arrived while the save still ran."""
    path = root / f"quit-{round_}.txt"
    body = "dòng é 👩‍💻\r\n" * 380_000
    path.write_bytes(body.encode())
    ui = Session([str(BINARY), str(path)], preferences_path=root / "preferences.toml")
    seen = watch(ui, QUITS)
    try:
        ui.wait("dòng é")
        ui.send(f"q{round_}")
        ui.wait("MODIFIED")
        ui.send(CTRL_S + CTRL_Q)
        ui.wait("TERM_STATE_OK", timeout=30)
        ui.wait("CHILD_EXIT=0")
        waited = QUITS in seen
        ui.close()
        assert path.read_bytes() == (f"q{round_}" + body).encode()
        return waited
    except BaseException:
        ui.close()
        raise


def main():
    with tempfile.TemporaryDirectory(prefix="guineanote-typeahead-") as directory:
        root = Path(directory)
        opens = [during_open(root, n) for n in range(3)]
        sort = during_sort(root)
        cancels = [cancel_sort(root, n) for n in range(3)]
        quits = [quit_during_save(root, n) for n in range(3)]
    assert any(cancels), "Esc never arrived while the sort ran"
    # Exact bytes prove nothing was lost; the status line proves the input
    # really arrived while a job ran (in at least one round per scenario).
    assert any(opens), "no round typed while the open job ran"
    assert sort, "the typing did not arrive while the sort ran"
    assert any(quits), "Ctrl+Q never arrived while a save ran"
    print(json.dumps({"typeahead": {"open_rounds": len(opens), "open_queued": sum(opens),
                                    "sort_queued": sort, "esc_cancelled": sum(cancels),
                                    "quit_waited_for_save": sum(quits),
                                    "exact_bytes": True}}))


if __name__ == "__main__":
    main()
