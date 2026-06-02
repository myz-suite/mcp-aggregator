use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, Request, Response, StatusCode};
use axum::routing::{get, post};
use axum::Router;
use log::{debug, error, info, warn};
use serde_json::{json, Value};

use crate::runtime::{McpManager, McpSession, SUPPORTED_PROTOCOL_VERSION};

pub async fn start_http_server(manager: McpManager, addr: SocketAddr) {
    info!("starting MCP HTTP gateway at {}", addr);
    let app = Router::new()
        .route("/mcp", post(handle_post).get(handle_get))
        .route("/health", get(handle_health))
        .with_state(manager);
    if let Ok(listener) = tokio::net::TcpListener::bind(addr).await {
        if let Err(err) = axum::serve(listener, app).await {
            error!("MCP HTTP gateway exited with error: {}", err);
        }
    } else {
        error!("failed to bind MCP HTTP gateway listener at {}", addr);
    }
}

async fn handle_health() -> Response<Body> {
    Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "application/json")
        .body(Body::from(r#"{"status":"ok"}"#))
        .unwrap()
}

async fn handle_get() -> Response<Body> {
    let status = StatusCode::OK;
    debug!("HTTP GET /mcp (SSE stub) -> status={}", status);
    Response::builder()
        .status(StatusCode::OK)
        .header(axum::http::header::CONTENT_TYPE, "text/event-stream")
        .body(Body::empty())
        .unwrap()
}

async fn handle_post(
    State(manager): State<McpManager>,
    req: Request<Body>,
) -> Result<Response<Body>, StatusCode> {
    let (parts, body) = req.into_parts();
    let headers = parts.headers;
    debug!("HTTP POST /mcp request: headers={:?}", headers);

    let bytes = to_bytes(body, 1024 * 1024)
        .await
        .map_err(|_| {
            warn!("failed to read MCP HTTP request body");
            StatusCode::BAD_REQUEST
        })?;
    let msg: Value = serde_json::from_slice(&bytes).map_err(|_| {
        warn!("failed to parse MCP HTTP request body as JSON");
        StatusCode::BAD_REQUEST
    })?;
    let method = msg.get("method").and_then(|v| v.as_str());
    let id = msg.get("id").cloned();
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    if method.is_none() {
        return Ok(empty_accepted_response());
    }
    let method = method.unwrap();
    if id.is_none() {
        return Ok(empty_accepted_response());
    }
    let id_value = id.unwrap();
    if method == "initialize" {
        let protocol_version = params
            .get("protocolVersion")
            .and_then(|v| v.as_str())
            .unwrap_or(SUPPORTED_PROTOCOL_VERSION);
        if protocol_version != SUPPORTED_PROTOCOL_VERSION {
            warn!(
                "unsupported MCP protocol version from client: {}, expected {}",
                protocol_version, SUPPORTED_PROTOCOL_VERSION
            );
            let body = json!({
                "jsonrpc": "2.0",
                "id": id_value,
                "error": {
                    "code": -32602,
                    "message": "Unsupported protocol version"
                }
            });
            let status = StatusCode::OK;
            debug!(
                "HTTP POST /mcp initialize response: status={} error=Unsupported protocol version",
                status
            );
            return Ok(json_response(body, None, status));
        }
        let session = manager.create_session(protocol_version.to_string());
        let result = json!({
            "protocolVersion": SUPPORTED_PROTOCOL_VERSION,
            "capabilities": {
                "tools": {
                    "listChanged": false
                }
            },
            "serverInfo": {
                "name": "mcp-proxy",
                "version": "0.1.0"
            }
        });
        let body = json!({
            "jsonrpc": "2.0",
            "id": id_value,
            "result": result
        });
        let mut extra_headers = HeaderMap::new();
        extra_headers.insert(
            "Mcp-Session-Id",
            HeaderValue::from_str(&session.id).unwrap(),
        );
        extra_headers.insert(
            "MCP-Protocol-Version",
            HeaderValue::from_static(SUPPORTED_PROTOCOL_VERSION),
        );
        let status = StatusCode::OK;
        debug!(
            "HTTP POST /mcp initialize response: status={} session_id={}",
            status, session.id
        );
        return Ok(json_response(body, Some(extra_headers), status));
    }
    let session_id = headers
        .get("Mcp-Session-Id")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if session_id.is_empty() {
        warn!("missing Mcp-Session-Id on non-initialize MCP request");
        return Err(StatusCode::BAD_REQUEST);
    }
    let session = manager
        .get_session(session_id)
        .ok_or(StatusCode::NOT_FOUND)?;
    let header_version = headers
        .get("MCP-Protocol-Version")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if header_version != session.protocol_version {
        return Err(StatusCode::BAD_REQUEST);
    }
    if method == "tools/list" {
        let response = handle_tools_list(&manager, session, id_value, params).await?;
        debug!(
            "HTTP POST /mcp tools/list response: status={}",
            response.status()
        );
        return Ok(response);
    }
    if method == "tools/call" {
        let response = handle_tools_call(&manager, session, id_value, params).await?;
        debug!(
            "HTTP POST /mcp tools/call response: status={}",
            response.status()
        );
        return Ok(response);
    }
    let body = json!({
        "jsonrpc": "2.0",
        "id": id_value,
        "error": {
            "code": -32601,
            "message": "Method not implemented"
        }
    });
    let status = StatusCode::OK;
    debug!(
        "HTTP POST /mcp unknown method '{}' response: status={}",
        method, status
    );
    Ok(json_response(body, None, status))
}

fn empty_accepted_response() -> Response<Body> {
    let status = StatusCode::ACCEPTED;
    debug!(
        "HTTP POST /mcp response: status={} (empty 202 Accepted)",
        status
    );
    Response::builder()
        .status(status)
        .body(Body::empty())
        .unwrap()
}

fn json_response(body: Value, extra_headers: Option<HeaderMap>, status: StatusCode) -> Response<Body> {
    let bytes = serde_json::to_vec(&body).unwrap();
    let mut builder = Response::builder()
        .status(status)
        .header(axum::http::header::CONTENT_TYPE, "application/json");
    if let Some(extra) = extra_headers {
        for (name, value) in extra {
            if let Some(name) = name {
                builder = builder.header(name, value);
            }
        }
    }
    builder.body(Body::from(bytes)).unwrap()
}

async fn handle_tools_list(
    manager: &McpManager,
    session: Arc<McpSession>,
    id: Value,
    _params: Value,
) -> Result<Response<Body>, StatusCode> {
    let mut tools_out = Vec::new();
    for server in manager.servers() {
        let tools = match server.list_tools().await {
            Ok(t) => t,
            Err(err) => {
                error!(
                    "failed to list tools from MCP server {}: {}",
                    server.id, err
                );
                continue;
            }
        };
        for tool in tools {
            let name = tool
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if name.is_empty() {
                continue;
            }
            let external_name = if let Some(alias) = server.config.aliases.get(&name) {
                alias.clone()
            } else if let Some(prefix) = &server.config.prefix {
                if prefix.ends_with('.') || prefix.ends_with('/') || prefix.ends_with(':') {
                    format!("{prefix}{name}")
                } else {
                    format!("{prefix}.{name}")
                }
            } else {
                name.clone()
            };
            let mut tool_value = tool.clone();
            if let Some(obj) = tool_value.as_object_mut() {
                obj.insert("name".to_string(), Value::String(external_name.clone()));
                let annotations = obj
                    .entry("annotations".to_string())
                    .or_insert_with(|| Value::Object(serde_json::Map::new()));
                if let Value::Object(map) = annotations {
                    let mut gateway = serde_json::Map::new();
                    gateway.insert("serverId".to_string(), Value::String(server.id.clone()));
                    gateway.insert("originalTool".to_string(), Value::String(name.clone()));
                    map.insert("mcpProxy".to_string(), Value::Object(gateway));
                }
            }
            session
                .insert_tool_mapping(external_name.clone(), server.id.clone(), name.clone())
                .await;
            tools_out.push(tool_value);
        }
    }
    let result = Value::Object({
        let mut map = serde_json::Map::new();
        map.insert("tools".to_string(), Value::Array(tools_out.clone()));
        map
    });
    let body = json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    });
    let status = StatusCode::OK;
    debug!(
        "HTTP POST /mcp tools/list response body built: status={} tools_count={}",
        status,
        tools_out.len()
    );
    Ok(json_response(body, None, status))
}

async fn handle_tools_call(
    manager: &McpManager,
    session: Arc<McpSession>,
    id: Value,
    params: Value,
) -> Result<Response<Body>, StatusCode> {
    let external_name = params
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if external_name.is_empty() {
        let body = json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": -32602,
                "message": "Missing tool name"
            }
        });
        let status = StatusCode::OK;
        debug!(
            "HTTP POST /mcp tools/call response: status={} error=Missing tool name",
            status
        );
        return Ok(json_response(body, None, status));
    }
    let route = match session.resolve_tool(&external_name).await {
        Some(r) => r,
        None => match manager.resolve_tool_global(&external_name) {
            Some(r) => {
                session
                    .insert_tool_mapping(
                        external_name.clone(),
                        r.server_id.clone(),
                        r.tool_name.clone(),
                    )
                    .await;
                r
            }
            None => {
                let body = json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": {
                        "code": -32602,
                        "message": "Unknown tool"
                    }
                });
                let status = StatusCode::OK;
                debug!(
                    "HTTP POST /mcp tools/call response: status={} error=Unknown tool",
                    status
                );
                return Ok(json_response(body, None, status));
            }
        },
    };
    let server = manager
        .inner
        .servers
        .read()
        .unwrap()
        .get(&route.server_id)
        .cloned()
        .ok_or(StatusCode::NOT_FOUND)?;
    let mut new_params = params.clone();
    if let Some(obj) = new_params.as_object_mut() {
        obj.insert("name".to_string(), Value::String(route.tool_name.clone()));
    }
    let result = server
        .request("tools/call", Some(new_params))
        .await
        .map_err(|err| {
            error!(
                "tools/call to downstream server {} failed: {}",
                route.server_id, err
            );
            StatusCode::BAD_GATEWAY
        })?;
    let body = json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    });
    let status = StatusCode::OK;
    debug!(
        "HTTP POST /mcp tools/call response body built: status={} server_id={} tool_name={}",
        status, route.server_id, route.tool_name
    );
    Ok(json_response(body, None, status))
}
