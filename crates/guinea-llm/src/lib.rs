//! Guinea Note's client for a local AI server (LM Studio, Ollama, the
//! llama.cpp server, or anything else that speaks the OpenAI chat API).
//!
//! Only plain HTTP to this computer or the local network is possible:
//! [`Endpoint::parse`] refuses public addresses, public names and `https://`,
//! so a prompt never goes to the internet. Nothing is logged, no proxy
//! setting is read and no redirect is followed. Calls block the calling thread; the editor runs them on a
//! worker and cancels through an [`AtomicBool`], seen within 50 ms.
mod endpoint;
mod http;
mod stream;

pub use endpoint::{Endpoint, Host, is_local_ip};

use http::{Conn, Wait, Waiting};
use serde_json::{Value, json};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use stream::{SseLines, ThinkFilter};

/// The part of a call that took too long.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Connect,
    /// Waiting for the server to start answering (a model may be loading).
    FirstToken,
    /// A pause between two parts of the answer.
    Idle,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    HttpsNotSupported,
    /// A public address or name: outside this computer and the local network.
    NotLocalNetwork(String),
    /// `0.0.0.0` or `::`: the address a server listens on, not one to call.
    Unspecified(String),
    BadEndpoint(String),
    /// Nothing listens there (connection refused) or the network failed.
    Unreachable {
        endpoint: String,
        detail: String,
    },
    Timeout {
        stage: Stage,
        seconds: u64,
    },
    ModelNotFound(String),
    NoModel,
    ContextTooLong(String),
    Http {
        status: u16,
        message: String,
    },
    /// An error the server reported inside the stream.
    Server(String),
    Protocol(String),
    Io(String),
    Cancelled,
}

impl Error {
    /// A sentence for the status line, in Vietnamese or English.
    pub fn describe(&self, vi: bool) -> String {
        let t = |en: String, vi_text: String| if vi { vi_text } else { en };
        match self {
            Error::HttpsNotSupported => t(
                "Only http:// is supported, to this computer or the local network".into(),
                "Chỉ hỗ trợ http://, tới máy này hoặc máy trong mạng nội bộ".into(),
            ),
            Error::NotLocalNetwork(host) => t(
                format!(
                    "{host} is outside your local network; use 127.0.0.1, a LAN address such as 192.168.x.x or 10.x.x.x, or a name ending in .local"
                ),
                format!(
                    "{host} nằm ngoài mạng nội bộ; dùng 127.0.0.1, địa chỉ LAN như 192.168.x.x, 10.x.x.x hoặc tên kết thúc bằng .local"
                ),
            ),
            Error::Unspecified(host) => t(
                format!(
                    "{host} is where a server listens, not an address to call; use 127.0.0.1 or the server computer's LAN address"
                ),
                format!(
                    "{host} là địa chỉ server lắng nghe, không dùng để gọi; dùng 127.0.0.1 hoặc địa chỉ LAN của máy chạy server"
                ),
            ),
            Error::BadEndpoint(text) => t(
                format!("Not a server address: {text} (e.g. http://127.0.0.1:1234/v1)"),
                format!("Địa chỉ server không hợp lệ: {text} (ví dụ http://127.0.0.1:1234/v1)"),
            ),
            Error::Unreachable { endpoint, .. } => t(
                format!(
                    "No AI server at {endpoint}. Is LM Studio or Ollama running and, on another computer, shared on the network?"
                ),
                format!(
                    "Không thấy server AI ở {endpoint}. Đã mở LM Studio hoặc Ollama chưa, và nếu ở máy khác thì đã mở cho mạng nội bộ chưa?"
                ),
            ),
            Error::Timeout { stage, seconds } => match stage {
                Stage::Connect => t(
                    format!("The AI server did not accept the connection within {seconds} s"),
                    format!("Server AI không nhận kết nối sau {seconds} giây"),
                ),
                Stage::FirstToken => t(
                    format!("The AI server did not start answering within {seconds} s; stopped"),
                    format!("Server AI không bắt đầu trả lời sau {seconds} giây; đã dừng"),
                ),
                Stage::Idle => t(
                    format!("The AI server stopped answering for {seconds} s; stopped"),
                    format!("Server AI ngừng trả lời {seconds} giây; đã dừng"),
                ),
            },
            Error::ModelNotFound(model) => t(
                format!("The server has no model \"{model}\"; choose one in F9 › AI local"),
                format!("Server không có model \"{model}\"; chọn lại trong F9 › AI local"),
            ),
            Error::NoModel => t(
                "No model chosen; choose one in F9 › AI local".into(),
                "Chưa chọn model; chọn trong F9 › AI local".into(),
            ),
            Error::ContextTooLong(message) => t(
                format!("The prompt is longer than the model accepts; send less text ({message})"),
                format!("Prompt dài hơn model nhận được; gửi ít nội dung hơn ({message})"),
            ),
            Error::Http { status, message } => t(
                format!("The AI server answered {status}: {message}"),
                format!("Server AI báo lỗi {status}: {message}"),
            ),
            Error::Server(message) => t(
                format!("The AI server reported: {message}"),
                format!("Server AI báo: {message}"),
            ),
            Error::Protocol(message) => t(
                format!("Unexpected answer from the AI server ({message})"),
                format!("Server AI trả lời không đúng dạng ({message})"),
            ),
            Error::Io(message) => t(
                format!("Connection to the AI server failed ({message})"),
                format!("Kết nối tới server AI bị lỗi ({message})"),
            ),
            Error::Cancelled => t("Cancelled".into(), "Đã hủy".into()),
        }
    }

    fn with_wait(self, wait: Wait) -> Self {
        match self {
            Error::Timeout { stage, .. } => Error::Timeout {
                stage,
                seconds: match stage {
                    Stage::Idle => wait.idle,
                    _ => wait.first,
                }
                .as_secs()
                .max(1),
            },
            other => other,
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.describe(false))
    }
}

impl std::error::Error for Error {}

#[derive(Debug, Clone, Copy)]
pub struct Timeouts {
    pub connect: Duration,
    /// Until the answer starts: loading a model can take minutes.
    pub first: Duration,
    /// Between two parts of the answer.
    pub idle: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(2),
            first: Duration::from_secs(180),
            idle: Duration::from_secs(60),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Request {
    pub model: String,
    pub system: Option<String>,
    pub prompt: String,
    pub temperature: Option<f32>,
    pub max_tokens: Option<u32>,
    /// Ask the model to answer without thinking first (faster), through
    /// `chat_template_kwargs.enable_thinking = false`, which the llama.cpp
    /// server and vLLM honor and other servers ignore. A server that
    /// refuses the field gets the request again without it.
    pub no_thinking: bool,
    /// Ask how much of the prompt has been read while it is
    /// (`return_progress`, llama.cpp server; others ignore it).
    pub progress: bool,
    /// Put the system prompt in front of the user's message, for models
    /// whose chat template has no system role.
    pub merge_system: bool,
    /// Ask how many tokens of prompt the model was given (`stream_options`):
    /// Ollama cuts a prompt longer than its context without a word.
    pub usage: bool,
}

impl Request {
    pub fn body(&self) -> Vec<u8> {
        serde_json::to_vec(&self.json()).unwrap_or_default()
    }

    fn json(&self) -> Value {
        let mut messages = Vec::new();
        let system = self.system.as_deref().filter(|s| !s.trim().is_empty());
        match system {
            Some(system) if self.merge_system => {
                let joined = format!("{system}\n\n{}", self.prompt);
                messages.push(json!({"role": "user", "content": joined}));
            }
            _ => {
                if let Some(system) = system {
                    messages.push(json!({"role": "system", "content": system}));
                }
                messages.push(json!({"role": "user", "content": self.prompt}));
            }
        }
        let mut body = json!({
            "model": self.model,
            "messages": messages,
            "stream": true,
        });
        if let Some(t) = self.temperature {
            body["temperature"] = json!(t);
        }
        if let Some(n) = self.max_tokens.filter(|n| *n > 0) {
            body["max_tokens"] = json!(n);
        }
        if self.no_thinking {
            body["chat_template_kwargs"] = json!({"enable_thinking": false});
        }
        if self.progress {
            body["return_progress"] = json!(true);
        }
        if self.usage {
            body["stream_options"] = json!({"include_usage": true});
        }
        body
    }
}

/// What arrives while an answer streams.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The server accepted the request and started answering.
    Started,
    /// Tokens of the prompt read so far, and all of them.
    Reading {
        read: u64,
        total: u64,
    },
    Text(String),
    /// Reasoning text (`reasoning_content`, `<think>` blocks, thinking
    /// that starts with a heading such as "Thinking Process:").
    Thinking(String),
    /// Every `Text` so far was thinking after all: a lone `</think>`
    /// arrived (the chat template opened the block, so the client never
    /// saw `<think>`). Move it out of the answer.
    AnswerWasThinking,
    /// The `Thinking` since the last `Text` (a block that began with a
    /// thinking heading and never closed) was the answer. Sent once, at
    /// the end.
    ThinkingWasAnswer,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Finish {
    /// The server's reason (`stop`, `length` …), if it sent one.
    pub reason: Option<String>,
    /// The answer reached the size limit and was cut.
    pub truncated: bool,
    /// Bytes of answer text (not counting thinking).
    pub bytes: usize,
    /// Tokens of prompt the model was given, if the server says.
    pub prompt_tokens: Option<u64>,
    /// The stream ended with neither a reason nor `[DONE]`: the server
    /// stopped in the middle.
    pub broken: bool,
}

/// Sends one prompt and streams the answer to `on_event`. Returns when the
/// answer is complete, `max_output` bytes have arrived, the call fails or
/// `cancel` is set (then `Err(Error::Cancelled)`).
pub fn chat(
    endpoint: &Endpoint,
    request: &Request,
    timeouts: Timeouts,
    max_output: usize,
    cancel: &AtomicBool,
    on_event: &mut dyn FnMut(Event),
) -> Result<Finish, Error> {
    let mut request = request.clone();
    // Ollama takes no `chat_template_kwargs`; there this field turns the
    // thinking off. Others may know only some of its values, so only Ollama
    // (by its port) gets it.
    let mut no_effort = request.no_thinking && endpoint.port == OLLAMA_PORT;
    // Each refusal drops the one thing it names, so this ends.
    loop {
        let heard = std::cell::Cell::new(false);
        let result = chat_once(
            endpoint,
            &request,
            no_effort,
            timeouts,
            max_output,
            cancel,
            &mut |event| {
                heard.set(heard.get() || !matches!(event, Event::Started));
                on_event(event);
            },
        );
        let message = match &result {
            Err(Error::Http { message, .. } | Error::Server(message)) if !heard.get() => {
                message.to_ascii_lowercase()
            }
            _ => return result,
        };
        if no_effort && (message.contains("effort") || message.contains("think")) {
            no_effort = false;
        } else if request.usage
            && (message.contains("stream_options") || message.contains("include_usage"))
        {
            request.usage = false;
        } else if request.no_thinking
            && (message.contains("chat_template_kwargs") || message.contains("enable_thinking"))
        {
            request.no_thinking = false;
        } else if request.progress && message.contains("return_progress") {
            request.progress = false;
        } else if !request.merge_system && request.system.is_some() && refuses_system(&message) {
            request.merge_system = true;
        } else {
            return result;
        }
    }
}

/// A chat template that takes no system message (Gemma 2, some Mistral and
/// community models): "System role not supported", "Only user and assistant
/// roles are supported!", "Conversation roles must alternate user/assistant".
fn refuses_system(message: &str) -> bool {
    message.contains("system role")
        || message.contains("only user and assistant roles")
        || message.contains("roles must alternate")
}

/// Where Ollama listens unless told otherwise.
const OLLAMA_PORT: u16 = 11434;

fn chat_once(
    endpoint: &Endpoint,
    request: &Request,
    no_effort: bool,
    timeouts: Timeouts,
    max_output: usize,
    cancel: &AtomicBool,
    on_event: &mut dyn FnMut(Event),
) -> Result<Finish, Error> {
    if request.model.trim().is_empty() {
        return Err(Error::NoModel);
    }
    let wait = Wait {
        first: timeouts.first,
        idle: timeouts.idle,
    };
    let mut body = request.json();
    if no_effort {
        body["reasoning_effort"] = json!("none");
    }
    let mut conn = Conn::open(endpoint, timeouts.connect, cancel)?;
    conn.send(
        endpoint,
        "POST",
        &endpoint.url("/chat/completions"),
        Some(&serde_json::to_vec(&body).unwrap_or_default()),
    )?;
    drop(body);
    let head = conn.head(wait, cancel).map_err(|e| e.with_wait(wait))?;
    if head.status >= 400 {
        let message = error_body(&mut conn, head.framing, wait, cancel);
        conn.close();
        return Err(classify(head.status, message, &request.model));
    }
    on_event(Event::Started);
    let sse = head.content_type.contains("text/event-stream");
    let seen = std::cell::Cell::new(false);
    // The last word that the prompt is still being read: a long one on a
    // slow computer may take longer than the wait for the first token.
    let reading = std::cell::Cell::new(None);
    let done = std::cell::Cell::new(false);
    let mut finish = Finish::default();
    let mut think = ThinkFilter::default();
    let mut lines = SseLines::default();
    let mut whole = Vec::new();
    let emit = |delta: stream::Delta,
                finish: &mut Finish,
                think: &mut ThinkFilter,
                on_event: &mut dyn FnMut(Event)|
     -> bool {
        if let Some((read, total)) = delta.read {
            reading.set(Some(std::time::Instant::now()));
            on_event(Event::Reading { read, total });
        }
        if !delta.reasoning.is_empty() {
            seen.set(true);
            think.reasoning_seen();
            on_event(Event::Thinking(delta.reasoning));
        }
        let pieces = think.push(&delta.content);
        if !pieces.is_empty() {
            seen.set(true);
        }
        sort_pieces(pieces, think, finish, max_output, on_event);
        if delta.finish.is_some() {
            finish.reason = delta.finish;
        }
        if delta.prompt_tokens.is_some() {
            finish.prompt_tokens = delta.prompt_tokens;
        }
        !finish.truncated
    };
    let result = conn.body(
        head.framing,
        wait,
        cancel,
        &|| {
            if seen.get() {
                Waiting::Next
            } else {
                Waiting::First(reading.get())
            }
        },
        &mut |bytes| {
            if !sse {
                if whole.len() + bytes.len() > max_output.saturating_mul(2) + MAX_JSON_SLACK {
                    return Err(Error::Protocol("answer too large".into()));
                }
                whole.extend_from_slice(bytes);
                return Ok(true);
            }
            lines.push(bytes, &mut |data| {
                if data.trim() == "[DONE]" {
                    done.set(true);
                    return Ok(false);
                }
                Ok(emit(
                    stream::parse_chunk(data)?,
                    &mut finish,
                    &mut think,
                    on_event,
                ))
            })
        },
    );
    result.map_err(|e| e.with_wait(wait))?;
    if sse {
        lines.finish(&mut |data| {
            if data.trim() == "[DONE]" {
                done.set(true);
                return Ok(false);
            }
            Ok(emit(
                stream::parse_chunk(data)?,
                &mut finish,
                &mut think,
                on_event,
            ))
        })?;
    } else {
        let text = String::from_utf8_lossy(&whole);
        emit(
            stream::parse_chunk(&text)?,
            &mut finish,
            &mut think,
            on_event,
        );
    }
    finish.broken = sse && !done.get() && finish.reason.is_none() && !finish.truncated;
    if !finish.truncated {
        let pieces = think.finish();
        sort_pieces(pieces, &think, &mut finish, max_output, on_event);
    }
    conn.close();
    if cancel.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    Ok(finish)
}

const MAX_JSON_SLACK: usize = 64 * 1024;

/// Hands the filter's pieces on as events, cutting the answer at
/// `max_output` bytes.
fn sort_pieces(
    pieces: Vec<stream::Piece>,
    think: &ThinkFilter,
    finish: &mut Finish,
    max_output: usize,
    on_event: &mut dyn FnMut(Event),
) {
    for piece in pieces {
        if finish.truncated {
            return;
        }
        match piece {
            stream::Piece::Thinking(text) => on_event(Event::Thinking(text)),
            stream::Piece::AnswerWasThinking => {
                finish.bytes = 0;
                on_event(Event::AnswerWasThinking);
            }
            stream::Piece::ThinkingWasAnswer => {
                finish.bytes += think.implicit_bytes;
                if finish.bytes > max_output {
                    finish.truncated = true;
                }
                on_event(Event::ThinkingWasAnswer);
            }
            stream::Piece::Answer(mut answer) => {
                let room = max_output.saturating_sub(finish.bytes);
                if answer.len() > room {
                    let mut cut = room;
                    while !answer.is_char_boundary(cut) {
                        cut -= 1;
                    }
                    answer.truncate(cut);
                    finish.truncated = true;
                }
                finish.bytes += answer.len();
                if !answer.is_empty() {
                    on_event(Event::Text(answer));
                }
            }
        }
    }
}

/// The model ids the server offers (`GET {base}/models`).
pub fn list_models(
    endpoint: &Endpoint,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<Vec<String>, Error> {
    let wait = Wait {
        first: timeout.max(Duration::from_secs(2)),
        idle: timeout.max(Duration::from_secs(2)),
    };
    let mut conn = Conn::open(endpoint, timeout, cancel)?;
    conn.send(endpoint, "GET", &endpoint.url("/models"), None)?;
    let head = conn.head(wait, cancel).map_err(|e| e.with_wait(wait))?;
    let mut body = Vec::new();
    let read = conn.body(
        head.framing,
        wait,
        cancel,
        &|| Waiting::Next,
        &mut |bytes| {
            if body.len() + bytes.len() > 4 * 1024 * 1024 {
                return Err(Error::Protocol("model list too large".into()));
            }
            body.extend_from_slice(bytes);
            Ok(true)
        },
    );
    conn.close();
    read.map_err(|e| e.with_wait(wait))?;
    if head.status >= 400 {
        let message = message_of(&body);
        return Err(Error::Http {
            status: head.status,
            message,
        });
    }
    let value: Value = serde_json::from_slice(&body)
        .map_err(|_| Error::Protocol("model list is not JSON".into()))?;
    let mut models: Vec<String> = value
        .get("data")
        .or_else(|| value.get("models"))
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|m| {
                    m.get("id")
                        .or_else(|| m.get("name"))
                        .or_else(|| m.get("model"))
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default();
    models.dedup();
    // Models that only make embeddings cannot answer: keep them out of the
    // way of "the first one".
    models.sort_by_key(|name| name.to_ascii_lowercase().contains("embed"));
    Ok(models)
}

/// A server found by [`probe`].
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub name: &'static str,
    pub endpoint: Endpoint,
    pub models: Vec<String>,
}

/// Looks for the known servers on their default ports on this computer, all
/// at once; each gets `timeout` (a closed port answers at once). `also` is
/// the configured server, checked too when it is elsewhere (another
/// computer on the network, another port), with at least
/// [`NETWORK_PROBE`]: the local network is never scanned.
pub fn probe(timeout: Duration, also: Option<&Endpoint>) -> Vec<Found> {
    let cancel = AtomicBool::new(false);
    let mut targets: Vec<(&'static str, Endpoint, Duration)> = Endpoint::KNOWN
        .iter()
        .map(|(name, port)| (*name, Endpoint::loopback(*port), timeout))
        .collect();
    if let Some(also) = also
        && !targets.iter().any(|(_, e, _)| e == also)
    {
        let wait = if also.is_this_computer() {
            timeout
        } else {
            timeout.max(NETWORK_PROBE)
        };
        targets.push((also.known_name().unwrap_or("Server"), also.clone(), wait));
    }
    std::thread::scope(|scope| {
        let handles: Vec<_> = targets
            .into_iter()
            .map(|(name, endpoint, wait)| {
                let cancel = &cancel;
                scope.spawn(move || {
                    list_models(&endpoint, wait, cancel)
                        .ok()
                        .map(|models| Found {
                            name,
                            endpoint,
                            models,
                        })
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|h| h.join().ok().flatten())
            .collect()
    })
}

/// How long [`probe`] waits for a server on another computer.
pub const NETWORK_PROBE: Duration = Duration::from_millis(1500);

/// Reads an error body (bounded) for its message.
fn error_body(conn: &mut Conn, framing: http::Framing, wait: Wait, cancel: &AtomicBool) -> String {
    let short = Wait {
        first: wait.first.min(Duration::from_secs(5)),
        idle: Duration::from_secs(5),
    };
    let mut body = Vec::new();
    let _ = conn.body(framing, short, cancel, &|| Waiting::Next, &mut |bytes| {
        body.extend_from_slice(bytes);
        Ok(body.len() < http::MAX_ERROR_BODY)
    });
    message_of(&body)
}

fn message_of(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    let message = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|v| error_message(&v))
        .unwrap_or_else(|| text.trim().to_string());
    let line = message.lines().next().unwrap_or("").trim();
    http::clip(line, 160)
}

/// `{"error": {"message": …}}`, `{"error": "…"}` or `{"message": …}`.
pub(crate) fn error_message(value: &Value) -> Option<String> {
    let error = value.get("error")?;
    error
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| error.as_str())
        .map(str::to_string)
        .or_else(|| (!error.is_null()).then(|| error.to_string()))
}

fn classify(status: u16, message: String, model: &str) -> Error {
    let lower = message.to_ascii_lowercase();
    let about_model = lower.contains("model");
    if (status == 404 && (about_model || message.is_empty()))
        || (about_model
            && (lower.contains("not found")
                || lower.contains("does not exist")
                || lower.contains("not loaded")
                || lower.contains("no models loaded")))
    {
        return Error::ModelNotFound(model.to_string());
    }
    if lower.contains("context")
        && (lower.contains("length")
            || lower.contains("window")
            || lower.contains("exceed")
            || lower.contains("overflow"))
        || lower.contains("too long")
        || lower.contains("n_ctx")
    {
        return Error::ContextTooLong(message);
    }
    Error::Http { status, message }
}
