r"""Prompt includes never open network paths (Windows SMB credential leak).

A {{file:...}} include naming \\host\share, //host/share or \\?\UNC\... made
Windows connect to the host over SMB (and send the user's NTLM credentials)
as soon as the path was resolved, from Copy prompt in the editor or from an
AI client calling prompts/get on `guinea --mcp`; each call also hung ~20 s.

This probe runs `guinea --mcp --root TMP` with one prompt per form, calls
prompts/get over stdio and watches TCP sockets for 8 s. Hosts are in
TEST-NET-1 (192.0.2.0/24, never routed). It fails on any connection to them,
or if a reply is slow or does not say the path was refused. Run after
cargo build --release; an optional argument names another binary.
"""
import json
import os
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

from pty_smoke import ROOT  # adds target/pty-tools to sys.path
import psutil

BINARY = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "target/release" / (
    "guinea.exe" if os.name == "nt" else "guinea"
)
CASES = {
    "unc-backslash": r"\\192.0.2.51\share\a.txt",
    "unc-slash": "//192.0.2.52/share/b.txt",
    "device-unc": r"\\?\UNC\192.0.2.53\share\c.txt",
}


def watch(stop, found):
    while not stop.is_set():
        try:
            for conn in psutil.net_connections(kind="tcp"):
                if conn.raddr and str(conn.raddr.ip).startswith("192.0.2."):
                    found.add(f"{conn.raddr.ip}:{conn.raddr.port} {conn.status} pid={conn.pid}")
        except psutil.AccessDenied:
            pass
        time.sleep(0.05)


def main():
    failures = []
    with tempfile.TemporaryDirectory(prefix="guineanote-prompt-net-") as directory:
        root = Path(directory)
        for name, target in CASES.items():
            (root / f"{name}.prompt.md").write_text(
                f"---\nname: {name}\n---\nData:\n{{{{file:{target}}}}}\n", encoding="utf-8"
            )
        stop, found = threading.Event(), set()
        watcher = threading.Thread(target=watch, args=(stop, found), daemon=True)
        watcher.start()
        proc = subprocess.Popen(
            [str(BINARY), "--mcp", "--root", str(root)],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            text=True, encoding="utf-8",
        )

        def send(message):
            proc.stdin.write(json.dumps(message) + "\n")
            proc.stdin.flush()

        def call(id_, method, params):
            send({"jsonrpc": "2.0", "id": id_, "method": method, "params": params})
            return json.loads(proc.stdout.readline())

        try:
            call(1, "initialize", {"protocolVersion": "2025-06-18", "capabilities": {},
                                   "clientInfo": {"name": "pty_prompt_network", "version": "0"}})
            send({"jsonrpc": "2.0", "method": "notifications/initialized"})
            for number, name in enumerate(CASES, start=2):
                started = time.monotonic()
                reply = call(number, "prompts/get", {"name": name, "arguments": {}})
                took = (time.monotonic() - started) * 1000
                text = reply["result"]["messages"][0]["content"]["text"]
                last = text.splitlines()[-1]
                print(f"{name}: {took:.0f} ms, {last}")
                if "network or device path" not in last or took > 1000:
                    failures.append(f"{name}: {took:.0f} ms, {last}")
            time.sleep(8)
        finally:
            stop.set()
            proc.stdin.close()
            proc.wait(timeout=20)
    if found:
        failures.append(f"connections: {sorted(found)}")
    print(json.dumps({"connections": sorted(found), "failures": failures}))
    if failures:
        print("FAIL: " + "; ".join(failures))
        return 1
    print("PASS: prompt includes never open network paths")
    return 0


if __name__ == "__main__":
    sys.exit(main())
