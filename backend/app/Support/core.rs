//! Shop context: channel / locale / currency resolution and formatting.
//! Mirrors `Webkul\Core\Core` + the `Locale`/`Currency` middlewares.

use larust_support::axum::http::HeaderMap;
use larust_support::serde_json::{json, Map, Value};

use super::db;
use super::response::{ApiError, ApiResult};

pub type RowMap = Map<String, Value>;

/// The active channel: by `Host` header hostname, else the first channel.
pub async fn current_channel(headers: &HeaderMap) -> ApiResult<RowMap> {
    let host = headers
        .get("host")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.split(':').next().unwrap_or(value).to_string());

    let row = if let Some(host) = host.as_deref() {
        db::select_one(
            "SELECT * FROM `channels` WHERE `hostname` = ? LIMIT 1",
            &[Value::String(host.to_string())],
        )
        .await?
        .or(db::select_one("SELECT * FROM `channels` ORDER BY `id` LIMIT 1", &[]).await?)
    } else {
        db::select_one("SELECT * FROM `channels` ORDER BY `id` LIMIT 1", &[]).await?
    };

    row.ok_or_else(|| ApiError::internal("No channel configured"))
}

/// Locales enabled on the channel.
pub async fn channel_locales(channel_id: i64) -> ApiResult<Vec<RowMap>> {
    db::select(
        "SELECT `l`.* FROM `locales` `l` \
         INNER JOIN `channel_locales` `cl` ON `cl`.`locale_id` = `l`.`id` \
         WHERE `cl`.`channel_id` = ? ORDER BY `l`.`id`",
        &[Value::from(channel_id)],
    )
    .await
}

/// Currencies enabled on the channel.
pub async fn channel_currencies(channel_id: i64) -> ApiResult<Vec<RowMap>> {
    db::select(
        "SELECT `c`.* FROM `currencies` `c` \
         INNER JOIN `channel_currencies` `cc` ON `cc`.`currency_id` = `c`.`id` \
         WHERE `cc`.`channel_id` = ? ORDER BY `c`.`id`",
        &[Value::from(channel_id)],
    )
    .await
}

pub async fn default_locale(channel: &RowMap) -> ApiResult<RowMap> {
    let id = channel["default_locale_id"].as_i64().unwrap_or(1);
    db::find_by_id("locales", id)
        .await?
        .ok_or_else(|| ApiError::internal("No default locale"))
}

pub async fn base_currency(channel: &RowMap) -> ApiResult<RowMap> {
    let id = channel["base_currency_id"].as_i64().unwrap_or(1);
    db::find_by_id("currencies", id)
        .await?
        .ok_or_else(|| ApiError::internal("No base currency"))
}

/// Resolves the requested locale: `?locale=` validated against the channel,
/// else the channel default (mirrors the `Locale` middleware).
pub async fn resolve_locale(channel: &RowMap, query_locale: Option<&str>) -> ApiResult<RowMap> {
    if let Some(code) = query_locale {
        let available = channel_locales(channel["id"].as_i64().unwrap_or(0)).await?;
        if let Some(matched) = available
            .iter()
            .find(|locale| locale["code"].as_str() == Some(code))
        {
            return Ok(matched.clone());
        }
    }
    default_locale(channel).await
}

/// Resolves the requested currency: `?currency=` validated against the
/// channel, else the channel base currency (mirrors the `Currency` middleware).
pub async fn resolve_currency(channel: &RowMap, query_currency: Option<&str>) -> ApiResult<RowMap> {
    if let Some(code) = query_currency {
        let available = channel_currencies(channel["id"].as_i64().unwrap_or(0)).await?;
        if let Some(matched) = available
            .iter()
            .find(|currency| currency["code"].as_str() == Some(code))
        {
            return Ok(matched.clone());
        }
    }
    base_currency(channel).await
}

/// `core()->formatPrice()`: symbol + grouped number with the currency's
/// decimals (defaults to 2).
pub fn format_price(amount: f64, currency: &RowMap) -> String {
    let symbol = currency["symbol"].as_str().unwrap_or("");
    let decimals = currency["decimal"].as_i64().unwrap_or(2) as usize;
    format!("{}{}", symbol, format_amount(amount, decimals))
}

/// `1234.5` -> `1,234.50`.
pub fn format_amount(amount: f64, decimals: usize) -> String {
    let value = format!("{:.*}", decimals, amount);
    let (integer, fraction) = value.split_once('.').unwrap_or((&value, ""));
    let mut grouped = String::new();
    let chars: Vec<char> = integer.chars().collect();
    for (index, character) in chars.iter().enumerate() {
        if index > 0 && (chars.len() - index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(*character);
    }
    if fraction.is_empty() {
        grouped
    } else {
        format!("{grouped}.{fraction}")
    }
}

/// Exchange rate of `code` relative to the channel base currency
/// (`currency_exchange_rates.target_currency`).
pub async fn exchange_rate(base_code: &str, code: &str) -> f64 {
    if base_code == code {
        return 1.0;
    }
    let row = db::select_one(
        "SELECT `er`.`rate` FROM `currency_exchange_rates` `er` \
         INNER JOIN `currencies` `c` ON `c`.`id` = `er`.`target_currency` \
         WHERE `c`.`code` = ? LIMIT 1",
        &[Value::String(code.to_string())],
    )
    .await
    .ok()
    .flatten();
    row.and_then(|row| row["rate"].as_f64())
        .filter(|rate| *rate > 0.0)
        .unwrap_or(1.0)
}

/// `core()->convertPrice()`: base amount -> currency amount.
pub async fn convert_price(amount: f64, base_code: &str, code: &str) -> f64 {
    amount * exchange_rate(base_code, code).await
}

/// `core()->convertToBasePrice()`: currency amount -> base amount.
pub async fn convert_to_base(amount: f64, base_code: &str, code: &str) -> f64 {
    amount / exchange_rate(base_code, code).await
}

/// `core()->getConfigData()`: `core_config` lookup with channel+locale
/// precedence.
pub async fn get_config_data(
    field: &str,
    channel_code: Option<&str>,
    locale_code: Option<&str>,
) -> ApiResult<Option<Value>> {
    let mut sql = String::from("SELECT `value` FROM `core_config` WHERE `code` = ?");
    let mut binds = vec![Value::String(field.to_string())];
    if let Some(channel) = channel_code {
        sql.push_str(" AND (`channel_code` = ? OR `channel_code` IS NULL)");
        binds.push(Value::String(channel.to_string()));
    } else {
        sql.push_str(" AND `channel_code` IS NULL");
    }
    if let Some(locale) = locale_code {
        sql.push_str(" AND (`locale_code` = ? OR `locale_code` IS NULL)");
        binds.push(Value::String(locale.to_string()));
    } else {
        sql.push_str(" AND `locale_code` IS NULL");
    }
    sql.push_str(" ORDER BY `channel_code` IS NULL, `locale_code` IS NULL LIMIT 1");

    let row = db::select_one(&sql, &binds).await?;
    Ok(row.map(|row| row["value"].clone()))
}

/// Product attribute value read (EAV): the value column by attribute type.
pub fn attribute_value(attribute_type: &str, row: &RowMap) -> Value {
    match attribute_type {
        "boolean" => row["boolean_value"].clone(),
        "integer" | "select" => row["integer_value"].clone(),
        "price" | "float" | "decimal" => row["float_value"].clone(),
        "date" => row["date_value"].clone(),
        "datetime" => row["datetime_value"].clone(),
        "multiselect" | "checkbox" => row["json_value"].clone(),
        _ => row["text_value"].clone(),
    }
}

/// Resource metadata shared by shop endpoints: active channel, locale,
/// currency and their catalogues.
pub async fn context_payload(
    headers: &HeaderMap,
    query: &std::collections::HashMap<String, String>,
) -> ApiResult<Value> {
    let channel = current_channel(headers).await?;
    let locale = resolve_locale(&channel, query.get("locale").map(String::as_str)).await?;
    let currency = resolve_currency(&channel, query.get("currency").map(String::as_str)).await?;
    let locales = channel_locales(channel["id"].as_i64().unwrap_or(0)).await?;
    let currencies = channel_currencies(channel["id"].as_i64().unwrap_or(0)).await?;

    // Tasa de la moneda activa respecto a la base (presentación client-side
    // en carrito/checkout; el catálogo ya viene convertido).
    let base_code = base_currency(&channel)
        .await
        .map(|c| c["code"].clone())
        .unwrap_or(Value::Null);
    let exchange_rate = match (&base_code, currency["code"].as_str()) {
        (Value::String(base), Some(code)) => exchange_rate(base, code).await,
        _ => 1.0,
    };

    let header_offer = get_config_data(
        "general.content.header_offer",
        channel["code"].as_str(),
        locale["code"].as_str(),
    )
    .await
    .ok()
    .flatten()
    .unwrap_or(Value::Null);

    // Idioma de la interfaz (tienda + panel). Se configura en
    // `general.general.locale_options.ui_locale`; si no hay valor se usa el
    // locale por defecto del canal.
    let default_locale_code = default_locale(&channel)
        .await
        .map(|l| l["code"].clone())
        .unwrap_or(Value::Null);
    let ui_locale = get_config_data(
        "general.general.locale_options.ui_locale",
        channel["code"].as_str(),
        locale["code"].as_str(),
    )
    .await
    .ok()
    .flatten()
    .and_then(|value| value.as_str().map(|code| code.trim().to_string()))
    .filter(|code| !code.is_empty())
    .map(Value::String)
    .unwrap_or_else(|| default_locale_code.clone());

    // Recursos de marca configurados en `general.design.admin_logo`. Si no
    // hay valor se conserva el logo/favicon del canal.
    let brand_logo = get_config_data(
        "general.design.admin_logo.logo_image",
        channel["code"].as_str(),
        locale["code"].as_str(),
    )
    .await
    .ok()
    .flatten()
    .and_then(|value| {
        value
            .as_str()
            .map(str::trim)
            .filter(|path| !path.is_empty())
            .map(str::to_string)
    });
    let brand_favicon = get_config_data(
        "general.design.admin_logo.favicon",
        channel["code"].as_str(),
        locale["code"].as_str(),
    )
    .await
    .ok()
    .flatten()
    .and_then(|value| {
        value
            .as_str()
            .map(str::trim)
            .filter(|path| !path.is_empty())
            .map(str::to_string)
    });

    Ok(json!({
        "channel": {
            "id": channel["id"],
            "code": channel["code"],
            "name": channel_name(&channel).await,
            "theme": channel["theme"],
            "logo": brand_logo
                .map(Value::String)
                .unwrap_or_else(|| channel["logo"].clone()),
            "favicon": brand_favicon
                .map(Value::String)
                .unwrap_or_else(|| channel["favicon"].clone()),
            "base_currency_code": base_code,
            "default_locale_code": default_locale_code,
        },
        "header_offer": header_offer,
        "ui_locale": ui_locale,
        "locale": locale["code"].clone(),
        "currency": currency["code"].clone(),
        "exchange_rate": exchange_rate,
        "locales": locales.iter().map(|l| json!({
            "id": l["id"], "code": l["code"], "name": l["name"], "direction": l["direction"],
        })).collect::<Vec<_>>(),
        "currencies": currencies.iter().map(|c| json!({
            "id": c["id"], "code": c["code"], "name": c["name"], "symbol": c["symbol"],
        })).collect::<Vec<_>>(),
    }))
}

async fn channel_name(channel: &RowMap) -> Value {
    db::select_one(
        "SELECT `name` FROM `channel_translations` WHERE `channel_id` = ? ORDER BY `id` LIMIT 1",
        &[channel["id"].clone()],
    )
    .await
    .ok()
    .flatten()
    .map(|row| row["name"].clone())
    .unwrap_or(Value::Null)
}

/// Code of the first channel's base currency (la moneda de almacenamiento).
pub async fn base_currency_code() -> Option<String> {
    db::select_one(
        "SELECT `c`.`code` FROM `channels` `ch` \
         LEFT JOIN `currencies` `c` ON `c`.`id` = `ch`.`base_currency_id` \
         ORDER BY `ch`.`id` LIMIT 1",
        &[],
    )
    .await
    .ok()
    .flatten()
    .and_then(|row| row["code"].as_str().map(str::to_string))
}

/// Caché del locale por defecto (por proceso). Se invalida desde settings
/// al escribir `channels.default_locale_id` o al editar/borrar locales —
/// el canal se reconfigura en caliente por API, no con redeploy.
static DEFAULT_LOCALE: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);

/// Código del locale por defecto del canal principal: lecturas de fallback
/// (carrito/admin), defaults de escritura sin cabeceras de petición y el
/// join del grid de productos. Cacheado por proceso (ver
/// [`invalidate_default_locale_cache`]) y limitado al charset seguro
/// `[A-Za-z0-9_-]`: el valor acaba interpolado en SQL de grids, y los
/// códigos de locale se validan a este mismo charset al crearlos.
/// «en» solo cuando no hay canal/locale configurado (y sin cachear en ese
/// caso: se re-resuelve en cuanto exista uno).
pub async fn default_locale_code() -> String {
    if let Ok(cached) = DEFAULT_LOCALE.read() {
        if let Some(locale) = cached.as_ref() {
            return locale.clone();
        }
    }
    let from_db = db::select_one(
        "SELECT `l`.`code` FROM `channels` `ch` \
         LEFT JOIN `locales` `l` ON `l`.`id` = `ch`.`default_locale_id` \
         ORDER BY `ch`.`id` LIMIT 1",
        &[],
    )
    .await
    .ok()
    .flatten()
    .and_then(|row| row["code"].as_str().map(str::to_string));
    let (resolved, cacheable) = resolve_default_locale(from_db);
    if cacheable {
        if let Ok(mut cache) = DEFAULT_LOCALE.write() {
            *cache = Some(resolved.clone());
        }
    }
    resolved
}

/// Resolución y cacheabilidad del locale por defecto a partir del código
/// obtenido de BD (`None` = sin canal/locale todavía): el «en» de emergencia
/// NO es cacheable, para no quedárselo pegado cuando el seed o el admin
/// configuren el canal después (#58).
fn resolve_default_locale(from_db: Option<String>) -> (String, bool) {
    match from_db.as_deref() {
        Some(code) if is_safe_locale_code(code) => (code.to_string(), true),
        Some(code) => {
            // Códigos legacy anteriores a la validación de settings: sin
            // este log, el admin escribiría bajo «en» sin aviso.
            eprintln!(
                "default_locale_code: channel locale {code:?} is not SQL-safe; falling back to en"
            );
            ("en".to_string(), true)
        }
        None => ("en".to_string(), false),
    }
}

/// Invalida la caché del locale por defecto. Debe llamarse tras escribir
/// `channels.default_locale_id` (store/update de channels en settings).
pub fn invalidate_default_locale_cache() {
    if let Ok(mut cache) = DEFAULT_LOCALE.write() {
        *cache = None;
    }
}

/// Charset seguro para un código de locale (interpolable en SQL y URLs).
pub fn is_safe_locale_code(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= 15
        && code
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
}

/// Currency row by code (para la conversión de presentación del shop).
pub async fn resolve_currency_by_code(code: &str) -> Option<RowMap> {
    db::select_one(
        "SELECT * FROM `currencies` WHERE `code` = ? LIMIT 1",
        &[Value::String(code.to_string())],
    )
    .await
    .ok()
    .flatten()
}

/// Código de la moneda del visitante (`?currency=` validado contra el canal,
/// NULL si es la base) — para la presentación del carrito/checkout.
pub async fn shop_currency_code(
    headers: &HeaderMap,
    query_currency: Option<&str>,
) -> Option<String> {
    let channel = current_channel(headers).await.ok()?;
    let currency = resolve_currency(&channel, query_currency).await.ok()?;
    let base = base_currency(&channel).await.ok()?;
    if currency["code"].as_str() == base["code"].as_str() {
        return None;
    }
    currency["code"].as_str().map(str::to_string)
}

#[cfg(test)]
mod default_locale_tests {
    use super::resolve_default_locale;

    /// Sin canal/locale en BD el «en» de emergencia no es cacheable: si se
    /// resuelve durante un arranque con `channels` vacía, debe refrescarse
    /// cuando el seed o el admin configuren el canal (#58).
    #[test]
    fn emergency_en_is_not_cacheable_without_row() {
        let (resolved, cacheable) = resolve_default_locale(None);
        assert_eq!(resolved, "en");
        assert!(!cacheable);
    }

    #[test]
    fn safe_row_code_resolves_and_is_cacheable() {
        let (resolved, cacheable) = resolve_default_locale(Some("es".to_string()));
        assert_eq!(resolved, "es");
        assert!(cacheable);
    }

    /// Los códigos legacy inseguros caen a «en» pero sí se cachean (la fila
    /// existe): sin ello, el camino caliente reconsultaría BD y el aviso se
    /// registraría en cada petición hasta que el admin corrija el código.
    #[test]
    fn legacy_unsafe_code_falls_back_but_is_cacheable() {
        let (resolved, cacheable) = resolve_default_locale(Some("es; drop".to_string()));
        assert_eq!(resolved, "en");
        assert!(cacheable);
    }
}
