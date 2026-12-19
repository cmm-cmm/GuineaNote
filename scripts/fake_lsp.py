"""A tiny language server for the language-server probe (no dependencies).

It reports the word `bad` as an error and `TODO` as a warning, answers
hover with the word at the position, definition with the line that says
`def <word>`, and completion with a few fixed names. UTF-16 positions.
"""
import json
import re
import sys

texts = {}


def send(message):
    body = json.dumps(message).encode("utf-8")
    sys.stdout.buffer.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
    sys.stdout.buffer.flush()


def read():
    length = None
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            return None
        line = line.strip()
        if not line:
            if length is not None:
                break
            continue
        name, _, value = line.decode().partition(":")
        if name.lower() == "content-length":
            length = int(value)
    return json.loads(sys.stdin.buffer.read(length))


def utf16(text):
    return len(text.encode("utf-16-le")) // 2


def publish(uri):
    diagnostics = []
    for number, line in enumerate(texts[uri].split("\n")):
        for match in re.finditer(r"\bbad\b", line):
            diagnostics.append({
                "range": {"start": {"line": number, "character": utf16(line[:match.start()])},
                          "end": {"line": number, "character": utf16(line[:match.end()])}},
                "severity": 1, "source": "fake", "message": "'bad' is not allowed here"})
        for match in re.finditer(r"TODO", line):
            diagnostics.append({
                "range": {"start": {"line": number, "character": utf16(line[:match.start()])},
                          "end": {"line": number, "character": utf16(line[:match.end()])}},
                "severity": 2, "source": "fake", "message": "unfinished work"})
    send({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics",
          "params": {"uri": uri, "diagnostics": diagnostics}})


def word_at(uri, position):
    line = texts[uri].split("\n")[position["line"]]
    units = 0
    index = len(line)
    for i, ch in enumerate(line):
        if units >= position["character"]:
            index = i
            break
        units += utf16(ch)
    start = index
    while start > 0 and (line[start - 1].isalnum() or line[start - 1] == "_"):
        start -= 1
    end = index
    while end < len(line) and (line[end].isalnum() or line[end] == "_"):
        end += 1
    return line[start:end]


while True:
    message = read()
    if message is None:
        break
    method = message.get("method")
    ident = message.get("id")
    params = message.get("params") or {}
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": ident, "result": {"capabilities": {
            "textDocumentSync": 1, "hoverProvider": True, "definitionProvider": True,
            "completionProvider": {"triggerCharacters": ["."]}}}})
    elif method == "textDocument/didOpen":
        document = params["textDocument"]
        texts[document["uri"]] = document["text"]
        publish(document["uri"])
    elif method == "textDocument/didChange":
        uri = params["textDocument"]["uri"]
        texts[uri] = params["contentChanges"][-1]["text"]
        publish(uri)
    elif method == "textDocument/hover":
        word = word_at(params["textDocument"]["uri"], params["position"])
        send({"jsonrpc": "2.0", "id": ident, "result": {"contents": {
            "kind": "markdown", "value": f"```python\ndef {word}(x: int) -> str\n```\nFake docs for {word}."}}})
    elif method == "textDocument/definition":
        uri = params["textDocument"]["uri"]
        word = word_at(uri, params["position"])
        result = None
        for number, line in enumerate(texts[uri].split("\n")):
            column = line.find(f"def {word}")
            if column >= 0:
                start = utf16(line[:column + 4])
                result = {"uri": uri, "range": {"start": {"line": number, "character": start},
                                                "end": {"line": number, "character": start + utf16(word)}}}
                break
        send({"jsonrpc": "2.0", "id": ident, "result": result})
    elif method == "textDocument/completion":
        send({"jsonrpc": "2.0", "id": ident, "result": {"isIncomplete": False, "items": [
            {"label": "append_item", "sortText": "1"}, {"label": "apply_tax", "sortText": "2"},
            {"label": "total", "sortText": "3"}]}})
    elif method == "shutdown":
        send({"jsonrpc": "2.0", "id": ident, "result": None})
    elif method == "exit":
        break
    elif ident is not None:
        send({"jsonrpc": "2.0", "id": ident, "result": None})
