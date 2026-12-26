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
    /// How much of the prompt the server has read, in tokens: `(read,
    /// total)`. The llama.cpp server says so when asked (`return_progress`).
    pub read: Option<(u64, u64)>,
    /// Tokens of prompt the model was given (`usage`, in the last chunk).
    pub prompt_tokens: Option<u64>,
}

pub(crate) fn parse_chunk(data: &str) -> Result<Delta, Error> {
    let value: Value = serde_json::from_str(data)
        .map_err(|_| Error::Protocol(format!("not JSON: {}", crate::http::clip(data, 60))))?;
    if let Some(message) = crate::error_message(&value) {
        return Err(Error::Server(message));
    }
    let mut delta = Delta::default();
    if let Some(progress) = value.get("prompt_progress") {
        let count = |key| progress.get(key).and_then(Value::as_u64);
        if let (Some(read), Some(total)) = (count("processed"), count("total"))
            && total > 0
        {
            delta.read = Some((read.min(total), total));
        }
    }
    delta.prompt_tokens = value
        .get("usage")
        .and_then(|usage| usage.get("prompt_tokens"))
        .and_then(Value::as_u64)
        .filter(|n| *n > 0);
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

/// One piece of streamed text, sorted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Piece {
    Answer(String),
    Thinking(String),
    /// A lone `</think>` arrived: every answer piece so far was thinking
    /// (models whose chat template opens the block for them, so only the
    /// closing tag reaches the client).
    AnswerWasThinking,
    /// The stream ended inside a block that started with a thinking
    /// heading but never closed: those thinking pieces were the answer.
    ThinkingWasAnswer,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Nothing but blank space yet: the first words decide.
    #[default]
    Start,
    Answer,
    /// Inside `<think>…</think>`.
    Tagged,
    /// Inside thinking that began with a heading such as "Thinking
    /// Process:" and no opening tag; it ends at `</think>`.
    Implicit,
}

/// Separates the model's thinking from the answer as text streams in:
/// `<think>…</think>` blocks anywhere, a block whose opening tag the chat
/// template already wrote (only `</think>` arrives), and thinking that
/// starts with a heading like "Thinking Process:". A tag cut between two
/// chunks is held back until it is complete.
#[derive(Debug)]
pub(crate) struct ThinkFilter {
    mode: Mode,
    held: String,
    /// A lone `</think>` may still turn the answer so far into thinking:
    /// true until an opening tag, a separate reasoning field or one such
    /// turn has been seen.
    may_turn: bool,
    /// Bytes of thinking in the current implicit block.
    pub(crate) implicit_bytes: usize,
}

impl Default for ThinkFilter {
    fn default() -> Self {
        Self {
            mode: Mode::Start,
            held: String::new(),
            may_turn: true,
            implicit_bytes: 0,
        }
    }
}

const OPEN: &str = "<think>";
const CLOSE: &str = "</think>";

/// How reasoning models label thinking written as plain text (lower case).
const HEADINGS: [&str; 8] = [
    "thinking process",
    "thought process",
    "here's a thinking process",
    "here is a thinking process",
    "quá trình suy nghĩ",
    "quá trình suy luận",
    "思考过程",
    "思考過程",
];

/// The length of the longest suffix of `text` that starts one of `tags`.
fn partial_tag(text: &str, tags: &[&str]) -> usize {
    let longest = tags.iter().map(|t| t.len()).max().unwrap_or(0);
    (1..longest)
        .rev()
        .find(|n| {
            text.len() >= *n
                && text.is_char_boundary(text.len() - n)
                && tags
                    .iter()
                    .any(|t| t.len() > *n && t.starts_with(&text[text.len() - n..]))
        })
        .unwrap_or(0)
}

impl ThinkFilter {
    /// The server sends reasoning in its own field: the content is all
    /// answer, so a stray `</think>` in it is text.
    pub(crate) fn reasoning_seen(&mut self) {
        self.may_turn = false;
    }

    pub(crate) fn push(&mut self, text: &str) -> Vec<Piece> {
        let mut input = std::mem::take(&mut self.held);
        input.push_str(text);
        let mut out = Vec::new();
        let mut rest = input.as_str();
        if self.mode == Mode::Start {
            let start = rest.trim_start();
            let lower = start.to_lowercase();
            if start.is_empty() {
                self.held = input;
                return out;
            }
            if let Some(after) = start.strip_prefix(OPEN) {
                self.mode = Mode::Tagged;
                self.may_turn = false;
                rest = after;
            } else if OPEN.starts_with(start) {
                self.held = input;
                return out;
            } else if HEADINGS.iter().any(|h| lower.starts_with(h)) {
                self.mode = Mode::Implicit;
            } else if lower.len() < 32 && HEADINGS.iter().any(|h| h.starts_with(&lower)) {
                self.held = input;
                return out;
            } else {
                self.mode = Mode::Answer;
            }
        }
        loop {
            match self.mode {
                Mode::Start => unreachable!("decided above"),
                Mode::Answer => {
                    let open = rest.find(OPEN);
                    let close = if self.may_turn {
                        rest.find(CLOSE)
                    } else {
                        None
                    };
                    match (open, close) {
                        (Some(o), c) if c.is_none_or(|c| o < c) => {
                            push(&mut out, Piece::Answer(rest[..o].to_string()));
                            rest = &rest[o + OPEN.len()..];
                            self.mode = Mode::Tagged;
                            self.may_turn = false;
                        }
                        (_, Some(c)) => {
                            push(&mut out, Piece::Answer(rest[..c].to_string()));
                            out.push(Piece::AnswerWasThinking);
                            rest = &rest[c + CLOSE.len()..];
                            self.may_turn = false;
                        }
                        _ => {
                            let tags: &[&str] = if self.may_turn {
                                &[OPEN, CLOSE]
                            } else {
                                &[OPEN]
                            };
                            let keep = partial_tag(rest, tags);
                            push(
                                &mut out,
                                Piece::Answer(rest[..rest.len() - keep].to_string()),
                            );
                            self.held = rest[rest.len() - keep..].to_string();
                            break;
                        }
                    }
                }
                Mode::Tagged | Mode::Implicit => match rest.find(CLOSE) {
                    Some(c) => {
                        self.thinking(&mut out, &rest[..c]);
                        rest = &rest[c + CLOSE.len()..];
                        self.mode = Mode::Answer;
                        self.may_turn = false;
                        self.implicit_bytes = 0;
                    }
                    None => {
                        let keep = partial_tag(rest, &[CLOSE]);
                        self.thinking(&mut out, &rest[..rest.len() - keep]);
                        self.held = rest[rest.len() - keep..].to_string();
                        break;
                    }
                },
            }
        }
        out
    }

    fn thinking(&mut self, out: &mut Vec<Piece>, text: &str) {
        if self.mode == Mode::Implicit {
            self.implicit_bytes += text.len();
        }
        push(out, Piece::Thinking(text.to_string()));
    }

    /// Whatever was held back at the end of the stream.
    pub(crate) fn finish(&mut self) -> Vec<Piece> {
        let held = std::mem::take(&mut self.held);
        let mut out = Vec::new();
        match self.mode {
            Mode::Start | Mode::Answer => push(&mut out, Piece::Answer(held)),
            Mode::Tagged => push(&mut out, Piece::Thinking(held)),
            Mode::Implicit => {
                self.implicit_bytes += held.len();
                push(&mut out, Piece::Thinking(held));
                out.push(Piece::ThinkingWasAnswer);
            }
        }
        self.mode = Mode::Answer;
        out
    }
}

fn push(out: &mut Vec<Piece>, piece: Piece) {
    match &piece {
        Piece::Answer(text) | Piece::Thinking(text) if text.is_empty() => {}
        _ => out.push(piece),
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
        assert_eq!(
            d,
            Delta {
                prompt_tokens: Some(3),
                ..Delta::default()
            }
        );
        assert!(matches!(
            parse_chunk(r#"{"error":{"message":"model crashed"}}"#),
            Err(Error::Server(m)) if m == "model crashed"
        ));
        assert!(matches!(parse_chunk("nope"), Err(Error::Protocol(_))));
    }

    /// Feeds `text` cut at `cut` and returns `(answer, thinking)` as a
    /// reader would see them after every turn.
    fn sorted(text: &str, cut: usize) -> (String, String) {
        let mut filter = ThinkFilter::default();
        let (mut answer, mut thinking) = (String::new(), String::new());
        let mut pieces = filter.push(&text[..cut]);
        pieces.extend(filter.push(&text[cut..]));
        pieces.extend(filter.finish());
        for piece in pieces {
            match piece {
                Piece::Answer(t) => answer.push_str(&t),
                Piece::Thinking(t) => thinking.push_str(&t),
                Piece::AnswerWasThinking => {
                    thinking.push_str(&answer);
                    answer.clear();
                }
                Piece::ThinkingWasAnswer => {
                    answer.push_str(&thinking);
                    thinking.clear();
                }
            }
        }
        (answer, thinking)
    }

    fn every_cut(text: &str, answer: &str, thinking: &str) {
        for cut in 0..=text.len() {
            if !text.is_char_boundary(cut) {
                continue;
            }
            let (a, t) = sorted(text, cut);
            assert_eq!(a, answer, "answer, cut at {cut} of {text:?}");
            assert_eq!(t, thinking, "thinking, cut at {cut} of {text:?}");
        }
    }

    #[test]
    fn think_blocks_split_from_the_answer_even_when_tags_are_cut() {
        every_cut(
            "<think>plan à</think>Kết quả <b>ok</b>",
            "Kết quả <b>ok</b>",
            "plan à",
        );
        every_cut("\n  <think>a</think>b", "b", "a");
        every_cut("Trước <think>giữa</think> sau", "Trước  sau", "giữa");
    }

    #[test]
    fn a_lone_closing_tag_turns_the_text_before_it_into_thinking() {
        // Qwen-style templates write `<think>` themselves.
        every_cut(
            "Người dùng muốn dịch.\nĐược.</think>\n\nXin chào",
            "\n\nXin chào",
            "Người dùng muốn dịch.\nĐược.",
        );
        // Only once, and never after an opening tag.
        every_cut("a</think>b</think>c", "b</think>c", "a");
        every_cut("<think>x</think>y</think>z", "y</think>z", "x");
    }

    #[test]
    fn a_thinking_heading_without_tags_is_thinking_until_the_closing_tag() {
        every_cut(
            "Thinking Process:\n\n1. **Analyze** à\n</think>\n\nKết quả",
            "\n\nKết quả",
            "Thinking Process:\n\n1. **Analyze** à\n",
        );
        every_cut(
            "  Quá trình suy nghĩ:\n- ý</think>Đáp án",
            "Đáp án",
            "  Quá trình suy nghĩ:\n- ý",
        );
        // Never closed: it was the answer after all.
        every_cut(
            "Thinking process of a cat: sleep.",
            "Thinking process of a cat: sleep.",
            "",
        );
    }

    #[test]
    fn ordinary_answers_pass_through_and_short_ones_are_not_lost() {
        every_cut("Thin", "Thin", "");
        every_cut("Thinking about it, yes.", "Thinking about it, yes.", "");
        every_cut("<thi", "<thi", "");
        every_cut("   ", "   ", "");
        every_cut("Viết <b>đậm</b>", "Viết <b>đậm</b>", "");
    }

    #[test]
    fn a_separate_reasoning_field_keeps_a_stray_closing_tag_as_text() {
        let mut filter = ThinkFilter::default();
        filter.reasoning_seen();
        let mut pieces = filter.push("Dùng </think> để đóng.");
        pieces.extend(filter.finish());
        assert_eq!(pieces, vec![Piece::Answer("Dùng </think> để đóng.".into())]);
    }
}
