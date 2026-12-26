//! The client against a scripted server on 127.0.0.1 (and on this
//! computer's LAN address when it has one): no model needed.
use guinea_llm::{Endpoint, Error, Event, Request, Stage, Timeouts, chat, list_models};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// Serves one connection: reads the request, then runs `script`.
fn serve(script: impl FnOnce(TcpStream, String) + Send + 'static) -> Endpoint {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = Vec::new();
        let mut buf = [0u8; 4096];
        // Headers, then the body by Content-Length.
        loop {
            let n = stream.read(&mut buf).unwrap();
            request.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&request).to_string();
            if let Some(end) = text.find("\r\n\r\n") {
                let length = text
                    .lines()
                    .find_map(|l| l.strip_prefix("Content-Length: "))
                    .and_then(|v| v.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                if request.len() >= end + 4 + length {
                    break;
                }
            }
            if n == 0 {
                break;
            }
        }
        script(stream, String::from_utf8_lossy(&request).to_string());
    });
    Endpoint::parse(&format!("http://127.0.0.1:{port}/v1")).unwrap()
}

fn request() -> Request {
    Request {
        model: "tiny".into(),
        prompt: "Tóm tắt".into(),
        ..Request::default()
    }
}

fn run(
    endpoint: &Endpoint,
    timeouts: Timeouts,
) -> (Result<guinea_llm::Finish, Error>, String, String) {
    run_request(endpoint, &request(), timeouts)
}

fn run_request(
    endpoint: &Endpoint,
    request: &Request,
    timeouts: Timeouts,
) -> (Result<guinea_llm::Finish, Error>, String, String) {
    let cancel = AtomicBool::new(false);
    let (mut text, mut thinking) = (String::new(), String::new());
    let result = chat(
        endpoint,
        request,
        timeouts,
        1 << 20,
        &cancel,
        &mut |e| match e {
            Event::Text(t) => text.push_str(&t),
            Event::Thinking(t) => thinking.push_str(&t),
            Event::AnswerWasThinking => thinking.push_str(&std::mem::take(&mut text)),
            Event::ThinkingWasAnswer => text.push_str(&std::mem::take(&mut thinking)),
            Event::Started | Event::Reading { .. } => {}
        },
    );
    (result, text, thinking)
}

fn chunk(stream: &mut TcpStream, data: &str) {
    write!(stream, "{:x}\r\n{data}\r\n", data.len()).unwrap();
    stream.flush().unwrap();
}

#[test]
fn streams_chunked_sse_with_thinking_and_sends_the_prompt() {
    let seen = Arc::new(std::sync::Mutex::new(String::new()));
    let keep = seen.clone();
    let endpoint = serve(move |mut s, request| {
        *keep.lock().unwrap() = request;
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n")
            .unwrap();
        chunk(
            &mut s,
            "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"nghĩ\"}}]}\n\n",
        );
        // A line cut across two chunks, and inside "ế" (three bytes).
        let line = "data: {\"choices\":[{\"delta\":{\"content\":\"Kết quả\"}}]}\n\n".as_bytes();
        let cut = line.iter().position(|b| *b == 0xE1).unwrap() + 1;
        let (a, b) = line.split_at(cut);
        write!(s, "{:x}\r\n", a.len()).unwrap();
        s.write_all(a).unwrap();
        s.write_all(b"\r\n").unwrap();
        s.flush().unwrap();
        thread::sleep(Duration::from_millis(30));
        write!(s, "{:x}\r\n", b.len()).unwrap();
        s.write_all(b).unwrap();
        s.write_all(b"\r\n").unwrap();
        chunk(
            &mut s,
            "data: {\"choices\":[{\"delta\":{\"content\":\" <think>x</think>xong\"},\"finish_reason\":\"stop\"}]}\n\n",
        );
        chunk(&mut s, "data: [DONE]\n\n");
        s.write_all(b"0\r\n\r\n").unwrap();
    });
    let (result, text, thinking) = run(&endpoint, Timeouts::default());
    let finish = result.unwrap();
    assert_eq!(text, "Kết quả xong");
    assert_eq!(thinking, "nghĩx");
    assert_eq!(finish.reason.as_deref(), Some("stop"));
    let request = seen.lock().unwrap().clone();
    assert!(request.starts_with("POST /v1/chat/completions HTTP/1.1\r\n"));
    assert!(request.contains("Host: 127.0.0.1:"));
    assert!(request.contains("\"stream\":true"));
    assert!(request.contains("Tóm tắt"));
}

fn sse_head(s: &mut TcpStream) {
    s.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n",
    )
    .unwrap();
}

fn content(s: &mut TcpStream, text: &str) {
    let data = serde_json::json!({"choices": [{"delta": {"content": text}}]});
    chunk(s, &format!("data: {data}\n\n"));
}

#[test]
fn thinking_without_an_opening_tag_never_reaches_the_answer() {
    // Qwen-style: the template opens the block, the model writes a
    // "Thinking Process:" heading and closes it.
    let endpoint = serve(|mut s, _| {
        sse_head(&mut s);
        content(&mut s, "Thinking Pro");
        content(&mut s, "cess:\n1. Dịch câu.\n</th");
        content(&mut s, "ink>\n\nXin chào");
        chunk(&mut s, "data: [DONE]\n\n");
        s.write_all(b"0\r\n\r\n").unwrap();
    });
    let (result, text, thinking) = run(&endpoint, Timeouts::default());
    assert_eq!(text, "\n\nXin chào");
    assert_eq!(thinking, "Thinking Process:\n1. Dịch câu.\n");
    assert_eq!(result.unwrap().bytes, "\n\nXin chào".len());
    // No heading: the text streams as answer until the lone tag.
    let endpoint = serve(|mut s, _| {
        sse_head(&mut s);
        content(&mut s, "Người dùng muốn");
        content(&mut s, " dịch.</think>Hello");
        chunk(&mut s, "data: [DONE]\n\n");
        s.write_all(b"0\r\n\r\n").unwrap();
    });
    let (result, text, thinking) = run(&endpoint, Timeouts::default());
    assert_eq!(text, "Hello");
    assert_eq!(thinking, "Người dùng muốn dịch.");
    assert_eq!(result.unwrap().bytes, 5);
}

/// Serves `count` connections in turn, each with `script`.
fn serve_each(
    count: usize,
    script: impl Fn(TcpStream, String) + Send + Sync + 'static,
) -> Endpoint {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for _ in 0..count {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                let n = stream.read(&mut buf).unwrap();
                request.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&request).to_string();
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text
                        .lines()
                        .find_map(|l| l.strip_prefix("Content-Length: "))
                        .and_then(|v| v.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    if request.len() >= end + 4 + length || n == 0 {
                        break;
                    }
                }
            }
            script(stream, String::from_utf8_lossy(&request).to_string());
        }
    });
    Endpoint::parse(&format!("http://127.0.0.1:{port}/v1")).unwrap()
}

#[test]
fn no_thinking_asks_the_template_and_retries_without_it_when_refused() {
    let bodies = Arc::new(std::sync::Mutex::new(Vec::new()));
    let keep = bodies.clone();
    let endpoint = serve_each(2, move |mut s, request| {
        let refused = request.contains("chat_template_kwargs");
        keep.lock().unwrap().push(request);
        if refused {
            let body =
                r#"{"error":{"message":"Unrecognized request argument: chat_template_kwargs"}}"#;
            write!(
                s,
                "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        } else {
            sse_head(&mut s);
            content(&mut s, "nhanh");
            chunk(&mut s, "data: [DONE]\n\n");
            s.write_all(b"0\r\n\r\n").unwrap();
        }
    });
    let fast = Request {
        no_thinking: true,
        ..request()
    };
    let (result, text, _) = run_request(&endpoint, &fast, Timeouts::default());
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(text, "nhanh");
    let bodies = bodies.lock().unwrap();
    assert_eq!(bodies.len(), 2);
    assert!(bodies[0].contains(r#""chat_template_kwargs":{"enable_thinking":false}"#));
    assert!(!bodies[1].contains("chat_template_kwargs"));
}

#[test]
fn a_template_without_a_system_role_gets_the_context_in_front_of_the_prompt() {
    let bodies = Arc::new(std::sync::Mutex::new(Vec::new()));
    let keep = bodies.clone();
    let endpoint = serve_each(2, move |mut s, request| {
        let refused = request.contains(r#""role":"system""#);
        keep.lock().unwrap().push(request);
        if refused {
            let body = r#"{"error":"Error rendering prompt with jinja template: \"System role not supported\""}"#;
            write!(
                s,
                "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        } else {
            sse_head(&mut s);
            content(&mut s, "ok");
            chunk(&mut s, "data: [DONE]\n\n");
            s.write_all(b"0\r\n\r\n").unwrap();
        }
    });
    let with_context = Request {
        system: Some("You are a translator.".into()),
        prompt: "Xin chào".into(),
        ..request()
    };
    let (result, text, _) = run_request(&endpoint, &with_context, Timeouts::default());
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(text, "ok");
    let bodies = bodies.lock().unwrap();
    assert!(
        bodies[1].contains(r#""content":"You are a translator.\n\nXin chào""#),
        "{}",
        bodies[1]
    );
}

#[test]
fn says_how_much_of_the_prompt_was_read_when_the_server_does() {
    let endpoint = serve(|mut s, request| {
        assert!(request.contains(r#""return_progress":true"#), "{request}");
        sse_head(&mut s);
        for read in [256, 512] {
            chunk(
                &mut s,
                &format!(
                    "data: {{\"choices\":[{{\"delta\":{{\"content\":null}}}}],\"prompt_progress\":{{\"total\":512,\"cache\":0,\"processed\":{read},\"time_ms\":9}}}}\n\n"
                ),
            );
        }
        content(&mut s, "xong");
        chunk(&mut s, "data: [DONE]\n\n");
        s.write_all(b"0\r\n\r\n").unwrap();
    });
    let asked = Request {
        progress: true,
        ..request()
    };
    let mut read = Vec::new();
    let result = guinea_llm::chat(
        &endpoint,
        &asked,
        Timeouts::default(),
        1024,
        &AtomicBool::new(false),
        &mut |event| {
            if let guinea_llm::Event::Reading { read: n, total } = event {
                read.push((n, total));
            }
        },
    );
    assert_eq!(result.unwrap().bytes, 4);
    assert_eq!(read, [(256, 512), (512, 512)]);
}

#[test]
fn says_what_the_model_was_given_and_whether_the_answer_is_whole() {
    let asked = Request {
        usage: true,
        ..request()
    };
    // Refuses the field, then answers with it left out.
    let endpoint = serve_each(2, |mut s, request| {
        if request.contains("stream_options") {
            let body = r#"{"error":"unknown field stream_options"}"#;
            write!(
                s,
                "HTTP/1.1 400 Bad Request\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            return;
        }
        sse_head(&mut s);
        content(&mut s, "nửa");
        // Neither a reason nor [DONE]: it stopped in the middle.
        s.write_all(b"0\r\n\r\n").unwrap();
    });
    let (result, text, _) = run_request(&endpoint, &asked, Timeouts::default());
    let finish = result.unwrap();
    assert_eq!(text, "nửa");
    assert!(finish.broken);
    assert_eq!(finish.prompt_tokens, None);

    let endpoint = serve(|mut s, request| {
        assert!(request.contains(r#""stream_options":{"include_usage":true}"#));
        sse_head(&mut s);
        content(&mut s, "cả");
        chunk(
            &mut s,
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":4096}}\n\n",
        );
        chunk(&mut s, "data: [DONE]\n\n");
        s.write_all(b"0\r\n\r\n").unwrap();
    });
    let (result, ..) = run_request(&endpoint, &asked, Timeouts::default());
    let finish = result.unwrap();
    assert!(!finish.broken);
    assert_eq!(finish.prompt_tokens, Some(4096));
}

#[test]
fn reads_a_single_json_answer_from_a_server_that_ignores_stream() {
    let endpoint = serve(|mut s, _| {
        let body = r#"{"choices":[{"message":{"content":"một lần"},"finish_reason":"stop"}]}"#;
        write!(
            s,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    });
    let (result, text, _) = run(&endpoint, Timeouts::default());
    assert!(result.is_ok());
    assert_eq!(text, "một lần");
}

#[test]
fn maps_error_statuses_to_clear_errors() {
    for (status, body, check) in [
        (
            404,
            r#"{"error":{"message":"model 'tiny' not found"}}"#,
            "model",
        ),
        (
            400,
            r#"{"error":"the request exceeds the available context size"}"#,
            "context",
        ),
        (500, "boom\nmore", "http"),
    ] {
        let endpoint = serve(move |mut s, _| {
            write!(
                s,
                "HTTP/1.1 {status} X\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let (result, _, _) = run(&endpoint, Timeouts::default());
        let error = result.unwrap_err();
        match check {
            "model" => assert_eq!(error, Error::ModelNotFound("tiny".into())),
            "context" => assert!(matches!(error, Error::ContextTooLong(_)), "{error:?}"),
            _ => assert_eq!(
                error,
                Error::Http {
                    status: 500,
                    message: "boom".into()
                }
            ),
        }
        assert!(!error.describe(true).is_empty());
    }
}

#[test]
fn a_server_error_inside_the_stream_stops_with_its_message() {
    let endpoint = serve(|mut s, _| {
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"a\"}}]}\n\ndata: {\"error\":{\"message\":\"out of memory\"}}\n\n")
            .unwrap();
    });
    let (result, text, _) = run(&endpoint, Timeouts::default());
    assert_eq!(result.unwrap_err(), Error::Server("out of memory".into()));
    assert_eq!(text, "a");
}

#[test]
fn cancel_closes_a_running_stream_quickly() {
    let endpoint = serve(|mut s, _| {
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n")
            .unwrap();
        for _ in 0..400 {
            if s.write_all(b"data: {\"choices\":[{\"delta\":{\"content\":\"x\"}}]}\n\n")
                .is_err()
            {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
    });
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let mut cancelled_at = None;
    let mut count = 0;
    let result = chat(
        &endpoint,
        &request(),
        Timeouts::default(),
        1 << 20,
        &cancel,
        &mut |e| {
            if let Event::Text(_) = e {
                count += 1;
                if count == 5 {
                    flag.store(true, Ordering::Release);
                    cancelled_at = Some(Instant::now());
                }
            }
        },
    );
    assert_eq!(result.unwrap_err(), Error::Cancelled);
    assert!(cancelled_at.unwrap().elapsed() < Duration::from_millis(200));
}

#[test]
fn waits_are_bounded_before_and_during_the_answer() {
    // Nothing after the headers: the first-token wait applies.
    let endpoint = serve(|mut s, _| {
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n")
            .unwrap();
        thread::sleep(Duration::from_secs(2));
    });
    let short = Timeouts {
        connect: Duration::from_secs(1),
        first: Duration::from_millis(300),
        idle: Duration::from_secs(30),
    };
    let started = Instant::now();
    let (result, _, _) = run(&endpoint, short);
    assert_eq!(
        result.unwrap_err(),
        Error::Timeout {
            stage: Stage::FirstToken,
            seconds: 1
        }
    );
    assert!(started.elapsed() < Duration::from_secs(1));
    // Text, then silence: the idle wait applies.
    let endpoint = serve(|mut s, _| {
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"a\"}}]}\n\n").unwrap();
        thread::sleep(Duration::from_secs(2));
    });
    let short = Timeouts {
        connect: Duration::from_secs(1),
        first: Duration::from_secs(30),
        idle: Duration::from_millis(300),
    };
    let (result, text, _) = run(&endpoint, short);
    assert!(matches!(
        result,
        Err(Error::Timeout {
            stage: Stage::Idle,
            ..
        })
    ));
    assert_eq!(text, "a");
}

#[test]
fn output_stops_at_the_size_limit_on_a_character_boundary() {
    let endpoint = serve(|mut s, _| {
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n")
            .unwrap();
        for _ in 0..10 {
            let _ = s.write_all(
                "data: {\"choices\":[{\"delta\":{\"content\":\"ếếế\"}}]}\n\n".as_bytes(),
            );
        }
    });
    let cancel = AtomicBool::new(false);
    let mut text = String::new();
    let finish = chat(
        &endpoint,
        &request(),
        Timeouts::default(),
        10,
        &cancel,
        &mut |e| {
            if let Event::Text(t) = e {
                text.push_str(&t);
            }
        },
    )
    .unwrap();
    assert!(finish.truncated);
    assert_eq!(text, "ếếế");
}

#[test]
fn nothing_listening_is_reported_as_unreachable() {
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let endpoint = Endpoint::loopback(port);
    let (result, _, _) = run(&endpoint, Timeouts::default());
    assert!(
        matches!(result, Err(Error::Unreachable { .. })),
        "{result:?}"
    );
    assert!(result.unwrap_err().describe(true).contains("LM Studio"));
}

#[test]
fn lists_models_from_openai_style_answers() {
    let endpoint = serve(|mut s, request| {
        assert!(request.starts_with("GET /v1/models "));
        let body = r#"{"object":"list","data":[{"id":"qwen2.5:0.5b"},{"id":"gemma-3"}]}"#;
        write!(
            s,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    });
    let cancel = AtomicBool::new(false);
    let models = list_models(&endpoint, Duration::from_secs(1), &cancel).unwrap();
    assert_eq!(models, vec!["qwen2.5:0.5b", "gemma-3"]);
}

/// This computer's address on its local network, when it has a private one
/// (found by asking which interface would reach a documentation address; no
/// packet is sent).
fn lan_address() -> Option<std::net::IpAddr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (guinea_llm::is_local_ip(ip) && !ip.is_loopback()).then_some(ip)
}

#[test]
fn reaches_a_server_on_a_local_network_address() {
    let Some(ip) = lan_address() else {
        eprintln!("no private LAN address here; skipped");
        return;
    };
    let Ok(listener) = TcpListener::bind((ip, 0)) else {
        eprintln!("cannot listen on {ip}; skipped");
        return;
    };
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let mut buf = [0u8; 4096];
        let n = s.read(&mut buf).unwrap();
        let request = String::from_utf8_lossy(&buf[..n]).to_string();
        assert!(request.starts_with("GET /v1/models "), "{request}");
        assert!(request.contains(&format!("Host: {ip}:{port}")), "{request}");
        let body = r#"{"data":[{"id":"llama3.2"}]}"#;
        write!(
            s,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    });
    let endpoint = Endpoint::parse(&format!("http://{ip}:{port}/v1")).unwrap();
    assert!(!endpoint.is_this_computer());
    let cancel = AtomicBool::new(false);
    let models = list_models(&endpoint, Duration::from_secs(2), &cancel).unwrap();
    assert_eq!(models, vec!["llama3.2".to_string()]);
}

#[test]
fn probe_also_checks_the_chosen_server_on_another_port() {
    let endpoint = serve(|mut s, request| {
        assert!(request.starts_with("GET /v1/models "));
        let body = r#"{"data":[{"id":"phi-4-mini"}]}"#;
        write!(
            s,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    });
    let found = guinea_llm::probe(Duration::from_millis(400), Some(&endpoint));
    let ours = found
        .iter()
        .find(|f| f.endpoint == endpoint)
        .expect("the chosen server is probed");
    assert_eq!(ours.models, vec!["phi-4-mini".to_string()]);
}

#[test]
fn a_local_name_that_does_not_resolve_is_unreachable_not_a_panic() {
    let endpoint = Endpoint::parse("http://guinea-note-test-nowhere.invalid-but.local:1234/v1");
    // `.local` ending, so it is accepted and resolved only when called.
    let endpoint = endpoint.unwrap();
    let cancel = AtomicBool::new(false);
    let result = list_models(&endpoint, Duration::from_millis(500), &cancel);
    assert!(
        matches!(
            result,
            Err(Error::Unreachable { .. }) | Err(Error::NotLocalNetwork(_))
        ),
        "{result:?}"
    );
}
