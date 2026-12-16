//! Agente de IA del panel (épica #78, issue #80): chats históricos por admin,
//! envío de mensajes con imágenes y bucle LLM↔herramientas (`support::agent`).
//! Todos los endpoints exigen el gate del agente activo (visible) y que el
//! chat pertenezca al admin autenticado.

use larust_support::axum::extract::Path;
use larust_support::axum::http::header;
use larust_support::axum::http::StatusCode;
use larust_support::axum::response::{IntoResponse, Response};
use larust_support::axum::Json;
use larust_support::serde_json::{json, Value};

use crate::controllers::admin_setting_controller::{ai_gate, ai_values, validate_ai_base_url};
use crate::support::agent::{self, AgentTurn, LlmConfig};
use crate::support::response::{message, resource};
use crate::support::{auth, db, response};

fn now() -> String {
    db::now_db()
}

pub struct AgentController;

impl AgentController {
    /// `GET /api/admin/agent/chats` - chats del admin logueado.
    pub async fn chats(admin: auth::Admin) -> Response {
        let rows = db::select(
            "SELECT `id`, `title`, `created_at`, `updated_at` FROM `ai_chats` \
         WHERE `admin_id` = ? ORDER BY `updated_at` DESC, `id` DESC",
            &[Value::from(admin.id)],
        )
        .await
        .unwrap_or_default();
        resource(json!(rows), Value::Null)
    }

    /// `POST /api/admin/agent/chats` - crea un chat vacío.
    pub async fn create_chat(admin: auth::Admin) -> Response {
        let id = db::insert(
            "ai_chats",
            &json!({
                "admin_id": admin.id,
                "title": Value::Null,
                "created_at": now(),
                "updated_at": now(),
            }),
        )
        .await
        .unwrap_or(0);
        resource(
            json!({"id": id, "title": Value::Null, "created_at": now(), "updated_at": now()}),
            Value::Null,
        )
    }

    /// `GET /api/admin/agent/chats/{id}` - mensajes de un chat propio.
    pub async fn chat_messages(admin: auth::Admin, Path(id): Path<i64>) -> Response {
        let chat = db::select_one(
            "SELECT * FROM `ai_chats` WHERE `id` = ? AND `admin_id` = ? LIMIT 1",
            &[Value::from(id), Value::from(admin.id)],
        )
        .await
        .ok()
        .flatten();
        let Some(chat) = chat else {
            return message(StatusCode::NOT_FOUND, "Chat not found.");
        };
        let _ = chat;
        let rows = db::select(
        "SELECT `id`, `role`, `content`, `attachments`, `tool_name`, `tool_args`, `created_at` \
         FROM `ai_messages` WHERE `chat_id` = ? ORDER BY `id`",
        &[Value::from(id)],
    )
    .await
    .unwrap_or_default();
        resource(json!(rows), Value::Null)
    }

    /// `DELETE /api/admin/agent/chats/{id}` - borra un chat propio y sus mensajes.
    pub async fn delete_chat(admin: auth::Admin, Path(id): Path<i64>) -> Response {
        let chat = db::select_one(
            "SELECT `id` FROM `ai_chats` WHERE `id` = ? AND `admin_id` = ? LIMIT 1",
            &[Value::from(id), Value::from(admin.id)],
        )
        .await
        .ok()
        .flatten();
        if chat.is_none() {
            return message(StatusCode::NOT_FOUND, "Chat not found.");
        }
        let _ = db::execute(
            "DELETE FROM `ai_messages` WHERE `chat_id` = ?",
            &[Value::from(id)],
        )
        .await;
        let _ = db::execute(
            "DELETE FROM `ai_chats` WHERE `id` = ?",
            &[Value::from(id)],
        )
        .await;
        resource(
            Value::Array(Vec::new()),
            "The chat has been deleted.",
        )
    }

    /// `GET /api/admin/agent/chats/{id}/attachments/{file}` - sirve un adjunto
    /// desde el almacenamiento privado tras verificar la propiedad del chat.
    /// Las imágenes del agente NO cuelgan de `public/storage` (review PR #84).
    pub async fn attachment(admin: auth::Admin, Path((id, file)): Path<(i64, String)>) -> Response {
        let owned = db::select_one(
            "SELECT `id` FROM `ai_chats` WHERE `id` = ? AND `admin_id` = ? LIMIT 1",
            &[Value::from(id), Value::from(admin.id)],
        )
        .await
        .ok()
        .flatten();
        if owned.is_none() {
            return message(StatusCode::NOT_FOUND, "Chat not found.");
        }
        let safe: String = file
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
            .collect();
        if safe.is_empty() || safe.contains("..") {
            return message(StatusCode::NOT_FOUND, "Attachment not found.");
        }
        let path = crate::paths()
            .join("storage/ai/chats")
            .join(id.to_string())
            .join(safe);
        let Ok(bytes) = std::fs::read(&path) else {
            return message(StatusCode::NOT_FOUND, "Attachment not found.");
        };
        let mime = match path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(|extension| extension.to_ascii_lowercase())
            .as_deref()
        {
            Some("png") => "image/png",
            Some("jpg") | Some("jpeg") => "image/jpeg",
            Some("webp") => "image/webp",
            Some("gif") => "image/gif",
            _ => "application/octet-stream",
        };
        (
            StatusCode::OK,
            [(header::CONTENT_TYPE, mime.to_string())],
            bytes,
        )
            .into_response()
    }

    /// `POST /api/admin/agent/chats/{id}/messages` - `{content, attachments?}`.
    /// Ejecuta el bucle del agente, persiste el turno del usuario, la traza de
    /// herramientas y la respuesta. Devuelve las filas nuevas.
    pub async fn send_message(
        admin: auth::Admin,
        Path(id): Path<i64>,
        Json(body): Json<Value>,
    ) -> Response {
        // Gate: sin conexión probada + interruptor, el agente no atiende.
        let gate = ai_gate().await;
        if gate["visible"].as_bool() != Some(true) {
            return message(
            StatusCode::CONFLICT,
            "The AI agent is not active: configure and test the LLM connection in Settings > AI and switch it on.",
        );
        }

        let chat = db::select_one(
            "SELECT * FROM `ai_chats` WHERE `id` = ? AND `admin_id` = ? LIMIT 1",
            &[Value::from(id), Value::from(admin.id)],
        )
        .await
        .ok()
        .flatten();
        let Some(chat) = chat else {
            return message(StatusCode::NOT_FOUND, "Chat not found.");
        };
        let _ = chat;

        let Some(content) = body["content"]
            .as_str()
            .map(str::trim)
            .filter(|c| !c.is_empty())
        else {
            return response::validation_error(vec![(
                "content".into(),
                "The content field is required.".into(),
            )]);
        };
        let content = content.to_string();

        // Adjuntos: imágenes en base64 → ficheros en public/storage/ai/chats/{id}.
        let mut attachments: Vec<Value> = Vec::new();
        let mut saved_paths: Vec<(String, String, Vec<u8>)> = Vec::new(); // (url, mime, bytes)
        if let Some(items) = body["attachments"].as_array() {
            if items.len() > 4 {
                return response::validation_error(vec![(
                    "attachments".into(),
                    "A maximum of 4 attachments per message is allowed.".into(),
                )]);
            }
            for (index, item) in items.iter().enumerate() {
                let Some(data) = item["data"].as_str().filter(|d| !d.is_empty()) else {
                    continue;
                };
                let mime = item["mime"].as_str().unwrap_or("image/png").to_string();
                if !matches!(
                    mime.as_str(),
                    "image/png" | "image/jpeg" | "image/webp" | "image/gif"
                ) {
                    return response::validation_error(vec![(
                        "attachments".into(),
                        "Only png, jpeg, webp or gif images are allowed.".into(),
                    )]);
                }
                let decoded = match decode_base64(data) {
                    Some(bytes) => bytes,
                    None => {
                        return response::validation_error(vec![(
                            "attachments".into(),
                            format!("The attachment {index} is not valid base64."),
                        )]);
                    }
                };
                if decoded.len() > 4 * 1024 * 1024 {
                    return response::validation_error(vec![(
                        "attachments".into(),
                        "Attachments are limited to 4 MB.".into(),
                    )]);
                }
                let raw_name = item["name"].as_str().unwrap_or("image.png");
                let safe_name: String = raw_name
                    .chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                            c
                        } else {
                            '_'
                        }
                    })
                    .collect();
                let filename = format!(
                    "{}_{index}_{}",
                    db::now_db().replace([':', ' ', '-'], ""),
                    safe_name
                );
                // Almacenamiento PRIVADO (no public/storage): los adjuntos del
                // chat solo se sirven vía endpoint autenticado por chat.
                let dir = crate::paths().join("storage/ai/chats").join(id.to_string());
                if std::fs::create_dir_all(&dir).is_err() {
                    return message(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Could not store the attachment.",
                    );
                }
                let path = dir.join(&filename);
                if std::fs::write(&path, &decoded).is_err() {
                    return message(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Could not store the attachment.",
                    );
                }
                let url = format!("admin/agent/chats/{id}/attachments/{filename}");
                attachments.push(json!({"name": raw_name, "mime": mime, "url": url}));
                saved_paths.push((url, mime, decoded));
            }
        }

        let attachments_json = if attachments.is_empty() {
            Value::Null
        } else {
            json!(attachments)
        };

        // Historial previo → turnos normalizados. Solo la ventana reciente:
        // el coste no crece con la antigüedad del chat (review PR #84).
        let mut previous = db::select(
            "SELECT `id`, `role`, `content`, `attachments` FROM `ai_messages` \
             WHERE `chat_id` = ? ORDER BY `id` DESC LIMIT 30",
            &[Value::from(id)],
        )
        .await
        .unwrap_or_default();
        previous.reverse();
        let max_id = previous
            .iter()
            .filter_map(|row| row["id"].as_i64())
            .max()
            .unwrap_or(0);
        let include_images_from = max_id.saturating_sub(6);
        // Los adjuntos se resuelven de su URL: los recién subidos vienen en
        // memoria; los históricos se leen del disco (privado) por la ruta
        // `admin/agent/chats/{id}/attachments/{file}` que guardaron.
        let saved: Vec<(String, String, Vec<u8>)> = saved_paths.clone();
        let history = agent::turns_from_rows(
            &previous,
            include_images_from,
            &move |attachment: &Value| {
                let url = attachment["url"].as_str()?;
                let mime = attachment["mime"].as_str()?.to_string();
                if let Some((_, _, bytes)) =
                    saved.iter().find(|(saved_url, _, _)| saved_url == url)
                {
                    return Some((mime, url.to_string(), bytes.clone()));
                }
                // Histórico: leer del almacenamiento privado del chat.
                let rest = url.strip_prefix(&format!("admin/agent/chats/{id}/attachments/"))?;
                if rest.is_empty() || rest.contains("..") || rest.contains('/') {
                    return None;
                }
                let path = crate::paths()
                    .join("storage/ai/chats")
                    .join(id.to_string())
                    .join(rest);
                std::fs::read(path).ok().map(|bytes| (mime, url.to_string(), bytes))
            },
        );

        // Conexión LLM validada desde la config (#79).
        let values = ai_values().await;
        let field = |name: &str| {
            values
                .get(name)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        };
        let (Some(api_format), Some(base_url), Some(api_key), Some(model)) = (
            field("api_format"),
            field("base_url"),
            field("api_key"),
            field("model"),
        ) else {
            return message(StatusCode::CONFLICT, "The AI connection is incomplete.");
        };
        if let Err(hint) = validate_ai_base_url(&base_url) {
            return message(StatusCode::CONFLICT, hint);
        }
        let config = LlmConfig {
            api_format,
            base_url,
            api_key,
            model,
        };

        // Turno del usuario + ejecución del agente.
        let user_turn = AgentTurn {
            role: "user".into(),
            text: content.clone(),
            images: saved_paths
                .iter()
                .map(|(_, mime, bytes)| agent::image_data_url(mime, bytes))
                .collect(),
            tool_calls: Vec::new(),
            tool_call_id: String::new(),
        };
        let mut history = history;
        history.push(user_turn);

        let output = match agent::run(&config, history, admin.id).await {
            Ok(output) => output,
            Err(error) => return message(StatusCode::BAD_GATEWAY, error),
        };

        let mut inserted: Vec<i64> = Vec::new();
        inserted.push(
            db::insert(
                "ai_messages",
                &json!({
                    "chat_id": id,
                    "role": "user",
                    "content": content,
                    "attachments": attachments_json,
                    "created_at": now(),
                }),
            )
            .await
            .unwrap_or(0),
        );
        for row in &output.trace {
            inserted.push(
            db::insert(
                "ai_messages",
                &json!({
                    "chat_id": id,
                    "role": row.role,
                    "content": row.content,
                    "tool_name": row.tool_name.clone().map(Value::String).unwrap_or(Value::Null),
                    "tool_args": row.tool_args.clone().map(|args| Value::String(args.to_string())).unwrap_or(Value::Null),
                    "created_at": now(),
                }),
            )
            .await
            .unwrap_or(0),
        );
        }
        inserted.push(
            db::insert(
                "ai_messages",
                &json!({
                    "chat_id": id,
                    "role": "assistant",
                    "content": output.text,
                    "created_at": now(),
                }),
            )
            .await
            .unwrap_or(0),
        );

        // Título del chat con el primer mensaje; tocamos updated_at siempre.
        if chat["title"].as_str().map(str::is_empty).unwrap_or(true) {
            let title: String = content.chars().take(60).collect();
            let _ = db::update(
                "ai_chats",
                id,
                &json!({"title": title, "updated_at": now()}),
            )
            .await;
        } else {
            let _ = db::update("ai_chats", id, &json!({"updated_at": now()})).await;
        }

        let ids: Vec<i64> = inserted.into_iter().filter(|new_id| *new_id > 0).collect();
        let placeholders: Vec<&str> = ids.iter().map(|_| "?").collect();
        let sql = format!(
        "SELECT `id`, `role`, `content`, `attachments`, `tool_name`, `tool_args`, `created_at` \
         FROM `ai_messages` WHERE `chat_id` = ? AND `id` IN ({}) ORDER BY `id`",
        placeholders.join(", ")
    );
        let mut binds = vec![Value::from(id)];
        binds.extend(ids.into_iter().map(Value::from));
        let rows = db::select(&sql, &binds).await.unwrap_or_default();
        resource(json!(rows), Value::Null)
    }
}

fn decode_base64(data: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD
        .decode(data.trim())
        .ok()
}
