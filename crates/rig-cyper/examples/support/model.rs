//! A deterministic Chat Completions peer. The final answer is sent only after
//! checking that Rig returned the tool's actual output with the original call ID.
use super::tcp::*;
use serde_json::{Value, json};
use std::{
    io::Write,
    net::{TcpListener, TcpStream},
    sync::mpsc,
    time::Duration,
};

fn incoming(listener: &TcpListener) -> (TcpStream, Value) {
    let mut socket = accept(listener);
    let (head, body) = request(&mut socket);
    assert!(head.starts_with("POST /v1/chat/completions HTTP/1.1"));
    assert!(
        head.to_lowercase()
            .contains("authorization: bearer local-demo\r\n")
    );
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["model"], "gpt-4o-mini");
    (socket, body)
}

fn completion(mut socket: TcpStream, message: Value, reason: &str) {
    let body = json!({
        "id":"local-response", "object":"chat.completion", "created":1, "model":"gpt-4o-mini",
        "choices":[{"index":0,"message":message,"finish_reason":reason}],
        "usage":{"prompt_tokens":5,"completion_tokens":2,"total_tokens":7}
    });
    reply(
        &mut socket,
        "200 OK",
        "Connection: close\r\nContent-Type: application/json\r\n",
        body.to_string().as_bytes(),
    );
}

fn event(text: &str, reason: Option<&str>) -> String {
    let data = json!({
        "id":"local-stream", "object":"chat.completion.chunk", "created":1, "model":"gpt-4o-mini",
        "choices":[{"index":0, "delta":{"content":text}, "finish_reason":reason}]
    });
    format!("data: {data}\r\n\r\n")
}

pub fn serve(listener: TcpListener, consumed: mpsc::Receiver<()>) {
    let (socket, doc) = incoming(&listener);
    assert_ne!(doc["stream"], true);
    completion(
        socket,
        json!({"role":"assistant","content":"文章摘要"}),
        "stop",
    );

    let (mut socket, doc) = incoming(&listener);
    assert_eq!(doc["stream"], true);
    socket.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n").unwrap();
    // Split a UTF-8 code point across two HTTP chunks. Do not emit the rest
    // until the consumer has actually seen the first decoded event.
    let first = event("流", None);
    let split = first.find('流').unwrap() + 1;
    let (a, b) = first.as_bytes().split_at(split);
    chunk(&mut socket, a);
    chunk(&mut socket, b);
    consumed.recv_timeout(Duration::from_secs(5)).unwrap();
    let combined = format!(
        "{}{}data: [DONE]\r\n\r\n",
        event("式", None),
        event("回复", Some("stop"))
    );
    chunk(&mut socket, combined.as_bytes());
    chunk(&mut socket, b"");
    drop(socket);

    let (socket, doc) = incoming(&listener);
    assert_eq!(doc["tools"][0]["function"]["name"], "add");
    completion(
        socket,
        json!({
            "role":"assistant", "content":null,
            "tool_calls":[{"id":"local-add","type":"function",
                "function":{"name":"add","arguments":"{\"a\":17,\"b\":25}"}}]
        }),
        "tool_calls",
    );

    let (socket, doc) = incoming(&listener);
    let result = doc["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(result["role"], "tool");
    assert_eq!(result["tool_call_id"], "local-add");
    assert_eq!(result["content"], "42");
    completion(
        socket,
        json!({"role":"assistant","content":"17 + 25 = 42"}),
        "stop",
    );
}
