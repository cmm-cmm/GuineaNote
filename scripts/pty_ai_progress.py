"""How the loading bar over a streaming AI answer moves in a real terminal.

A fake local server waits, thinks, then answers. Every frame the editor writes
is stamped as it arrives; the bar's row is read back cell by cell and its
centre of light located, so the numbers say what the eye gets: how evenly the
frames come and how far the light jumps from one to the next. Run after
cargo build --release:

    python -X utf8 scripts/pty_ai_progress.py [--binary PATH] [--check] [--cast FILE]

`--check` fails when the light jumps, its edges are hard, frames come unevenly
or the seconds stop; `--cast` keeps the timed frames of the run (JSON).
"""
import argparse
import http.server
import json
import os
import statistics
import tempfile
import threading
import time
from pathlib import Path

from pty_smoke import ROOT, Session

NEW_PROMPT, RUN_AI = "\x1bP", "\x1bR"
SYNC_END = b"\x1b[?2026l"


class Server:
    """Silent for `wait` s, thinks for `think` s, then answers for `answer` s."""

    def __init__(self, wait, think, answer):
        class Handler(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                self.rfile.read(int(self.headers.get("Content-Length", 0)))
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.end_headers()
                try:
                    time.sleep(wait)
                    self.stream(think, "reasoning_content", "step by step ")
                    self.stream(answer, "content", "a **word** or two. ")
                    self.part("[DONE]")
                except OSError:
                    pass

            def stream(self, seconds, key, text):
                end = time.monotonic() + seconds
                count = 0
                while time.monotonic() < end:
                    count += 1
                    more = "\n\n" if key == "content" and count % 12 == 0 else ""
                    self.part(json.dumps({"choices": [{"delta": {key: text + more}}]}))
                    time.sleep(.045)

            def part(self, line):
                self.wfile.write(f"data: {line}\n\n".encode())
                self.wfile.flush()

            def log_message(self, *_):
                pass

        self.http = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.http.daemon_threads = True
        threading.Thread(target=self.http.serve_forever, daemon=True).start()
        self.port = self.http.server_port


class Watch(Session):
    """A session that keeps the time and content of every finished frame."""

    def __init__(self, *args, **kwargs):
        self.frames, self.watching, self.rest = [], False, b""
        super().__init__(*args, **kwargs)

    def read(self, duration=0.15, until=None):
        if not self.watching:
            return super().read(duration, until)
        import select
        deadline = time.monotonic() + duration
        while (left := deadline - time.monotonic()) > 0:
            ready, _, _ = select.select([self.fd], [], [], left)
            if not ready:
                break
            chunk = self.fd.recv(65536) if os.name == "nt" else os.read(self.fd, 65536)
            now = time.perf_counter()
            if not chunk:
                break
            self.output += chunk
            self.stream.feed(self.decoder.decode(chunk))
            self.frames.append((now, self.cells()))

    def cells(self):
        return [[(c.data, c.fg, c.bg, c.bold) for c in (self.screen.buffer[y][x] for x in range(self.screen.columns))]
                for y in range(self.screen.lines)]


def rgb(name):
    try:
        return tuple(int(name[i:i + 2], 16) for i in (0, 2, 4))
    except ValueError:
        return (0, 0, 0)


def bar_row(frame):
    """The cells of the row that is nothing but a line between two borders."""
    for row in frame[:12]:
        sides = [x for x, c in enumerate(row) if c[0] == "│"]
        if len(sides) == 2:
            inner = row[sides[0] + 2:sides[1] - 1]
            if len(inner) > 20 and all(c[0] in "─━╸╺╼╾" for c in inner):
                return inner
    return None


def centre(row):
    """Where the light is, in cells: the mean place of what differs from the track."""
    cells = [(x, rgb(c[1])) for x, c in enumerate(row)]
    tally = {}
    for _, colour in cells:
        tally[colour] = tally.get(colour, 0) + 1
    track = max(tally, key=tally.get)
    weights = [(x, sum(abs(a - b) for a, b in zip(colour, track))) for x, colour in cells]
    total = sum(w for _, w in weights)
    if not total:
        return None
    return sum(x * w for x, w in weights) / total


def measure(frames, seconds):
    points = []
    for at, frame in frames:
        bar = bar_row(frame)
        if bar is None:
            continue
        where = centre(bar)
        if where is not None and (not points or abs(points[-1][1] - where) > 1e-9):
            points.append((at, where, [rgb(c[1]) for c in bar]))
    gaps = [(b[0] - a[0]) * 1000 for a, b in zip(points, points[1:])]
    jumps = [abs(b[1] - a[1]) for a, b in zip(points, points[1:])]
    # The largest change of one cell between two frames, 0..1 of full light.
    peak = max(max(sum(abs(x - y) for x, y in zip(c, d)) for c, d in zip(points[0][2], p[2])) for p in points)
    flicks = [max(sum(abs(x - y) for x, y in zip(c, d)) for c, d in zip(a[2], b[2])) / max(peak, 1)
              for a, b in zip(points, points[1:])]
    pick = lambda values, q: sorted(values)[min(len(values) - 1, int(len(values) * q))]
    return {
        "frames_per_second": round(len(points) / seconds, 1),
        "gap_ms": {"p50": round(pick(gaps, .5), 1), "p95": round(pick(gaps, .95), 1), "max": round(max(gaps), 1),
                   "spread": round(statistics.pstdev(gaps), 1)},
        "jump_cells": {"mean": round(statistics.mean(jumps), 2), "p95": round(pick(jumps, .95), 2), "max": round(max(jumps), 2)},
        "cell_change": {"mean": round(statistics.mean(flicks), 2), "p95": round(pick(flicks, .95), 2)},
    }


def seconds_shown(frames):
    import re
    seen = set()
    for _, frame in frames:
        text = "\n".join("".join(c[0] for c in row) for row in frame)
        seen.update(int(n) for n in re.findall(r"(?:· |  )(\d+) (?:s|giây)\b", text))
    return sorted(seen)


def run(binary, args):
    server = Server(args.wait, args.think, args.answer)
    with tempfile.TemporaryDirectory(prefix="guineanote-progress-") as directory:
        root = Path(directory)
        config = root / "config.toml"
        config.write_text(f'[ai]\nenabled = true\nmodel = "gemma-4"\nendpoint = "http://127.0.0.1:{server.port}/v1"\n',
                          encoding="utf-8")
        ui = Watch([str(binary), "--language", args.language, "--config", str(config)], colors=True,
                   preferences_path=root / "preferences.toml", hot_exit=True)
        try:
            ui.resize(args.rows, args.cols)
            ui.wait("Guinea Note v")
            ui.read(.3)
            ui.send(NEW_PROMPT)
            ui.wait("AI PROMPT" if args.language == "en" else "PROMPT AI")
            ui.send("1")
            ui.read(.5)
            ui.send("Explain how tides work.")
            ui.read(.4)
            import psutil
            editor = next(p for p in psutil.Process(ui.pid).children(recursive=True)
                          if p.name().casefold() == binary.name.casefold())
            phases = {}
            ui.send(RUN_AI)
            ui.read(.3)
            cpu = editor.cpu_times()
            ui.watching = True
            start = time.perf_counter()
            for name, seconds in (("waiting", args.wait), ("thinking", args.think), ("answering", args.answer)):
                first, sent = len(ui.frames), len(ui.output)
                ui.read(.25)
                settled = len(ui.frames)
                ui.read(seconds - .5)
                part = ui.frames[settled:]
                phases[name] = measure(part, seconds - .5)
                phases[name]["bytes_per_second"] = round((len(ui.output) - sent) / (seconds - .25))
                phases[name]["seconds_shown"] = seconds_shown(ui.frames[first:])
                ui.read(.25)
            after = editor.cpu_times()
            wall = time.perf_counter() - start
            phases["cpu_percent"] = round(100 * (after.user + after.system - cpu.user - cpu.system) / wall, 1)
            if args.cast:
                Path(args.cast).write_text(json.dumps([[at - start, f] for at, f in ui.frames]), encoding="utf-8")
            print(json.dumps({"os": os.name, "size": [args.cols, args.rows], **phases}, indent=2, ensure_ascii=False))
        finally:
            ui.close()
    if args.check:
        for name in ("waiting", "thinking", "answering"):
            result = phases[name]
            # In mid-sweep the light covers 2.6 cells in one 31 ms Windows frame.
            assert result["jump_cells"]["p95"] <= 3, (name, result)
            assert result["cell_change"]["p95"] <= .35, (name, result)
            assert result["gap_ms"]["p95"] <= 50, (name, result)
            assert len(result["seconds_shown"]) >= 3, (name, result)
        print("PASS")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, default=ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea"))
    parser.add_argument("--cols", type=int, default=120)
    parser.add_argument("--rows", type=int, default=36)
    parser.add_argument("--wait", type=float, default=4)
    parser.add_argument("--think", type=float, default=4)
    parser.add_argument("--answer", type=float, default=4)
    parser.add_argument("--language", default="vi")
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--cast")
    options = parser.parse_args()
    run(options.binary.resolve(), options)
