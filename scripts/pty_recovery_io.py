"""Background write volume and memory while editing large files (perf plan P1/P3).

Opens a file, types one character every 200 ms for a fixed time, and reports
the bytes the editor process wrote (recovery checkpoints) plus its peak
memory. Recovery, session and preferences go to a temporary folder.

    python -X utf8 scripts/pty_recovery_io.py [--binary PATH] [--seconds 30] [--mib 10 40]
"""
import argparse
import json
import os
import sys
import tempfile
import time
from pathlib import Path

from pty_smoke import ROOT, Session
import psutil

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")
LINE = "    let việt = tính(42); // é 👩‍💻 ascii text padding padding\r\n"


def editor_process(name):
    for proc in psutil.process_iter(["name"]):
        if proc.info["name"] == name:
            return proc
    return None


def peak_bytes(proc):
    info = proc.memory_info()
    return getattr(info, "peak_wset", 0) or info.rss


def run(binary, path, seconds, root):
    env = {"GUINEANOTE_RECOVERY_DIR": str(root / "recovery"),
           "GUINEANOTE_SESSION": str(root / "session.toml")}
    ui = Session([str(binary), "--language", "en", str(path)],
                 preferences_path=root / "preferences.toml", env=env)
    try:
        ui.resize(30, 110)
        ui.wait_until(lambda rows: any("Open anyway" in r or "Opened" in r for r in rows), timeout=120)
        if any("Open anyway" in r for r in ui.screen.display):
            ui.send("y")
        ui.wait("Opened", timeout=120)
        proc = editor_process(binary.name)
        assert proc, f"no {binary.name} process"
        ui.read(1.5)
        start = proc.io_counters().write_bytes
        deadline = time.monotonic() + seconds
        typed = 0
        while time.monotonic() < deadline:
            ui.send("x")
            typed += 1
            ui.read(0.2)
        ui.read(1.0)
        written = proc.io_counters().write_bytes - start
        peak = peak_bytes(proc)
        ui.send("\x11")
        ui.wait("Discard", timeout=20)
        ui.send("y")
        ui.wait("CHILD_EXIT=0", timeout=60)
    finally:
        ui.close()
    return {"typed": typed, "written_mib": round(written / 2**20, 1),
            "written_mib_per_min": round(written / 2**20 * 60 / seconds, 1),
            "peak_mib": round(peak / 2**20, 1)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=BINARY)
    parser.add_argument("--seconds", type=float, default=30)
    parser.add_argument("--mib", type=int, nargs="+", default=[10, 40])
    args = parser.parse_args()
    results = {}
    with tempfile.TemporaryDirectory(prefix="guineanote-recovery-io-") as directory:
        root = Path(directory)
        for mib in args.mib:
            path = root / f"f{mib}.txt"
            reps = mib * 1024 * 1024 // len(LINE.encode())
            path.write_text(LINE * reps, encoding="utf-8", newline="")
            path.read_bytes()
            results[f"{mib} MiB"] = run(args.binary.resolve(), path, args.seconds, root)
            print(f"{mib} MiB: {results[f'{mib} MiB']}", file=sys.stderr)
    print(json.dumps({"binary": str(args.binary), "seconds": args.seconds, "results": results}, indent=2))


if __name__ == "__main__":
    main()
