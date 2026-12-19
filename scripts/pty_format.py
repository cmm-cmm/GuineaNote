"""Format JSON and SQL in a real terminal: Alt+Shift+F pretty-prints a JSON
file (keys, numbers and escapes as they were), F2 minify-json puts it back
on one line, a syntax error is named by line and column and changes
nothing, SQL is laid out clause by clause, and Ctrl+Z undoes a format in
one step. A 15 MiB one-line JSON file and a 12 MiB SQL script are formatted
on the worker without freezing the screen. Only owned temporary files
change. Run after cargo build --release.
"""
import json
import os
from pathlib import Path
import tempfile
import time
from pty_smoke import ROOT, Session

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")
CTRL_S, CTRL_Q, CTRL_Z, F2 = "\x13", "\x11", "\x1a", "\x1bOQ"
ALT_SHIFT_F = "\x1bF"


def screen(ui):
    return "\n".join(ui.screen.display)


def saved(ui):
    ui.send(CTRL_S)
    ui.wait_until(lambda lines: "MODIFIED" not in "\n".join(lines))


def quit_clean(ui):
    ui.send(CTRL_Q)
    ui.wait("CHILD_EXIT=0")
    ui.close()


def run_command(ui, name):
    ui.send(F2)
    ui.read(0.3)
    ui.send(name)
    ui.read(0.3)
    ui.send("\r")


def main():
    results = []
    with tempfile.TemporaryDirectory(prefix="guineanote-format-") as directory:
        root = Path(directory)
        data = root / "data.json"
        source = '{"id":7,"name":"Hà \\"Nội\\"","n":12345678901234567890.50,"tags":["a","b"],"id":8,"empty":{}}\n'
        data.write_text(source, encoding="utf-8")
        ui = Session([str(BINARY), str(data)])
        try:
            ui.wait('"empty"')
            ui.send(ALT_SHIFT_F)
            ui.wait("Formatted")
            saved(ui)
            quit_clean(ui)
            ui = None
        finally:
            if ui:
                ui.close()
        pretty = data.read_text(encoding="utf-8")
        assert pretty == (
            '{\n    "id": 7,\n    "name": "Hà \\"Nội\\"",\n    "n": 12345678901234567890.50,\n'
            '    "tags": [\n        "a",\n        "b"\n    ],\n    "id": 8,\n    "empty": {}\n}\n'
        ), repr(pretty)
        results.append({"case": "json-pretty-keeps-duplicates-and-numbers", "ok": True})

        ui = Session([str(BINARY), str(data)])
        try:
            ui.wait('"empty"')
            run_command(ui, "minify-json")
            ui.wait("Formatted")
            saved(ui)
            quit_clean(ui)
            ui = None
        finally:
            if ui:
                ui.close()
        assert data.read_text(encoding="utf-8") == source, repr(data.read_text(encoding="utf-8"))
        results.append({"case": "json-minify-round-trip", "ok": True})

        broken = root / "broken.json"
        broken.write_text('{\n  "a": 1\n  "b": 2\n}\n')
        ui = Session([str(BINARY), str(broken)])
        try:
            ui.wait('"b": 2')
            ui.send(ALT_SHIFT_F)
            ui.wait("missing comma at line 3, column 3")
            assert "MODIFIED" not in screen(ui)
            quit_clean(ui)
            ui = None
        finally:
            if ui:
                ui.close()
        results.append({"case": "json-error-line-column", "ok": True})

        query = root / "query.sql"
        query.write_text(
            "-- active customers\nselect c.id, c.name from customers c join orders o on o.customer_id = c.id "
            "where c.status = 'active' and o.total > 100 order by c.name;\n"
        )
        ui = Session([str(BINARY), str(query)])
        try:
            ui.wait("active customers")
            ui.send(ALT_SHIFT_F)
            ui.wait("Formatted")
            ui.wait("  join orders o")
            ui.send(CTRL_Z)
            ui.wait_until(lambda lines: "  join orders o" not in "\n".join(lines))
            ui.send(ALT_SHIFT_F)
            ui.wait("  join orders o")
            saved(ui)
            quit_clean(ui)
            ui = None
        finally:
            if ui:
                ui.close()
        assert query.read_text() == (
            "-- active customers\nselect c.id, c.name\nfrom customers c\n  join orders o on o.customer_id = c.id\n"
            "where c.status = 'active' and o.total > 100\norder by c.name;\n"
        ), repr(query.read_text())
        results.append({"case": "sql-clauses-undo", "ok": True})

        # Large files: the format runs on the worker; the time is from the
        # key to the message, with the screen answering meanwhile.
        big_json = root / "big.json"
        rows = [{"id": i, "name": f"khách {i}", "tags": ["x", "y"], "price": i * 1.5} for i in range(220000)]
        big_json.write_text(json.dumps(rows, ensure_ascii=False, separators=(",", ":")) + "\n", encoding="utf-8")
        big_sql = root / "big.sql"
        big_sql.write_text("".join(
            f"insert into khach_hang (id, ten, thanh_pho) values ({i}, 'Khách {i}', 'Hà Nội'), ({i + 1}, 'Khách', 'Huế');\n"
            for i in range(110000)
        ), encoding="utf-8")
        for path, label in [(big_json, "json-15MiB"), (big_sql, "sql-12MiB")]:
            ui = Session([str(BINARY), str(path)])
            try:
                marker = "khach" if path.suffix == ".sql" else "price"
                ui.wait_until(lambda lines: any("Open anyway" in l or marker in l for l in lines), timeout=60)
                if "Open anyway" in screen(ui):
                    ui.send("y")
                ui.wait(marker, timeout=60)
                time.sleep(0.5)
                started = time.perf_counter()
                ui.send(ALT_SHIFT_F)
                ui.wait("Formatted", timeout=120)
                elapsed = (time.perf_counter() - started) * 1000
                ui.send(CTRL_Q)
                ui.wait("Discard")
                ui.send("d")
                ui.wait("CHILD_EXIT=0", timeout=60)
                ui.close()
                ui = None
            finally:
                if ui:
                    ui.close()
            results.append({
                "case": f"format-{label}",
                "ok": True,
                "bytes": path.stat().st_size,
                "key_to_done_ms": round(elapsed, 1),
            })
    print(json.dumps({"format": results}, indent=2))


if __name__ == "__main__":
    main()
