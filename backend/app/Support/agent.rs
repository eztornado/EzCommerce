//! Motor del agente de IA del panel (épica #78, issue #80).
//!
//! Bucle LLM ↔ herramientas: reutiliza las herramientas del MCP admin de la
//! propia instalación (`mcp::call_tool`) más `read_url` y `web_search`,
//! contra el LLM configurado en Ajustes > IA (#79). Los turnos se guardan en
//! un modelo normalizado y se renderizan al formato del proveedor
//! (openai-compatible o anthropic-compatible para coding plans).

use larust_support::serde_json::{json, Map, Value};

use crate::support::db;
use crate::support::mcp;

const MAX_TOOL_ROUNDS: usize = 8;

/// Ventana de turnos que ve el LLM. Pública: el controller recorta el
/// historial ANTES de resolver adjuntos desde disco para no leer ficheros
/// de turnos que se descartarán (review PR #84 r2).
pub const HISTORY_WINDOW: usize = 24;
const TOOL_RESULT_LIMIT: usize = 12_000;
const READ_URL_LIMIT: usize = 8_000;

/// Conexión LLM resuelta desde `core_config` (validada por el controller).
pub struct LlmConfig {
    pub api_format: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
}

/// Un turno de conversación normalizado entre formatos de proveedor.
#[derive(Clone)]
pub struct AgentTurn {
    pub role: String, // user | assistant | tool
    pub text: String,
    pub images: Vec<String>, // data URLs, solo turnos user
    pub tool_calls: Vec<ToolCallReq>,
    pub tool_call_id: String, // tool
}

#[derive(Clone)]
pub struct ToolCallReq {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

/// Trazabilidad de una ejecución: lo que el controller persiste en ai_messages.
pub struct TraceRow {
    pub role: String,
    pub content: String,
    pub tool_name: Option<String>,
    pub tool_args: Option<Value>,
}

pub struct RunOutput {
    pub text: String,
    pub trace: Vec<TraceRow>,
}

fn system_prompt() -> String {
    format!(
        "You are the AI assistant embedded in the EzCommerce admin panel of an online store. \
         Today is {date}. You help administrators with their store: products, orders, invoices, \
         customers, rules, CMS, configuration and any store data.\n\n\
         Rules:\n\
         - Use the provided tools to read real store data before answering questions about the store. \
         Never invent data that a tool could return.\n\
         - The tools operate on the live database of the installation where you run.\n\
         - Tools include write operations (create_invoice, cancel_order, create_product...). \
         Execute write operations only when the administrator explicitly asks for them in the \
         conversation, and double-check identifiers before destructive actions.\n\
         - You can also read a public URL with read_url to help with external pages.\n\
         - Answer in the same language the administrator writes in. Be concise and factual.",
        date = chrono_now_date()
    )
}

fn chrono_now_date() -> String {
    chrono::Utc::now().date_naive().to_string()
}

// ----------------------------------------------------------------------
// Herramientas expuestas al LLM
// ----------------------------------------------------------------------

fn extra_tools() -> Value {
    json!([
        {
            "name": "read_url",
            "description": "Fetch a public web URL and return its readable text content. Use it to look at external pages the administrator mentions.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "url": { "type": "string", "description": "Absolute http(s) URL to read." }
                },
                "required": ["url"],
                "additionalProperties": false
            }
        }
    ])
}

async fn web_search_enabled() -> bool {
    let key = db::select_one(
        "SELECT `value` FROM `core_config` WHERE `code` = 'ai.web_search.key' AND `channel_code` IS NULL AND `locale_code` IS NULL LIMIT 1",
        &[],
    )
    .await
    .ok()
    .flatten()
    .and_then(|row| row["value"].as_str().map(str::trim).map(str::to_string))
    .filter(|value| !value.is_empty());
    key.is_some()
}

async fn tools_catalogue() -> Value {
    // Todas las herramientas del MCP admin de esta instalación + las internas.
    let mut tools = mcp::tools().as_array().cloned().unwrap_or_default();
    for extra in extra_tools().as_array().cloned().unwrap_or_default() {
        tools.push(extra);
    }
    if web_search_enabled().await {
        tools.push(json!({
            "name": "web_search",
            "description": "Search the public web and return the top results with title, URL and an extract.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Search query." }
                },
                "required": ["query"],
                "additionalProperties": false
            }
        }));
    }
    Value::Array(tools)
}

fn tools_payload(catalogue: &[Value], api_format: &str) -> Value {
    let mapped: Vec<Value> = catalogue
        .iter()
        .filter_map(|tool| {
            let name = tool["name"].as_str()?;
            let description = tool["description"].as_str().unwrap_or_default();
            let schema = tool
                .get("inputSchema")
                .cloned()
                .unwrap_or(json!({"type":"object"}));
            match api_format {
                "anthropic" => Some(json!({
                    "name": name,
                    "description": description,
                    "input_schema": schema,
                })),
                _ => Some(json!({
                    "type": "function",
                    "function": {
                        "name": name,
                        "description": description,
                        "parameters": schema,
                    },
                })),
            }
        })
        .collect();
    Value::Array(mapped)
}

/// Ejecuta una herramienta: internas propias o las del MCP admin (en caliente,
/// con el admin logueado). El resultado siempre es JSON serializable.
async fn execute_tool(name: &str, args: &Value, admin_id: i64) -> Value {
    let result = match name {
        "read_url" => read_url(args).await,
        "web_search" => web_search(args).await,
        _ => match mcp::call_tool(name, args, admin_id).await {
            Ok(value) => value,
            Err(error) => json!({"ok": false, "error": error.message}),
        },
    };
    truncate_value(result)
}

fn truncate_value(mut value: Value) -> Value {
    let serialized = value.to_string();
    if serialized.chars().count() > TOOL_RESULT_LIMIT {
        // Recorte tosco pero seguro: el LLM pierde la cola, no la estructura previa.
        let cut: String = serialized.chars().take(TOOL_RESULT_LIMIT).collect();
        value = json!({"truncated": true, "data_raw": cut});
    }
    value
}

/// URL apta para lectura web pública (hallazgo HIGH de la review del PR #84):
/// la URL la decide el LLM, que puede ser inducido por contenido remoto, así
/// que aquí SÍ se bloquea todo lo interno — loopback, RFC1918, link-local
/// (v4/v6), CGNAT, ULA, IPv4 mapeada, wildcard/hosts internos y metadata de
/// cloud. Sin redirects: un 3xx se devuelve al LLM con el destino para que
/// pida la URL explícita, que pasará de nuevo por esta validación.
fn read_url_blocked_host(host: &str) -> bool {
    let host = host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if host.is_empty() {
        return true;
    }
    if host == "localhost"
        || host.ends_with(".localhost")
        || host == "metadata.google.internal"
        || host.ends_with(".internal")
        || host.ends_with(".local")
        || host.ends_with(".lan")
    {
        return true;
    }
    let blocked_v4 = |ip: std::net::Ipv4Addr| {
        let octets = ip.octets();
        ip.is_loopback()
            || ip.is_private()
            || ip.is_link_local()
            || ip.is_unspecified()
            || ip.is_broadcast()
            || ip.is_multicast()
            || octets[0] == 0
            || (octets[0] == 100 && (octets[1] & 0xc0) == 64)
    };
    let blocked_v6 = |ip: std::net::Ipv6Addr| match ip.to_ipv4_mapped() {
        Some(v4) => blocked_v4(v4),
        None => {
            ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast()
                || ip.segments()[0] & 0xfff0 == 0xfe80      // link-local
                || ip.segments()[0] & 0xfe00 == 0xfc00      // ULA fc00::/7
                || (ip.segments()[0] == 0xfd00 && ip.segments()[1] == 0x0ec2) // AWS metadata
                || ip.segments()[0] == 0x100 // 100::/64 discard-only
        }
    };
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(v4)) => blocked_v4(v4),
        Ok(std::net::IpAddr::V6(v6)) => blocked_v6(v6),
        _ => false,
    }
}

async fn read_url(args: &Value) -> Value {
    let Some(url) = args["url"]
        .as_str()
        .map(str::trim)
        .filter(|u| !u.is_empty())
    else {
        return json!({"ok": false, "error": "The url field is required."});
    };
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return json!({"ok": false, "error": "The url must start with http:// or https://."});
    }
    let parsed = match reqwest::Url::parse(url) {
        Ok(parsed) => parsed,
        Err(_) => return json!({"ok": false, "error": "The url is not a valid absolute URL."}),
    };
    let host = parsed.host_str().unwrap_or_default().to_string();
    if read_url_blocked_host(&host) {
        return json!({"ok": false, "error": "The url points to a private, loopback or metadata address and cannot be read. Only public web URLs are allowed."});
    }
    let client = match reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("Mozilla/5.0 (compatible; EzCommerceAgent/1.0)")
        .build()
    {
        Ok(client) => client,
        Err(_) => return json!({"ok": false, "error": "Could not build the HTTP client."}),
    };
    let response = match client
        .get(parsed)
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
    {
        Ok(response) => response,
        Err(error) => {
            return json!({"ok": false, "error": format!("Could not fetch the URL: {error}")})
        }
    };
    let status = response.status().as_u16();
    if (300..400).contains(&status) {
        // Sin seguir redirects (podrían apuntar a hosts internos): devolvemos
        // el destino al LLM para que lo pida explícitamente y se revalide.
        let location = response
            .headers()
            .get("location")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        return json!({
            "ok": false,
            "error": format!("The URL answered with a redirect (HTTP {status}) to: {location}. Request that URL explicitly with read_url to follow it."),
        });
    }
    // Acotar el consumo (review PR #84 r2): el tope por Content-Length cubre
    // el caso normal y la lectura por chunks cubre las respuestas chunked
    // sin cabecera, donde un body ilimitado agotaría la memoria (r3).
    const MAX_RESPONSE_BYTES: usize = 10 * 1024 * 1024;
    if let Some(length) = response
        .headers()
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
    {
        if length > MAX_RESPONSE_BYTES as u64 {
            return json!({"ok": false, "error": "The response is too large to read (over 10 MB)."});
        }
    }
    let mut response = response;
    let mut raw: Vec<u8> = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                if raw.len() + chunk.len() > MAX_RESPONSE_BYTES {
                    return json!({"ok": false, "error": "The response is too large to read (over 10 MB)."});
                }
                raw.extend_from_slice(&chunk);
            }
            Ok(None) => break,
            Err(error) => {
                return json!({"ok": false, "error": format!("Could not read the response: {error}")})
            }
        }
    }
    let body = String::from_utf8_lossy(&raw).into_owned();
    let text = html_to_text(&body);
    let text: String = text.chars().take(READ_URL_LIMIT).collect();
    json!({"url": url, "status": status, "text": text})
}

/// Extracción de texto tosca pero suficiente para que el LLM lea una página:
/// fuera scripts/estilos/comentarios y etiquetas, colapsado el espacio.
fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let mut stack: Vec<String> = Vec::new();
    let bytes = html;
    let mut i = 0;
    let skipping = |stack: &[String]| {
        stack
            .last()
            .map(|tag| matches!(tag.as_str(), "script" | "style"))
            .unwrap_or(false)
    };
    while i < bytes.len() {
        if bytes[i..].starts_with("<!--") {
            i += bytes[i..]
                .find("-->")
                .map(|p| p + 3)
                .unwrap_or(bytes.len() - i);
            continue;
        }
        if bytes[i..].starts_with('<') {
            let Some(end_rel) = bytes[i + 1..].find('>') else {
                break;
            };
            let end = i + 1 + end_rel;
            let tag_text = &bytes[i + 1..end];
            let tag_name: String = tag_text
                .trim_start_matches('/')
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect::<String>()
                .to_ascii_lowercase();
            if tag_text.starts_with('/') {
                stack.pop();
            } else if !tag_text.ends_with('/') && !tag_name.is_empty() {
                stack.push(tag_name.clone());
            }
            if matches!(
                tag_name.as_str(),
                "br" | "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "h4"
            ) {
                out.push('\n');
            } else {
                out.push(' ');
            }
            i = end + 1;
            continue;
        }
        // Texto fuera de etiquetas: respetar si estamos dentro de script/style.
        let chunk_end = bytes[i..].find('<').unwrap_or(bytes.len() - i);
        if !skipping(&stack) {
            let chunk: String = bytes[i..i + chunk_end]
                .replace("&nbsp;", " ")
                .replace("&amp;", "&")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"");
            out.push_str(&chunk);
        }
        i += chunk_end.max(1);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

async fn web_search(args: &Value) -> Value {
    let Some(query) = args["query"]
        .as_str()
        .map(str::trim)
        .filter(|q| !q.is_empty())
    else {
        return json!({"ok": false, "error": "The query field is required."});
    };
    let Some(key) = db::select_one(
        "SELECT `value` FROM `core_config` WHERE `code` = 'ai.web_search.key' AND `channel_code` IS NULL AND `locale_code` IS NULL LIMIT 1",
        &[],
    )
    .await
    .ok()
    .flatten()
    .and_then(|row| row["value"].as_str().map(str::to_string))
    .filter(|value| !value.trim().is_empty())
    else {
        return json!({"ok": false, "error": "Web search is not configured (ai.web_search.key)."});
    };
    let client = reqwest::Client::new();
    let response = client
        .post("https://api.tavily.com/search")
        .timeout(std::time::Duration::from_secs(20))
        .json(&json!({"api_key": key, "query": query, "max_results": 5}))
        .send()
        .await;
    match response {
        Ok(response) if response.status().is_success() => {
            let data: Value = response.json().await.unwrap_or(Value::Null);
            json!({"query": query, "results": data["results"].clone()})
        }
        Ok(response) => {
            let status = response.status().as_u16();
            json!({"ok": false, "error": format!("The search provider returned HTTP {status}.")})
        }
        Err(error) => json!({"ok": false, "error": format!("Search failed: {error}")}),
    }
}

// ----------------------------------------------------------------------
// Llamada al LLM (formatos openai y anthropic)
// ----------------------------------------------------------------------

fn render_turn(turn: &AgentTurn, api_format: &str) -> Value {
    match api_format {
        "anthropic" => render_turn_anthropic(turn),
        _ => render_turn_openai(turn),
    }
}

fn render_turn_openai(turn: &AgentTurn) -> Value {
    match turn.role.as_str() {
        "user" => {
            if turn.images.is_empty() {
                json!({"role": "user", "content": turn.text})
            } else {
                let mut parts = vec![json!({"type": "text", "text": turn.text})];
                for url in &turn.images {
                    parts.push(json!({"type": "image_url", "image_url": {"url": url}}));
                }
                json!({"role": "user", "content": Value::Array(parts)})
            }
        }
        "assistant" => {
            let mut message = json!({"role": "assistant"});
            if !turn.text.is_empty() {
                message["content"] = Value::String(turn.text.clone());
            } else {
                message["content"] = Value::Null;
            }
            if !turn.tool_calls.is_empty() {
                let calls: Vec<Value> = turn
                    .tool_calls
                    .iter()
                    .map(|call| {
                        json!({
                            "id": call.id,
                            "type": "function",
                            "function": {
                                "name": call.name,
                                "arguments": call.arguments.to_string(),
                            },
                        })
                    })
                    .collect();
                message["tool_calls"] = Value::Array(calls);
            }
            message
        }
        _ => json!({
            "role": "tool",
            "tool_call_id": turn.tool_call_id,
            "content": turn.text,
        }),
    }
}

fn render_turn_anthropic(turn: &AgentTurn) -> Value {
    match turn.role.as_str() {
        "user" => {
            let mut parts = Vec::new();
            for url in &turn.images {
                if let Some((mime, data)) = split_data_url(url) {
                    parts.push(json!({
                        "type": "image",
                        "source": {"type": "base64", "media_type": mime, "data": data},
                    }));
                }
            }
            parts.push(json!({"type": "text", "text": turn.text}));
            json!({"role": "user", "content": Value::Array(parts)})
        }
        "assistant" => {
            let mut parts = Vec::new();
            if !turn.text.is_empty() {
                parts.push(json!({"type": "text", "text": turn.text}));
            }
            for call in &turn.tool_calls {
                parts.push(json!({
                    "type": "tool_use",
                    "id": call.id,
                    "name": call.name,
                    "input": call.arguments,
                }));
            }
            json!({"role": "assistant", "content": Value::Array(parts)})
        }
        _ => json!({
            "role": "user",
            "content": [{
                "type": "tool_result",
                "tool_use_id": turn.tool_call_id,
                "content": turn.text,
            }],
        }),
    }
}

fn split_data_url(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("data:")?;
    let (meta, data) = rest.split_once(',')?;
    let mime = meta.strip_suffix(";base64")?;
    Some((mime.to_string(), data.to_string()))
}

struct LlmReply {
    text: String,
    tool_calls: Vec<ToolCallReq>,
}

async fn llm_chat(
    config: &LlmConfig,
    turns: &[AgentTurn],
    catalogue: &[Value],
    allow_tools: bool,
) -> Result<LlmReply, String> {
    let base = config.base_url.trim_end_matches('/');
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|error| format!("Could not build the HTTP client: {error}"))?;

    let tools = if allow_tools {
        tools_payload(catalogue, &config.api_format)
    } else {
        json!([])
    };

    let (url, headers, body) = match config.api_format.as_str() {
        "anthropic" => {
            let mut messages = Vec::new();
            for turn in turns {
                // Anthropic exige que el primer turno sea user.
                if messages.is_empty() && turn.role != "user" {
                    continue;
                }
                messages.push(render_turn(turn, "anthropic"));
            }
            (
                format!("{base}/v1/messages"),
                vec![
                    ("x-api-key", config.api_key.clone()),
                    ("anthropic-version", "2023-06-01".to_string()),
                ],
                json!({
                    "model": config.model,
                    "max_tokens": 2048,
                    "system": system_prompt(),
                    "messages": messages,
                    "tools": tools,
                }),
            )
        }
        _ => {
            let mut messages = vec![json!({"role": "system", "content": system_prompt()})];
            for turn in turns {
                messages.push(render_turn(turn, "openai"));
            }
            (
                format!("{base}/chat/completions"),
                vec![("Authorization", format!("Bearer {}", config.api_key))],
                json!({
                    "model": config.model,
                    "messages": messages,
                    "tools": tools,
                }),
            )
        }
    };

    let mut request = client
        .post(url)
        .timeout(std::time::Duration::from_secs(120));
    for (name, value) in &headers {
        request = request.header(*name, value);
    }
    let response = request.json(&body).send().await.map_err(|error| {
        if error.is_timeout() {
            "The provider did not answer within 120 seconds.".to_string()
        } else if error.is_connect() {
            format!(
                "Could not connect to {}. Check the base URL, DNS and network.",
                config.base_url
            )
        } else {
            format!("Connection failed: {error}")
        }
    })?;

    let status = response.status();
    let raw = response.text().await.unwrap_or_default();
    if !status.is_success() {
        let code = status.as_u16();
        let hint = match code {
            401 | 403 => "The API key was rejected by the provider.".to_string(),
            _ => format!(
                "HTTP {code}: {}",
                &raw.chars().take(200).collect::<String>()
            ),
        };
        return Err(hint);
    }

    let data: Value = larust_support::serde_json::from_str(&raw).map_err(|_| {
        format!(
            "Unexpected response shape from the provider: {}",
            raw.chars().take(200).collect::<String>()
        )
    })?;

    parse_llm_reply(&data, &config.api_format)
}

fn parse_llm_reply(data: &Value, api_format: &str) -> Result<LlmReply, String> {
    let mut reply = LlmReply {
        text: String::new(),
        tool_calls: Vec::new(),
    };
    match api_format {
        "anthropic" => {
            let blocks = data["content"]
                .as_array()
                .ok_or("Missing content blocks.")?;
            for block in blocks {
                match block["type"].as_str() {
                    Some("text") => {
                        if let Some(text) = block["text"].as_str() {
                            reply.text.push_str(text);
                        }
                    }
                    Some("tool_use") => {
                        reply.tool_calls.push(ToolCallReq {
                            id: block["id"].as_str().unwrap_or_default().to_string(),
                            name: block["name"].as_str().unwrap_or_default().to_string(),
                            arguments: block.get("input").cloned().unwrap_or(json!({})),
                        });
                    }
                    _ => {}
                }
            }
        }
        _ => {
            let message = &data["choices"][0]["message"];
            if let Some(text) = message["content"].as_str() {
                reply.text = text.to_string();
            }
            if let Some(calls) = message["tool_calls"].as_array() {
                for call in calls {
                    let raw_args = call["function"]["arguments"].as_str().unwrap_or("{}");
                    let arguments: Value =
                        larust_support::serde_json::from_str(raw_args).unwrap_or(json!({}));
                    reply.tool_calls.push(ToolCallReq {
                        id: call["id"].as_str().unwrap_or_default().to_string(),
                        name: call["function"]["name"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string(),
                        arguments,
                    });
                }
            }
        }
    }
    Ok(reply)
}

// ----------------------------------------------------------------------
// Bucle del agente
// ----------------------------------------------------------------------

/// Ejecuta el bucle LLM↔herramientas con el historial dado + el turno nuevo
/// del usuario (que va al final de `history`). Devuelve el texto final y la
/// traza de lo ocurrido (para persistir en ai_messages).
pub async fn run(
    config: &LlmConfig,
    mut history: Vec<AgentTurn>,
    admin_id: i64,
) -> Result<RunOutput, String> {
    if history.len() > HISTORY_WINDOW {
        history = history.split_off(history.len() - HISTORY_WINDOW);
    }
    let catalogue = tools_catalogue()
        .await
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut turns = history;
    let mut trace: Vec<TraceRow> = Vec::new();

    // Estructura de la review (PR #84): rondas con herramientas y, agotadas,
    // una llamada final SIN ellas; si el modelo devuelve tool_calls en esa
    // llamada, NO se ejecutan (evita escrituras fuera de política).
    for _round in 0..MAX_TOOL_ROUNDS {
        let reply = llm_chat(config, &turns, &catalogue, true).await?;
        if reply.tool_calls.is_empty() {
            return Ok(RunOutput {
                text: reply.text,
                trace,
            });
        }

        // Registrar la petición del asistente y ejecutar cada herramienta.
        let calls = reply.tool_calls.clone();
        trace.push(TraceRow {
            role: "assistant".into(),
            content: reply.text.clone(),
            tool_name: None,
            tool_args: None,
        });
        turns.push(AgentTurn {
            role: "assistant".into(),
            text: reply.text,
            images: Vec::new(),
            tool_calls: calls.clone(),
            tool_call_id: String::new(),
        });

        for call in calls {
            let result = execute_tool(&call.name, &call.arguments, admin_id).await;
            let result_text = result.to_string();
            trace.push(TraceRow {
                role: "tool".into(),
                content: result_text.clone(),
                tool_name: Some(call.name.clone()),
                tool_args: Some(call.arguments.clone()),
            });
            turns.push(AgentTurn {
                role: "tool".into(),
                text: result_text,
                images: Vec::new(),
                tool_calls: Vec::new(),
                tool_call_id: call.id,
            });
        }
    }

    // Agotadas las rondas de herramientas: última llamada SIN herramientas.
    // Si el modelo aún devolviera tool_calls, NO se ejecutan (review PR #84).
    let reply = llm_chat(config, &turns, &catalogue, false).await?;
    Ok(RunOutput {
        text: if reply.text.is_empty() {
            "I reached the tool-call limit before producing a final answer. Please try again."
                .to_string()
        } else {
            reply.text
        },
        trace,
    })
}

/// Construye la data URL de una imagen ya guardada (para el LLM).
pub fn image_data_url(mime: &str, bytes: &[u8]) -> String {
    use base64::Engine as _;
    format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}

/// Convierte filas de `ai_messages` en turnos para el LLM. Los turnos tool no
/// se reproducen (la respuesta del asistente ya resume el resultado) y las
/// imágenes solo se adjuntan en turnos user recientes.
pub fn turns_from_rows(
    rows: &[Map<String, Value>],
    include_images_from: i64,
    read_attachment: &dyn Fn(&Value) -> Option<(String, String, Vec<u8>)>,
) -> Vec<AgentTurn> {
    let mut turns = Vec::new();
    for row_map in rows {
        let row = Value::Object(row_map.clone());
        let role = row["role"].as_str().unwrap_or_default().to_string();
        let text = row["content"].as_str().unwrap_or_default().to_string();
        match role.as_str() {
            "user" => {
                let mut images = Vec::new();
                if row["id"].as_i64().unwrap_or(0) >= include_images_from {
                    if let Some(attachments) = row["attachments"].as_str() {
                        if let Ok(parsed) =
                            larust_support::serde_json::from_str::<Value>(attachments)
                        {
                            for attachment in parsed.as_array().cloned().unwrap_or_default() {
                                if let Some((mime, _name, bytes)) = read_attachment(&attachment) {
                                    images.push(image_data_url(&mime, &bytes));
                                }
                            }
                        }
                    }
                }
                turns.push(AgentTurn {
                    role: "user".into(),
                    text,
                    images,
                    tool_calls: Vec::new(),
                    tool_call_id: String::new(),
                });
            }
            "assistant" => turns.push(AgentTurn {
                role: "assistant".into(),
                text,
                images: Vec::new(),
                tool_calls: Vec::new(),
                tool_call_id: String::new(),
            }),
            _ => {}
        }
    }
    turns
}
