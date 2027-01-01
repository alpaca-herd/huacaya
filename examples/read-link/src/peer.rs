//! A minimal loopback peer for this example. Each connection has one request.
//! Both peers are driven by the same Compio runtime as the agent.
use compio::{
    io::{AsyncRead, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};
use serde_json::{Value, json};

pub async fn request(listener: &TcpListener, line: &str) -> (TcpStream, Vec<u8>) {
    let (mut socket, addr) = listener.accept().await.unwrap();
    assert!(addr.ip().is_loopback());
    let mut request = Vec::new();
    let mut read = async || {
        let (n, chunk) = socket.read(Vec::with_capacity(4096)).await.unwrap();
        assert_ne!(n, 0, "client closed an incomplete request");
        chunk
    };
    let offset = loop {
        request.extend_from_slice(&read().await);
        assert!(request.len() <= 64 * 1024);
        if let Some(end) = request.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
            break end + 4;
        }
    };
    let head = std::str::from_utf8(&request[..offset]).unwrap();
    assert_eq!(head.lines().next().unwrap(), line);
    let length = head
        .lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .map_or(0, |(_, v)| v.trim().parse::<usize>().unwrap());
    assert!(length <= 64 * 1024);
    while request.len() < offset + length {
        request.extend_from_slice(&read().await);
    }
    assert_eq!(request.len(), offset + length);
    (socket, request.split_off(offset))
}

pub async fn reply(mut socket: TcpStream, mime: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    socket.write_all(response).await.unwrap();
}

async fn completion(socket: TcpStream, message: Value, reason: &str) {
    let frame = json!({
        "id": "demo", "object": "chat.completion", "model": "gpt-4o-mini", "created": 1,
        "choices": [{"index": 0, "message": message, "finish_reason": reason}]
    });
    reply(socket, "application/json", &frame.to_string()).await;
}

const POST: &str = "POST /v1/chat/completions HTTP/1.1";

pub async fn request_article(listener: &TcpListener) {
    let (socket, body) = request(listener, POST).await;
    let prompt: Value = serde_json::from_slice(&body).unwrap();
    let tool = &prompt["tools"][0]["function"];
    assert_eq!(tool["name"], "read_link");
    assert_eq!(tool["parameters"]["properties"]["id"]["type"], "integer");
    assert_eq!(tool["parameters"]["required"], json!(["id"]));
    completion(
        socket,
        json!({
            "role": "assistant", "content": null,
            "tool_calls": [{"id": "article-call", "type": "function",
                "function": {"name": "read_link", "arguments": "{\"id\":0}"}}]
        }),
        "tool_calls",
    )
    .await;
}

pub async fn model(listener: &TcpListener, expected: &str) {
    request_article(listener).await;
    let (socket, body) = request(listener, POST).await;
    let follow_up: Value = serde_json::from_slice(&body).unwrap();
    let result = follow_up["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(result["role"], "tool");
    assert_eq!(result["tool_call_id"], "article-call");
    assert_eq!(result["content"], expected);
    completion(
        socket,
        json!({"role":"assistant", "content":result["content"]}),
        "stop",
    )
    .await;
}
