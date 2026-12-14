//! Run the guide's actual Python samples against a loopback HTTP fixture.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Scenario {
    Complete,
    Interrupted,
    DropHeaders,
    Embeddings,
}

fn serve(mut stream: TcpStream, case: Scenario) {
    // Windows inherits the listening socket's nonblocking mode on accept.
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut reader = BufReader::new(&stream);
    let mut headers = String::new();
    loop {
        let mut line = String::new();
        assert!(reader.read_line(&mut line).unwrap() > 0);
        if line == "\r\n" {
            break;
        }
        headers.push_str(&line);
    }
    let headers = headers.to_ascii_lowercase();
    assert!(headers.contains("authorization: bearer synthetic\r\n"));
    let length: usize = headers
        .lines()
        .find_map(|line| line.strip_prefix("content-length: "))
        .unwrap()
        .parse()
        .unwrap();
    let mut data = vec![0; length];
    reader.read_exact(&mut data).unwrap();
    let body: Value = serde_json::from_slice(&data).unwrap();
    let (mime, id, response) = if case == Scenario::Embeddings {
        assert!(headers.starts_with("post /v1/embeddings "));
        assert_eq!(
            body["input"],
            json!(["Invoice payment terms", "Hardware installation guide"])
        );
        assert_eq!(body["encoding_format"], "base64");
        assert_eq!(body["dimensions"], 2);
        ("application/json","batch-receipt",json!({"object":"list","model":body["model"],
 "data":[{"object":"embedding","index":0,"embedding":"AACAPwAAAAA="},{"object":"embedding","index":1,"embedding":"AAAAAAAAgD8="}],
 "usage":{"prompt_tokens":8,"total_tokens":8},"channel":{"request":"batch-receipt","micro_gbp":2}}).to_string())
    } else {
        assert!(headers.starts_with("post /v1/chat/completions "));
        assert_eq!(body["stop"], json!(["END"]));
        assert_eq!(body["stream"], true);
        assert_eq!(body["model"], "fixture");
        if case == Scenario::DropHeaders {
            return;
        }
        if case == Scenario::Interrupted {
            (
                "text/event-stream",
                "interrupted-test",
                "data: {\"error\":{\"message\":\"Provider stream interrupted\"}}\n\n".to_string(),
            )
        } else {
            let mut text = String::new();
            for mut chunk in [
                json!({"choices":[{"index":0,"delta":{"content":"Mars"},"finish_reason":null}]}),
                json!({"choices":[{"index":0,"delta":{},"finish_reason":"stop","native_finish_reason":"stop_sequence","native_stop_sequence":"END"}]}),
                json!({"choices":[],"channel":{"request":"synthetic-receipt","micro_gbp":10}}),
            ] {
                chunk["id"] = json!("test");
                chunk["model"] = json!("fixture");
                chunk["created"] = json!(1);
                chunk["object"] = json!("chat.completion.chunk");
                text.push_str(&format!("data: {chunk}\n\n"));
            }
            text.push_str("data: [DONE]\n\n");
            ("text/event-stream", "synthetic-receipt", text)
        }
    };
    write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nX-Channel-Request-Id: {id}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{response}",response.len()).unwrap();
}

fn run(case: Scenario) {
    let page = include_str!("../../cloudflare-public/docs/client-sdks.html");
    let id = if case == Scenario::Embeddings {
        "python-embedding-batch"
    } else {
        "python-claude-stream"
    };
    let section = page.split_once(&format!("id=\"{id}\"")).unwrap().1;
    let example = section
        .split_once("<pre>")
        .unwrap()
        .1
        .split_once("</pre>")
        .unwrap()
        .0;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = "https://app.example.com/v1";
    assert_eq!(example.matches(url).count(), 1);
    let source = example
        .replace(
            url,
            &format!("http://{}/v1", listener.local_addr().unwrap()),
        )
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&");
    let mut child = Command::new(std::env::var_os("PYTHON").unwrap_or_else(|| "python".into()))
        .args(["-c", &source])
        .env("CHANNEL_API_KEY", "synthetic")
        .env("CHANNEL_MODEL", "fixture")
        .env("NO_PROXY", "*")
        .env_remove("HTTP_PROXY")
        .env_remove("HTTPS_PROXY")
        .env_remove("ALL_PROXY")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    let mut attempts = 0;
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(45) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("Python SDK timed out during {case:?}");
        }
        match listener.accept() {
            Ok((stream, _)) => {
                attempts += 1;
                serve(stream, case);
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(10)),
            Err(e) => panic!("{e}"),
        }
    }
    let out = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(attempts, 1, "{case:?} {stderr}");
    assert_eq!(
        out.status.success(),
        matches!(case, Scenario::Complete | Scenario::Embeddings),
        "{stderr}"
    );
    match case {
        Scenario::Complete => {
            assert!(stdout.starts_with("Statement request: synthetic-receipt\n"));
            for expected in ["Mars", "stop_sequence END", "synthetic-receipt GBP 0.00001"] {
                assert!(stdout.contains(expected), "{stdout}")
            }
        }
        Scenario::Interrupted => {
            assert_eq!(stdout.trim(), "Statement request: interrupted-test");
            assert!(
                stderr.contains("APIError:") && stderr.contains("Provider stream interrupted"),
                "{stderr}"
            );
        }
        Scenario::DropHeaders => assert!(stderr.contains("APIConnectionError:"), "{stderr}"),
        Scenario::Embeddings => assert_eq!(
            stdout.lines().collect::<Vec<_>>(),
            [
                "Invoice payment terms [1.0, 0.0]",
                "Hardware installation guide [0.0, 1.0]",
                "batch-receipt GBP 0.000002"
            ]
        ),
    }
}

#[test]
#[ignore = "requires Python with the OpenAI SDK installed"]
fn published_sdk_examples() {
    for case in [
        Scenario::Complete,
        Scenario::Interrupted,
        Scenario::DropHeaders,
        Scenario::Embeddings,
    ] {
        run(case)
    }
}
