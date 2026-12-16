//! Idempotent seeders mirroring Bagisto's installer order:
//! attributes/family/groups -> customer groups -> root category ->
//! inventory source -> locales/currencies/channel/config -> countries ->
//! admin -> demo catalog (`SEED_DEMO_DATA=true`).

use larust_core::AppError;
use larust_support::orm::{backend, pool, Backend};
use larust_support::serde_json::{json, Value};

use crate::config::app::config;
use crate::support::db;

fn internal(error: impl std::error::Error + Send + Sync + 'static) -> AppError {
    AppError::Internal(Box::new(error))
}

fn now() -> String {
    chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

/// Insert-if-missing by `code`/unique key, keeping seeders re-runnable.
async fn insert_ignore(table: &str, columns: &[&str], row: &[Value]) -> Result<(), AppError> {
    let pool = pool()?;
    let placeholders: Vec<String> = vec!["?"; columns.len()]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let sql = match backend() {
        Backend::Sqlite => format!(
            "INSERT OR IGNORE INTO `{}` ({}) VALUES ({})",
            table,
            columns
                .iter()
                .map(|c| format!("`{c}`"))
                .collect::<Vec<_>>()
                .join(", "),
            placeholders.join(", ")
        ),
        _ => format!(
            "INSERT IGNORE INTO `{}` ({}) VALUES ({})",
            table,
            columns
                .iter()
                .map(|c| format!("`{c}`"))
                .collect::<Vec<_>>()
                .join(", "),
            placeholders.join(", ")
        ),
    };
    let mut query = sqlx::query(&sql);
    for value in row {
        query = bind(value, query);
    }
    query.execute(pool).await.map_err(internal)?;
    Ok(())
}

fn bind<'q>(
    value: &'q Value,
    query: sqlx::query::Query<'q, sqlx::Any, sqlx::any::AnyArguments<'q>>,
) -> sqlx::query::Query<'q, sqlx::Any, sqlx::any::AnyArguments<'q>> {
    match value {
        Value::Null => query.bind(None::<String>),
        Value::Bool(b) => query.bind(*b as i64),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                query.bind(i)
            } else {
                query.bind(n.as_f64().unwrap_or(0.0))
            }
        }
        Value::String(s) => query.bind(s.as_str()),
        other => query.bind(other.to_string()),
    }
}

/// SELECT id by unique code, creating nothing.
async fn id_of(table: &str, code: &str) -> Option<i64> {
    let Ok(pool) = pool() else { return None };
    let column = match table {
        "currencies" | "locales" => "code",
        "attribute_families" | "attributes" | "tax_categories" | "inventory_sources" => "code",
        "customer_groups" => "code",
        "channels" => "code",
        _ => "code",
    };
    let sql = format!("SELECT `id` FROM `{table}` WHERE `{column}` = ? LIMIT 1");
    sqlx::query_scalar(&sql)
        .bind(code)
        .fetch_one(pool)
        .await
        .ok()
}

/// Id del canal default resuelto por `code = 'default'` (determinista con
/// `ORDER BY id`): los seeds demo no inventan `channel_id = 1` porque en BDs
/// con el AUTOINCREMENT desplazado violaría la FK o enlazaría los pivotes a
/// un canal ajeno (#56, review PR #57). `None` = no hay canal default: los
/// datos demo se saltan en vez de abortar el seed.
async fn demo_channel_id() -> Option<i64> {
    id_of("channels", "default").await
}

pub async fn run() -> Result<(), AppError> {
    let config = config();
    seed_locales_and_currencies().await?;
    seed_customer_groups().await?;
    seed_attribute_family().await?;
    seed_system_attributes().await?;
    mark_localizable_attributes().await?;
    seed_root_category().await?;
    seed_inventory_source().await?;
    seed_channel().await?;
    seed_countries().await?;
    seed_admin(&config).await?;
    if config["seed_demo_data"].as_bool().unwrap_or(true) {
        seed_demo_catalog().await?;
        seed_demo_home().await?;
        seed_demo_theme_home().await?;
        seed_demo_media().await?;
        seed_demo_attributes().await?;
        seed_demo_cart_rules().await?;
        seed_demo_catalog_rule().await?;
        seed_demo_customers_orders().await?;
        seed_rma_statuses().await?;
    }
    Ok(())
}

async fn seed_locales_and_currencies() -> Result<(), AppError> {
    let stamp = now();
    for (code, name, direction) in [
        ("en", "English", "ltr"),
        ("es", "Spanish", "ltr"),
        ("ja", "Japanese", "ltr"),
        ("fr", "French", "ltr"),
        ("de", "German", "ltr"),
        ("ar", "Arabic", "rtl"),
    ] {
        insert_ignore(
            "locales",
            &["code", "name", "direction", "created_at", "updated_at"],
            &[
                json!(code),
                json!(name),
                json!(direction),
                json!(stamp),
                json!(stamp),
            ],
        )
        .await?;
    }
    for (code, name, symbol) in [
        ("USD", "US Dollar", "$"),
        ("EUR", "Euro", "€"),
        ("GBP", "Pound Sterling", "£"),
    ] {
        insert_ignore(
            "currencies",
            &[
                "code",
                "name",
                "symbol",
                "decimal",
                "created_at",
                "updated_at",
            ],
            &[
                json!(code),
                json!(name),
                json!(symbol),
                json!(2),
                json!(stamp),
                json!(stamp),
            ],
        )
        .await?;
    }
    // Exchange rates relative to EUR (base of the default channel).
    let eur = id_of("currencies", "EUR").await.unwrap_or(2);
    for (code, rate) in [("USD", 1.08), ("GBP", 0.85)] {
        insert_ignore(
            "currency_exchange_rates",
            &["rate", "target_currency", "created_at", "updated_at"],
            &[
                json!(rate),
                json!(id_of("currencies", code).await.unwrap_or(1)),
                json!(stamp),
                json!(stamp),
            ],
        )
        .await?;
    }
    let _ = eur;
    Ok(())
}

async fn seed_customer_groups() -> Result<(), AppError> {
    let stamp = now();
    for (code, name) in [
        ("guest", "Guest"),
        ("general", "General"),
        ("wholesale", "Wholesale"),
    ] {
        insert_ignore(
            "customer_groups",
            &[
                "code",
                "name",
                "is_user_defined",
                "created_at",
                "updated_at",
            ],
            &[
                json!(code),
                json!(name),
                json!(0),
                json!(stamp),
                json!(stamp),
            ],
        )
        .await?;
    }
    Ok(())
}

async fn seed_attribute_family() -> Result<(), AppError> {
    let stamp = now();
    insert_ignore(
        "attribute_families",
        &[
            "code",
            "name",
            "status",
            "is_user_defined",
            "created_at",
            "updated_at",
        ],
        &[
            json!("default"),
            json!("Default"),
            json!(1),
            json!(0),
            json!(stamp),
            json!(stamp),
        ],
    )
    .await?;
    let family_id = id_of("attribute_families", "default").await.unwrap_or(1);
    for (position, group) in [
        "General",
        "Description",
        "Meta Description",
        "Price",
        "Shipping",
        "Settings",
        "Inventories",
    ]
    .iter()
    .enumerate()
    {
        insert_ignore(
            "attribute_groups",
            &[
                "attribute_family_id",
                "name",
                "position",
                "is_user_defined",
                "created_at",
                "updated_at",
            ],
            &[
                json!(family_id),
                json!(group),
                json!(position),
                json!(0),
                json!(stamp),
                json!(stamp),
            ],
        )
        .await?;
    }
    Ok(())
}

/// Atributos con contenido por idioma (Bagisto los marca per-locale).
async fn mark_localizable_attributes() -> Result<(), AppError> {
    let pool = pool()?;
    sqlx::query(
        "UPDATE `attributes` SET `value_per_locale` = 1          WHERE `code` IN ('name', 'description', 'short_description', 'url_key',          'meta_title', 'meta_description', 'meta_keywords')",
    )
    .execute(pool)
    .await
    .map_err(internal)?;
    Ok(())
}

/// The 29 system attributes of Bagisto (`AttributeTableSeeder`).
async fn seed_system_attributes() -> Result<(), AppError> {
    let stamp = now();
    // (code, admin_name, type, position, is_filterable, is_configurable, visible_on_front, value_per_locale)
    let attributes: &[(&str, &str, &str, i64, bool, bool, bool, bool)] = &[
        ("sku", "SKU", "text", 1, false, false, false, false),
        ("name", "Name", "text", 2, false, false, true, false),
        ("url_key", "URL Key", "text", 3, false, false, false, false),
        (
            "tax_category_id",
            "Tax Category",
            "select",
            4,
            false,
            false,
            false,
            false,
        ),
        ("new", "New", "boolean", 5, true, false, false, false),
        (
            "featured", "Featured", "boolean", 6, true, false, false, false,
        ),
        (
            "visible_individually",
            "Visible Individually",
            "boolean",
            7,
            false,
            false,
            false,
            false,
        ),
        ("status", "Status", "boolean", 8, false, false, false, false),
        (
            "short_description",
            "Short Description",
            "textarea",
            9,
            false,
            false,
            true,
            false,
        ),
        (
            "description",
            "Description",
            "textarea",
            10,
            false,
            false,
            true,
            false,
        ),
        ("price", "Price", "price", 11, true, false, true, false),
        ("cost", "Cost", "price", 12, false, false, false, false),
        (
            "special_price",
            "Special Price",
            "price",
            13,
            true,
            false,
            true,
            false,
        ),
        (
            "special_price_from",
            "Special Price From",
            "date",
            14,
            false,
            false,
            false,
            false,
        ),
        (
            "special_price_to",
            "Special Price To",
            "date",
            15,
            false,
            false,
            false,
            false,
        ),
        (
            "meta_title",
            "Meta Title",
            "text",
            16,
            false,
            false,
            false,
            false,
        ),
        (
            "meta_keywords",
            "Meta Keywords",
            "textarea",
            17,
            false,
            false,
            false,
            false,
        ),
        (
            "meta_description",
            "Meta Description",
            "textarea",
            18,
            false,
            false,
            false,
            false,
        ),
        ("length", "Length", "text", 19, false, false, true, false),
        ("width", "Width", "text", 20, false, false, true, false),
        ("height", "Height", "text", 21, false, false, true, false),
        ("weight", "Weight", "text", 22, false, false, true, false),
        ("color", "Color", "select", 23, true, true, true, false),
        ("size", "Size", "select", 24, true, true, true, false),
        ("brand", "Brand", "select", 25, true, false, true, false),
        (
            "manage_stock",
            "Manage Stock",
            "boolean",
            26,
            false,
            false,
            false,
            false,
        ),
        (
            "product_number",
            "Product Number",
            "text",
            27,
            false,
            false,
            false,
            false,
        ),
        (
            "guest_checkout",
            "Guest Checkout",
            "boolean",
            28,
            false,
            false,
            false,
            false,
        ),
        (
            "allow_rma",
            "Allow RMA",
            "boolean",
            29,
            false,
            false,
            false,
            false,
        ),
    ];

    for (code, name, kind, position, filterable, configurable, visible, _per_locale) in attributes {
        insert_ignore(
            "attributes",
            &[
                "code",
                "admin_name",
                "type",
                "position",
                "is_required",
                "is_unique",
                "is_filterable",
                "is_comparable",
                "is_configurable",
                "is_user_defined",
                "is_visible_on_front",
                "value_per_locale",
                "value_per_channel",
                "enable_wysiwyg",
                "created_at",
                "updated_at",
            ],
            &[
                json!(code),
                json!(name),
                json!(kind),
                json!(position),
                json!(if *code == "sku" { 1 } else { 0 }),
                json!(if *code == "sku" { 1 } else { 0 }),
                json!(*filterable as i64),
                json!(0),
                json!(*configurable as i64),
                json!(0),
                json!(*visible as i64),
                json!(0),
                json!(0),
                json!(0),
                json!(stamp),
                json!(stamp),
            ],
        )
        .await?;
    }

    // Swatch options for color/size/brand.
    let options: &[(&str, &str, &str)] = &[
        ("color", "Red", "#DC2626"),
        ("color", "Green", "#059669"),
        ("color", "Blue", "#1D4ED8"),
        ("color", "Black", "#111827"),
        ("color", "White", "#FFFFFF"),
        ("size", "S", ""),
        ("size", "M", ""),
        ("size", "L", ""),
        ("size", "XL", ""),
        ("brand", "EzCommerce", ""),
        ("brand", "Acme", ""),
    ];
    for (attribute_code, name, swatch) in options {
        let attribute_id = id_of("attributes", attribute_code).await.unwrap_or(0);
        if attribute_id == 0 {
            continue;
        }
        let pool = pool()?;
        let existing: Option<(i64,)> = sqlx::query_as(
            "SELECT `id` FROM `attribute_options` WHERE `attribute_id` = ? AND `admin_name` = ?",
        )
        .bind(attribute_id)
        .bind(name)
        .fetch_optional(pool)
        .await
        .map_err(internal)?;
        if existing.is_none() {
            let _ = sqlx::query(
                "INSERT INTO `attribute_options` (`attribute_id`, `admin_name`, `sort_order`, `swatch_value`) VALUES (?, ?, 0, ?)",
            )
            .bind(attribute_id)
            .bind(name)
            .bind(swatch)
            .execute(pool)
            .await;
        }
    }
    Ok(())
}

async fn seed_root_category() -> Result<(), AppError> {
    let stamp = now();
    insert_ignore(
        "categories",
        &[
            "id",
            "position",
            "status",
            "_lft",
            "_rgt",
            "parent_id",
            "display_mode",
            "created_at",
            "updated_at",
        ],
        &[
            json!(1),
            json!(1),
            json!(1),
            json!(1),
            json!(2),
            Value::Null,
            json!("products_and_description"),
            json!(stamp),
            json!(stamp),
        ],
    )
    .await?;
    insert_ignore(
        "category_translations",
        &[
            "category_id",
            "locale",
            "name",
            "slug",
            "url_path",
            "created_at",
            "updated_at",
        ],
        &[
            json!(1),
            json!("en"),
            json!("Root"),
            json!("root"),
            json!(""),
            json!(stamp),
            json!(stamp),
        ],
    )
    .await?;
    Ok(())
}

async fn seed_inventory_source() -> Result<(), AppError> {
    let stamp = now();
    // Sin id forzado: `code` es UNIQUE y `insert_ignore` deduplica por código,
    // así que el almacén default se siembra en el id que toque aunque otra
    // fila ocupe el 1 (BDs desplazadas); forzarlo lo dejaba sin sembrar y el
    // catálogo demo sin stock (#56, review PR #57).
    insert_ignore(
        "inventory_sources",
        &[
            "code",
            "name",
            "priority",
            "status",
            "created_at",
            "updated_at",
        ],
        &[
            json!("default"),
            json!("Default"),
            json!(0),
            json!(1),
            json!(stamp),
            json!(stamp),
        ],
    )
    .await?;
    Ok(())
}

async fn seed_channel() -> Result<(), AppError> {
    let stamp = now();
    insert_ignore(
        "channels",
        &[
            "id",
            "code",
            "timezone",
            "theme",
            "hostname",
            "root_category_id",
            "default_locale_id",
            "base_currency_id",
            "created_at",
            "updated_at",
        ],
        &[
            json!(1),
            json!("default"),
            json!("UTC"),
            json!("default"),
            Value::Null,
            // FKs resueltas si la fila destino existe; NULL si no (el
            // fill_default_channel_gaps las rellena por su fuente natural).
            // Inventar un id de respaldo violaría la FK en BDs con el
            // AUTOINCREMENT desplazado (#56, review PR #57).
            Value::Null,
            match id_of("locales", "en").await {
                Some(id) => json!(id),
                None => Value::Null,
            },
            match id_of("currencies", "EUR").await {
                Some(id) => json!(id),
                None => Value::Null,
            },
            json!(stamp),
            json!(stamp),
        ],
    )
    .await?;
    let default_channel_id = fill_default_channel_gaps().await?;
    insert_ignore(
        "channel_translations",
        &[
            "channel_id",
            "locale",
            "name",
            "description",
            "created_at",
            "updated_at",
        ],
        &[
            json!(default_channel_id),
            json!("en"),
            json!("EzCommerce"),
            json!("EzCommerce store"),
            json!(stamp),
            json!(stamp),
        ],
    )
    .await?;
    for code in ["en", "es", "ja"] {
        if let Some(locale_id) = id_of("locales", code).await {
            insert_ignore(
                "channel_locales",
                &["channel_id", "locale_id"],
                &[json!(default_channel_id), json!(locale_id)],
            )
            .await?;
        }
    }
    for code in ["USD", "EUR", "GBP"] {
        if let Some(currency_id) = id_of("currencies", code).await {
            insert_ignore(
                "channel_currencies",
                &["channel_id", "currency_id"],
                &[json!(default_channel_id), json!(currency_id)],
            )
            .await?;
        }
    }
    // Almacén resuelto por código (el sembrado es code 'default'): el id 1
    // fijo apuntaría a otro almacén o violaría la FK en BDs desplazadas
    // (#56, review PR #57). Sin almacén, se omite el pivote.
    if let Some(inventory_source_id) = id_of("inventory_sources", "default").await {
        insert_ignore(
            "channel_inventory_sources",
            &[
                "channel_id",
                "inventory_source_id",
                "created_at",
                "updated_at",
            ],
            &[
                json!(default_channel_id),
                json!(inventory_source_id),
                json!(stamp),
                json!(stamp),
            ],
        )
        .await?;
    }
    Ok(())
}

/// La migración 0022 crea el channel por defecto en instalaciones nuevas
/// (`migrate` corre antes que el seed) y `insert_ignore` no toca un registro
/// ya existente, así que ahí los campos que referencian datos del seed
/// quedarían NULL (los fallbacks del código resuelven la moneda base a USD en
/// lugar de la EUR que el seed pretende). Se rellenan solo los huecos, sin
/// pisar nunca lo que el admin haya configurado en redeploys. Devuelve el id
/// del canal default resuelto para que los pivotes que `seed_channel` inserta
/// después apunten al mismo canal en BDs con AUTOINCREMENT desplazado (sin
/// fila `code = 'default'` aborta con error explícito: no hay canal real al
/// que enlazar los pivotes). Si no hubiera raíces de categorías,
/// `root_category_id` se queda a NULL A PROPÓSITO (elegir una hija dejaría el
/// catálogo parcial en silencio): lo cubren los fallbacks de runtime del
/// issue #60.
async fn fill_default_channel_gaps() -> Result<i64, AppError> {
    let pool = pool()?;
    // El canal se resuelve por `code = 'default'` (la 0022 vincula el locale
    // al mismo canal): en BDs con el AUTOINCREMENT desplazado el default no
    // tiene por qué vivir en id 1, y `ORDER BY id LIMIT 1` lo hace
    // determinista aunque el UNIQUE de `code` lo impida.
    let row: Option<(
        i64,
        Option<i64>,
        Option<i64>,
        Option<i64>,
        Option<String>,
        Option<String>,
    )> = sqlx::query_as(
        "SELECT `id`, `root_category_id`, `default_locale_id`, `base_currency_id`, \
             `timezone`, `theme` FROM `channels` WHERE `code` = 'default' ORDER BY `id` LIMIT 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(internal)?;
    let Some((channel_id, root_category_id, default_locale_id, base_currency_id, timezone, theme)) =
        row
    else {
        // Sin fila `code = 'default'` no hay canal real al que enlazar los
        // pivotes: usar el id 1 a ciegas podría vincularlos a un canal ajeno
        // cuando el id está ocupado (#56, review PR #57). Error explícito y
        // accionable en vez de inventar el id.
        let occupant: Option<String> =
            sqlx::query_scalar("SELECT `code` FROM `channels` WHERE `id` = 1")
                .fetch_optional(pool)
                .await
                .ok()
                .flatten();
        return Err(internal(std::io::Error::new(
            std::io::ErrorKind::Other,
            format!(
                "seed_channel: no channel row with code 'default', so channel pivots cannot be linked{}; \
                 restore the default channel (or rename its code back) and re-run the seed",
                occupant
                    .map(|code| format!(" (channel id 1 currently holds code '{code}')"))
                    .unwrap_or_default(),
            ),
        )));
    };
    if root_category_id.is_some()
        && default_locale_id.is_some()
        && base_currency_id.is_some()
        && timezone.is_some()
        && theme.is_some()
    {
        return Ok(channel_id);
    }
    // Cada FK se resuelve por su código (o por ser la raíz del árbol) y solo
    // se rellena si existe la fila destino: inventar un id haría abortar el
    // seed con una FK (1452 en MySQL). Si algo no resuelve se deja a NULL y
    // no se reintenta a ciegas.
    let mut sets: Vec<&'static str> = Vec::new();
    let mut binds: Vec<Value> = Vec::new();
    if timezone.is_none() {
        sets.push("`timezone` = ?");
        binds.push(json!("UTC"));
    }
    if theme.is_none() {
        sets.push("`theme` = ?");
        binds.push(json!("default"));
    }
    if root_category_id.is_none() {
        // Raíz del árbol: SOLO filas con `parent_id` NULL (raíces reales);
        // `_lft`/`id` desempatan entre raíces de forma determinista. Elegir
        // una hija como raíz dejaría el catálogo del canal vacío o parcial de
        // forma silenciosa (#56, review PR #57): si no hay raíces se queda a
        // NULL y lo resuelven los fallbacks de runtime (issue #60).
        let root: Option<i64> = sqlx::query_scalar(
            "SELECT `id` FROM `categories` \
             WHERE `parent_id` IS NULL ORDER BY `_lft`, `id` LIMIT 1",
        )
        .fetch_optional(pool)
        .await
        .ok()
        .flatten();
        if let Some(root) = root {
            sets.push("`root_category_id` = ?");
            binds.push(json!(root));
        }
    }
    if default_locale_id.is_none() {
        if let Some(locale) = id_of("locales", "en").await {
            sets.push("`default_locale_id` = ?");
            binds.push(json!(locale));
        }
    }
    if base_currency_id.is_none() {
        if let Some(currency) = id_of("currencies", "EUR").await {
            sets.push("`base_currency_id` = ?");
            binds.push(json!(currency));
        }
    }
    if sets.is_empty() {
        return Ok(channel_id);
    }
    let sql = format!(
        "UPDATE `channels` SET {}, `updated_at` = ? WHERE `id` = ?",
        sets.join(", ")
    );
    binds.push(json!(now()));
    binds.push(json!(channel_id));
    db::execute(&sql, &binds).await.map_err(internal)?;
    Ok(channel_id)
}

/// ISO-3166 alpha-2 selection (the full 250-country list lands with the
/// complete countries seeder; checkout needs the common ones first).
async fn seed_countries() -> Result<(), AppError> {
    let countries: &[(&str, &str)] = &[
        ("AD", "Andorra"),
        ("AR", "Argentina"),
        ("AT", "Austria"),
        ("AU", "Australia"),
        ("BE", "Belgium"),
        ("BO", "Bolivia"),
        ("BR", "Brazil"),
        ("CA", "Canada"),
        ("CH", "Switzerland"),
        ("CL", "Chile"),
        ("CN", "China"),
        ("CO", "Colombia"),
        ("CR", "Costa Rica"),
        ("CU", "Cuba"),
        ("CZ", "Czechia"),
        ("DE", "Germany"),
        ("DK", "Denmark"),
        ("DO", "Dominican Republic"),
        ("EC", "Ecuador"),
        ("EE", "Estonia"),
        ("EG", "Egypt"),
        ("ES", "Spain"),
        ("FI", "Finland"),
        ("FR", "France"),
        ("GB", "United Kingdom"),
        ("GR", "Greece"),
        ("GT", "Guatemala"),
        ("HN", "Honduras"),
        ("HR", "Croatia"),
        ("HU", "Hungary"),
        ("ID", "Indonesia"),
        ("IE", "Ireland"),
        ("IL", "Israel"),
        ("IN", "India"),
        ("IS", "Iceland"),
        ("IT", "Italy"),
        ("JP", "Japan"),
        ("KR", "South Korea"),
        ("LT", "Lithuania"),
        ("LU", "Luxembourg"),
        ("LV", "Latvia"),
        ("MA", "Morocco"),
        ("MX", "Mexico"),
        ("NI", "Nicaragua"),
        ("NL", "Netherlands"),
        ("NO", "Norway"),
        ("NZ", "New Zealand"),
        ("PA", "Panama"),
        ("PE", "Peru"),
        ("PL", "Poland"),
        ("PT", "Portugal"),
        ("PY", "Paraguay"),
        ("RO", "Romania"),
        ("SE", "Sweden"),
        ("SG", "Singapore"),
        ("SI", "Slovenia"),
        ("SK", "Slovakia"),
        ("SV", "El Salvador"),
        ("TR", "Turkey"),
        ("UA", "Ukraine"),
        ("US", "United States"),
        ("UY", "Uruguay"),
        ("VE", "Venezuela"),
        ("ZA", "South Africa"),
    ];
    for (code, name) in countries {
        insert_ignore("countries", &["code", "name"], &[json!(code), json!(name)]).await?;
    }
    // Spanish states (provinces abbreviated set) for checkout testing.
    let states: &[(&str, &str)] = &[
        ("AN", "Andalusia"),
        ("AR", "Aragon"),
        ("AS", "Asturias"),
        ("CB", "Cantabria"),
        ("CM", "Castile-La Mancha"),
        ("CL", "Castile and Leon"),
        ("CT", "Catalonia"),
        ("EX", "Extremadura"),
        ("GA", "Galicia"),
        ("IB", "Balearic Islands"),
        ("MC", "Murcia"),
        ("MD", "Madrid"),
        ("NC", "Navarre"),
        ("PV", "Basque Country"),
        ("RI", "La Rioja"),
        ("VC", "Valencian Community"),
    ];
    for (code, name) in states {
        insert_ignore(
            "country_states",
            &["country_code", "code", "default_name", "country_id"],
            &[json!("ES"), json!(code), json!(name), json!(22)],
        )
        .await?;
    }
    Ok(())
}

async fn seed_admin(config: &Value) -> Result<(), AppError> {
    let stamp = now();
    let email = config["admin_email"]
        .as_str()
        .unwrap_or("admin@example.com");
    let password = config["admin_password"].as_str().unwrap_or("admin123");
    let hash = bcrypt::hash(password, bcrypt::DEFAULT_COST).map_err(internal)?;

    insert_ignore(
        "roles",
        &[
            "name",
            "description",
            "permission_type",
            "created_at",
            "updated_at",
        ],
        &[
            json!("Administrator"),
            json!("Admin role"),
            json!("all"),
            json!(stamp),
            json!(stamp),
        ],
    )
    .await?;

    let pool = pool()?;
    let role_id: i64 =
        sqlx::query_scalar("SELECT `id` FROM `roles` WHERE `permission_type` = 'all' LIMIT 1")
            .fetch_one(pool)
            .await
            .map_err(internal)?;

    let existing: Option<(i64,)> = sqlx::query_as("SELECT `id` FROM `admins` WHERE `email` = ?")
        .bind(email)
        .fetch_optional(pool)
        .await
        .map_err(internal)?;
    if existing.is_none() {
        sqlx::query(
            "INSERT INTO `admins` (`name`, `email`, `password`, `status`, `role_id`, `created_at`, `updated_at`) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind("Admin")
        .bind(email)
        .bind(&hash)
        .bind(1)
        .bind(role_id)
        .bind(&stamp)
        .bind(&stamp)
        .execute(pool)
        .await
        .map_err(internal)?;
    }

    // Default core_config for carriers + payment methods.
    let defaults: &[(&str, &str)] = &[
        ("sales.carriers.flatrate.active", "1"),
        ("sales.carriers.flatrate.default_rate", "10"),
        ("sales.carriers.flatrate.type", "per_unit"),
        ("sales.carriers.free.active", "1"),
        ("sales.payment_methods.cashondelivery.active", "1"),
        ("sales.payment_methods.moneytransfer.active", "1"),
        ("sales.taxes.calculation.based_on", "billing_address"),
        ("catalog.products.home_page.out_of_stock_items", "0"),
    ];
    for (code, value) in defaults {
        let existing: Option<(i64,)> =
            sqlx::query_as("SELECT `id` FROM `core_config` WHERE `code` = ? AND `channel_code` IS NULL AND `locale_code` IS NULL")
                .bind(code)
                .fetch_optional(pool)
                .await
                .map_err(internal)?;
        if existing.is_none() {
            sqlx::query("INSERT INTO `core_config` (`code`, `value`, `created_at`, `updated_at`) VALUES (?, ?, ?, ?)")
                .bind(code)
                .bind(value)
                .bind(&stamp)
                .bind(&stamp)
                .execute(pool)
                .await
                .map_err(internal)?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Demo catalog (`SEED_DEMO_DATA=true`)
// ---------------------------------------------------------------------------

async fn attr_id(code: &str) -> i64 {
    id_of("attributes", code).await.unwrap_or(0)
}

async fn set_attr(product_id: i64, code: &str, value: Value) {
    let attribute_id = attr_id(code).await;
    if attribute_id == 0 {
        return;
    }
    let Ok(pool) = pool() else { return };
    let attribute_type =
        sqlx::query_scalar::<_, String>("SELECT `type` FROM `attributes` WHERE `id` = ?")
            .bind(attribute_id)
            .fetch_one(pool)
            .await
            .unwrap_or_else(|_| "text".to_string());

    let mut row = json!({"product_id": product_id, "attribute_id": attribute_id});
    match attribute_type.as_str() {
        "boolean" => row["boolean_value"] = json!(value.as_i64().unwrap_or(0)),
        "integer" | "select" => row["integer_value"] = value,
        "price" => row["float_value"] = value,
        "date" => row["date_value"] = value,
        "datetime" => row["datetime_value"] = value,
        "multiselect" | "checkbox" => row["json_value"] = value,
        // Text columns hold strings: coerce numbers so `json!(1)` is not lost.
        _ => {
            row["text_value"] = match &value {
                Value::String(text) => json!(text),
                Value::Null => Value::Null,
                other => json!(other.to_string()),
            }
        }
    }

    let existing: Option<(i64,)> = sqlx::query_as(
        "SELECT `id` FROM `product_attribute_values` WHERE `product_id` = ? AND `attribute_id` = ?",
    )
    .bind(product_id)
    .bind(attribute_id)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();
    match existing {
        Some((id,)) => {
            let _ = sqlx::query("UPDATE `product_attribute_values` SET `text_value` = ?, `boolean_value` = ?, `integer_value` = ?, `float_value` = ?, `date_value` = ?, `datetime_value` = ?, `json_value` = ? WHERE `id` = ?")
                .bind(row["text_value"].as_str())
                .bind(row["boolean_value"].as_i64())
                .bind(row["integer_value"].as_i64())
                .bind(row["float_value"].as_f64())
                .bind(row["date_value"].as_str())
                .bind(row["datetime_value"].as_str())
                .bind(row["json_value"].as_str().map(|s| s.to_string()))
                .bind(id)
                .execute(pool)
                .await;
        }
        None => {
            let _ = sqlx::query("INSERT INTO `product_attribute_values` (`product_id`, `attribute_id`, `text_value`, `boolean_value`, `integer_value`, `float_value`, `date_value`, `datetime_value`, `json_value`) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)")
                .bind(row["product_id"].as_i64())
                .bind(row["attribute_id"].as_i64())
                .bind(row["text_value"].as_str())
                .bind(row["boolean_value"].as_i64())
                .bind(row["integer_value"].as_i64())
                .bind(row["float_value"].as_f64())
                .bind(row["date_value"].as_str())
                .bind(row["datetime_value"].as_str())
                .bind(row["json_value"].as_str().map(|s| s.to_string()))
                .execute(pool)
                .await;
        }
    }
}

async fn seed_demo_catalog() -> Result<(), AppError> {
    let pool = pool()?;
    let existing: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM `products`")
        .fetch_one(pool)
        .await
        .map_err(internal)?;
    if existing > 0 {
        return Ok(());
    }
    larust_support::tracing::info!("SEED_DEMO_DATA=true; creando catálogo demo");

    // Almacén resuelto por código: el stock demo debe colgar del mismo source
    // que el pivote channel_inventory_sources del canal default; el id 1 fijo
    // lo descuelga en BDs con el AUTOINCREMENT desplazado y el chequeo de
    // stock del carrito devolvería 0 (abortando los pedidos demo) (#56,
    // review PR #57). Sin almacén, sin stock demo (los productos se crean
    // igual).
    let inventory_source_id = id_of("inventory_sources", "default").await;

    let stamp = now();
    // Categories under root.
    let demo_categories: &[(&str, &str)] = &[
        ("electronics", "Electronics"),
        ("men", "Men"),
        ("women", "Women"),
        ("home", "Home & Living"),
    ];
    let mut lft = 2;
    for (slug, name) in demo_categories {
        sqlx::query(
            "INSERT INTO `categories` (`position`, `status`, `_lft`, `_rgt`, `parent_id`, `display_mode`, `created_at`, `updated_at`) VALUES (?, 1, ?, ?, 1, 'products_and_description', ?, ?)",
        )
        .bind(lft - 1)
        .bind(lft)
        .bind(lft + 1)
        .bind(&stamp)
        .bind(&stamp)
        .execute(pool)
        .await
        .map_err(internal)?;
        lft += 2;
        let category_id: i64 = sqlx::query_scalar("SELECT MAX(`id`) FROM `categories`")
            .fetch_one(pool)
            .await
            .map_err(internal)?;
        sqlx::query(
            "INSERT INTO `category_translations` (`category_id`, `locale`, `name`, `slug`, `url_path`, `created_at`, `updated_at`) VALUES (?, 'en', ?, ?, ?, ?, ?)",
        )
        .bind(category_id)
        .bind(name)
        .bind(slug)
        .bind(slug)
        .bind(&stamp)
        .bind(&stamp)
        .execute(pool)
        .await
        .map_err(internal)?;
    }

    // Filterable attributes on root + demo categories.
    for code in ["price", "color", "size", "brand", "new"] {
        let attribute_id = attr_id(code).await;
        if attribute_id > 0 {
            let _ = sqlx::query(
                "INSERT OR IGNORE INTO `category_filterable_attributes` (`category_id`, `attribute_id`) VALUES (1, ?)",
            )
            .bind(attribute_id)
            .execute(pool)
            .await;
            for offset in 2..6 {
                let _ = sqlx::query(
                    "INSERT OR IGNORE INTO `category_filterable_attributes` (`category_id`, `attribute_id`) VALUES (?, ?)",
                )
                .bind(offset)
                .bind(attribute_id)
                .execute(pool)
                .await;
            }
        }
    }

    // Simple products.
    let products: &[(&str, &str, &str, f64, i64, &str, &str)] = &[
        ("EZ-WATCH-01", "Classic Analog Watch", "electronics", 89.99, 3, "A timeless analog watch with a stainless steel case.", "The Classic Analog Watch pairs a minimalist dial with a durable stainless steel bracelet. Water resistant up to 5 ATM."),
        ("EZ-HEAD-01", "Wireless Headphones", "electronics", 149.0, 3, "Over-ear wireless headphones with active noise cancelling.", "Studio-quality sound with 30 hours of battery life, plush ear cushions and active noise cancelling."),
        ("EZ-TEE-01", "Cotton Crew T-Shirt", "men", 24.99, 1, "100% organic cotton t-shirt.", "Soft, breathable and pre-shrunk. A wardrobe staple in organic cotton with reinforced stitching."),
        ("EZ-JEAN-01", "Slim Fit Jeans", "men", 59.99, 2, "Slim fit jeans in stretch denim.", "Five-pocket jeans in comfortable stretch denim with a modern slim cut."),
        ("EZ-DRESS-01", "Summer Wrap Dress", "women", 69.99, 1, "Flowy wrap dress in viscose.", "A flattering wrap silhouette in breezy viscose, perfect for warm days and layering."),
        ("EZ-BAG-01", "Leather Tote Bag", "women", 119.99, 2, "Handcrafted leather tote.", "Handcrafted from full-grain leather with an interior zip pocket and magnetic closure."),
        ("EZ-MUG-01", "Ceramic Coffee Mug", "home", 14.99, 3, "350 ml stoneware mug.", "A generous 350 ml stoneware mug with a matte glaze. Dishwasher and microwave safe."),
        ("EZ-LAMP-01", "Minimal Desk Lamp", "home", 49.99, 3, "LED desk lamp with touch dimming.", "Three light temperatures, touch dimming and a slim aluminium body."),
    ];
    let category_ids: Vec<i64> =
        sqlx::query_scalar("SELECT `id` FROM `categories` WHERE `parent_id` = 1 ORDER BY `id`")
            .fetch_all(pool)
            .await
            .map_err(internal)?
            .into_iter()
            .filter_map(Some)
            .collect();

    let mut index = 0usize;
    for (sku, name, slug, price, color_option, short_description, description) in products {
        let category_id = category_ids.iter().find(|_| true).copied().unwrap_or(1);
        let _ = slug;
        // Find the category id by slug translation.
        let category_id: i64 = sqlx::query_scalar(
            "SELECT `c`.`id` FROM `categories` `c` INNER JOIN `category_translations` `ct` ON `ct`.`category_id` = `c`.`id` WHERE `ct`.`slug` = ? LIMIT 1",
        )
        .bind(slug)
        .fetch_one(pool)
        .await
        .unwrap_or(category_id);

        sqlx::query(
            "INSERT INTO `products` (`sku`, `type`, `attribute_family_id`, `created_at`, `updated_at`) VALUES (?, 'simple', 1, ?, ?)",
        )
        .bind(sku)
        .bind(&stamp)
        .bind(&stamp)
        .execute(pool)
        .await
        .map_err(internal)?;
        let product_id: i64 = sqlx::query_scalar("SELECT MAX(`id`) FROM `products`")
            .fetch_one(pool)
            .await
            .map_err(internal)?;

        set_attr(product_id, "sku", json!(sku)).await;
        set_attr(product_id, "name", json!(name)).await;
        set_attr(product_id, "url_key", json!(slugify_sku(sku))).await;
        set_attr(product_id, "status", json!(1)).await;
        set_attr(product_id, "new", json!(1)).await;
        set_attr(product_id, "visible_individually", json!(1)).await;
        set_attr(product_id, "manage_stock", json!(1)).await;
        set_attr(product_id, "price", json!(price)).await;
        set_attr(product_id, "short_description", json!(short_description)).await;
        set_attr(product_id, "description", json!(description)).await;
        set_attr(product_id, "weight", json!(1)).await;
        if *color_option > 0 {
            set_attr(product_id, "color", json!(color_option)).await;
        }

        let _ = sqlx::query(
            "INSERT OR IGNORE INTO `product_categories` (`product_id`, `category_id`) VALUES (?, ?)",
        )
        .bind(product_id)
        .bind(category_id)
        .execute(pool)
        .await;
        if let Some(source_id) = inventory_source_id {
            let _ = sqlx::query(
                "INSERT INTO `product_inventories` (`qty`, `product_id`, `inventory_source_id`, `created_at`, `updated_at`) VALUES (100, ?, ?, ?, ?)",
            )
            .bind(product_id)
            .bind(source_id)
            .bind(&stamp)
            .bind(&stamp)
            .execute(pool)
            .await;
        }

        index += 1;
        let _ = index;
    }

    // One configurable product (t-shirt with color variants).
    sqlx::query(
        "INSERT INTO `products` (`sku`, `type`, `attribute_family_id`, `created_at`, `updated_at`) VALUES ('EZ-SNEAKER-01', 'configurable', 1, ?, ?)",
    )
    .bind(&stamp)
    .bind(&stamp)
    .execute(pool)
    .await
    .map_err(internal)?;
    let parent_id: i64 = sqlx::query_scalar("SELECT MAX(`id`) FROM `products`")
        .fetch_one(pool)
        .await
        .map_err(internal)?;
    set_attr(parent_id, "sku", json!("EZ-SNEAKER-01")).await;
    set_attr(parent_id, "name", json!("Running Sneaker")).await;
    set_attr(parent_id, "url_key", json!("running-sneaker")).await;
    set_attr(parent_id, "status", json!(1)).await;
    set_attr(parent_id, "new", json!(1)).await;
    set_attr(parent_id, "visible_individually", json!(1)).await;
    set_attr(parent_id, "price", json!(99.99)).await;
    set_attr(
        parent_id,
        "short_description",
        json!("Lightweight running sneaker."),
    )
    .await;
    set_attr(parent_id, "description", json!("Cushioned midsole, breathable mesh upper and a grippy outsole. Available in three colors.")).await;

    let _ = sqlx::query(
        "INSERT OR IGNORE INTO `product_super_attributes` (`product_id`, `attribute_id`) VALUES (?, ?)",
    )
    .bind(parent_id)
    .bind(attr_id("color").await)
    .execute(pool)
    .await;

    let colors: &[(i64, &str, f64)] = &[(2, "Green", 99.99), (3, "Blue", 99.99), (1, "Red", 94.99)];
    let sneaker_category: i64 = sqlx::query_scalar(
        "SELECT `c`.`id` FROM `categories` `c` INNER JOIN `category_translations` `ct` ON `ct`.`category_id` = `c`.`id` WHERE `ct`.`slug` = 'men' LIMIT 1",
    )
    .fetch_one(pool)
    .await
    .unwrap_or(2);
    for (color_option_id, color_name, price) in colors {
        let variant_sku = format!("EZ-SNEAKER-01-{}", color_name.to_uppercase());
        sqlx::query(
            "INSERT INTO `products` (`sku`, `type`, `parent_id`, `attribute_family_id`, `created_at`, `updated_at`) VALUES (?, 'simple', ?, 1, ?, ?)",
        )
        .bind(&variant_sku)
        .bind(parent_id)
        .bind(&stamp)
        .bind(&stamp)
        .execute(pool)
        .await
        .map_err(internal)?;
        let variant_id: i64 = sqlx::query_scalar("SELECT MAX(`id`) FROM `products`")
            .fetch_one(pool)
            .await
            .map_err(internal)?;
        set_attr(variant_id, "sku", json!(variant_sku)).await;
        set_attr(
            variant_id,
            "name",
            json!(format!("Running Sneaker - {color_name}")),
        )
        .await;
        set_attr(variant_id, "status", json!(1)).await;
        set_attr(variant_id, "price", json!(price)).await;
        set_attr(variant_id, "color", json!(color_option_id)).await;
        set_attr(variant_id, "manage_stock", json!(1)).await;
        set_attr(variant_id, "weight", json!(1)).await;
        if let Some(source_id) = inventory_source_id {
            let _ = sqlx::query(
                "INSERT INTO `product_inventories` (`qty`, `product_id`, `inventory_source_id`, `created_at`, `updated_at`) VALUES (50, ?, ?, ?, ?)",
            )
            .bind(variant_id)
            .bind(source_id)
            .bind(&stamp)
            .bind(&stamp)
            .execute(pool)
            .await;
        }
    }
    let _ = sqlx::query(
        "INSERT OR IGNORE INTO `product_categories` (`product_id`, `category_id`) VALUES (?, ?)",
    )
    .bind(parent_id)
    .bind(sneaker_category)
    .execute(pool)
    .await;

    // Materialize product_flat + price/inventory indices for the shop listing.
    let product_ids: Vec<i64> = sqlx::query_scalar("SELECT `id` FROM `products` ORDER BY `id`")
        .fetch_all(pool)
        .await
        .map_err(internal)?
        .into_iter()
        .filter_map(Some)
        .collect();
    for product_id in product_ids {
        crate::support::products::refresh_flat(product_id).await;
    }

    Ok(())
}

fn slugify_sku(sku: &str) -> String {
    sku.to_lowercase().replace('_', "-")
}

/// Home sections del tema por defecto (carrusel + categorías + productos).
async fn seed_demo_home() -> Result<(), AppError> {
    let pool = pool()?;
    let existing: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM `theme_sections`")
        .fetch_one(pool)
        .await
        .map_err(internal)?;
    if existing > 0 {
        return Ok(());
    }
    // Canal resuelto por código: los seeds demo no inventan channel_id 1
    // (#56, review PR #57). Sin canal default, sin datos demo.
    let Some(channel_id) = demo_channel_id().await else {
        return Ok(());
    };
    let stamp = now();

    let slides = json!({
        "slides": [
            {"image": "", "title": "New Season", "link": "/products"},
            {"image": "", "title": "Up to 30% off electronics", "link": "/products?category=electronics"},
            {"image": "", "title": "Free shipping over 50 EUR", "link": "/products"},
        ]
    });
    let _ = sqlx::query(
        "INSERT INTO `theme_sections` (`type`, `name`, `sort_order`, `status`, `channel_id`, `theme_code`, `created_at`, `updated_at`) VALUES ('image_carousel', 'Hero Slider', 1, 1, ?, 'default', ?, ?)",
    )
    .bind(channel_id)
    .bind(&stamp)
    .bind(&stamp)
    .execute(pool)
    .await
    .map_err(internal)?;
    let section_id: i64 = sqlx::query_scalar("SELECT MAX(`id`) FROM `theme_sections`")
        .fetch_one(pool)
        .await
        .map_err(internal)?;
    let _ = sqlx::query(
        "INSERT INTO `theme_section_translations` (`theme_section_id`, `locale`, `options`) VALUES (?, 'en', ?)",
    )
    .bind(section_id)
    .bind(slides.to_string())
    .execute(pool)
    .await
    .map_err(internal)?;

    let _ = sqlx::query(
        "INSERT INTO `theme_sections` (`type`, `name`, `sort_order`, `status`, `channel_id`, `theme_code`, `created_at`, `updated_at`) VALUES ('category_carousel', 'Shop by Category', 2, 1, ?, 'default', ?, ?)",
    )
    .bind(channel_id)
    .bind(&stamp)
    .bind(&stamp)
    .execute(pool)
    .await
    .map_err(internal)?;
    let section_id: i64 = sqlx::query_scalar("SELECT MAX(`id`) FROM `theme_sections`")
        .fetch_one(pool)
        .await
        .map_err(internal)?;
    let _ = sqlx::query(
        "INSERT INTO `theme_section_translations` (`theme_section_id`, `locale`, `options`) VALUES (?, 'en', ?)",
    )
    .bind(section_id)
    .bind(json!({"title": "Shop by Category", "filters": {"parent_id": 1}, "limit": 8}).to_string())
    .execute(pool)
    .await
    .map_err(internal)?;

    let _ = sqlx::query(
        "INSERT INTO `theme_sections` (`type`, `name`, `sort_order`, `status`, `channel_id`, `theme_code`, `created_at`, `updated_at`) VALUES ('product_carousel', 'New Products', 3, 1, ?, 'default', ?, ?)",
    )
    .bind(channel_id)
    .bind(&stamp)
    .bind(&stamp)
    .execute(pool)
    .await
    .map_err(internal)?;
    let section_id: i64 = sqlx::query_scalar("SELECT MAX(`id`) FROM `theme_sections`")
        .fetch_one(pool)
        .await
        .map_err(internal)?;
    let _ = sqlx::query(
        "INSERT INTO `theme_section_translations` (`theme_section_id`, `locale`, `options`) VALUES (?, 'en', ?)",
    )
    .bind(section_id)
    .bind(json!({"title": "New Products", "filters": {"sort": "newest"}, "limit": 8}).to_string())
    .execute(pool)
    .await
    .map_err(internal)?;

    let _ = sqlx::query(
        "INSERT INTO `theme_sections` (`type`, `name`, `sort_order`, `status`, `channel_id`, `theme_code`, `created_at`, `updated_at`) VALUES ('static_content', 'Offer Banner', 4, 1, ?, 'default', ?, ?)",
    )
    .bind(channel_id)
    .bind(&stamp)
    .bind(&stamp)
    .execute(pool)
    .await
    .map_err(internal)?;
    let section_id: i64 = sqlx::query_scalar("SELECT MAX(`id`) FROM `theme_sections`")
        .fetch_one(pool)
        .await
        .map_err(internal)?;
    let _ = sqlx::query(
        "INSERT INTO `theme_section_translations` (`theme_section_id`, `locale`, `options`) VALUES (?, 'en', ?)",
    )
    .bind(section_id)
    .bind(
        json!({"title": "Get ready for the new season", "subtitle": "Up to 30% off selected items", "button": {"title": "Shop now", "link": "/products"}})
            .to_string(),
    )
    .execute(pool)
    .await
    .map_err(internal)?;

    Ok(())
}

/// Home del tema demo (#48): una sección estática con theme_code 'demo' para
/// que el tema de ejemplo tenga contenido propio al activarlo por canal.
async fn seed_demo_theme_home() -> Result<(), AppError> {
    let pool = pool()?;
    let existing: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM `theme_sections` WHERE `theme_code` = 'demo'")
            .fetch_one(pool)
            .await
            .map_err(internal)?;
    if existing > 0 {
        return Ok(());
    }
    // Canal resuelto por código, no id 1 fijo (#56, review PR #57).
    let Some(channel_id) = demo_channel_id().await else {
        return Ok(());
    };
    let stamp = now();
    // db::insert devuelve el id real del INSERT (last_insert_id robusto por
    // dialecto, ver Support/db.rs): MAX(id) posterior asociaría la traducción
    // a la fila equivocada si otra sección se inserta entre ambas (#48, review
    // PR #49).
    let section_id: i64 = crate::support::db::insert(
        "theme_sections",
        &json!({
            "type": "static_content",
            "name": "Demo banner",
            "sort_order": 1,
            "status": 1,
            "channel_id": channel_id,
            "theme_code": "demo",
            "created_at": stamp,
            "updated_at": stamp,
        }),
    )
    .await
    .map_err(internal)?;
    let _ = sqlx::query(
        "INSERT INTO `theme_section_translations` (`theme_section_id`, `locale`, `options`) VALUES (?, 'en', ?)",
    )
    .bind(section_id)
    .bind(
        json!({"title": "Demo theme works", "subtitle": "Sections per theme", "button": {"title": "Shop now", "link": "/products"}})
            .to_string(),
    )
    .execute(pool)
    .await
    .map_err(internal)?;
    Ok(())
}

/// Medios demo (idempotente): imágenes de producto, banners de categoría y
/// slides del hero. Se puede ejecutar sobre una base ya existente.
async fn seed_demo_media() -> Result<(), AppError> {
    let pool = pool()?;
    let stamp = now();

    // Limpieza de índices huérfanos (productos eliminados desde el admin).
    for table in [
        "product_flat",
        "product_price_indices",
        "product_inventory_indices",
    ] {
        let _ = sqlx::query(&format!(
            "DELETE FROM `{table}` WHERE `product_id` NOT IN (SELECT `id` FROM `products`)"
        ))
        .execute(pool)
        .await;
    }

    let product_images: &[(&str, &[&str])] = &[
        (
            "EZ-WATCH-01",
            &[
                "products/watch-78f68494-w900.jpg",
                "products/watch-2-998015fb-w900.jpg",
            ],
        ),
        (
            "EZ-HEAD-01",
            &[
                "products/headphones-b8797959-w900.jpg",
                "products/headphones-2-153e21d1-w900.jpg",
            ],
        ),
        (
            "EZ-TEE-01",
            &[
                "products/tshirt-66c74e23-w900.jpg",
                "products/tshirt-2-4d09831b-w900.jpg",
            ],
        ),
        (
            "EZ-JEAN-01",
            &[
                "products/jeans-55b79845-w900.jpg",
                "products/jeans-2-1cdbf33d-w900.jpg",
            ],
        ),
        (
            "EZ-DRESS-01",
            &[
                "products/dress-03c291ee-w900.jpg",
                "products/dress-2-23857d22-w900.jpg",
            ],
        ),
        (
            "EZ-BAG-01",
            &[
                "products/bag-32b55730-w900.jpg",
                "products/bag-2-638b8fb2-w900.jpg",
            ],
        ),
        ("EZ-MUG-01", &["products/mug-c14c7d69-w900.jpg"]),
        (
            "EZ-LAMP-01",
            &[
                "products/lamp-44c4cab9-w900.jpg",
                "products/lamp-2-b6194607-w900.jpg",
            ],
        ),
        (
            "EZ-SNEAKER-01",
            &[
                "products/sneaker-dda7917f-w900.jpg",
                "products/sneaker-2-9d8fc420-w900.jpg",
            ],
        ),
        ("EZ-IMPORT-01", &["products/keyboard-0212cae5-w900.jpg"]),
        ("EZ-IMPORT-02", &["products/camera-7c0690fb-w900.jpg"]),
    ];

    for (sku, paths) in product_images {
        let product_id: Option<i64> =
            sqlx::query_scalar("SELECT `id` FROM `products` WHERE `sku` = ? LIMIT 1")
                .bind(sku)
                .fetch_optional(pool)
                .await
                .map_err(internal)?;
        let Some(product_id) = product_id else {
            continue;
        };
        let _ = sqlx::query("DELETE FROM `product_images` WHERE `product_id` = ?")
            .bind(product_id)
            .execute(pool)
            .await;
        for (position, path) in paths.iter().enumerate() {
            let _ = sqlx::query(
                "INSERT INTO `product_images` (`type`, `path`, `position`, `product_id`, `created_at`, `updated_at`) \
                 VALUES ('image', ?, ?, ?, ?, ?)",
            )
            .bind(*path)
            .bind(position as i64)
            .bind(product_id)
            .bind(&stamp)
            .bind(&stamp)
            .execute(pool)
            .await;
        }
    }

    let category_images: &[(&str, &str)] = &[
        ("electronics", "categories/electronics.jpg"),
        ("men", "categories/men.jpg"),
        ("women", "categories/women.jpg"),
        ("home", "categories/home.jpg"),
    ];
    for (slug, path) in category_images {
        let _ = sqlx::query(
            "UPDATE `categories` SET `image` = ?, `category_banner` = ?, `updated_at` = ? \
             WHERE `id` = (SELECT `category_id` FROM `category_translations` WHERE `slug` = ? LIMIT 1)",
        )
        .bind(*path)
        .bind(*path)
        .bind(&stamp)
        .bind(*slug)
        .execute(pool)
        .await;
    }

    let slides = json!({
        "slides": [
            {
                "image": "/storage/hero/hero-1-7d6e9ed2-w1600.jpg",
                "title": "The Autumn Edit",
                "subtitle": "Considered essentials for the season ahead.",
                "button": {"title": "Shop the collection", "link": "/category/3"},
                "link": "/category/3"
            },
            {
                "image": "/storage/hero/hero-2-8a6dd1a1-w1600.jpg",
                "title": "Technology, refined",
                "subtitle": "Headphones, watches and everyday carry.",
                "button": {"title": "Shop electronics", "link": "/category/2"},
                "link": "/category/2"
            },
            {
                "image": "/storage/hero/hero-3-44f34641-w1600.jpg",
                "title": "New season, new you",
                "subtitle": "Up to 30% off selected styles this week.",
                "button": {"title": "Shop women", "link": "/category/4"},
                "link": "/category/4"
            }
        ]
    });
    let _ = sqlx::query(
        "UPDATE `theme_section_translations` SET `options` = ? \
         WHERE `theme_section_id` IN (SELECT `id` FROM `theme_sections` WHERE `type` = 'image_carousel') \
           AND `locale` = 'en'",
    )
    .bind(slides.to_string())
    .execute(pool)
    .await;

    Ok(())
}

/// Atributos demo (idempotente): peso, medidas, color, talla y marca de los
/// productos demo para que la pestaña "Additional Information" tenga contenido.
async fn seed_demo_attributes() -> Result<(), AppError> {
    // (sku, peso kg, largo, ancho, alto, color, talla, marca)
    // Los ids de opción salen de `attribute_options` (color 1-5, talla 6-9,
    // marca 10-11).
    let rows: &[(&str, f64, i64, i64, i64, Option<i64>, Option<i64>, i64)] = &[
        ("EZ-WATCH-01", 0.25, 8, 8, 6, Some(4), None, 10),
        ("EZ-HEAD-01", 0.35, 20, 18, 8, Some(4), None, 10),
        ("EZ-TEE-01", 0.20, 30, 25, 3, Some(5), Some(7), 10),
        ("EZ-JEAN-01", 0.65, 32, 28, 5, Some(3), Some(7), 10),
        ("EZ-DRESS-01", 0.40, 34, 28, 4, Some(1), Some(6), 10),
        ("EZ-BAG-01", 0.85, 40, 15, 30, Some(4), None, 10),
        ("EZ-MUG-01", 0.45, 12, 9, 10, Some(5), None, 11),
        ("EZ-LAMP-01", 1.60, 30, 30, 45, Some(4), None, 11),
        ("EZ-SNEAKER-01", 0.90, 32, 22, 12, None, None, 10),
        ("EZ-SNEAKER-01-GREEN", 0.90, 32, 22, 12, Some(2), None, 10),
        ("EZ-SNEAKER-01-BLUE", 0.90, 32, 22, 12, Some(3), None, 10),
        ("EZ-SNEAKER-01-RED", 0.90, 32, 22, 12, Some(1), None, 10),
    ];

    for (sku, weight, length, width, height, color, size, brand) in rows {
        let Some(product_id) = demo_product_id(sku).await? else {
            continue;
        };
        set_attr(product_id, "weight", json!(weight)).await;
        set_attr(product_id, "length", json!(length)).await;
        set_attr(product_id, "width", json!(width)).await;
        set_attr(product_id, "height", json!(height)).await;
        set_attr(product_id, "brand", json!(brand)).await;
        if let Some(color) = color {
            set_attr(product_id, "color", json!(color)).await;
        }
        if let Some(size) = size {
            set_attr(product_id, "size", json!(size)).await;
        }
    }

    Ok(())
}

/// Reglas demo: 10% sin cupón para todos + cupón WELCOME10 (10 EUR de
/// descuento fijo al carrito, límite 100 usos).
async fn seed_demo_cart_rules() -> Result<(), AppError> {
    let pool = pool()?;
    let existing: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM `cart_rules`")
        .fetch_one(pool)
        .await
        .map_err(internal)?;
    if existing > 0 {
        return Ok(());
    }
    let stamp = now();

    // 10% sin cupón.
    sqlx::query(
        "INSERT INTO `cart_rules` (`name`, `description`, `status`, `coupon_type`, `condition_type`, `action_type`, `discount_amount`, `apply_to_shipping`, `free_shipping`, `sort_order`, `created_at`, `updated_at`) \
         VALUES ('10% off everything', 'Automatic 10% discount on the whole cart.', 1, 1, 1, 'by_percent', 10, 0, 0, 0, ?, ?)",
    )
    .bind(&stamp)
    .bind(&stamp)
    .execute(pool)
    .await
    .map_err(internal)?;
    let rule_id: i64 = sqlx::query_scalar("SELECT MAX(`id`) FROM `cart_rules`")
        .fetch_one(pool)
        .await
        .map_err(internal)?;
    if let Some(channel_id) = demo_channel_id().await {
        let _ = db::execute("INSERT OR IGNORE INTO `cart_rule_channels` (`cart_rule_id`, `channel_id`) VALUES (?, ?)", &[Value::from(rule_id), Value::from(channel_id)]).await;
    }
    for group_id in [1, 2] {
        let _ = db::execute("INSERT OR IGNORE INTO `cart_rule_customer_groups` (`cart_rule_id`, `customer_group_id`) VALUES (?, ?)", &[Value::from(rule_id), Value::from(group_id)]).await;
    }

    // Cupón WELCOME10: 10 EUR fijos.
    sqlx::query(
        "INSERT INTO `cart_rules` (`name`, `description`, `status`, `coupon_type`, `condition_type`, `action_type`, `discount_amount`, `sort_order`, `created_at`, `updated_at`) \
         VALUES ('Welcome coupon', '10 EUR off your first order with the coupon WELCOME10.', 1, 2, 1, 'by_fixed', 10, 1, ?, ?)",
    )
    .bind(&stamp)
    .bind(&stamp)
    .execute(pool)
    .await
    .map_err(internal)?;
    let rule_id: i64 = sqlx::query_scalar("SELECT MAX(`id`) FROM `cart_rules`")
        .fetch_one(pool)
        .await
        .map_err(internal)?;
    if let Some(channel_id) = demo_channel_id().await {
        let _ = db::execute("INSERT OR IGNORE INTO `cart_rule_channels` (`cart_rule_id`, `channel_id`) VALUES (?, ?)", &[Value::from(rule_id), Value::from(channel_id)]).await;
    }
    for group_id in [1, 2] {
        let _ = db::execute("INSERT OR IGNORE INTO `cart_rule_customer_groups` (`cart_rule_id`, `customer_group_id`) VALUES (?, ?)", &[Value::from(rule_id), Value::from(group_id)]).await;
    }
    let _ = sqlx::query(
        "INSERT INTO `cart_rule_coupons` (`code`, `usage_limit`, `usage_per_customer`, `times_used`, `type`, `is_primary`, `cart_rule_id`, `created_at`, `updated_at`) \
         VALUES ('WELCOME10', 100, 1, 0, 0, 1, ?, ?, ?)",
    )
    .bind(rule_id)
    .bind(&stamp)
    .bind(&stamp)
    .execute(pool)
    .await
    .map_err(internal)?;

    Ok(())
}

/// Regla de catálogo demo: -15% a todos los productos (para el grupo guest).
async fn seed_demo_catalog_rule() -> Result<(), AppError> {
    let pool = pool()?;
    let existing: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM `catalog_rules`")
        .fetch_one(pool)
        .await
        .map_err(internal)?;
    if existing > 0 {
        return Ok(());
    }
    let stamp = now();
    sqlx::query(
        "INSERT INTO `catalog_rules` (`name`, `description`, `status`, `condition_type`, `action_type`, `discount_amount`, `sort_order`, `created_at`, `updated_at`) \
         VALUES ('15% catalog sale', 'Automatic 15% discount on every product price.', 1, 1, 'by_percent', 15, 0, ?, ?)",
    )
    .bind(&stamp)
    .bind(&stamp)
    .execute(pool)
    .await
    .map_err(internal)?;
    let rule_id: i64 = sqlx::query_scalar("SELECT MAX(`id`) FROM `catalog_rules`")
        .fetch_one(pool)
        .await
        .map_err(internal)?;
    if let Some(channel_id) = demo_channel_id().await {
        let _ = db::execute("INSERT OR IGNORE INTO `catalog_rule_channels` (`catalog_rule_id`, `channel_id`) VALUES (?, ?)", &[Value::from(rule_id), Value::from(channel_id)]).await;
    }
    for group_id in [1, 2] {
        let _ = db::execute("INSERT OR IGNORE INTO `catalog_rule_customer_groups` (`catalog_rule_id`, `customer_group_id`) VALUES (?, ?)", &[Value::from(rule_id), Value::from(group_id)]).await;
    }
    // Reindexa los precios de todo el catálogo con la regla aplicada.
    if let Err(error) = crate::support::catalog_rules::reindex_all().await {
        larust_support::tracing::error!(%error, "catalog rules reindex failed");
    }
    Ok(())
}

/// Estados y motivos RMA base (los del instalador de Bagisto).
async fn seed_rma_statuses() -> Result<(), AppError> {
    let pool = pool()?;
    let existing: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM `rma_statuses`")
        .fetch_one(pool)
        .await
        .map_err(internal)?;
    if existing > 0 {
        return Ok(());
    }
    let stamp = now();
    let statuses: &[(&str, &str, i64)] = &[
        ("Pending Review", "#EAB308", 1),
        ("Approved", "#4F46E5", 0),
        ("Awaiting Return", "#0891B2", 0),
        ("Return In Transit", "#94A3B8", 0),
        ("Refunded", "#16A34A", 0),
        ("Solved", "#16A34A", 0),
        ("Request Declined", "#DC2626", 0),
        ("Item Canceled", "#E11D48", 0),
        ("Request Canceled", "#DC2626", 0),
    ];
    for (title, color, default) in statuses {
        let _ = sqlx::query(
            "INSERT INTO `rma_statuses` (`title`, `status`, `color`, `default`, `created_at`, `updated_at`) VALUES (?, 1, ?, ?, ?, ?)",
        )
        .bind(title)
        .bind(color)
        .bind(default)
        .bind(&stamp)
        .bind(&stamp)
        .execute(pool)
        .await;
    }
    let reasons: &[&str] = &[
        "Manufacturer Defect",
        "Damaged During Shipping",
        "Wrong Description Online",
        "Dead On Arrival",
        "Product Not Received Yet",
    ];
    for (position, title) in reasons.iter().enumerate() {
        let _ = sqlx::query(
            "INSERT INTO `rma_reasons` (`title`, `status`, `position`, `is_admin`, `created_at`, `updated_at`) VALUES (?, 1, ?, 0, ?, ?)",
        )
        .bind(title)
        .bind(position as i64)
        .bind(&stamp)
        .bind(&stamp)
        .execute(pool)
        .await;
    }
    Ok(())
}

/// Clientes, pedidos, reseñas y wishlist de demostración
/// (`SEED_DEMO_DATA=true`). Reutiliza el motor de carrito y ventas reales
/// para que los pedidos tengan totales, facturas y envíos coherentes.
/// Idempotente: si existe el cliente principal, no hace nada.
async fn seed_demo_customers_orders() -> Result<(), AppError> {
    let existing: Option<i64> = sqlx::query_scalar(
        "SELECT `id` FROM `customers` WHERE `email` = 'customer@example.com' LIMIT 1",
    )
    .fetch_optional(pool()?)
    .await
    .map_err(internal)?;
    if existing.is_some() {
        return Ok(());
    }
    // Canal resuelto por código (#56, review PR #57): carritos, wishlist y
    // pedidos demo se ligan al canal default real. Sin canal, sin demo (los
    // pedidos pasan por el motor real de carrito, que valida stock a través
    // del pivote channel_inventory_sources del canal del carrito).
    let Some(channel_id) = demo_channel_id().await else {
        return Ok(());
    };

    let stamp = now();
    let Ok(password_hash) = crate::support::auth::hash_password("customer123") else {
        return Ok(());
    };
    let pool = pool()?;

    // ------------------------------------------------------------------
    // Clientes demo (contraseña: customer123)
    // ------------------------------------------------------------------
    let customers: &[(i64, &str, &str, &str, &str)] = &[
        (
            1,
            "customer@example.com",
            "Ana",
            "García",
            "Featured Customer",
        ),
        (2, "marc@example.com", "Marc", "Puig", "General"),
        (3, "laura@example.com", "Laura", "Ortega", "General"),
    ];
    let mut customer_ids = Vec::new();
    for (group_id, email, first_name, last_name, _note) in customers {
        sqlx::query(
            "INSERT INTO `customers` (`first_name`, `last_name`, `gender`, `email`, `password`, `status`, `customer_group_id`, `created_at`, `updated_at`) \
             VALUES (?, ?, 'Other', ?, ?, 1, ?, ?, ?)",
        )
        .bind(first_name)
        .bind(last_name)
        .bind(email)
        .bind(&password_hash)
        .bind(group_id)
        .bind(&stamp)
        .bind(&stamp)
        .execute(pool)
        .await
        .map_err(internal)?;
        let customer_id: i64 = sqlx::query_scalar("SELECT MAX(`id`) FROM `customers`")
            .fetch_one(pool)
            .await
            .map_err(internal)?;
        customer_ids.push(customer_id);
    }
    let ana = customer_ids[0];
    let marc = customer_ids[1];
    let laura = customer_ids[2];

    // ------------------------------------------------------------------
    // Direcciones del cliente principal
    // ------------------------------------------------------------------
    let addresses: &[(&str, &str, &str, &str, &str, &str)] = &[
        (
            "Calle Mayor 12",
            "Madrid",
            "28013",
            "ES",
            "Madrid",
            "600123456",
        ),
        (
            "Rambla 45",
            "Barcelona",
            "08002",
            "ES",
            "Barcelona",
            "600987654",
        ),
    ];
    for (address, city, postcode, country, state, phone) in addresses {
        sqlx::query(
            "INSERT INTO `addresses` (`customer_id`, `address_type`, `first_name`, `last_name`, `address1`, `city`, `postcode`, `country`, `state`, `phone`, `created_at`, `updated_at`) \
             VALUES (?, 'customer', 'Ana', 'García', ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(ana)
        .bind(address)
        .bind(city)
        .bind(postcode)
        .bind(country)
        .bind(state)
        .bind(phone)
        .bind(&stamp)
        .bind(&stamp)
        .execute(pool)
        .await
        .map_err(internal)?;
    }

    // ------------------------------------------------------------------
    // Productos del catálogo demo (creados por seed_demo_catalog)
    // ------------------------------------------------------------------
    let p1 = demo_product_id("EZ-BAG-01").await?.unwrap_or(0);
    let p2 = demo_product_id("EZ-WATCH-01").await?.unwrap_or(0);
    let p3 = demo_product_id("EZ-MUG-01").await?.unwrap_or(0);
    let variant_green = demo_product_id("EZ-SNEAKER-01-GREEN").await?.unwrap_or(0);

    // ------------------------------------------------------------------
    // Pedidos demo: carrito real (motor de carrito) -> pedido
    // ------------------------------------------------------------------

    // 1) Ana: bolsa + reloj -> factura + envío (completed).
    if p1 > 0 && p2 > 0 {
        let order_id =
            demo_order(channel_id, ana, "Ana", "García", &[(p1, 1.0), (p2, 1.0)]).await?;
        if order_id > 0 {
            let _ = crate::support::sales::create_invoice(order_id).await;
            let selected = larust_support::serde_json::Map::new();
            let _ = crate::support::sales::create_shipment(order_id, 1, &selected).await;
            let _ = crate::support::sales::update_order_status(order_id).await;
        }
    }
    // 2) Ana: gorra -> factura (processing).
    if p3 > 0 {
        let order_id = demo_order(channel_id, ana, "Ana", "García", &[(p3, 2.0)]).await?;
        if order_id > 0 {
            let _ = crate::support::sales::create_invoice(order_id).await;
            let _ = crate::support::sales::update_order_status(order_id).await;
        }
    }
    // 3) Marc: bolsa -> se queda 'pending' (estado de creación, sin recalcular).
    if p1 > 0 {
        let _ = demo_order(channel_id, marc, "Marc", "Puig", &[(p1, 1.0)]).await?;
    }
    // 4) Laura: zapatilla verde (variante configurable) -> factura + envío.
    if variant_green > 0 {
        let order_id = demo_order(
            channel_id,
            laura,
            "Laura",
            "Ortega",
            &[(variant_green, 1.0)],
        )
        .await?;
        if order_id > 0 {
            let _ = crate::support::sales::create_invoice(order_id).await;
            let selected = larust_support::serde_json::Map::new();
            let _ = crate::support::sales::create_shipment(order_id, 1, &selected).await;
            let _ = crate::support::sales::update_order_status(order_id).await;
        }
    }

    // ------------------------------------------------------------------
    // Wishlist del cliente principal
    // ------------------------------------------------------------------
    for sku in ["EZ-BAG-01", "EZ-WATCH-01"] {
        if let Ok(Some(product_id)) = demo_product_id(sku).await {
            sqlx::query(
                "INSERT INTO `wishlist_items` (`channel_id`, `product_id`, `customer_id`, `created_at`, `updated_at`) VALUES (?, ?, ?, ?, ?)",
            )
            .bind(channel_id)
            .bind(product_id)
            .bind(ana)
            .bind(&stamp)
            .bind(&stamp)
            .execute(pool)
            .await
            .map_err(internal)?;
        }
    }

    // ------------------------------------------------------------------
    // Reseñas aprobadas
    // ------------------------------------------------------------------
    let reviews: &[(i64, &str, &str, i64, &str, &str)] = &[
        (
            ana,
            "Ana García",
            "Muy práctica",
            5,
            "Perfecta para el día a día, caben el portátil y más cosas.",
            "EZ-BAG-01",
        ),
        (
            marc,
            "Marc Puig",
            "Elegante y ligera",
            4,
            "El acabado es mejor de lo que esperaba por el precio.",
            "EZ-WATCH-01",
        ),
        (
            laura,
            "Laura Ortega",
            "Cómodas",
            3,
            "La talla viene algo justa, pedir una más.",
            "EZ-SNEAKER-01",
        ),
    ];
    for (customer_id, name, title, rating, comment, sku) in reviews {
        if let Ok(Some(product_id)) = demo_product_id(sku).await {
            sqlx::query(
                "INSERT INTO `product_reviews` (`name`, `title`, `rating`, `comment`, `status`, `product_id`, `customer_id`, `created_at`, `updated_at`) \
                 VALUES (?, ?, ?, ?, 'approved', ?, ?, ?, ?)",
            )
            .bind(name)
            .bind(title)
            .bind(rating)
            .bind(comment)
            .bind(product_id)
            .bind(customer_id)
            .bind(&stamp)
            .bind(&stamp)
            .execute(pool)
            .await
            .map_err(internal)?;
        }
    }

    larust_support::tracing::info!("clientes, pedidos, reseñas y wishlist de demostración creados (customer@example.com / customer123)");
    Ok(())
}

/// Id de un producto demo por SKU (sin crear nada).
async fn demo_product_id(sku: &str) -> Result<Option<i64>, AppError> {
    sqlx::query_scalar::<_, i64>("SELECT `id` FROM `products` WHERE `sku` = ? LIMIT 1")
        .bind(sku)
        .fetch_optional(pool()?)
        .await
        .map_err(internal)
}

/// Crea un pedido demo pasando por el carrito real (motor de carrito +
/// ventas), con pago y direcciones de Madrid. El carrito se liga al canal
/// default resuelto (#56, review PR #57): el chequeo de stock del motor usa
/// el pivote channel_inventory_sources del canal del carrito.
async fn demo_order(
    channel_id: i64,
    customer_id: i64,
    first: &str,
    last: &str,
    items: &[(i64, f64)],
) -> Result<i64, AppError> {
    let stamp = now();
    let context = crate::support::cart::CartContext {
        customer_id: Some(customer_id),
        cart_token: None,
    };
    let cart = crate::support::cart::get_or_create_cart(&context, channel_id, "EUR", "EUR")
        .await
        .map_err(internal)?;
    for (product_id, qty) in items {
        let selected = larust_support::serde_json::Map::new();
        crate::support::cart::add_product(&cart, *product_id, *qty, &selected)
            .await
            .map_err(internal)?;
    }
    let cart_id = cart["id"].as_i64().unwrap_or(0);
    sqlx::query(
        "INSERT INTO `cart_payment` (`cart_id`, `method`, `method_title`, `created_at`, `updated_at`) VALUES (?, 'cashondelivery', 'Cash On Delivery', ?, ?)",
    )
    .bind(cart_id)
    .bind(&stamp)
    .bind(&stamp)
    .execute(pool()?)
    .await
    .map_err(internal)?;
    for kind in ["cart_billing", "cart_shipping"] {
        sqlx::query(
            "INSERT INTO `addresses` (`cart_id`, `customer_id`, `address_type`, `first_name`, `last_name`, `email`, `address1`, `city`, `postcode`, `country`, `state`, `phone`, `created_at`, `updated_at`) \
             VALUES (?, ?, ?, ?, ?, 'customer@example.com', 'Calle Mayor 12', 'Madrid', '28013', 'ES', 'Madrid', '600123456', ?, ?)",
        )
        .bind(cart_id)
        .bind(customer_id)
        .bind(kind)
        .bind(first)
        .bind(last)
        .bind(&stamp)
        .bind(&stamp)
        .execute(pool()?)
        .await
        .map_err(internal)?;
    }
    let order = crate::support::sales::create_order_from_cart(cart_id)
        .await
        .map_err(internal)?;
    Ok(order["id"].as_i64().unwrap_or(0))
}
