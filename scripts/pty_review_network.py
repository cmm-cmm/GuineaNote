"""Network image paths in a Markdown preview must never be opened (PR #5).

Windows resolves UNC and device paths through SMB (port 445, or WebDAV on 80)
and sends the user's NTLM credentials. This probe opens a Markdown file whose
images point at hosts in TEST-NET-1 (192.0.2.0/24, never routed), shows the
Reader, and watches every TCP socket for 8 seconds: any connection attempt to
those hosts stays visible as SYN_SENT and fails the probe. On v0.1.5 the
percent-encoded UNC case connected to 192.0.2.12:445 from the System process.

Run after a release build (Windows; on other systems it still checks the
REMOTE badges and that no socket opens):

    python -X utf8 scripts/pty_review_network.py [--binary PATH]
"""
import argparse
import json
import os
import sys
import tempfile
import time
from pathlib import Path

from pty_smoke import ROOT, Session
import psutil  # target/pty-tools, added to sys.path by pty_smoke

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")
F8 = "\x1b[19~"
CASES = {
    "unc-backslash": r"\\192.0.2.10\share\a.png",
    "unc-slash": "//192.0.2.11/share/b.png",
    "percent-backslash": "%5C%5C192.0.2.12%5Cshare%5Cc.png",
    "file-host": "file://192.0.2.13/share/d.png",
    "device-unc": r"\\?\UNC\192.0.2.14\share\e.png",
    "html-img": r"\\192.0.2.15\share\f.png",
}


def test_net_sockets():
    found = set()
    for conn in psutil.net_connections(kind="tcp"):
        if conn.raddr and str(conn.raddr.ip).startswith("192.0.2."):
            found.add(f"{conn.raddr.ip}:{conn.raddr.port} {conn.status} pid={conn.pid}")
    return found


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=BINARY)
    binary = parser.parse_args().binary.resolve()
    with tempfile.TemporaryDirectory(prefix="guineanote-review-network-") as directory:
        root = Path(directory)
        md = root / "remote.md"
        lines = ["# Network images\n"]
        for name, url in CASES.items():
            if name == "html-img":
                lines.append(f'<img src="{url}" alt="{name}">\n')
            else:
                lines.append(f"![{name}]({url})\n")
        md.write_text("\n".join(lines), encoding="utf-8")
        before = test_net_sockets()
        seen = set()
        ui = Session([str(binary), "--language", "en", str(md)], colors=True,
                     preferences_path=root / "preferences.toml")
        try:
            ui.resize(60, 140)
            ui.wait("Opened")
            ui.send(F8)
            ui.wait("REVIEW OPTIONS")
            ui.send("2")
            ui.wait("MARKDOWN READER")
            deadline = time.monotonic() + 8
            while time.monotonic() < deadline:
                ui.read(0.2)
                seen |= test_net_sockets() - before
            badges = "\n".join(ui.screen.display).count("IMAGE · REMOTE")
            ui.send("\x1b")
            ui.read(0.3)
            ui.send("\x11")
            ui.wait("CHILD_EXIT=0", timeout=40)
        finally:
            ui.close()
    result = {"binary": str(binary), "connections_during_preview": sorted(seen),
              "remote_badges_on_screen": badges}
    print(json.dumps(result, indent=2))
    if seen:
        print("FAIL: the preview contacted a network host", file=sys.stderr)
        return 1
    if badges == 0:
        print("FAIL: no network image was shown as remote", file=sys.stderr)
        return 1
    print("PASS: network image paths stay unopened")
    return 0


if __name__ == "__main__":
    sys.exit(main())
