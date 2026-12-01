use crate::{api, mcp_tools};
use axum::{
    body::Bytes,
    http::{HeaderMap, Method, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

const LEGACY: &str = "2025-03-26";
const CURRENT: &str = "2025-11-25";

fn supported(version: &str) -> bool {
    matches!(version, LEGACY | "2025-06-18" | CURRENT)
}

fn rpc_error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn invalid(message: &str) -> Value {
    rpc_error(&Value::Null, -32600, message)
}

fn json_response(status: StatusCode, value: Value) -> Response {
    (status, [("cache-control", "no-store")], Json(value)).into_response()
}

pub(crate) async fn handle(
    app: api::App,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let version = match headers.get("MCP-Protocol-Version") {
        None => LEGACY,
        Some(header) => match header.to_str() {
            Ok(version) if supported(version) => version,
            _ => {
                return json_response(
                    StatusCode::BAD_REQUEST,
                    invalid("不支持此 MCP-Protocol-Version"),
                );
            }
        },
    };
    if method != Method::POST {
        return (StatusCode::METHOD_NOT_ALLOWED, [("allow", "POST")]).into_response();
    }
    let version = version.to_owned();
    match tokio::task::spawn_blocking(move || respond(&app, &body, &version)).await {
        Ok(response) => response,
        Err(error) => {
            eprintln!("MCP 请求处理失败: {error}");
            json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                rpc_error(&Value::Null, -32603, "服务内部错误"),
            )
        }
    }
}

fn respond(app: &api::App, body: &[u8], version: &str) -> Response {
    let message = match serde_json::from_slice::<Value>(body) {
        Ok(message) => message,
        Err(_) => {
            return json_response(
                StatusCode::BAD_REQUEST,
                rpc_error(&Value::Null, -32700, "无效的 JSON"),
            );
        }
    };
    if let Some(batch) = message.as_array() {
        if version != LEGACY
            || batch.is_empty()
            || batch.iter().any(|m| m["method"] == "initialize")
        {
            return json_response(StatusCode::BAD_REQUEST, invalid("需要单条 JSON-RPC 消息"));
        }
        // The March revision accepted batches. Send each correlated reply as its
        // own message, finish the response, and keep no stream or session open.
        let replies: Vec<_> = batch
            .iter()
            .filter_map(|request| dispatch(app, request, version))
            .collect();
        return match replies.as_slice() {
            [] => StatusCode::ACCEPTED.into_response(),
            [reply] => json_response(StatusCode::OK, reply.clone()),
            _ => {
                let mut stream = String::new();
                for reply in replies {
                    use std::fmt::Write;
                    writeln!(stream, "event: message\ndata: {reply}\n").unwrap();
                }
                (
                    [
                        ("content-type", "text/event-stream"),
                        ("cache-control", "no-store"),
                    ],
                    stream,
                )
                    .into_response()
            }
        };
    }
    match dispatch(app, &message, version) {
        None => StatusCode::ACCEPTED.into_response(),
        Some(reply) => {
            let status = if reply["error"]["code"] == -32600 {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::OK
            };
            json_response(status, reply)
        }
    }
}

fn dispatch(app: &api::App, request: &Value, version: &str) -> Option<Value> {
    let id = request.get("id");
    if request["jsonrpc"] != "2.0"
        || id.is_some_and(|id| !(id.is_string() || id.is_i64() || id.is_u64()))
    {
        return Some(invalid("无效的 JSON-RPC 2.0 消息或请求编号"));
    }
    if request.get("method").is_none() {
        let result = request.get("result");
        let error = request.get("error");
        if id.is_some()
            && ((result.is_some_and(Value::is_object) && error.is_none())
                || (result.is_none()
                    && error.is_some_and(|e| e["code"].is_i64() && e["message"].is_string())))
        {
            return None;
        }
        return Some(invalid("消息缺少 method 或有效的响应内容"));
    }
    let Some(method) = request["method"].as_str() else {
        return Some(invalid("method 必须是字符串"));
    };
    if request.get("result").is_some() || request.get("error").is_some() {
        return Some(invalid("请求和通知不能包含 result 或 error"));
    }
    if request.get("params").is_some_and(|p| !p.is_object()) {
        return Some(rpc_error(
            id.unwrap_or(&Value::Null),
            -32600,
            "params 必须是对象",
        ));
    }
    // A notification has no id. Acknowledge it without invoking any tool.
    let id = id?;
    let params = &request["params"];
    let result = match method {
        "initialize" => {
            let requested = params["protocolVersion"].as_str();
            if requested.is_none()
                || !params["capabilities"].is_object()
                || !params["clientInfo"]["name"].is_string()
                || !params["clientInfo"]["version"].is_string()
            {
                return Some(rpc_error(
                    id,
                    -32602,
                    "initialize 需要协议版本、客户端信息和能力",
                ));
            }
            json!({
                "protocolVersion": requested.filter(|v| supported(v)).unwrap_or(CURRENT),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": env!("CARGO_PKG_NAME"), "version": env!("CARGO_PKG_VERSION")}
            })
        }
        "ping" => json!({}),
        "tools/list" => {
            if params.get("cursor").is_some() {
                return Some(rpc_error(id, -32602, "工具列表已一次返回，游标无效"));
            }
            mcp_tools::list()
        }
        "tools/call" => {
            let Some(name) = params["name"].as_str() else {
                return Some(rpc_error(id, -32602, "缺少工具名称"));
            };
            let Some(call) = mcp_tools::handler(name) else {
                return Some(rpc_error(id, -32602, "不存在此工具"));
            };
            let args = match params.get("arguments") {
                None => json!({}),
                Some(args) if args.is_object() => args.clone(),
                _ => return Some(rpc_error(id, -32602, "arguments 必须是对象")),
            };
            match call(&app.store, name, args) {
                Ok(data) => {
                    let mut result = json!({"content":[{"type":"text", "text":data.to_string()}]});
                    if version != LEGACY {
                        result["structuredContent"] = data;
                    }
                    result
                }
                Err(error) => json!({
                    "isError": true,
                    "content": [{"type":"text", "text":error.to_string()}]
                }),
            }
        }
        _ => return Some(rpc_error(id, -32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}
