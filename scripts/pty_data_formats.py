"""Raw data formats in a real truecolor terminal: keys and values get
distinct colours in the editor and in the review, and a parse error shows its
location and the marked source line.

A 240,001-line YAML file opens with key, number, constant and string colours.
Ctrl+End reaches the end, and a block scalar line there is coloured as a
string. That shows the multi-line lexer state reached the bottom. Typing at the
end is timed. A small TOML file opens in split view and its formatted review
uses the key colour. An invalid line typed into it shows the error view
("Line N, column M" and ▶), and Undo restores the formatted view. An XML file
shows tag, attribute-key and attribute-value colours. SQL (block comment
across lines, keywords, functions, strings), a Compose file (interpolation,
`- KEY=value`), nginx.conf and a Dockerfile (references, a continued
`RUN`) show their colours.

Every key's visible feedback is timed from key to fresh screen and fails above
50 ms; the end-of-file colour scan and review refreshes are reported as
completions. Source files must be unchanged. Run after cargo build --release.
"""
import os
from pathlib import Path
import re
import statistics
import tempfile
import time
from pty_smoke import ROOT, Session

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")
F8 = "\x1b[19~"
CTRL_HOME, CTRL_END = "\x1b[1;5H", "\x1b[1;5F"
LIMIT_MS = 50
# Theme colours as pyte reports truecolor cells.
KEY, WARM, ACCENT, KEYWORD, MUTED, SECONDARY = "82c4ec", "dbad5b", "86d38a", "bad68a", "bbb6a5", "bdd9b3"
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


def colour(ui, needle, offset=0, occurrence=0, after=0):
    """Foreground of the cell `offset` columns into the `occurrence`-th match
    of an ASCII `needle` at or after column `after`, or None."""
    found = 0
    for y, line in enumerate(ui.screen.display):
        # Column index of every cell (wide characters leave an empty cell).
        cells = [ui.screen.buffer[y][x].data for x in range(ui.screen.columns)]
        text = "".join(c if c else "\0" for c in cells)
        x = text.find(needle, after)
        while x != -1:
            if found == occurrence:
                return ui.screen.buffer[y][x + offset].fg
            found += 1
            x = text.find(needle, x + 1)
    return None


def expect_colour(ui, name, needle, expected, offset=0, occurrence=0, after=0):
    """Wait (bounded) for a complete frame showing `needle` in `expected`."""
    deadline = time.monotonic() + 5
    actual = colour(ui, needle, offset, occurrence, after)
    while actual != expected and time.monotonic() < deadline:
        ui.read(0.002)
        actual = colour(ui, needle, offset, occurrence, after)
    assert actual == expected, f"{name}: {needle!r} is {actual}, expected {expected}\n{screen(ui)}"


def type_text(ui, text):
    """Type `text` one key at a time, timing each key until it is visible."""
    for n, key in enumerate(text):
        typed = text[: n + 1]
        timed(ui, f"type {key!r}", key, lambda s, t=typed: t in s)


def discard_and_quit(ui):
    ui.send("\x11")
    wait_for(ui, "quit dialog", lambda s: "Discard & quit" in s or "TERM_STATE_OK" in s)
    if "Discard & quit" in screen(ui):
        ui.send("d")
    ui.wait("TERM_STATE_OK", timeout=20)
    ui.wait("CHILD_EXIT=0")
    ui.close()


def large_yaml(root):
    path = root / "config.yaml"
    blocks = []
    for n in range(40_000):
        blocks.append(
            f"item_{n}:\n"
            f"  name: \"Mục {n}\"\n"
            f"  port: {8000 + n % 1000}\n"
            f"  enabled: true\n"
            f"  note: |\n"
            f"    line {n} key: not a key"
        )
    path.write_text("\n".join(blocks) + "\n", encoding="utf-8")
    original = path.read_bytes()
    ui = Session([str(BINARY), "--language", "en", str(path)], colors=True, preferences_path=root / "prefs.toml")
    try:
        ui.resize(32, 130)
        wait_for(ui, "open", lambda s: "Opened" in s and "item_0:" in s, timeout=30)
        wait_for(ui, "colours", lambda s: colour(ui, "item_0") == KEY, timeout=10)
        expect_colour(ui, "key", "port:", KEY)
        expect_colour(ui, "number", "port: 8000", WARM, offset=6)
        expect_colour(ui, "constant", "enabled: true", WARM, offset=9)
        expect_colour(ui, "quoted string", "name: \"M", ACCENT, offset=6)
        expect_colour(ui, "block scalar", "line 0 key", ACCENT, offset=7)
        start = timed(ui, "Ctrl+End", CTRL_END, lambda s: re.search(r"Ln 240,?001", s) is not None)
        completed(ui, "colour state at line 240,000", start,
                  lambda s: colour(ui, "line 39999 key") == ACCENT, timeout=30)
        expect_colour(ui, "key near the end", "item_39999", KEY)
        type_text(ui, "new_key: 42")
        expect_colour(ui, "typed key", "new_key", KEY)
        expect_colour(ui, "typed number", "new_key: 42", WARM, offset=9)
        discard_and_quit(ui)
        assert path.read_bytes() == original, "YAML changed"
    except BaseException:
        ui.close()
        raise


def toml_review(root):
    path = root / "settings.toml"
    original = (
        "# Guinea Note\n"
        "[server]\n"
        "host = \"127.0.0.1\"\n"
        "port = 8080\n"
        "\n"
        "[\"người dùng\"]\n"
        "\"tên\" = \"Việt\"\n"
        "enabled = true\n"
    ).encode()
    path.write_bytes(original)
    ui = Session([str(BINARY), "--language", "en", str(path)], colors=True, preferences_path=root / "prefs.toml")
    try:
        ui.resize(34, 160)
        wait_for(ui, "open", lambda s: "Opened" in s and "[server]" in s, timeout=30)
        expect_colour(ui, "source key", "host =", KEY)
        timed(ui, "F8 options", F8, "REVIEW OPTIONS")
        start = timed(ui, "split", "1", lambda s: "TOML · formatted view" in s or "Rendering review" in s)
        completed(ui, "formatted review", start, lambda s: "TOML · formatted view" in s)
        middle = ui.screen.columns // 2
        # pretty-printed review on the right: `port = 8080`.
        expect_colour(ui, "review key", "port", KEY, after=middle)
        expect_colour(ui, "review number", "port = 8080", WARM, offset=7, after=middle)
        timed(ui, "Ctrl+End", CTRL_END, lambda s: "Ln 9, Col 1" in s)
        type_text(ui, "broken =")
        start = time.perf_counter()
        completed(ui, "error view", start,
                  lambda s: "Line 9, column 9" in s and re.search(r"▶ +9 │ broken =", s), timeout=10)
        assert "Invalid data" in screen(ui), screen(ui)
        expect_colour(ui, "error context key", "8 │ enabled", KEY, offset=4, after=middle)
        for n in range(len("broken =")):
            ui.send("\x1a")
        start = time.perf_counter()
        completed(ui, "review restored", start,
                  lambda s: "TOML · formatted view" in s and "▶" not in s, timeout=10)
        discard_and_quit(ui)
        assert path.read_bytes() == original, "TOML changed"
    except BaseException:
        ui.close()
        raise


def xml_colours(root):
    path = root / "catalog.xml"
    original = (
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"
        "<catalog>\n"
        "  <book id=\"bk101\" lang='vi'>Tiếng Việt &amp; more</book>\n"
        "  <path d=\"M0 0\n"
        "           L 10 10\" fill=\"red\"/>\n"
        "</catalog>\n"
    ).encode()
    path.write_bytes(original)
    ui = Session([str(BINARY), "--language", "vi", str(path)], colors=True, preferences_path=root / "prefs.toml")
    try:
        ui.resize(30, 120)
        wait_for(ui, "open", lambda s: "</catalog>" in s and "Đang mở" not in s, timeout=30)
        wait_for(ui, "colours", lambda s: colour(ui, "<book", 1) == KEYWORD, timeout=10)
        expect_colour(ui, "attribute key", " id=", KEY, offset=1)
        expect_colour(ui, "attribute value", "\"bk101\"", ACCENT)
        expect_colour(ui, "entity", "&amp;", WARM)
        # The attribute value continues on the next line, then `fill` is a key.
        expect_colour(ui, "continued value", "L 10 10", ACCENT)
        expect_colour(ui, "key after a continued value", "fill=", KEY)
        discard_and_quit(ui)
        assert path.read_bytes() == original, "XML changed"
    except BaseException:
        ui.close()
        raise


def small_file(root, name, text, checks, locale="en"):
    """Open a small file and check `(label, needle, colour, offset)` cells."""
    path = root / name
    original = text.encode()
    path.write_bytes(original)
    ui = Session([str(BINARY), "--language", locale, str(path)], colors=True, preferences_path=root / "prefs.toml")
    try:
        ui.resize(30, 120)
        last = text.rstrip("\n").splitlines()[-1].strip()[:20]
        wait_for(ui, f"open {name}", lambda s: last in s and "Opening" not in s and "Đang mở" not in s, timeout=30)
        for label, needle, expected, offset in checks:
            expect_colour(ui, f"{name}: {label}", needle, expected, offset=offset)
        discard_and_quit(ui)
        assert path.read_bytes() == original, f"{name} changed"
    except BaseException:
        ui.close()
        raise


def config_and_sql(root):
    small_file(root, "schema.sql", (
        "/* Báo cáo\n"
        "   SELECT inside a comment */\n"
        "SELECT u.id, COUNT(*) AS n FROM users u\n"
        "WHERE u.name LIKE 'Nguy%' AND u.flag IS NULL; -- note\n"
    ), [
        ("block comment line", "SELECT inside", MUTED, 0),
        ("keyword", "SELECT u.id", KEYWORD, 0),
        ("function", "COUNT(", SECONDARY, 0),
        ("string", "'Nguy%'", ACCENT, 0),
        ("null", "NULL;", WARM, 0),
        ("line comment", "-- note", MUTED, 0),
    ])
    small_file(root, "compose.yaml", (
        "services:\n"
        "  web:\n"
        "    image: \"nginx:${NGINX_TAG:-1.27}\"\n"
        "    environment:\n"
        "      - API_URL=http://api:3000\n"
        "    ports: [\"8080:80\"]\n"
    ), [
        ("service key", "web:", KEY, 0),
        ("interpolation", "${NGINX_TAG", KEYWORD, 0),
        ("environment item key", "API_URL", KEY, 0),
        ("environment item value", "http://api", ACCENT, 0),
    ])
    small_file(root, "nginx.conf", (
        "worker_processes auto;\n"
        "http {\n"
        "    server {\n"
        "        listen 80;\n"
        "        location / { proxy_pass http://127.0.0.1:3000; }\n"
        "    }\n"
        "}\n"
    ), [
        ("directive", "listen", KEY, 0),
        ("number", "listen 80", WARM, 7),
        ("terminator", "80;", MUTED, 2),
    ], locale="vi")
    small_file(root, "Dockerfile", (
        "FROM rust:1.98 AS build\n"
        "ENV APP_HOME=/app PATH=\"/usr/bin:${PATH}\"\n"
        "RUN apt-get update \\\n"
        "    && apt-get install -y curl\n"
    ), [
        ("instruction", "FROM", KEYWORD, 0),
        ("env key", "APP_HOME", KEY, 0),
        ("reference", "${PATH}", KEYWORD, 0),
        ("continued operator", "&& apt", WARM, 0),
    ])


def main():
    with tempfile.TemporaryDirectory(prefix="guinea-data-formats-") as temp:
        root = Path(temp)
        large_yaml(root)
        toml_review(root)
        xml_colours(root)
        config_and_sql(root)
    values = sorted(ms for _, ms in RESULTS)
    p95 = values[min(len(values) - 1, int(len(values) * 0.95))]
    print(f"{len(values)} keys: p50 {statistics.median(values):.1f} ms · p95 {p95:.1f} ms · max {values[-1]:.1f} ms")
    slowest = sorted(RESULTS, key=lambda item: -item[1])[:3]
    print("slowest: " + ", ".join(f"{name} {ms:.1f} ms" for name, ms in slowest))
    for name, ms in COMPLETIONS:
        print(f"completion · {name}: {ms:.0f} ms")
    slow = [(name, round(ms, 1)) for name, ms in RESULTS if ms > LIMIT_MS]
    if slow:
        raise SystemExit(f"FAIL: feedback over {LIMIT_MS} ms: {slow}")
    print("PTY_DATA_FORMATS_OK")


if __name__ == "__main__":
    main()
