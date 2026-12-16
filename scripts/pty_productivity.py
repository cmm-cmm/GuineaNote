"""Word completion and compare of two tabs in a real terminal.

Word completion: in an ~8 MiB file, Ctrl+Space after a prefix opens the
popup; the index is built on a worker, typing narrows the list, Down and
Enter insert a word. Compare: two ~5 MiB files with 30 changed lines are
compared with F2 compare-tabs; n / p move between changes and Enter opens the
line in its tab.

Every key's visible feedback is timed from key to fresh screen and fails
above 50 ms; worker completions (index, compare) are printed
separately. Source files must be unchanged. Run after cargo build --release.
"""
import os
import re
from pathlib import Path
import statistics
import tempfile
import time
from pty_smoke import ROOT, Session

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")
F2, DOWN = "\x1bOQ", "\x1b[B"
CTRL_END = "\x1b[1;5F"
# A literal NUL does not reach the editor as Ctrl+Space through ConPTY.
if os.name == "nt":
    CTRL_SPACE = "\x1b[32;57;0;1;8;1_\x1b[32;57;0;0;8;1_"
    ESC = "\x1b[27;1;27;1;0;1_\x1b[27;1;27;0;0;1_"
else:
    CTRL_SPACE = "\x00"
    ESC = "\x1b"
LIMIT_MS = 50
RESULTS = []
COMPLETIONS = []


def screen(ui):
    return "\n".join(ui.screen.display)


def wait_for(ui, name, predicate, timeout=30):
    deadline = time.monotonic() + timeout
    while not predicate(screen(ui)):
        if time.monotonic() > deadline:
            raise AssertionError(f"{name}: timeout; screen:\n{screen(ui)}")
        ui.read(0.002)


def timed(ui, name, keys, expected, timeout=30):
    start = time.perf_counter()
    ui.send(keys)
    check = expected if callable(expected) else (lambda text: expected in text)
    wait_for(ui, name, check, timeout)
    RESULTS.append((name, (time.perf_counter() - start) * 1000))
    return start


def completed(ui, name, start, predicate, timeout=60):
    wait_for(ui, name, predicate, timeout)
    COMPLETIONS.append((name, (time.perf_counter() - start) * 1000))


def discard_and_quit(ui):
    ui.send("\x11")
    wait_for(ui, "quit dialog", lambda s: "Discard & quit" in s or "TERM_STATE_OK" in s)
    if "Discard & quit" in screen(ui):
        ui.send("d")
    ui.wait("TERM_STATE_OK", timeout=20)
    ui.wait("CHILD_EXIT=0")
    ui.close()


def popup(text):
    """True while the completion popup shows its " k/N " count or waits."""
    return "Collecting words" in text or re.search(r"(?<!Tabs )\b\d+/\d+ ", text) is not None


def row_with(ui, text):
    return next((line for line in ui.screen.display if text in line), "")


def completion(root):
    path = root / "words.txt"
    lines = [f"identifier_{n % 5000} = tiếng_việt_{n % 97} + value{n}" for n in range(180_000)]
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    original = path.read_bytes()
    ui = Session([str(BINARY), "--language", "en", str(path)], preferences_path=root / "prefs.toml")
    try:
        ui.resize(30, 120)
        ui.wait("Opened", timeout=30)
        ui.send(CTRL_END)
        ui.wait("Ln 180001")
        typed = ""
        for ch in "ident":
            typed += ch
            timed(ui, f"type {ch}", ch, typed)
        # The popup shows at once (waiting row or words); the index lands.
        start = timed(ui, "Ctrl+Space", CTRL_SPACE, popup)
        completed(ui, "index 8 MiB on a worker", start, lambda s: popup(s) and "Collecting" not in s)
        for ch in "ifier_49":
            typed += ch
            timed(ui, f"narrow {ch}", ch, lambda s, t=typed: t in s and "identifier_49" in s)
        timed(ui, "popup down", DOWN, lambda s: True)
        timed(ui, "popup enter", "\r", lambda s: not popup(s))
        row = row_with(ui, "180001 ")
        assert re.search(r"identifier_49\d+\s*\S\s*$", row), row
        # Esc closes the popup without a change.
        ui.send(" ide")
        ui.wait(" ide")
        ui.send(CTRL_SPACE)
        wait_for(ui, "second popup", popup)
        timed(ui, "Esc closes", ESC, lambda s: not popup(s))
        assert re.search(r" ide\s*\S\s*$", row_with(ui, "180001 ")), row_with(ui, "180001 ")
        discard_and_quit(ui)
        assert path.read_bytes() == original, "source changed"
    except BaseException:
        ui.close()
        raise


def compare(root):
    a = root / "a.txt"
    b = root / "b.txt"
    lines = [f"dòng {n:06} · nội dung giống nhau ở cả hai file" for n in range(100_000)]
    a.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    for n in range(30):
        lines[n * 3000 + 7] = f"dòng {n * 3000 + 7:06} · ĐÃ SỬA ở file b"
    b.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    ui = Session([str(BINARY), "--language", "en", str(a), str(b)], preferences_path=root / "prefs.toml")
    try:
        ui.resize(32, 130)
        wait_for(ui, "both open", lambda s: "Opened" in s and "5.53 MiB" in s and "a.txt" in s, timeout=30)
        timed(ui, "F2 opens", F2, "Command (")
        ui.send("compare-tabs")
        ui.wait("compare-tabs")
        start = timed(ui, "start compare", "\r", lambda s: "Comparing" in s or "Compare:" in s)
        completed(ui, "compare 2 × 5 MiB", start, lambda s: "30 changes (−30 +30 lines)" in s)
        assert "@@ −5,7 +5,7 @@" in screen(ui), screen(ui)
        timed(ui, "n next change", "n", "@@ −3005,7 +3005,7 @@")
        timed(ui, "p previous change", "p", lambda s: "Ln 4," in s)
        for _ in range(4):
            timed(ui, "compare down", DOWN, lambda s: True)
        timed(ui, "Enter opens a.txt", "\r", lambda s: "Ln 8, Col 1" in s)
        discard_and_quit(ui)
    except BaseException:
        ui.close()
        raise


def main():
    with tempfile.TemporaryDirectory(prefix="guinea-productivity-") as temp:
        root = Path(temp)
        completion(root)
        compare(root)
    values = sorted(ms for _, ms in RESULTS)
    p95 = values[min(len(values) - 1, int(len(values) * 0.95))]
    print(f"{len(values)} keys: p50 {statistics.median(values):.1f} ms · p95 {p95:.1f} ms · max {values[-1]:.1f} ms")
    for name, ms in COMPLETIONS:
        print(f"completion · {name}: {ms:.0f} ms")
    slow = [(name, round(ms, 1)) for name, ms in RESULTS if ms > LIMIT_MS]
    if slow:
        raise SystemExit(f"FAIL: feedback over {LIMIT_MS} ms: {slow}")
    print("PTY_PRODUCTIVITY_OK")


if __name__ == "__main__":
    main()
