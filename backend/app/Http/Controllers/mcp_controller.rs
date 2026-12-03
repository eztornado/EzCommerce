//! Stateless MCP JSON-RPC endpoint (`POST {api_prefix}/mcp`), protected by the
//! regular admin JWT.

use larust_support::axum::body::Bytes;
use larust_support::axum::http::{HeaderMap, StatusCode};
use larust_support::axum::response::{IntoResponse, Response};
use larust_support::axum::Json;
use larust_support::serde_json::{json, Value};

use crate::support::auth;
use crate::support::core;
use crate::support::db;
use crate::support::mcp;

pub struct McpController;

fn rpc_ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
}

fn tool_result(result: Value) -> Value {
    let text = larust_support::serde_json::to_string_pretty(&result)
        .unwrap_or_else(|_| result.to_string());
    json!({
        "content": [{ "type": "text", "text": text }],
        "structuredContent": result,
        "isError": false
    })
}

fn tool_error(message: String) -> Value {
    json!({
        "content": [{ "type": "text", "text": message }],
        "isError": true
    })
}

async fn call_tool(
    params: &Value,
    admin_id: i64,
    public: Option<&mcp::PublicContext>,
) -> Result<Value, (i64, String)> {
    let name = params["name"]
        .as_str()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .ok_or((-32602, "Missing tool name.".to_string()))?;
    let catalogue = public
        .map(|_| mcp::public_tools())
        .unwrap_or_else(mcp::tools);
    let known = catalogue
        .as_array()
        .map(|tools| {
            tools
                .iter()
                .any(|tool| tool["name"].as_str() == Some(name))
        })
        .unwrap_or(false);
    if !known {
        return Err((-32602, format!("Unknown tool: {name}")));
    }
    let arguments = params
        .get("arguments")
        .cloned()
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    let result = if let Some(context) = public {
        mcp::call_public_tool(name, &arguments, context).await
    } else {
        mcp::call_tool(name, &arguments, admin_id).await
    };
    match result {
        Ok(result) => Ok(tool_result(result)),
        Err(error) => Ok(tool_error(error.message)),
    }
}

async fn process_request(
    request: Value,
    admin_id: i64,
    public: Option<&mcp::PublicContext>,
) -> Option<Value> {
    let id = request.get("id").cloned();
    let notification = id.is_none();
    let Some(object) = request.as_object() else {
        return if notification {
            None
        } else {
            Some(rpc_error(Value::Null, -32600, "Invalid Request"))
        };
    };
    if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return if notification {
            None
        } else {
            Some(rpc_error(
                id.unwrap_or(Value::Null),
                -32600,
                "Invalid Request",
            ))
        };
    }
    let Some(method) = object.get("method").and_then(Value::as_str) else {
        return if notification {
            None
        } else {
            Some(rpc_error(
                id.unwrap_or(Value::Null),
                -32600,
                "Invalid Request",
            ))
        };
    };
    let params = object.get("params").cloned().unwrap_or_else(|| json!({}));

    if notification {
        // `notifications/initialized` and future notifications need no reply.
        return None;
    }
    let id = id.unwrap_or(Value::Null);

    let result: Result<Value, (i64, String)> = match method {
        "initialize" => {
            let protocol = params["protocolVersion"]
                .as_str()
                .unwrap_or("2025-06-18");
            let is_public = public.is_some();
            Ok(json!({
                "protocolVersion": protocol,
                "capabilities": {
                    "tools": { "listChanged": false },
                    "resources": { "listChanged": false },
                    "prompts": { "listChanged": false }
                },
                "serverInfo": {
                    "name": if is_public { "EzCommerce Public MCP" } else { "EzCommerce MCP" },
                    "version": env!("CARGO_PKG_VERSION")
                },
                "instructions": if is_public {
                    "Public EzCommerce catalog tools. No authentication is required. Use tools/list to discover read-only catalog and store navigation operations."
                } else {
                    "EzCommerce administration tools. Authenticate with an admin JWT. Use tools/list to discover operations and tools/call to execute them."
                }
            }))
        }
        "notifications/initialized" => Ok(json!({})),
        "ping" => Ok(json!({})),
        "tools/list" => {
            let tools = if public.is_some() {
                mcp::public_tools()
            } else {
                mcp::tools()
            };
            Ok(json!({ "tools": tools }))
        }
        "tools/call" => call_tool(&params, admin_id, public).await,
        "resources/list" | "resources/templates/list" => {
            Ok(json!({ "resources": [], "resourceTemplates": [] }))
        }
        "prompts/list" => Ok(json!({ "prompts": [] })),
        _ => {
            return Some(rpc_error(id, -32601, "Method not found"));
        }
    };

    match result {
        Ok(result) => Some(rpc_ok(id, result)),
        Err((code, message)) => Some(rpc_error(id, code, &message)),
    }
}

fn request_base_url(headers: &HeaderMap) -> String {
    let host = headers
        .get("host")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            crate::config::app::config()["app_url"]
                .as_str()
                .unwrap_or("http://localhost:8000")
                .trim_start_matches("http://")
                .trim_start_matches("https://")
                .trim_end_matches('/')
                .to_string()
        });
    let domain = host.split(':').next().unwrap_or(&host);
    let scheme = headers
        .get("x-forwarded-proto")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            if domain == "localhost" || domain == "127.0.0.1" || domain.ends_with(".local") {
                "http".to_string()
            } else {
                "https".to_string()
            }
        });
    format!("{scheme}://{host}")
}

async fn public_context(headers: &HeaderMap) -> mcp::PublicContext {
    let channel = core::current_channel(headers)
        .await
        .unwrap_or_else(|_| db::empty_row());
    let channel_id = channel["id"].as_i64().unwrap_or(1);
    let locale = db::select_one(
        "SELECT `code` FROM `locales` WHERE `id` = ? LIMIT 1",
        &[channel["default_locale_id"].clone()],
    )
    .await
    .ok()
    .flatten()
    .and_then(|row| row["code"].as_str().map(str::to_string))
    .unwrap_or_else(|| "en".to_string());
    let currency = db::select_one(
        "SELECT `code` FROM `currencies` WHERE `id` = ? LIMIT 1",
        &[channel["base_currency_id"].clone()],
    )
    .await
    .ok()
    .flatten()
    .and_then(|row| row["code"].as_str().map(str::to_string))
    .unwrap_or_else(|| "EUR".to_string());
    let store_name = db::select_one(
        "SELECT `name` FROM `channel_translations` WHERE `channel_id` = ? AND `locale` = ? LIMIT 1",
        &[Value::from(channel_id), Value::String(locale.clone())],
    )
    .await
    .ok()
    .flatten()
    .or(db::select_one(
        "SELECT `name` FROM `channel_translations` WHERE `channel_id` = ? ORDER BY `id` LIMIT 1",
        &[Value::from(channel_id)],
    )
    .await
    .ok()
    .flatten())
    .and_then(|row| row["name"].as_str().map(str::to_string))
    .unwrap_or_else(|| "EzCommerce".to_string());

    mcp::PublicContext {
        base_url: request_base_url(headers),
        channel_id,
        locale,
        currency,
        store_name,
    }
}

async fn handle_payload(
    body: Bytes,
    admin_id: i64,
    public: Option<mcp::PublicContext>,
) -> Response {
    let payload: Value = match larust_support::serde_json::from_slice(&body) {
        Ok(payload) => payload,
        Err(_) => {
            return Json(rpc_error(Value::Null, -32700, "Parse error")).into_response();
        }
    };

    if let Value::Array(requests) = payload {
        let mut responses = Vec::new();
        for request in requests {
            if let Some(response) = process_request(request, admin_id, public.as_ref()).await {
                responses.push(response);
            }
        }
        if responses.is_empty() {
            return StatusCode::ACCEPTED.into_response();
        }
        return Json(Value::Array(responses)).into_response();
    }

    match process_request(payload, admin_id, public.as_ref()).await {
        Some(response) => Json(response).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    }
}

impl McpController {
    /// `POST {api_prefix}/mcp` - admin JSON-RPC 2.0 (JWT required).
    pub async fn handle(admin: auth::Admin, body: Bytes) -> Response {
        handle_payload(body, admin.id, None).await
    }

    /// `POST {api_prefix}/mcp/public` - public catalog/store JSON-RPC.
    pub async fn handle_public(headers: HeaderMap, body: Bytes) -> Response {
        let context = public_context(&headers).await;
        handle_payload(body, 0, Some(context)).await
    }
}
