"""SQL and log review in a real terminal. A SQL script shows its statement
summary, tables, checks, schema cards and statements; `v` shows its INSERT
rows in the data grid and returns to the overview. A log shows its level
counts and problems, and `]` jumps to the next error. Each key's visible
feedback must arrive within 50 ms. Source files must be unchanged. Run after
cargo build --release.
"""
import os
from pathlib import Path
import tempfile
import time
from pty_smoke import ROOT, Session

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")
F8 = "\x1b[19~"
PGDN = "\x1b[6~"
LIMIT_MS = 50
RESULTS = []

SQL = """-- shop
CREATE TABLE users (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  email VARCHAR(255) NOT NULL UNIQUE,
  team_id INTEGER REFERENCES teams(id)
);
CREATE TABLE orders (id INTEGER PRIMARY KEY, user_id INTEGER NOT NULL,
  total NUMERIC(10, 2), FOREIGN KEY (user_id) REFERENCES users (id));
INSERT INTO users (id, email, team_id) VALUES
  (1, 'an@example.com', 1), (2, 'binh@example.com', 2), (3, 'chi@example.com', 2);
SELECT u.email, sum(o.total) AS spent FROM users u JOIN orders o ON o.user_id = u.id
  WHERE o.total > 10 GROUP BY u.email ORDER BY spent DESC;
UPDATE users SET team_id = 3;
DELETE FROM orders WHERE total = NULL;
"""

LOG = """2026-12-19 08:00:00,120 [main] INFO  app - start
2026-12-19 08:00:01,005 [worker] DEBUG cache warm
2026-12-19 08:00:03,771 [http] WARN  slow request 1,842ms
2026-12-19 08:00:04,002 [worker] ERROR mail failed for order 1042
java.net.SocketTimeoutException: connect timed out
\tat app.Mailer.send(Mailer.java:88)
2026-12-19 08:00:11,011 [main] INFO  app - stopped
"""


def screen(ui):
    return "\n".join(ui.screen.display)


def timed(ui, name, keys, expected, timeout=20):
    start = time.perf_counter()
    ui.send(keys)
    deadline = time.monotonic() + timeout
    check = expected if callable(expected) else (lambda text: expected in text)
    while not check(screen(ui)):
        if time.monotonic() > deadline:
            raise AssertionError(f"{name}: timeout; screen:\n{screen(ui)}")
        ui.read(0.002)
    RESULTS.append((name, (time.perf_counter() - start) * 1000))


def quit(ui):
    ui.send("\x11")
    ui.wait("TERM_STATE_OK", timeout=20)
    ui.wait("CHILD_EXIT=0")
    ui.close()


def sql_review(root):
    path = root / "shop.sql"
    original = SQL.encode()
    path.write_bytes(original)
    ui = Session([str(BINARY), "--language", "en", str(path)], preferences_path=root / "prefs.toml")
    try:
        ui.resize(44, 130)
        ui.wait("Opened")
        ui.send(F8)
        ui.wait("REVIEW OPTIONS")
        ui.send("2")
        ui.wait("SQL REVIEW", timeout=20)
        ui.wait("SQL · 6 statements")
        ui.wait("2 CREATE TABLE · 1 DELETE · 1 INSERT · 1 SELECT · 1 UPDATE")
        ui.wait("UPDATE without WHERE changes every row")
        ui.wait("is never true; use IS NULL")
        timed(ui, "page-down", PGDN, "users · 3 columns")
        ui.wait("orders.user_id ──▶ users.id")
        # The view renders on a worker: the key shows "Updating review" (or
        # the result) at once, and the result follows.
        timed(ui, "rows-view", "v", lambda s: "Updating review" in s or "3 rows × 3 cols" in s)
        ui.wait("SQL · users · 3 rows × 3 cols")
        ui.wait("binh@example.com")
        timed(ui, "overview", "v", lambda s: "Updating review" in s or "SQL · 6 statements" in s)
        ui.wait("SQL · 6 statements")
        ui.send("must not edit")
        ui.read(0.1)
        quit(ui)
        assert path.read_bytes() == original, "SQL changed"
    except BaseException:
        ui.close()
        raise


def log_review(root):
    path = root / "app.log"
    original = LOG.encode()
    path.write_bytes(original)
    ui = Session([str(BINARY), "--language", "vi", str(path)], preferences_path=root / "prefs.toml")
    try:
        ui.resize(44, 130)
        ui.wait("Đã mở")
        ui.send(F8)
        ui.wait("CHẾ ĐỘ REVIEW", timeout=10)
        ui.send("2")
        ui.wait("XEM LOG", timeout=20)
        ui.wait("Log · 7 dòng")
        ui.wait("1 ERROR · 1 WARN · 2 INFO · 1 DEBUG")
        ui.wait("Lỗi và cảnh báo · 2")
        assert "\ufffd" not in screen(ui), "tabs must be expanded"
        before = screen(ui)
        timed(ui, "next-problem", "]", lambda s: s != before)
        quit(ui)
        assert path.read_bytes() == original, "log changed"
    except BaseException:
        ui.close()
        raise


def main():
    with tempfile.TemporaryDirectory(prefix="guinea-sql-log-") as d:
        root = Path(d)
        sql_review(root)
        log_review(root)
    worst = max(RESULTS, key=lambda r: r[1])
    for name, ms in RESULTS:
        print(f"{name:14} {ms:7.1f} ms")
    assert worst[1] <= LIMIT_MS, f"{worst[0]} took {worst[1]:.1f} ms"
    print("PASS: SQL and log review (PTY)")


if __name__ == "__main__":
    main()
