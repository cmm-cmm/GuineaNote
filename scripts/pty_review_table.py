"""Data grid review in a real terminal: a 100,000-row Unicode CSV opens as an
interactive grid; cell moves, paging, column scrolling, the record panel,
sort/filter feedback, copy, the header toggle and the record-card view are
timed from key to fresh screen. Sorting and filtering finish on a worker and
are reported as completions. Also reviews a space-aligned report (.txt) with
F2 › review-table and checks semicolon CSV with decimal commas. Fails when a
key's visible feedback takes more than 50 ms. Source files must be unchanged.
Only owned temporary files/preferences change. Run after cargo build --release.
"""
import os
from pathlib import Path
import re
import statistics
import tempfile
import time
from pty_smoke import ROOT, Session

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")
F2, F8 = "\x1bOQ", "\x1b[19~"
DOWN, RIGHT, PGDN, HOME, END = "\x1b[B", "\x1b[C", "\x1b[6~", "\x1b[H", "\x1b[F"
ROWS = 100_000
LIMIT_MS = 50
RESULTS = []
COMPLETIONS = []


def screen(ui):
    return "\n".join(ui.screen.display)


def timed(ui, name, keys, expected, timeout=30):
    start = time.perf_counter()
    ui.send(keys)
    deadline = time.monotonic() + timeout
    check = expected if callable(expected) else (lambda text: expected in text)
    while not check(screen(ui)):
        if time.monotonic() > deadline:
            raise AssertionError(f"{name}: timeout; screen:\n{screen(ui)}")
        ui.read(0.002)
    elapsed = (time.perf_counter() - start) * 1000
    RESULTS.append((name, elapsed))
    return start


def completed(ui, name, start, predicate, timeout=60):
    deadline = time.monotonic() + timeout
    while not predicate(screen(ui)):
        if time.monotonic() > deadline:
            raise AssertionError(f"{name}: no completion; screen:\n{screen(ui)}")
        ui.read(0.005)
    COMPLETIONS.append((name, (time.perf_counter() - start) * 1000))


def row(ui):
    match = re.search(r"Row ([\d,]+)/([\d,]+)", screen(ui))
    return int(match.group(1).replace(",", "")) if match else None


def quit(ui):
    ui.send("\x11")
    ui.wait("TERM_STATE_OK", timeout=20)
    ui.wait("CHILD_EXIT=0")
    ui.close()


def large_grid(root):
    path = root / "people.csv"
    cities = ["Hà Nội", "Huế", "Đà Nẵng", "Sài Gòn", "Cần Thơ"]
    lines = ["id,name,city,score,joined,note"]
    for n in range(ROWS):
        lines.append(
            f'{n + 1},Người {n:06} 👩‍💻,{cities[n % 5]},{(n * 37) % 1000 / 10},'
            f'2026-{n % 12 + 1:02}-{n % 28 + 1:02},"ghi chú, {n}"'
        )
    original = ("\n".join(lines) + "\n").encode()
    path.write_bytes(original)
    ui = Session([str(BINARY), "--language", "en", str(path)], preferences_path=root / "prefs.toml")
    try:
        ui.resize(40, 150)
        ui.wait("Opened", timeout=30)
        ui.send(F8)
        ui.wait("REVIEW OPTIONS")
        start = time.perf_counter()
        ui.send("2")
        ui.wait("100,000 rows × 6 cols", timeout=60)
        COMPLETIONS.append(("open grid (parse + stats)", (time.perf_counter() - start) * 1000))
        ui.wait("Row 1/100,000")
        for n in range(2, 12):
            timed(ui, "down", DOWN, f"Row {n}/100,000")
        before = row(ui)
        timed(ui, "page-down", PGDN, lambda s: (row(ui) or 0) > before)
        timed(ui, "end", END, "Row 100,000/100,000")
        timed(ui, "home", HOME, "Row 1/100,000")
        for n in range(2, 7):
            timed(ui, "right", RIGHT, f"Col {n}/6")
        timed(ui, "record-open", "\r", "RECORD · Enter closes")
        timed(ui, "record-close", "\r", lambda s: "RECORD · Enter closes" not in s)
        start = timed(ui, "sort-asc", "s", "▲ note")
        completed(ui, "sort 100k by text", start, lambda s: "sorting…" not in s and "▲ note" in s)
        start = timed(ui, "sort-desc", "s", "▼ note")
        completed(ui, "sort 100k descending", start, lambda s: "sorting…" not in s)
        timed(ui, "unsort", "s", lambda s: "▼ note" not in s and "▲ note" not in s)
        timed(ui, "filter-prompt", "/", "Filter rows")
        ui.send("city:huế")
        ui.wait("city:huế")
        start = timed(ui, "filter-apply", "\r", "filter “city:huế”")
        completed(ui, "filter 100k (city:huế)", start, lambda s: "20,000/100,000" in s)
        timed(ui, "copy-cell", "c", "Copied")
        timed(ui, "filter-clear", "\x1b", lambda s: "filter “" not in s)
        start = timed(ui, "header-off", "h", "First row is now data")
        completed(ui, "re-parse without header", start, lambda s: "no header (h)" in s and "of 100,001 records" in s)
        start = timed(ui, "header-on", "h", "First row is now the header")
        completed(ui, "re-parse with header", start, lambda s: "100,000 rows × 6 cols" in s and "no header" not in s)
        start = timed(ui, "cards-view", "v", lambda s: "Updating review" in s or "Record #1" in s)
        completed(ui, "record cards (100k rows)", start, lambda s: "Record #1" in s)
        start = timed(ui, "grid-view", "v", lambda s: "Updating review" in s or "Row 1/100,000" in s)
        completed(ui, "back to grid", start, lambda s: "Row 1/100,000" in s)
        ui.send("must not edit")
        ui.read(0.1)
        timed(ui, "source", "\x1b", lambda s: s.splitlines()[-1].lstrip().startswith("EDIT "))
        quit(ui)
        assert path.read_bytes() == original, "CSV changed"
    except BaseException:
        ui.close()
        raise


def report_as_table(root):
    path = root / "report.txt"
    original = "NAME        CITY        SCORE\nAn Nguyễn   Hà Nội      9\nBình        Huế         10\n".encode()
    path.write_bytes(original)
    ui = Session([str(BINARY), "--language", "vi", str(path)], preferences_path=root / "prefs.toml")
    try:
        ui.resize(30, 120)
        ui.wait("NAME")
        ui.send(F2)
        ui.wait("Enter Thực hiện")
        ui.send("review-table\r")
        ui.wait("Văn bản · cột thẳng hàng · 2 dòng × 3 cột")
        ui.wait("Hà Nội")
        ui.send(RIGHT + RIGHT + "s")
        ui.wait("▲ SCORE")
        quit(ui)
        assert path.read_bytes() == original, "report changed"
    except BaseException:
        ui.close()
        raise


def decimal_comma(root):
    path = root / "giá.csv"
    original = "mặt hàng;giá\nCà phê;25,5\nTrà;9\n".encode()
    path.write_bytes(original)
    ui = Session([str(BINARY), "--language", "en", str(path)], preferences_path=root / "prefs.toml")
    try:
        ui.resize(30, 120)
        ui.wait("Opened")
        ui.send(F8)
        ui.wait("REVIEW OPTIONS")
        ui.send("2")
        ui.wait("CSV · separator ; · 2 rows × 2 cols")
        ui.send(RIGHT + "\r")
        ui.wait("COLUMN giá · num")
        ui.wait("mean 17,25")
        quit(ui)
        assert path.read_bytes() == original, "CSV changed"
    except BaseException:
        ui.close()
        raise


def rows_to_prompt(root):
    """p sends the filtered rows to a new prompt as JSON."""
    path = root / "đơn.csv"
    original = "khách,thành phố,tổng\nAn,Huế,120\nBình,Hà Nội,80\nChi,Huế,95\n".encode()
    path.write_bytes(original)
    ui = Session([str(BINARY), "--language", "en", str(path)], preferences_path=root / "prompt-prefs.toml")
    try:
        ui.resize(30, 120)
        ui.wait("Opened")
        ui.send(F8)
        ui.wait("REVIEW OPTIONS")
        ui.send("2")
        ui.wait("3 rows × 3 cols")
        ui.send("/")
        ui.send("thành phố:Huế\r")
        ui.wait("Huế” 2/3")
        ui.send("p")
        ui.wait("SEND ROWS TO A PROMPT")
        ui.send("j")
        ui.send("\r")
        ui.wait('"tổng": 120')
        ui.wait('"khách": "Chi"')
        ui.send("\x1b[5~")
        ui.wait("Data from đơn.csv: 2 rows, 3 columns")
        ui.send("\x11")
        ui.wait_until(lambda rows: "Discard" in "\n".join(rows) or "TERM_STATE_OK" in "\n".join(rows), timeout=20)
        if "Discard" in "\n".join(ui.screen.display):
            ui.send("d")
        ui.wait("CHILD_EXIT=0", timeout=20)
        ui.close()
        assert path.read_bytes() == original, "CSV changed"
    except BaseException:
        ui.close()
        raise


def main():
    with tempfile.TemporaryDirectory(prefix="guinea-review-table-") as temp:
        root = Path(temp)
        large_grid(root)
        report_as_table(root)
        decimal_comma(root)
        rows_to_prompt(root)
    values = sorted(ms for _, ms in RESULTS)
    p95 = values[min(len(values) - 1, int(len(values) * 0.95))]
    print(f"{len(values)} grid keys: p50 {statistics.median(values):.1f} ms · p95 {p95:.1f} ms · max {values[-1]:.1f} ms")
    for name, ms in COMPLETIONS:
        print(f"completion · {name}: {ms:.0f} ms")
    slow = [(name, round(ms, 1)) for name, ms in RESULTS if ms > LIMIT_MS]
    if slow:
        raise SystemExit(f"FAIL: feedback over {LIMIT_MS} ms: {slow}")
    print("PTY_REVIEW_TABLE_OK")


if __name__ == "__main__":
    main()
