//! Admin settings: users, roles, channels, locales, currencies, core_config,
//! theme sections. Mirrors `Webkul\Admin\Http\Controllers\Settings\*` (phase 1).

use larust_support::axum::extract::Path;
use larust_support::axum::http::{HeaderMap, StatusCode};
use larust_support::axum::response::Response;
use larust_support::axum::Json;
use larust_support::serde_json::{json, Map, Value};

use crate::support::auth;
use crate::support::db;
use crate::support::response::{message, resource, validation_error};

pub struct AdminSettingController;

fn now() -> String {
    db::now_db()
}

impl AdminSettingController {
    /// `GET /api/admin/settings/users`.
    pub async fn users(admin: auth::Admin) -> Response {
        let _ = admin;
        let rows = db::select(
            "SELECT `a`.`id`, `a`.`name`, `a`.`email`, `a`.`status`, `a`.`role_id`, `r`.`name` AS role \
             FROM `admins` `a` LEFT JOIN `roles` `r` ON `r`.`id` = `a`.`role_id` ORDER BY `a`.`id`",
            &[],
        )
        .await
        .unwrap_or_default();
        resource(json!(rows), Value::Null)
    }

    /// `POST /api/admin/settings/users` - `{name, email, password, role_id, status}`.
    pub async fn store_user(admin: auth::Admin, Json(body): Json<Value>) -> Response {
        let _ = admin;
        let errors: Vec<(String, String)> = ["name", "email", "password"]
            .iter()
            .filter(|field| {
                body[**field]
                    .as_str()
                    .map(str::trim)
                    .unwrap_or_default()
                    .is_empty()
            })
            .map(|field| (field.to_string(), format!("The {field} field is required.")))
            .collect();
        if !errors.is_empty() {
            return validation_error(errors);
        }
        let Ok(hash) =
            crate::support::auth::hash_password(body["password"].as_str().unwrap_or_default())
        else {
            return message(
                larust_support::axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "Unable to hash the password.",
            );
        };
        match db::insert(
            "admins",
            &json!({
                "name": body["name"].clone(),
                "email": body["email"].as_str().unwrap_or_default().trim().to_lowercase(),
                "password": hash,
                "status": body["status"].as_i64().unwrap_or(1),
                "role_id": body["role_id"].as_i64().unwrap_or(1),
                "created_at": now(),
                "updated_at": now(),
            }),
        )
        .await
        {
            Ok(_) => resource(
                Value::Array(Vec::new()),
                "The user has been created successfully.",
            ),
            Err(error) => error.into(),
        }
    }

    /// `PUT /api/admin/settings/users/{id}` - update name/email/role/status and,
    /// optionally, the password. A user cannot disable their own account.
    pub async fn update_user(
        admin: auth::Admin,
        Path(id): Path<i64>,
        Json(body): Json<Value>,
    ) -> Response {
        let exists = db::find_by_id("admins", id).await.ok().flatten();
        if exists.is_none() {
            return message(StatusCode::NOT_FOUND, "User not found.");
        }
        let status = body["status"].as_i64().unwrap_or(1);
        if id == admin.id && status == 0 {
            return message(
                StatusCode::FORBIDDEN,
                "You cannot disable your own account.",
            );
        }
        let mut row = json!({"updated_at": now()});
        for key in ["name", "email"] {
            if let Some(value) = body[key].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                row[key] = json!(value);
            }
        }
        if let Some(email) = body["email"].as_str() {
            let email = email.trim().to_lowercase();
            let taken = db::select_one(
                "SELECT `id` FROM `admins` WHERE `email` = ? AND `id` <> ? LIMIT 1",
                &[Value::String(email.clone()), Value::from(id)],
            )
            .await
            .ok()
            .flatten();
            if taken.is_some() {
                return validation_error(vec![(
                    "email".into(),
                    "The email has already been taken.".into(),
                )]);
            }
            row["email"] = json!(email);
        }
        if !body["role_id"].is_null() {
            row["role_id"] = json!(body["role_id"].as_i64().unwrap_or(1));
        }
        if !body["status"].is_null() {
            row["status"] = json!(status);
        }
        if let Some(password) = body["password"].as_str().filter(|p| !p.is_empty()) {
            let Ok(hash) = crate::support::auth::hash_password(password) else {
                return message(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Unable to hash the password.",
                );
            };
            row["password"] = json!(hash);
        }
        match db::update("admins", id, &row).await {
            Ok(_) => resource(
                Value::Array(Vec::new()),
                "The user has been updated successfully.",
            ),
            Err(error) => error.into(),
        }
    }

    /// `DELETE /api/admin/settings/users/{id}` (self-deletion blocked).
    pub async fn destroy_user(admin: auth::Admin, Path(id): Path<i64>) -> Response {
        if id == admin.id {
            return message(StatusCode::FORBIDDEN, "You cannot delete your own account.");
        }
        match db::delete("admins", id).await {
            Ok(_) => resource(
                Value::Array(Vec::new()),
                "The user has been deleted successfully.",
            ),
            Err(error) => error.into(),
        }
    }

    /// `GET /api/admin/settings/roles`.
    pub async fn roles(admin: auth::Admin) -> Response {
        let _ = admin;
        let rows = db::select("SELECT * FROM `roles` ORDER BY `id`", &[])
            .await
            .unwrap_or_default();
        resource(json!(rows), Value::Null)
    }

    /// `POST /api/admin/settings/roles` - `{name, description, permission_type, permissions}`.
    pub async fn store_role(admin: auth::Admin, Json(body): Json<Value>) -> Response {
        let _ = admin;
        let Some(name) = body["name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return validation_error(vec![("name".into(), "The name field is required.".into())]);
        };
        match db::insert(
            "roles",
            &json!({
                "name": name,
                "description": body["description"].clone(),
                "permission_type": body["permission_type"].as_str().unwrap_or("custom"),
                "permissions": body["permissions"].clone(),
                "created_at": now(),
                "updated_at": now(),
            }),
        )
        .await
        {
            Ok(_) => resource(
                Value::Array(Vec::new()),
                "The role has been created successfully.",
            ),
            Err(error) => error.into(),
        }
    }

    /// `PUT /api/admin/settings/roles/{id}`.
    pub async fn update_role(
        admin: auth::Admin,
        Path(id): Path<i64>,
        Json(body): Json<Value>,
    ) -> Response {
        let _ = admin;
        let exists = db::find_by_id("roles", id).await.ok().flatten();
        if exists.is_none() {
            return message(StatusCode::NOT_FOUND, "Role not found.");
        }
        let Some(name) = body["name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return validation_error(vec![("name".into(), "The name field is required.".into())]);
        };
        let mut row = json!({"name": name, "updated_at": now()});
        if !body["description"].is_null() {
            row["description"] = body["description"].clone();
        }
        if let Some(permission_type) = body["permission_type"].as_str() {
            row["permission_type"] = json!(permission_type);
        }
        if !body["permissions"].is_null() {
            row["permissions"] = body["permissions"].clone();
        }
        match db::update("roles", id, &row).await {
            Ok(_) => resource(
                Value::Array(Vec::new()),
                "The role has been updated successfully.",
            ),
            Err(error) => error.into(),
        }
    }

    /// `DELETE /api/admin/settings/roles/{id}` - blocked while assigned to an
    /// administrator.
    pub async fn destroy_role(admin: auth::Admin, Path(id): Path<i64>) -> Response {
        let _ = admin;
        let exists = db::find_by_id("roles", id).await.ok().flatten();
        if exists.is_none() {
            return message(StatusCode::NOT_FOUND, "Role not found.");
        }
        let in_use = db::scalar_i64(
            "SELECT COUNT(*) FROM `admins` WHERE `role_id` = ?",
            &[Value::from(id)],
        )
        .await
        .unwrap_or(0);
        if in_use > 0 {
            return validation_error(vec![(
                "id".into(),
                "The role is assigned to administrators and cannot be deleted.".into(),
            )]);
        }
        match db::delete("roles", id).await {
            Ok(_) => resource(
                Value::Array(Vec::new()),
                "The role has been deleted successfully.",
            ),
            Err(error) => error.into(),
        }
    }

    /// `GET /api/admin/settings/locales`.
    pub async fn locales(admin: auth::Admin) -> Response {
        let _ = admin;
        let rows = db::select("SELECT * FROM `locales` ORDER BY `id`", &[])
            .await
            .unwrap_or_default();
        resource(json!(rows), Value::Null)
    }

    /// `POST /api/admin/settings/locales` - `{code, name, direction}`.
    pub async fn store_locale(admin: auth::Admin, Json(body): Json<Value>) -> Response {
        let _ = admin;
        let Some(code) = body["code"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return validation_error(vec![("code".into(), "The code field is required.".into())]);
        };
        if !valid_locale_code(code) {
            return validation_error(vec![(
                "code".into(),
                "The code may only contain letters, numbers, dashes and underscores.".into(),
            )]);
        }
        if locale_code_taken(code, 0).await {
            return validation_error(vec![(
                "code".into(),
                "The code has already been taken.".into(),
            )]);
        }
        match db::insert(
            "locales",
            &json!({
                "code": code,
                "name": body["name"].clone(),
                "direction": body["direction"].as_str().unwrap_or("ltr"),
                "created_at": now(),
                "updated_at": now(),
            }),
        )
        .await
        {
            Ok(_) => resource(
                Value::Array(Vec::new()),
                "The locale has been created successfully.",
            ),
            Err(error) => error.into(),
        }
    }

    /// `GET /api/admin/settings/currencies`.
    pub async fn currencies(admin: auth::Admin) -> Response {
        let _ = admin;
        let rows = db::select("SELECT * FROM `currencies` ORDER BY `id`", &[])
            .await
            .unwrap_or_default();
        resource(json!(rows), Value::Null)
    }

    /// `POST /api/admin/settings/currencies` - `{code, name, symbol, decimal}`.
    pub async fn store_currency(admin: auth::Admin, Json(body): Json<Value>) -> Response {
        let _ = admin;
        let Some(code) = body["code"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return validation_error(vec![("code".into(), "The code field is required.".into())]);
        };
        if currency_code_taken(code, 0).await {
            return validation_error(vec![(
                "code".into(),
                "The code has already been taken.".into(),
            )]);
        }
        match db::insert(
            "currencies",
            &json!({
                "code": code,
                "name": body["name"].clone(),
                "symbol": body["symbol"].clone(),
                "decimal": body["decimal"].as_i64().unwrap_or(2),
                "created_at": now(),
                "updated_at": now(),
            }),
        )
        .await
        {
            Ok(_) => resource(
                Value::Array(Vec::new()),
                "The currency has been created successfully.",
            ),
            Err(error) => error.into(),
        }
    }

    /// `PUT /api/admin/settings/currencies/edit/{id}`.
    pub async fn update_currency(
        admin: auth::Admin,
        Path(id): Path<i64>,
        Json(body): Json<Value>,
    ) -> Response {
        let _ = admin;
        let mut row = Map::new();
        if let Some(code) = body["code"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if currency_code_taken(code, id).await {
                return validation_error(vec![(
                    "code".into(),
                    "The code has already been taken.".into(),
                )]);
            }
            row.insert("code".into(), json!(code));
        }
        for key in ["name", "symbol"] {
            if !body[key].is_null() {
                row.insert(key.into(), body[key].clone());
            }
        }
        if let Some(decimal) = body["decimal"].as_i64() {
            row.insert("decimal".into(), json!(decimal));
        }
        row.insert("updated_at".into(), json!(now()));
        match db::update("currencies", id, &row).await {
            Ok(_) => resource(
                Value::Array(Vec::new()),
                "The currency has been updated successfully.",
            ),
            Err(error) => error.into(),
        }
    }

    /// `DELETE /api/admin/settings/currencies/{id}` - bloqueada mientras un
    /// canal la use como base o la tenga asociada.
    pub async fn destroy_currency(admin: auth::Admin, Path(id): Path<i64>) -> Response {
        let _ = admin;
        let in_use = db::scalar_i64(
            "SELECT COUNT(*) FROM `channels` WHERE `base_currency_id` = ?",
            &[Value::from(id)],
        )
        .await
        .unwrap_or(0)
            + db::scalar_i64(
                "SELECT COUNT(*) FROM `channel_currencies` WHERE `currency_id` = ?",
                &[Value::from(id)],
            )
            .await
            .unwrap_or(0);
        if in_use > 0 {
            return message(
                StatusCode::UNPROCESSABLE_ENTITY,
                "The currency is used by a channel and cannot be deleted.",
            );
        }
        match db::delete("currencies", id).await {
            Ok(_) => resource(
                Value::Array(Vec::new()),
                "The currency has been deleted successfully.",
            ),
            Err(error) => error.into(),
        }
    }

    /// `PUT /api/admin/settings/locales/edit/{id}` - `{name?, direction?, code?}`.
    pub async fn update_locale(
        admin: auth::Admin,
        Path(id): Path<i64>,
        Json(body): Json<Value>,
    ) -> Response {
        let _ = admin;
        let mut row = Map::new();
        if let Some(code) = body["code"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if !valid_locale_code(code) {
                return validation_error(vec![(
                    "code".into(),
                    "The code may only contain letters, numbers, dashes and underscores.".into(),
                )]);
            }
            if locale_code_taken(code, id).await {
                return validation_error(vec![(
                    "code".into(),
                    "The code has already been taken.".into(),
                )]);
            }
            row.insert("code".into(), json!(code));
        }
        if !body["name"].is_null() {
            row.insert("name".into(), body["name"].clone());
        }
        if let Some(direction) = body["direction"].as_str() {
            row.insert("direction".into(), json!(direction));
        }
        row.insert("updated_at".into(), json!(now()));
        match db::update("locales", id, &row).await {
            Ok(_) => {
                // Renombrar el código del locale por defecto del canal deja
                // obsoleta la caché de fallback (#58).
                crate::support::core::invalidate_default_locale_cache();
                resource(
                    Value::Array(Vec::new()),
                    "The locale has been updated successfully.",
                )
            }
            Err(error) => error.into(),
        }
    }

    /// `DELETE /api/admin/settings/locales/{id}` - bloqueado mientras un canal
    /// lo use por defecto o lo tenga asociado.
    pub async fn destroy_locale(admin: auth::Admin, Path(id): Path<i64>) -> Response {
        let _ = admin;
        let in_use = db::scalar_i64(
            "SELECT COUNT(*) FROM `channels` WHERE `default_locale_id` = ?",
            &[Value::from(id)],
        )
        .await
        .unwrap_or(0)
            + db::scalar_i64(
                "SELECT COUNT(*) FROM `channel_locales` WHERE `locale_id` = ?",
                &[Value::from(id)],
            )
            .await
            .unwrap_or(0);
        if in_use > 0 {
            return message(
                StatusCode::UNPROCESSABLE_ENTITY,
                "The locale is used by a channel and cannot be deleted.",
            );
        }
        match db::delete("locales", id).await {
            Ok(_) => {
                // Seguro extra: si la caché conservara este locale por
                // cualquier camino (p. ej. renombres previos), no quedará
                // servido un código borrado (#58).
                crate::support::core::invalidate_default_locale_cache();
                resource(
                    Value::Array(Vec::new()),
                    "The locale has been deleted successfully.",
                )
            }
            Err(error) => error.into(),
        }
    }

    /// `GET /api/admin/settings/channels` - con pivotes de locales y monedas.
    pub async fn channels(admin: auth::Admin) -> Response {
        let _ = admin;
        let mut rows = db::select(
            // Una sola translation por canal: la primera creada (los seeds
            // antiguos duplicaban filas del mismo locale).
            "SELECT `c`.*, `ct`.`name` FROM `channels` `c` \
             LEFT JOIN `channel_translations` `ct` ON `ct`.`id` = \
               (SELECT MIN(`t`.`id`) FROM `channel_translations` `t` WHERE `t`.`channel_id` = `c`.`id`) \
             ORDER BY `c`.`id`",
            &[],
        )
        .await
        .unwrap_or_default();
        for row in rows.iter_mut() {
            let channel_id = row["id"].as_i64().unwrap_or(0);
            let locale_ids: Vec<Value> = db::select(
                "SELECT `locale_id` FROM `channel_locales` WHERE `channel_id` = ?",
                &[Value::from(channel_id)],
            )
            .await
            .unwrap_or_default()
            .into_iter()
            .map(|r| r["locale_id"].clone())
            .collect();
            let currency_ids: Vec<Value> = db::select(
                "SELECT `currency_id` FROM `channel_currencies` WHERE `channel_id` = ?",
                &[Value::from(channel_id)],
            )
            .await
            .unwrap_or_default()
            .into_iter()
            .map(|r| r["currency_id"].clone())
            .collect();
            row.insert("locales".into(), Value::Array(locale_ids));
            row.insert("currencies".into(), Value::Array(currency_ids));
        }
        resource(json!(rows), Value::Null)
    }

    /// `PUT /api/admin/settings/channels/edit/{id}` - campos directos + name
    /// (translation) + pivotes `{locales: [id], currencies: [id]}`.
    pub async fn update_channel(
        admin: auth::Admin,
        Path(id): Path<i64>,
        Json(body): Json<Value>,
    ) -> Response {
        let _ = admin;
        let mut row = Map::new();
        for key in ["code", "timezone", "theme", "hostname", "logo", "favicon"] {
            if !body[key].is_null() {
                row.insert(key.into(), body[key].clone());
            }
        }
        for key in [
            "default_locale_id",
            "base_currency_id",
            "root_category_id",
            "is_maintenance_on",
        ] {
            if !body[key].is_null() {
                row.insert(key.into(), body[key].clone());
            }
        }
        row.insert("updated_at".into(), json!(now()));
        match db::update("channels", id, &row).await {
            Ok(_) => {}
            Err(error) => return error.into(),
        }
        // El locale por defecto pudo cambiar en caliente: la caché del core
        // queda invalidada (las escrituras siguientes ya usan el nuevo).
        if !body["default_locale_id"].is_null() {
            crate::support::core::invalidate_default_locale_cache();
        }

        if let Some(name) = body["name"].as_str() {
            upsert_channel_name(id, name).await;
        }
        if let Some(locales) = body["locales"].as_array() {
            replace_pivots("channel_locales", "channel_id", "locale_id", id, locales).await;
            // El locale por defecto debe estar asociado al canal.
            if let Some(default_locale_id) = body["default_locale_id"].as_i64() {
                let _ = db::execute(
                    "INSERT OR IGNORE INTO `channel_locales` (`channel_id`, `locale_id`) VALUES (?, ?)",
                    &[Value::from(id), Value::from(default_locale_id)],
                )
                .await;
            }
        }
        if let Some(currencies) = body["currencies"].as_array() {
            replace_pivots(
                "channel_currencies",
                "channel_id",
                "currency_id",
                id,
                currencies,
            )
            .await;
            if let Some(base_currency_id) = body["base_currency_id"].as_i64() {
                let _ = db::execute(
                    "INSERT OR IGNORE INTO `channel_currencies` (`channel_id`, `currency_id`) VALUES (?, ?)",
                    &[Value::from(id), Value::from(base_currency_id)],
                )
                .await;
            }
        }
        resource(
            Value::Array(Vec::new()),
            "The channel has been updated successfully.",
        )
    }

    /// `POST /api/admin/settings/channels` - `{code, name, locales: [id],
    /// currencies: [id], default_locale_id, base_currency_id, root_category_id,
    /// timezone, hostname, theme}`.
    pub async fn store_channel(admin: auth::Admin, Json(body): Json<Value>) -> Response {
        let _ = admin;
        let Some(code) = body["code"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return validation_error(vec![("code".into(), "The code field is required.".into())]);
        };
        let taken = db::select_one(
            "SELECT `id` FROM `channels` WHERE `code` = ? LIMIT 1",
            &[Value::String(code.to_string())],
        )
        .await
        .ok()
        .flatten();
        if taken.is_some() {
            return validation_error(vec![(
                "code".into(),
                "The code has already been taken.".into(),
            )]);
        }
        let channel_id = match db::insert(
            "channels",
            &json!({
                "code": code,
                "timezone": body["timezone"].clone(),
                "theme": body["theme"].as_str().unwrap_or("default"),
                "hostname": body["hostname"].clone(),
                "default_locale_id": body["default_locale_id"].clone(),
                "base_currency_id": body["base_currency_id"].clone(),
                "root_category_id": body["root_category_id"].clone(),
                "created_at": now(),
                "updated_at": now(),
            }),
        )
        .await
        {
            Ok(channel_id) => channel_id,
            Err(error) => return error.into(),
        };
        if let Some(name) = body["name"].as_str() {
            upsert_channel_name(channel_id, name).await;
        }
        let locales = body["locales"].as_array().cloned().unwrap_or_default();
        let currencies = body["currencies"].as_array().cloned().unwrap_or_default();
        let mut locale_values: Vec<Value> = locales;
        if !locale_values.is_empty() && body["default_locale_id"].as_i64().is_none() {
            if let Some(first) = locale_values.first().and_then(|v| v.as_i64()) {
                let _ = db::execute(
                    "UPDATE `channels` SET `default_locale_id` = ? WHERE `id` = ?",
                    &[Value::from(first), Value::from(channel_id)],
                )
                .await;
            }
        }
        replace_pivots(
            "channel_locales",
            "channel_id",
            "locale_id",
            channel_id,
            &locale_values,
        )
        .await;
        replace_pivots(
            "channel_currencies",
            "channel_id",
            "currency_id",
            channel_id,
            &currencies,
        )
        .await;
        // Si era el primer canal, su locale por defecto alimenta la caché del
        // core: invalidada tras la creación.
        crate::support::core::invalidate_default_locale_cache();
        // Asegurar base currency asociada si solo vino base_currency_id.
        if currencies.is_empty() {
            if let Some(base) = body["base_currency_id"].as_i64() {
                let _ = db::execute(
                    "INSERT OR IGNORE INTO `channel_currencies` (`channel_id`, `currency_id`) VALUES (?, ?)",
                    &[Value::from(channel_id), Value::from(base)],
                )
                .await;
            }
        }
        resource(
            json!({"id": channel_id}),
            "The channel has been created successfully.",
        )
    }

    /// `DELETE /api/admin/settings/channels/{id}` - el canal por defecto (id 1)
    /// no se puede borrar.
    pub async fn destroy_channel(admin: auth::Admin, Path(id): Path<i64>) -> Response {
        let _ = admin;
        if id == 1 {
            return message(
                StatusCode::UNPROCESSABLE_ENTITY,
                "The default channel cannot be deleted.",
            );
        }
        match db::delete("channels", id).await {
            Ok(_) => resource(
                Value::Array(Vec::new()),
                "The channel has been deleted successfully.",
            ),
            Err(error) => error.into(),
        }
    }

    // ------------------------------------------------------------------
    // Taxes: categorías y tarifas (el motor del carrito ya las aplica)
    // ------------------------------------------------------------------

    /// `GET /api/admin/settings/taxes/categories` - con sus tarifas anidadas.
    pub async fn tax_categories(admin: auth::Admin) -> Response {
        let _ = admin;
        let mut rows = db::select("SELECT * FROM `tax_categories` ORDER BY `id`", &[])
            .await
            .unwrap_or_default();
        for row in rows.iter_mut() {
            let category_id = row["id"].as_i64().unwrap_or(0);
            let rates = db::select(
                "SELECT `tr`.* FROM `tax_categories_tax_rates` `ttr` \
                 INNER JOIN `tax_rates` `tr` ON `tr`.`id` = `ttr`.`tax_rate_id` \
                 WHERE `ttr`.`tax_category_id` = ? ORDER BY `tr`.`id`",
                &[Value::from(category_id)],
            )
            .await
            .unwrap_or_default();
            row.insert(
                "taxrates".into(),
                Value::Array(rates.into_iter().map(Value::Object).collect()),
            );
        }
        resource(json!(rows), Value::Null)
    }

    /// `POST /api/admin/settings/taxes/categories` - `{code, name, description?, tax_rates?: [id]}`.
    pub async fn store_tax_category(admin: auth::Admin, Json(body): Json<Value>) -> Response {
        let _ = admin;
        let Some(code) = body["code"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return validation_error(vec![("code".into(), "The code field is required.".into())]);
        };
        let taken = db::select_one(
            "SELECT `id` FROM `tax_categories` WHERE `code` = ? LIMIT 1",
            &[Value::String(code.to_string())],
        )
        .await
        .ok()
        .flatten();
        if taken.is_some() {
            return validation_error(vec![(
                "code".into(),
                "The code has already been taken.".into(),
            )]);
        }
        let category_id = match db::insert(
            "tax_categories",
            &json!({
                "code": code,
                "name": body["name"].clone(),
                "description": body["description"].clone(),
                "created_at": now(),
                "updated_at": now(),
            }),
        )
        .await
        {
            Ok(category_id) => category_id,
            Err(error) => return error.into(),
        };
        replace_tax_rate_pivots(category_id, &body).await;
        resource(
            json!({"id": category_id}),
            "The tax category has been created successfully.",
        )
    }

    /// `PUT /api/admin/settings/taxes/categories/edit/{id}`.
    pub async fn update_tax_category(
        admin: auth::Admin,
        Path(id): Path<i64>,
        Json(body): Json<Value>,
    ) -> Response {
        let _ = admin;
        let mut row = Map::new();
        if let Some(code) = body["code"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            row.insert("code".into(), json!(code));
        }
        for key in ["name", "description"] {
            if !body[key].is_null() {
                row.insert(key.into(), body[key].clone());
            }
        }
        row.insert("updated_at".into(), json!(now()));
        match db::update("tax_categories", id, &row).await {
            Ok(_) => {}
            Err(error) => return error.into(),
        }
        replace_tax_rate_pivots(id, &body).await;
        resource(
            Value::Array(Vec::new()),
            "The tax category has been updated successfully.",
        )
    }

    /// `DELETE /api/admin/settings/taxes/categories/{id}`.
    pub async fn destroy_tax_category(admin: auth::Admin, Path(id): Path<i64>) -> Response {
        let _ = admin;
        match db::delete("tax_categories", id).await {
            Ok(_) => resource(
                Value::Array(Vec::new()),
                "The tax category has been deleted successfully.",
            ),
            Err(error) => error.into(),
        }
    }

    /// `GET /api/admin/settings/taxes/rates`.
    pub async fn tax_rates(admin: auth::Admin) -> Response {
        let _ = admin;
        let rows = db::select("SELECT * FROM `tax_rates` ORDER BY `id`", &[])
            .await
            .unwrap_or_default();
        resource(json!(rows), Value::Null)
    }

    fn tax_rate_row(body: &Value) -> Value {
        json!({
            "identifier": body["identifier"].as_str().unwrap_or_default().trim(),
            "is_zip": body["is_zip"].as_i64().unwrap_or(0),
            "zip_code": body["zip_code"].clone(),
            "zip_from": body["zip_from"].clone(),
            "zip_to": body["zip_to"].clone(),
            "state": body["state"].clone(),
            "country": body["country"].as_str().unwrap_or_default().to_uppercase(),
            "tax_rate": body["tax_rate"].as_f64().unwrap_or(0.0),
            "updated_at": now(),
        })
    }

    /// `POST /api/admin/settings/taxes/rates`.
    pub async fn store_tax_rate(admin: auth::Admin, Json(body): Json<Value>) -> Response {
        let _ = admin;
        if body["identifier"]
            .as_str()
            .map(str::trim)
            .unwrap_or_default()
            .is_empty()
        {
            return validation_error(vec![(
                "identifier".into(),
                "The identifier field is required.".into(),
            )]);
        }
        match db::insert("tax_rates", &Self::tax_rate_row(&body)).await {
            Ok(_) => resource(
                Value::Array(Vec::new()),
                "The tax rate has been created successfully.",
            ),
            Err(error) => error.into(),
        }
    }

    /// `PUT /api/admin/settings/taxes/rates/edit/{id}`.
    pub async fn update_tax_rate(
        admin: auth::Admin,
        Path(id): Path<i64>,
        Json(body): Json<Value>,
    ) -> Response {
        let _ = admin;
        match db::update("tax_rates", id, &Self::tax_rate_row(&body)).await {
            Ok(_) => resource(
                Value::Array(Vec::new()),
                "The tax rate has been updated successfully.",
            ),
            Err(error) => error.into(),
        }
    }

    /// `DELETE /api/admin/settings/taxes/rates/{id}`.
    pub async fn destroy_tax_rate(admin: auth::Admin, Path(id): Path<i64>) -> Response {
        let _ = admin;
        match db::delete("tax_rates", id).await {
            Ok(_) => resource(
                Value::Array(Vec::new()),
                "The tax rate has been deleted successfully.",
            ),
            Err(error) => error.into(),
        }
    }

    // ------------------------------------------------------------------
    // Tasas de cambio entre monedas
    // ------------------------------------------------------------------

    /// `GET /api/admin/settings/exchange-rates` - con moneda objetivo.
    pub async fn exchange_rates(admin: auth::Admin) -> Response {
        let _ = admin;
        let rows = db::select(
            "SELECT `cer`.`id`, `cer`.`rate`, `cer`.`target_currency`, \
                    `c`.`code`, `c`.`name`, `c`.`symbol` FROM `currency_exchange_rates` `cer` \
             LEFT JOIN `currencies` `c` ON `c`.`id` = `cer`.`target_currency` ORDER BY `cer`.`id`",
            &[],
        )
        .await
        .unwrap_or_default();
        resource(json!(rows), Value::Null)
    }

    /// `POST /api/admin/settings/exchange-rates` - `{target_currency, rate}`.
    pub async fn store_exchange_rate(admin: auth::Admin, Json(body): Json<Value>) -> Response {
        let _ = admin;
        let Some(target) = body["target_currency"].as_i64() else {
            return validation_error(vec![(
                "target_currency".into(),
                "The target currency field is required.".into(),
            )]);
        };
        let taken = db::select_one(
            "SELECT `id` FROM `currency_exchange_rates` WHERE `target_currency` = ? LIMIT 1",
            &[Value::from(target)],
        )
        .await
        .ok()
        .flatten();
        if taken.is_some() {
            return validation_error(vec![(
                "target_currency".into(),
                "This currency already has an exchange rate.".into(),
            )]);
        }
        match db::insert(
            "currency_exchange_rates",
            &json!({
                "rate": body["rate"].as_f64().unwrap_or(1.0),
                "target_currency": target,
                "created_at": now(),
                "updated_at": now(),
            }),
        )
        .await
        {
            Ok(_) => resource(
                Value::Array(Vec::new()),
                "The exchange rate has been created successfully.",
            ),
            Err(error) => error.into(),
        }
    }

    /// `PUT /api/admin/settings/exchange-rates/edit/{id}` - `{rate}`.
    pub async fn update_exchange_rate(
        admin: auth::Admin,
        Path(id): Path<i64>,
        Json(body): Json<Value>,
    ) -> Response {
        let _ = admin;
        match db::update(
            "currency_exchange_rates",
            id,
            &json!({"rate": body["rate"].as_f64().unwrap_or(1.0), "updated_at": now()}),
        )
        .await
        {
            Ok(_) => resource(
                Value::Array(Vec::new()),
                "The exchange rate has been updated successfully.",
            ),
            Err(error) => error.into(),
        }
    }

    /// `DELETE /api/admin/settings/exchange-rates/{id}`.
    pub async fn destroy_exchange_rate(admin: auth::Admin, Path(id): Path<i64>) -> Response {
        let _ = admin;
        match db::delete("currency_exchange_rates", id).await {
            Ok(_) => resource(
                Value::Array(Vec::new()),
                "The exchange rate has been deleted successfully.",
            ),
            Err(error) => error.into(),
        }
    }

    /// `GET /api/admin/configuration` - `core_config` rows (optionally by code prefix).
    pub async fn configuration(admin: auth::Admin, Path(code): Path<String>) -> Response {
        let _ = admin;
        let mut rows = db::select(
            "SELECT * FROM `core_config` WHERE `code` LIKE ? ORDER BY `code`",
            &[Value::String(format!("{code}%"))],
        )
        .await
        .unwrap_or_default();
        // Secretos conocidos (p. ej. `ai.llm.api_key`, #79) nunca salen en
        // claro por la ruta genérica de configuración.
        for row in rows.iter_mut() {
            if row.get("code").and_then(Value::as_str) == Some("ai.llm.api_key") {
                let masked = row
                    .get("value")
                    .and_then(Value::as_str)
                    .map(ai_mask_key)
                    .unwrap_or_default();
                row.insert("value".into(), Value::String(masked));
            }
        }
        resource(json!(rows), Value::Null)
    }

    /// `POST /api/admin/configuration` - upsert `{values: {code: value}}`.
    pub async fn save_configuration(admin: auth::Admin, Json(body): Json<Value>) -> Response {
        let _ = admin;
        let Some(values) = body["values"].as_object() else {
            return validation_error(vec![(
                "values".into(),
                "The values field is required.".into(),
            )]);
        };
        // La conexión IA tiene su propio endpoint con validaciones y
        // enmascarado (y write-only en la clave): no se escribe por aquí,
        // o se podría alterar la clave sin invalidar el último test.
        let ai_codes: Vec<&String> = values
            .keys()
            .filter(|code| code.starts_with("ai.llm."))
            .collect();
        if !ai_codes.is_empty() {
            return validation_error(vec![(
                "values".into(),
                format!(
                    "The AI connection must be saved through admin/settings/ai (rejected codes: {}).",
                    ai_codes.iter().map(|code| code.as_str()).collect::<Vec<_>>().join(", ")
                ),
            )]);
        }
        for (code, value) in values {
            let value = match value {
                Value::String(value) => value.clone(),
                other => other.to_string(),
            };
            upsert_core_config(code.clone(), value).await;
        }
        resource(
            Value::Array(Vec::new()),
            "The configuration has been saved.",
        )
    }

    // ------------------------------------------------------------------
    // IA: conexión LLM (#79, épica #78) — settings, test de conexión y
    // visibilidad del agente para el chat flotante (#81).
    // ------------------------------------------------------------------

    /// `GET /api/admin/settings/ai` - conexión LLM guardada (API key enmascarada).
    pub async fn ai_settings(admin: auth::Admin) -> Response {
        let _ = admin;
        resource(json!(ai_settings_payload().await), Value::Null)
    }

    /// `POST /api/admin/settings/ai` - guarda la conexión LLM
    /// `{api_format, base_url, model, plan?, enabled, api_key?}`.
    /// Un `api_key` vacío conserva la clave ya guardada (write-only).
    /// Cambiar formato/base URL/modelo/clave invalida el último test.
    /// Con solo `{enabled}` (toggle del panel) no se toca nada más: exige
    /// conexión completa, cambia el interruptor y conserva el último test.
    pub async fn save_ai_settings(admin: auth::Admin, Json(body): Json<Value>) -> Response {
        let _ = admin;
        let values = ai_values().await;

        // Modo «solo enabled» (toggle del panel): la única clave admitida en
        // el body es `enabled`, booleano explícito. Cualquier otro body entra
        // por el guardado completo con sus validaciones.
        let is_toggle = body
            .as_object()
            .map(|object| object.len() == 1 && object.contains_key("enabled"))
            .unwrap_or(false);
        if is_toggle {
            let Some(enabled) = body.get("enabled").and_then(Value::as_bool) else {
                return validation_error(vec![(
                    "enabled".into(),
                    "The enabled field must be a boolean.".into(),
                )]);
            };
            let complete = ["api_format", "base_url", "api_key", "model"]
                .iter()
                .all(|name| {
                    values
                        .get(*name)
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                        .is_some()
                });
            if !complete {
                return validation_error(vec![(
                    "enabled".into(),
                    "Save the AI connection (format, base URL, API key and model) before changing the agent switch.".into(),
                )]);
            }
            upsert_core_config(
                "ai.llm.enabled".into(),
                if enabled { "1" } else { "0" }.into(),
            )
            .await;
            let mut state = values;
            state.insert(
                "enabled".into(),
                Value::String(if enabled { "1" } else { "0" }.into()),
            );
            return resource(
                json!(ai_payload_from(state)),
                "The agent switch has been updated.",
            );
        }

        let api_format = body["api_format"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_string();
        let base_url = body["base_url"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .trim_end_matches('/')
            .to_string();
        let model = body["model"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_string();
        let plan = body["plan"].as_str().unwrap_or_default().trim().to_string();
        let enabled = body["enabled"].as_bool().unwrap_or(false);

        let mut errors: Vec<(String, String)> = Vec::new();
        if api_format != "openai" && api_format != "anthropic" {
            errors.push((
                "api_format".into(),
                "The API format must be openai or anthropic.".into(),
            ));
        }
        if let Err(hint) = validate_ai_base_url(&base_url) {
            errors.push(("base_url".into(), hint));
        }
        if model.is_empty() {
            errors.push(("model".into(), "The model field is required.".into()));
        }
        if !errors.is_empty() {
            return validation_error(errors);
        }

        let api_key = body["api_key"]
            .as_str()
            .map(str::trim)
            .filter(|key| !key.is_empty())
            .map(str::to_string);

        // La conexión cambió (formato, base URL, modelo o clave): el último
        // test ya no describe la conexión guardada y deja de contar.
        let connection_changed = values.get("api_format").and_then(Value::as_str)
            != Some(api_format.as_str())
            || values.get("base_url").and_then(Value::as_str) != Some(base_url.as_str())
            || values.get("model").and_then(Value::as_str) != Some(model.as_str())
            || api_key.is_some();

        upsert_core_config("ai.llm.api_format".into(), api_format.clone()).await;
        upsert_core_config("ai.llm.base_url".into(), base_url.clone()).await;
        upsert_core_config("ai.llm.model".into(), model.clone()).await;
        upsert_core_config("ai.llm.plan".into(), plan.clone()).await;
        upsert_core_config(
            "ai.llm.enabled".into(),
            if enabled { "1" } else { "0" }.into(),
        )
        .await;
        if let Some(key) = api_key.clone() {
            upsert_core_config("ai.llm.api_key".into(), key).await;
        }

        // El payload se construye del estado conocido (mapa previo + escritos)
        // en vez de releer la BD. Un solo `ai_values()` por guardado.
        let mut state = values;
        for (code, value) in [
            ("api_format", api_format),
            ("base_url", base_url),
            ("model", model),
            ("plan", plan),
        ] {
            state.insert(code.into(), Value::String(value));
        }
        state.insert(
            "enabled".into(),
            Value::String(if enabled { "1" } else { "0" }.into()),
        );
        if let Some(key) = api_key {
            state.insert("api_key".into(), Value::String(key));
        }
        if connection_changed {
            clear_ai_last_test().await;
            state.remove("last_test_ok");
            state.remove("last_test_at");
        }
        resource(
            json!(ai_payload_from(state)),
            "The AI connection has been saved.",
        )
    }

    /// `POST /api/admin/settings/ai/test` - envía un prompt básico al LLM
    /// guardado y registra el resultado (el gate del agente lo consulta).
    /// Siempre responde 200 con `{ok, reply|error}`; el error es accionable
    /// (indica si falla la clave, la base URL o el modelo cuando es distinguible).
    pub async fn test_ai_connection(admin: auth::Admin) -> Response {
        let _ = admin;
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
            return resource(
                json!({"ok": false, "error": "Save the AI connection first: API format, base URL, API key and model are required."}),
                Value::Null,
            );
        };

        // Defensa en profundidad: la config pudo guardarse antes de este
        // parche; no se envía la clave a una base URL que no la protege.
        if let Err(hint) = validate_ai_base_url(&base_url) {
            return resource(json!({"ok": false, "error": hint}), Value::Null);
        }

        let base = base_url.trim_end_matches('/');
        let started = std::time::Instant::now();
        let client = ai_test_http_client();
        let request = match api_format.as_str() {
            "anthropic" => client
                .post(format!("{base}/v1/messages"))
                .header("x-api-key", api_key.as_str())
                .header("anthropic-version", "2023-06-01")
                .json(&json!({
                    "model": model,
                    "max_tokens": 64,
                    "messages": [{"role": "user", "content": AI_TEST_PROMPT}],
                })),
            _ => client
                .post(format!("{base}/chat/completions"))
                .bearer_auth(api_key.as_str())
                .json(&json!({
                    "model": model,
                    "temperature": 0,
                    "max_tokens": 64,
                    "messages": [{"role": "user", "content": AI_TEST_PROMPT}],
                })),
        };

        let response = match request
            .timeout(std::time::Duration::from_secs(30))
            .send()
            .await
        {
            Ok(response) => response,
            Err(error) => {
                clear_ai_last_test().await;
                let hint = if error.is_timeout() {
                    "The provider did not answer within 30 seconds.".to_string()
                } else if error.is_connect() {
                    format!("Could not connect to {base}. Check the base URL, DNS and network.")
                } else {
                    format!(
                        "Connection failed: {}",
                        redact_secret(&error.to_string(), &api_key)
                    )
                };
                return resource(json!({"ok": false, "error": hint}), Value::Null);
            }
        };

        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        if !status.is_success() {
            clear_ai_last_test().await;
            let code = status.as_u16();
            // Los proveedores suelen hacer eco de la clave en sus errores
            // ("Incorrect API key provided: sk-…"): nunca devolverla tal cual.
            let provider = redact_secret(
                provider_error_message(&body)
                    .unwrap_or_else(|| truncate(&body, 200))
                    .as_str(),
                &api_key,
            );
            let hint = match code {
                401 | 403 => format!("The API key was rejected (HTTP {code}). Check the API key. Provider: {provider}"),
                404 => format!("Endpoint not found (HTTP 404). Check the base URL and the API format. Provider: {provider}"),
                429 => format!("Rate limited (HTTP 429): {provider}"),
                _ if code == 400 && provider.to_lowercase().contains("model") => {
                    format!("The model '{model}' was not accepted by the provider: {provider}")
                }
                300..=399 => format!(
                    "The base URL answered with a redirect (HTTP {code}): LLM endpoints should not redirect, so check the base URL. Provider: {provider}"
                ),
                _ => format!("HTTP {code}: {provider}"),
            };
            return resource(json!({"ok": false, "error": hint}), Value::Null);
        }

        let parsed: Value = larust_support::serde_json::from_str(&body).unwrap_or(Value::Null);
        let Some(reply) =
            extract_reply(&parsed, api_format.as_str()).filter(|reply| !reply.is_empty())
        else {
            clear_ai_last_test().await;
            return resource(
                json!({"ok": false, "error": format!("Unexpected response shape from the provider: {}", redact_secret(&truncate(&body, 200), &api_key))}),
                Value::Null,
            );
        };

        upsert_core_config("ai.llm.last_test_ok".into(), "1".into()).await;
        upsert_core_config("ai.llm.last_test_at".into(), now()).await;
        resource(
            json!({
                "ok": true,
                "reply": reply,
                "model": model,
                "latency_ms": started.elapsed().as_millis() as u64,
            }),
            "Connection test passed.",
        )
    }

    /// `GET /api/admin/settings/ai/status` - gate del chat del agente (#81):
    /// `visible` solo con conexión completa + último test correcto + activada.
    pub async fn ai_status(admin: auth::Admin) -> Response {
        let _ = admin;
        resource(json!(ai_gate().await), Value::Null)
    }

    /// `GET /api/admin/appearance/sections` - home sections of the channel.
    pub async fn theme_sections(admin: auth::Admin, Path(locale): Path<String>) -> Response {
        let _ = admin;
        let rows = db::select(
            "SELECT `ts`.*, `tst`.`options` FROM `theme_sections` `ts` \
             LEFT JOIN `theme_section_translations` `tst` ON `tst`.`theme_section_id` = `ts`.`id` AND `tst`.`locale` = ? \
             ORDER BY `ts`.`sort_order`",
            &[Value::String(locale)],
        )
        .await
        .unwrap_or_default();
        resource(json!(rows), Value::Null)
    }

    // ------------------------------------------------------------------
    // Inventory sources (almacenes)
    // ------------------------------------------------------------------

    /// `GET /api/admin/settings/inventory-sources`.
    pub async fn inventory_sources(admin: auth::Admin) -> Response {
        let _ = admin;
        let rows = db::select("SELECT * FROM `inventory_sources` ORDER BY `id`", &[])
            .await
            .unwrap_or_default();
        resource(json!(rows), Value::Null)
    }

    /// `POST /api/admin/settings/inventory-sources/store` - `{code, name, ...}`.
    pub async fn store_inventory_source(admin: auth::Admin, Json(body): Json<Value>) -> Response {
        let _ = admin;
        let Some(code) = body["code"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return validation_error(vec![("code".into(), "The code field is required.".into())]);
        };
        let taken = db::select_one(
            "SELECT `id` FROM `inventory_sources` WHERE `code` = ? LIMIT 1",
            &[Value::String(code.to_string())],
        )
        .await
        .ok()
        .flatten();
        if taken.is_some() {
            return validation_error(vec![(
                "code".into(),
                "The code has already been taken.".into(),
            )]);
        }
        match db::insert(
            "inventory_sources",
            &json!({
                "code": code,
                "name": body["name"].as_str().unwrap_or_default().trim(),
                "description": body["description"].clone(),
                "priority": body["priority"].as_i64().unwrap_or(0),
                "status": body["status"].as_i64().unwrap_or(1),
                "created_at": now(),
                "updated_at": now(),
            }),
        )
        .await
        {
            Ok(_) => resource(
                Value::Array(Vec::new()),
                "The inventory source has been created successfully.",
            ),
            Err(error) => error.into(),
        }
    }

    /// `PUT /api/admin/settings/inventory-sources/edit/{id}`.
    pub async fn update_inventory_source(
        admin: auth::Admin,
        Path(id): Path<i64>,
        Json(body): Json<Value>,
    ) -> Response {
        let _ = admin;
        let mut row = json!({"updated_at": now()});
        if !body["name"].is_null() {
            row["name"] = body["name"].clone();
        }
        if !body["description"].is_null() {
            row["description"] = body["description"].clone();
        }
        if let Some(status) = body["status"].as_i64() {
            row["status"] = json!(status);
        }
        match db::update("inventory_sources", id, &row).await {
            Ok(_) => resource(
                Value::Array(Vec::new()),
                "The inventory source has been updated successfully.",
            ),
            Err(error) => error.into(),
        }
    }

    /// `DELETE /api/admin/settings/inventory-sources/{id}` - la fuente
    /// por defecto (id 1) no se borra.
    pub async fn destroy_inventory_source(admin: auth::Admin, Path(id): Path<i64>) -> Response {
        let _ = admin;
        if id == 1 {
            return message(
                StatusCode::UNPROCESSABLE_ENTITY,
                "The default inventory source cannot be deleted.",
            );
        }
        match db::delete("inventory_sources", id).await {
            Ok(_) => resource(
                Value::Array(Vec::new()),
                "The inventory source has been deleted successfully.",
            ),
            Err(error) => error.into(),
        }
    }
}

/// `true` si el código de moneda ya existe (excluyendo `except_id`).
async fn currency_code_taken(code: &str, except_id: i64) -> bool {
    db::scalar_i64(
        "SELECT COUNT(*) FROM `currencies` WHERE `code` = ? AND `id` != ?",
        &[Value::String(code.to_string()), Value::from(except_id)],
    )
    .await
    .unwrap_or(0)
        > 0
}

/// `true` si el código de locale ya existe (excluyendo `except_id`).
async fn locale_code_taken(code: &str, except_id: i64) -> bool {
    db::scalar_i64(
        "SELECT COUNT(*) FROM `locales` WHERE `code` = ? AND `id` != ?",
        &[Value::String(code.to_string()), Value::from(except_id)],
    )
    .await
    .unwrap_or(0)
        > 0
}

/// Los códigos de locale acaban interpolados en SQL de grids y en URLs:
/// solo `[A-Za-z0-9_-]`, 1-15 caracteres.
fn valid_locale_code(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= 15
        && code
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
}

/// Upsert de la translation del canal en el locale por defecto de ESE canal
/// (los canales pueden tener defaults distintos; el global equivocaría la
/// fila al editar cualquier canal que no sea el primero).
async fn upsert_channel_name(channel_id: i64, name: &str) {
    let default_locale = db::select_one(
        "SELECT `l`.`code` FROM `channels` `ch` \
         LEFT JOIN `locales` `l` ON `l`.`id` = `ch`.`default_locale_id` \
         WHERE `ch`.`id` = ? LIMIT 1",
        &[Value::from(channel_id)],
    )
    .await
    .ok()
    .flatten()
    .and_then(|row| row["code"].as_str().map(str::to_string))
    .filter(|code| !code.is_empty())
    .unwrap_or_else(|| "en".to_string());
    let existing = db::select_one(
        "SELECT `id` FROM `channel_translations` WHERE `channel_id` = ? AND `locale` = ? LIMIT 1",
        &[
            Value::from(channel_id),
            Value::String(default_locale.clone()),
        ],
    )
    .await
    .ok()
    .flatten();
    match existing {
        Some(row) => {
            let _ = db::update(
                "channel_translations",
                row["id"].as_i64().unwrap_or(0),
                &json!({"name": name, "updated_at": now()}),
            )
            .await;
        }
        None => {
            let _ = db::insert(
                "channel_translations",
                &json!({
                    "channel_id": channel_id,
                    "locale": default_locale,
                    "name": name,
                    "created_at": now(),
                    "updated_at": now(),
                }),
            )
            .await;
        }
    }
}

/// Reemplaza los pivotes `{table} ({channel_col}, {pivot_col})` de un canal.
async fn replace_pivots(
    table: &str,
    channel_col: &str,
    pivot_col: &str,
    channel_id: i64,
    values: &[Value],
) {
    // Nombres construidos solo con literales internas: no hay entrada de usuario.
    let _ = db::execute(
        &format!("DELETE FROM `{table}` WHERE `{channel_col}` = ?"),
        &[Value::from(channel_id)],
    )
    .await;
    for value in values {
        if let Some(id) = value.as_i64().or_else(|| value["id"].as_i64()) {
            let _ = db::execute(
                &format!(
                    "INSERT OR IGNORE INTO `{table}` (`{channel_col}`, `{pivot_col}`) VALUES (?, ?)"
                ),
                &[Value::from(channel_id), Value::from(id)],
            )
            .await;
        }
    }
}

/// Reemplaza los pivotes tarifa-categoría de una tax category
/// (`{tax_rates: [id]}` del body).
async fn replace_tax_rate_pivots(category_id: i64, body: &Value) {
    let Some(rates) = body["tax_rates"].as_array() else {
        return;
    };
    let _ = db::execute(
        "DELETE FROM `tax_categories_tax_rates` WHERE `tax_category_id` = ?",
        &[Value::from(category_id)],
    )
    .await;
    for rate in rates {
        if let Some(rate_id) = rate.as_i64().or_else(|| rate["id"].as_i64()) {
            let _ = db::execute(
                "INSERT OR IGNORE INTO `tax_categories_tax_rates` (`tax_category_id`, `tax_rate_id`) VALUES (?, ?)",
                &[Value::from(category_id), Value::from(rate_id)],
            )
            .await;
        }
    }
}

// ----------------------------------------------------------------------
// IA: helpers de conexión LLM (#79). La configuración vive en `core_config`
// con códigos `ai.llm.*` (global: sin canal ni locale).
// ----------------------------------------------------------------------

/// Prompt del test de conexión: respuesta corta y determinista.
const AI_TEST_PROMPT: &str = "Reply with exactly: OK";

/// Cliente HTTP compartido de los tests de conexión (pool/TLS una sola vez).
/// Sin redirects: un 302 hacia metadata invalidaría el bloqueo del host
/// inicial y reenviaría el POST con la API key a otro destino. Específico del
/// test: no reutilizar para el agente (#80/#81) sin revisar la política de
/// redirects (su LLM legítimo podría 3xx hacia otra ruta del mismo host).
static AI_TEST_HTTP_CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();

fn ai_test_http_client() -> &'static reqwest::Client {
    AI_TEST_HTTP_CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

/// Máscara de un secreto para respuestas HTTP (nunca en claro).
fn ai_mask_key(key: &str) -> String {
    match key.chars().count() {
        0 => String::new(),
        n if n <= 8 => "••••".to_string(),
        _ => {
            let chars: Vec<char> = key.chars().collect();
            format!(
                "{}…{}",
                chars[..3].iter().collect::<String>(),
                chars[chars.len() - 3..].iter().collect::<String>()
            )
        }
    }
}

/// Host de una base URL (sin esquema, userinfo ni puerto/paths).
fn ai_base_url_host(base_url: &str) -> String {
    let rest = base_url
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(base_url);
    let rest = rest.split('/').next().unwrap_or("");
    let rest = rest.rsplit('@').next().unwrap_or("");
    if let Some(stripped) = rest.strip_prefix('[') {
        stripped.split(']').next().unwrap_or("").to_string()
    } else {
        rest.split(':').next().unwrap_or("").to_string()
    }
}

fn is_loopback_host(host: &str) -> bool {
    let host = host.trim().trim_start_matches('[').trim_end_matches(']');
    // Por IP parseada, nunca por prefijo textual: `127.0.0.1.evil.io` empieza
    // por "127." y NO es loopback (hallazgo de la ronda 2 del PR #82).
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(v4)) => v4.is_loopback(),
        Ok(std::net::IpAddr::V6(v6)) => match v6.to_ipv4_mapped() {
            // ::ffff:127.0.0.1 es la IPv4 de loopback disfrazada.
            Some(v4) => v4.is_loopback(),
            None => v6.is_loopback(),
        },
        _ => host.eq_ignore_ascii_case("localhost"),
    }
}

/// Direcciones de metadata de cloud: IPv4 link-local 169.254.0.0/16,
/// IPv6 link-local (fe80::/10), el endpoint fd00:ec2::254 de AWS, la misma
/// IPv4 mapeada en IPv6 y el hostname de GCP. Sobre la IP parseada.
fn is_metadata_host(host: &str) -> bool {
    let host = host.trim().trim_start_matches('[').trim_end_matches(']');
    if host.eq_ignore_ascii_case("metadata.google.internal") {
        return true;
    }
    let metadata_v4 = |v4: std::net::Ipv4Addr| {
        let octets = v4.octets();
        octets[0] == 169 && octets[1] == 254
    };
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(v4)) => metadata_v4(v4),
        Ok(std::net::IpAddr::V6(v6)) => match v6.to_ipv4_mapped() {
            Some(v4) => metadata_v4(v4),
            None => {
                v6.segments()[0] & 0xfff0 == 0xfe80
                    || (v6.segments()[0] == 0xfd00 && v6.segments()[1] == 0x0ec2)
            }
        },
        _ => false,
    }
}

/// `base_url` segura para enviar la API key: `https://` siempre; `http://`
/// solo a loopback (Ollama/LM Studio/dev locales). Se bloquea además la
/// metadata de cloud, corona clásica del SSRF, sin vedar las redes privadas
/// legítimas de LLMs self-hosted.
pub(crate) fn validate_ai_base_url(base_url: &str) -> Result<(), String> {
    if !base_url.starts_with("https://") && !base_url.starts_with("http://") {
        return Err(
            "The base url must start with https:// (http:// is only allowed for localhost/127.0.0.1/::1).".into(),
        );
    }
    let host = ai_base_url_host(base_url);
    if is_metadata_host(&host) {
        return Err("The base url must not point to a cloud metadata address.".into());
    }
    if base_url.starts_with("http://") && !is_loopback_host(&host) {
        return Err(
            "Only https:// is allowed for non-local hosts: the API key would travel unencrypted over http://.".into(),
        );
    }
    Ok(())
}

/// Upsert global de un valor de `core_config` (por código, sin canal/locale).
async fn upsert_core_config(code: String, value: String) {
    let existing = db::select_one(
        "SELECT `id` FROM `core_config` WHERE `code` = ? AND `channel_code` IS NULL AND `locale_code` IS NULL LIMIT 1",
        &[Value::String(code.clone())],
    )
    .await
    .ok()
    .flatten();
    match existing {
        Some(row) => {
            let _ = db::update(
                "core_config",
                row["id"].as_i64().unwrap_or(0),
                &json!({"value": value, "updated_at": now()}),
            )
            .await;
        }
        None => {
            let _ = db::insert(
                "core_config",
                &json!({
                    "code": code,
                    "value": value,
                    "created_at": now(),
                    "updated_at": now(),
                }),
            )
            .await;
        }
    }
}

/// Mapa `{sufijo: valor}` de los códigos `ai.llm.*` guardados
/// (p. ej. `base_url` para `ai.llm.base_url`).
pub(crate) async fn ai_values() -> Map<String, Value> {
    let rows = db::select(
        "SELECT `code`, `value` FROM `core_config` \
         WHERE `code` LIKE 'ai.llm.%' AND `channel_code` IS NULL AND `locale_code` IS NULL",
        &[],
    )
    .await
    .unwrap_or_default();
    let mut map = Map::new();
    for row in rows {
        if let (Some(code), Some(value)) = (row["code"].as_str(), row["value"].as_str()) {
            map.insert(
                code.trim_start_matches("ai.llm.").to_string(),
                Value::String(value.to_string()),
            );
        }
    }
    map
}

/// Payload del GET: nunca devuelve la API key en claro (solo máscara).
async fn ai_settings_payload() -> Value {
    ai_payload_from(ai_values().await)
}

/// Payload de la conexión a partir del mapa `{sufijo: valor}` ya cargado.
fn ai_payload_from(values: Map<String, Value>) -> Value {
    let field = |name: &str| {
        values
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let key = field("api_key");
    json!({
        "api_format": field("api_format"),
        "base_url": field("base_url"),
        "model": field("model"),
        "plan": field("plan"),
        "enabled": field("enabled") == "1",
        "has_api_key": !key.is_empty(),
        "api_key_masked": ai_mask_key(&key),
        "tested": values.contains_key("last_test_at"),
        "last_test_ok": field("last_test_ok") == "1",
        "last_test_at": field("last_test_at"),
    })
}

/// Invalida el registro del último test (conexión cambiada o test fallido).
async fn clear_ai_last_test() {
    let _ = db::execute(
        "DELETE FROM `core_config` WHERE `code` IN ('ai.llm.last_test_ok', 'ai.llm.last_test_at') \
         AND `channel_code` IS NULL AND `locale_code` IS NULL",
        &[],
    )
    .await;
}

/// Estado del gate del agente, compartido con `AgentController` (#80).
/// `visible` solo con conexión completa + último test correcto + activada.
pub(crate) async fn ai_gate() -> Value {
    let values = ai_values().await;
    let present = |name: &str| {
        values
            .get(name)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .is_some()
    };
    let has_config = ["api_format", "base_url", "api_key", "model"]
        .iter()
        .all(|name| present(name));
    let enabled = values.get("enabled").and_then(Value::as_str) == Some("1");
    let tested_ok = values.get("last_test_ok").and_then(Value::as_str) == Some("1");
    json!({
        "visible": has_config && enabled && tested_ok,
        "enabled": enabled,
        "has_config": has_config,
        "tested_ok": tested_ok,
    })
}

/// Mensaje de error del proveedor si el body lo trae en un formato conocido
/// (OpenAI y Anthropic usan `error.message`; algunos devuelven `message`).
fn provider_error_message(body: &str) -> Option<String> {
    let data: Value = larust_support::serde_json::from_str(body).ok()?;
    let message = data["error"]["message"]
        .as_str()
        .or_else(|| data["message"].as_str())
        .unwrap_or_default();
    (!message.is_empty()).then(|| truncate(message, 200))
}

/// Texto del primer bloque de respuesta según el formato de la API.
fn extract_reply(data: &Value, api_format: &str) -> Option<String> {
    match api_format {
        "anthropic" => data["content"]
            .as_array()
            .and_then(|parts| parts.iter().find_map(|part| part["text"].as_str()))
            .map(str::to_string),
        _ => data["choices"][0]["message"]["content"]
            .as_str()
            .map(str::to_string),
    }
}

/// Recorta un texto por caracteres (no bytes) para no partir UTF-8.
fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        format!("{}…", text.chars().take(max).collect::<String>())
    }
}

/// Sustituye el secreto por «…» en textos que van a la respuesta o a logs
/// (los errores de los proveedores suelen hacer eco de la API key).
fn redact_secret(text: &str, secret: &str) -> String {
    if secret.is_empty() {
        text.to_string()
    } else {
        text.replace(secret, "…")
    }
}
