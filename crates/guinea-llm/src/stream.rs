//! Turning a streamed body into text: server-sent event lines, the JSON
//! chunks inside them, and the "thinking" part of reasoning models.
use crate::Error;
use serde_json::Value;

/// Splits bytes into lines (LF or CRLF) and hands each `data:` payload on.
/// Lines are only decoded once complete, so a UTF-8 character cut between
/// two reads (common with Vietnamese text) is never broken.
#[derive(Default)]
pub(crate) struct SseLines {
    line: Vec<u8>,
}

impl SseLines {
    pub(crate) fn push(
        &mut self,
        bytes: &[u8],
        on_data: &mut dyn FnMut(&str) -> Result<bool, Error>,
    ) -> Result<bool, Error> {
        for &byte in bytes {
            if byte != b'\n' {
                self.line.push(byte);
                if self.line.len() > 8 * 1024 * 1024 {
                    return Err(Error::Protocol("event line too long".into()));
                }
                continue;
            }
            if self.line.last() == Some(&b'\r') {
                self.line.pop();
            }
            let line = std::mem::take(&mut self.line);
            let text = String::from_utf8_lossy(&line);
            if let Some(data) = text.strip_prefix("data:") {
                let data = data.strip_prefix(' ').unwrap_or(data);
                if !on_data(data)? {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    /// A last line without a final newline.
    pub(crate) fn finish(
        &mut self,
        on_data: &mut dyn FnMut(&str) -> Result<bool, Error>,
    ) -> Result<bool, Error> {
        if self.line.is_empty() {
            return Ok(true);
        }
        self.push(b"\n", on_data)
    }
}

/// One parsed chunk of a streamed chat completion.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Delta {
    pub content: String,
    pub reasoning: String,
    pub finish: Option<String>,
}

pub(crate) fn parse_chunk(data: &str) -> Result<Delta, Error> {
    let value: Value = serde_json::from_str(data)
        .map_err(|_| Error::Protocol(format!("not JSON: {}", crate::http::clip(data, 60))))?;
    if let Some(message) = crate::error_message(&value) {
        return Err(Error::Server(message));
    }
    let mut delta = Delta::default();
    let Some(choice) = value.get("choices").and_then(|c| c.get(0)) else {
        return Ok(delta);
    };
    // Streaming chunks carry `delta`; a server that ignored `stream`
    // answers once with `message`.
    let part = choice.get("delta").or_else(|| choice.get("message"));
    if let Some(part) = part {
        if let Some(text) = part.get("content").and_then(Value::as_str) {
            delta.content.push_str(text);
        }
        for key in ["reasoning_content", "reasoning"] {
            if let Some(text) = part.get(key).and_then(Value::as_str) {
                delta.reasoning.push_str(text);
            }
        }
    }
    delta.finish = choice
        .get("finish_reason")
        .and_then(Value::as_str)
        .map(str::to_string);
    Ok(delta)
}

/// Separates `<think>…</think>` blocks from the answer as text streams in.
/// A tag cut between two chunks is held back until it is complete.
#[derive(Default)]
pub(crate) struct ThinkFilter {
    inside: bool,
    held: String,
}

const OPEN: &str = "<think>";
const CLOSE: &str = "</think>";

impl ThinkFilter {
    /// Returns `(answer, thinking)` text ready to show.
    pub(crate) fn push(&mut self, text: &str) -> (String, String) {
        let mut input = std::mem::take(&mut self.held);
        input.push_str(text);
        let (mut answer, mut thinking) = (String::new(), String::new());
        let mut rest = input.as_str();
        loop {
            let tag = if self.inside { CLOSE } else { OPEN };
            match rest.find(tag) {
                Some(at) => {
                    let out = if self.inside {
                        &mut thinking
                    } else {
                        &mut answer
                    };
                    out.push_str(&rest[..at]);
                    rest = &rest[at + tag.len()..];
                    self.inside = !self.inside;
                }
                None => {
                    // Hold back a suffix that may be the start of the tag.
                    let keep = (1..tag.len())
                        .rev()
                        .find(|n| {
                            rest.len() >= *n
                                && rest.is_char_boundary(rest.len() - n)
                                && tag.starts_with(&rest[rest.len() - n..])
                        })
                        .unwrap_or(0);
                    let out = if self.inside {
                        &mut thinking
                    } else {
                        &mut answer
                    };
                    out.push_str(&rest[..rest.len() - keep]);
                    self.held = rest[rest.len() - keep..].to_string();
                    break;
                }
            }
        }
        (answer, thinking)
    }

    /// Whatever was held back at the end of the stream.
    pub(crate) fn finish(&mut self) -> (String, String) {
        let held = std::mem::take(&mut self.held);
        if self.inside {
            (String::new(), held)
        } else {
            (held, String::new())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect(chunks: &[&[u8]]) -> Vec<String> {
        let mut lines = SseLines::default();
        let mut out = Vec::new();
        for chunk in chunks {
            lines
                .push(chunk, &mut |d| {
                    out.push(d.to_string());
                    Ok(true)
                })
                .unwrap();
        }
        lines
            .finish(&mut |d| {
                out.push(d.to_string());
                Ok(true)
            })
            .unwrap();
        out
    }

    #[test]
    fn sse_lines_survive_cuts_inside_lines_and_inside_utf8_characters() {
        let whole = "data: {\"a\":\"Xin chào\"}\r\n\r\n: comment\ndata:[DONE]".as_bytes();
        // Cut at every byte, including inside "à" (two bytes).
        for cut in 0..whole.len() {
            let got = collect(&[&whole[..cut], &whole[cut..]]);
            assert_eq!(got, vec!["{\"a\":\"Xin chào\"}", "[DONE]"], "cut at {cut}");
        }
    }

    #[test]
    fn chunks_give_content_reasoning_finish_and_server_errors() {
        let d = parse_chunk(r#"{"choices":[{"delta":{"content":"Hi"},"finish_reason":null}]}"#)
            .unwrap();
        assert_eq!(d.content, "Hi");
        let d = parse_chunk(r#"{"choices":[{"delta":{"reasoning_content":"hmm"}}]}"#).unwrap();
        assert_eq!(d.reasoning, "hmm");
        let d = parse_chunk(r#"{"choices":[{"delta":{"reasoning":"ollama"}}]}"#).unwrap();
        assert_eq!(d.reasoning, "ollama");
        let d = parse_chunk(r#"{"choices":[{"delta":{},"finish_reason":"stop"}]}"#).unwrap();
        assert_eq!(d.finish.as_deref(), Some("stop"));
        let d = parse_chunk(r#"{"choices":[{"message":{"content":"once"}}]}"#).unwrap();
        assert_eq!(d.content, "once");
        let d = parse_chunk(r#"{"usage":{"prompt_tokens":3}}"#).unwrap();
        assert_eq!(d, Delta::default());
        assert!(matches!(
            parse_chunk(r#"{"error":{"message":"model crashed"}}"#),
            Err(Error::Server(m)) if m == "model crashed"
        ));
        assert!(matches!(parse_chunk("nope"), Err(Error::Protocol(_))));
    }

    #[test]
    fn think_blocks_split_from_the_answer_even_when_tags_are_cut() {
        let text = "<think>plan à</think>Kết quả <b>ok</b>";
        for cut in 0..=text.len() {
            if !text.is_char_boundary(cut) {
                continue;
            }
            let mut filter = ThinkFilter::default();
            let (mut answer, mut thinking) = filter.push(&text[..cut]);
            let (a, t) = filter.push(&text[cut..]);
            answer.push_str(&a);
            thinking.push_str(&t);
            let (a, t) = filter.finish();
            answer.push_str(&a);
            thinking.push_str(&t);
            assert_eq!(answer, "Kết quả <b>ok</b>", "cut at {cut}");
            assert_eq!(thinking, "plan à", "cut at {cut}");
        }
    }
}
