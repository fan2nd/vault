use super::{router, App, Temp};
use axum::{
    body::{to_bytes, Body},
    http::{HeaderMap, Request, StatusCode},
};
use serde_json::{json, Value};
use tower::ServiceExt;

struct Wire {
    status: StatusCode,
    headers: HeaderMap,
    body: String,
}
impl Wire {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap()
    }
}

async fn send(app: &App, method: &str, body: &str, headers: &[(&str, &str)]) -> Wire {
    let mut request = Request::builder()
        .method(method)
        .uri("/mcp")
        .header("accept", "application/json, text/event-stream")
        .header("content-type", "application/json")
        .header("host", "127.0.0.1:8765");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = router(app.clone())
        .oneshot(request.body(Body::from(body.to_owned())).unwrap())
        .await
        .unwrap();
    let (parts, body) = response.into_parts();
    Wire {
        status: parts.status,
        headers: parts.headers,
        body: String::from_utf8(to_bytes(body, 1_000_000).await.unwrap().to_vec()).unwrap(),
    }
}

const CURRENT: &[(&str, &str)] = &[("MCP-Protocol-Version", "2025-11-25")];

#[tokio::test]
async fn negotiated_client_can_initialize_discover_and_read() {
    let tmp = Temp::new();
    let app = App::open(tmp.0.clone()).unwrap();
    for (requested, negotiated) in [
        ("2025-03-26", "2025-03-26"),
        ("2025-06-18", "2025-06-18"),
        ("2025-11-25", "2025-11-25"),
        ("2099-01-01", "2025-11-25"),
    ] {
        let body = json!({"jsonrpc":"2.0","id":"init","method":"initialize","params":{
            "protocolVersion":requested,"clientInfo":{"name":"indexer","version":"1.0"},"capabilities":{}
        }});
        let reply = send(&app, "POST", &body.to_string(), &[]).await;
        assert_eq!(reply.status, 200);
        assert_eq!(reply.json()["result"]["protocolVersion"], negotiated);
        assert_eq!(reply.json()["result"]["capabilities"], json!({"tools":{}}));
    }
    let notice = send(
        &app,
        "POST",
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        CURRENT,
    )
    .await;
    assert_eq!(notice.status, 202);
    assert!(notice.body.is_empty());
    let list = send(
        &app,
        "POST",
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
        CURRENT,
    )
    .await
    .json();
    assert!(list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|tool| tool["name"] == "search_items"));
    let call = send(
        &app,
        "POST",
        r#"{"jsonrpc":"2.0","id":"lookup","method":"tools/call","params":{"name":"search_items"}}"#,
        CURRENT,
    )
    .await
    .json();
    assert_eq!(call["id"], "lookup");
    let result = &call["result"];
    assert_eq!(result["structuredContent"]["total"], 0);
    assert_eq!(
        serde_json::from_str::<Value>(result["content"][0]["text"].as_str().unwrap()).unwrap(),
        result["structuredContent"]
    );
    let bad_tool = send(
        &app,
        "POST",
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"unknown_tool"}}"#,
        CURRENT,
    )
    .await
    .json();
    assert_eq!(bad_tool["error"]["code"], -32602);
    let missing = send(&app, "POST", r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"get_item","arguments":{"id":"missing"}}}"#, CURRENT).await.json();
    assert_eq!(missing["result"]["isError"], true);
}

#[tokio::test]
async fn malformed_envelopes_and_unsupported_http_are_distinct_from_notifications() {
    let tmp = Temp::new();
    let app = App::open(tmp.0.clone()).unwrap();
    for (body, code) in [
        ("{", -32700),
        ("{}", -32600),
        (r#"{"method":"notifications/initialized"}"#, -32600),
        (r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#, -32600),
        (
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":[]}"#,
            -32600,
        ),
    ] {
        let reply = send(&app, "POST", body, CURRENT).await;
        assert_eq!(reply.status, 400);
        assert_eq!(reply.json()["error"]["code"], code);
    }
    let ping = r#"{"jsonrpc":"2.0","id":5,"method":"ping"}"#;
    let reply = send(
        &app,
        "POST",
        ping,
        &[("MCP-Protocol-Version", "2020-01-01")],
    )
    .await;
    assert_eq!(reply.status, 400);
    for method in ["GET", "DELETE"] {
        let reply = send(&app, method, "", CURRENT).await;
        assert_eq!(reply.status, 405);
        assert_eq!(reply.headers["allow"], "POST");
    }
    assert_eq!(
        send(&app, "POST", ping, &[("origin", "https://example.test")])
            .await
            .status,
        403
    );
    let reply = send(
        &app,
        "POST",
        r#"{"jsonrpc":"2.0","id":"q","method":"items/delete"}"#,
        CURRENT,
    )
    .await;
    assert_eq!(reply.json()["error"]["code"], -32601);
    assert_eq!(reply.json()["id"], "q");
}

#[tokio::test]
async fn only_legacy_batches_accept_multiple_requests_and_skip_notification_replies() {
    let tmp = Temp::new();
    let app = App::open(tmp.0.clone()).unwrap();
    let batch = json!([
        {"jsonrpc":"2.0","id":21,"method":"ping"},
        {"jsonrpc":"2.0","method":"notifications/initialized"},
        {"jsonrpc":"2.0","id":"b","method":"ping"}
    ]);
    let modern = send(&app, "POST", &batch.to_string(), CURRENT).await;
    assert_eq!(modern.status, 400);
    let march = send(&app, "POST", &batch.to_string(), &[]).await;
    assert_eq!(march.status, 200);
    assert_eq!(march.headers["content-type"], "text/event-stream");
    let replies: Vec<Value> = march
        .body
        .lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[0]["id"], 21);
    assert_eq!(replies[1]["id"], "b");
    let replies_only = send(
        &app,
        "POST",
        r#"[{"jsonrpc":"2.0","id":0,"result":{}}]"#,
        &[],
    )
    .await;
    assert_eq!(replies_only.status, 202);
    assert!(replies_only.body.is_empty());
}
