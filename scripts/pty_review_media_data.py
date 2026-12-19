"""End-to-end PTY probe for Markdown image/chart/diagram review and JSON/CSV/XML/YAML data review."""
import argparse
import base64
import os
import shutil
import tempfile
from pathlib import Path
from pty_smoke import ROOT, Session

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")
F8 = "\x1b[19~"


def screen_text(session):
    return "\n".join(session.screen.display)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=BINARY)
    binary = parser.parse_args().binary.resolve()
    with tempfile.TemporaryDirectory(prefix="guineanote-review-media-") as directory:
        root = Path(directory)
        prefs = root / "preferences.toml"

        # Copy a real PNG from the repository so we test decoding a real screenshot.
        src_png = ROOT / "docs/images/editor.png"
        local_png = root / "shot.png"
        shutil.copyfile(src_png, local_png)

        inline_svg = (
            '<svg viewBox="0 0 20 10"><title>Badge</title>'
            '<polygon points="2,8 10,1 18,8" fill="rgb(40,180,90)"/></svg>'
        )
        inline_svg_uri = (
            "data:image/svg+xml;base64,"
            + base64.b64encode(inline_svg.encode("utf-8")).decode("ascii")
        )

        md_file = root / "media.md"
        md_content = (
            "# Media and Diagrams\n\n"
            "![Editor Shot](shot.png)\n\n"
            f"![Inline Badge]({inline_svg_uri})\n\n"
            "```mermaid\n"
            "flowchart TD\n"
            "  A[Start] -->|ok| B[Done]\n"
            "```\n\n"
            "```mermaid\n"
            "sequenceDiagram\n"
            "  participant U as User\n"
            "  participant G as Guinea\n"
            "  U->>G: Open\n"
            "  G-->>U: Ready\n"
            "```\n\n"
            "```mermaid\n"
            "pie title Share\n"
            "  \"Rust\" : 75\n"
            "  \"Other\" : 25\n"
            "```\n\n"
            "```mermaid\n"
            "xychart-beta\n"
            "  title \"Revenue\"\n"
            "  x-axis [Q1, Q2, Q3]\n"
            "  y-axis 0 --> 100\n"
            "  bar [40, 75, 95]\n"
            "```\n\n"
            "```mermaid\n"
            "gantt\n"
            "  title Plan\n"
            "  section Build\n"
            "  Core :done, c1, 2026-01-01, 3d\n"
            "  UI :active, after c1, 2d\n"
            "```\n"
        )
        md_file.write_text(md_content, encoding="utf-8")

        yaml_file = root / "services.yaml"
        yaml_content = (
            "services:\n"
            "  - name: api\n"
            "    port: 8080\n"
            "    tls: true\n"
            "  - name: web\n"
            "    port: 443\n"
            "    tls: false\n"
        )
        yaml_file.write_text(yaml_content, encoding="utf-8")

        json_file = root / "items.json"
        json_content = '[{"id":1,"name":"Alpha","active":true},{"id":2,"name":"Beta","active":false}]\n'
        json_file.write_text(json_content, encoding="utf-8")

        csv_file = root / "scores.csv"
        csv_content = 'id,name,score,ok,date,note\n1,An,9.5,true,2026-11-29,"first line\nsecond line"\n2,Binh,8,false,2026-12-01,\n'
        csv_file.write_text(csv_content, encoding="utf-8")

        xml_file = root / "books.xml"
        xml_content = (
            '<?xml version="1.0"?>\n'
            '<catalog xmlns:app="https://example.com">\n'
            '  <book id="b1"><title>Guinea</title><note><![CDATA[a < b]]></note></book>\n'
            '</catalog>\n'
        )
        xml_file.write_text(xml_content, encoding="utf-8")
        invalid_xml = root / "invalid.xml"
        invalid_xml.write_text("<![CDATA[outside]]><root/>", encoding="utf-8")

        # 1. Markdown images (local + inline data URI), charts & diagrams
        # The removed nerd_icons key is still accepted (and ignored).
        icon_config = root / "icons.toml"
        icon_config.write_text("nerd_icons = false\n", encoding="utf-8")
        s = Session([str(binary), "--language", "en", "--config", str(icon_config), str(md_file)], colors=True, preferences_path=prefs)
        try:
            s.resize(44, 130)
            s.wait("Opened")
            s.send(F8)
            s.wait("REVIEW OPTIONS")
            s.send("2")
            s.wait("MARKDOWN READER")
            s.wait("PNG")
            s.wait("▀")
            s.wait("\uf4e5 Images 2 · \uf437 Diagrams 5")
            s.send(" ")
            s.wait("INLINE")
            s.send(" ")
            s.wait("Mermaid TD")
            s.send(" ")
            s.wait("75.0%")
            s.send(" ")
            s.wait("Revenue")
            s.send(" ")
            s.wait("Gantt")
            s.send("\x11")
            s.wait("TERM_STATE_OK")
            s.wait("CHILD_EXIT=0")
        finally:
            s.close()

        # 2. JSON review: visual header + formatted -> tree -> interactive grid
        s = Session([str(binary), "--language", "en", str(json_file)], colors=True, preferences_path=prefs)
        try:
            s.resize(36, 120)
            s.wait("Opened")
            s.send(F8)
            s.wait("REVIEW OPTIONS")
            s.send("2")
            s.wait("JSON DATA VIEWER")
            s.wait("JSON · formatted view")
            s.wait("STRUCTURE")
            s.send("v")
            s.wait("tree view")
            s.send("v")
            s.wait("JSON · 2 rows × 3 cols")
            s.wait("Alpha")
            s.send("\x11")
            s.wait("TERM_STATE_OK")
            s.wait("CHILD_EXIT=0")
        finally:
            s.close()

        # 3. CSV review: boxed table + columns outline + record cards
        s = Session([str(binary), "--language", "en", str(csv_file)], colors=True, preferences_path=prefs)
        try:
            s.resize(36, 120)
            s.wait("Opened")
            s.send(F8)
            s.wait("REVIEW OPTIONS")
            s.send("2")
            s.wait("2 rows × 6 cols")
            s.wait("COLUMNS")
            s.wait("┼")
            # Grid: sort by score, open the record panel, filter, cards.
            s.send("\x1b[C\x1b[C")
            s.wait("Col 3/6")
            s.send("s")
            s.wait("▲ score")
            s.send("\r")
            s.wait("RECORD · Enter closes")
            s.wait("mean 8.75")
            s.send("\r/")
            s.wait("Filter rows")
            s.send("name:binh\r")
            s.wait("filter “name:binh” 1/2")
            s.send("\x1b")
            s.wait("Filter cleared")
            s.send("v")
            s.wait("Record #1")
            s.wait("second line")
            s.send("\x11")
            s.wait("TERM_STATE_OK")
            s.wait("CHILD_EXIT=0")
        finally:
            s.close()

        # 4. XML review: colorized structure + element outline + compact tree
        s = Session([str(binary), "--language", "en", str(xml_file)], colors=True, preferences_path=prefs)
        try:
            s.resize(36, 120)
            s.wait("Opened")
            s.send(F8)
            s.wait("REVIEW OPTIONS")
            s.send("2")
            s.wait("XML · structure view")
            s.wait("STRUCTURE")
            s.wait('book id="b1"')
            s.send("v")
            s.wait("├─ title: Guinea")
            s.wait("CDATA: a < b")
            s.send("v")
            s.wait("XML <book> · 1 row × 3 cols")
            s.wait("@id")
            s.send("\x11")
            s.wait("TERM_STATE_OK")
            s.wait("CHILD_EXIT=0")
        finally:
            s.close()

        s = Session([str(binary), "--language", "en", str(invalid_xml)], colors=True, preferences_path=prefs)
        try:
            s.wait("Opened")
            s.send(F8)
            s.wait("REVIEW OPTIONS")
            s.send("2")
            s.wait("XML: CDATA outside the root element")
            s.send("\x11")
            s.wait("TERM_STATE_OK")
            s.wait("CHILD_EXIT=0")
        finally:
            s.close()

        # 5. YAML review: visual header + formatted -> tree -> interactive grid
        s = Session([str(binary), "--language", "en", str(yaml_file)], colors=True, preferences_path=prefs)
        try:
            s.resize(36, 120)
            s.wait("Opened")
            s.send(F8)
            s.wait("REVIEW OPTIONS")
            s.send("2")
            s.wait("YAML DATA VIEWER")
            s.wait("YAML · formatted view")
            s.wait("STRUCTURE")
            s.send("v")
            s.wait("tree view")
            s.send("v")
            s.wait("YAML · services · 2 rows × 3 cols")
            s.wait("COLUMNS")
            s.wait("8080")
            s.send("\x11")
            s.wait("TERM_STATE_OK")
            s.wait("CHILD_EXIT=0")
        finally:
            s.close()

        # Source files remain untouched.
        assert md_file.read_text(encoding="utf-8") == md_content
        assert json_file.read_text(encoding="utf-8") == json_content
        assert csv_file.read_text(encoding="utf-8") == csv_content
        assert xml_file.read_text(encoding="utf-8") == xml_content
        assert yaml_file.read_text(encoding="utf-8") == yaml_content
        print("PASS: Markdown image/chart/diagram review and JSON/CSV/XML/YAML data review (PTY)")


if __name__ == "__main__":
    main()
