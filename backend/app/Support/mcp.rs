//! MCP (Model Context Protocol) tools exposed over `/api/mcp`.
//!
//! The transport is stateless JSON-RPC 2.0 over HTTP. Authentication reuses
//! the regular admin JWT (`Authorization: Bearer <token>`).

use larust_support::serde_json::{json, Map, Value};

use super::catalog_rules;
use super::core;
use super::db;
use super::images;
use super::products;
use super::response::{ApiError, ApiResult};
use super::sales;

fn arg_str(args: &Value, key: &str) -> String {
    args[key]
        .as_str()
        .map(str::trim)
        .unwrap_or("")
        .to_string()
}

fn arg_i64(args: &Value, key: &str, default: i64) -> i64 {
    args[key].as_i64().unwrap_or(default)
}

/// Default locale of the first channel. Admin tools that read localized
/// tables (`product_flat`, `category_translations`) use it when the agent
/// does not pass an explicit `locale`, so listings never mix locales
/// (see issue #42: `SELECT DISTINCT` over `product_flat` rows of several
/// locales duplicates products whose translation differs).
async fn channel_default_locale() -> String {
    db::select_one(
        "SELECT `l`.`code` FROM `locales` `l` \
         INNER JOIN `channels` `c` ON `c`.`default_locale_id` = `l`.`id` \
         ORDER BY `c`.`id` LIMIT 1",
        &[],
    )
    .await
    .ok()
    .flatten()
    .and_then(|row| row["code"].as_str().map(str::to_string))
    .unwrap_or_else(|| "en".to_string())
}

/// Resolves the effective locale for a tool call: explicit `locale` argument
/// first, channel default otherwise.
async fn tool_locale(args: &Value) -> String {
    let requested = arg_str(args, "locale");
    if requested.is_empty() {
        channel_default_locale().await
    } else {
        requested
    }
}

/// Product attributes of type `boolean` (attributes table seed).
const BOOLEAN_ATTRIBUTE_CODES: [&str; 7] = [
    "status",
    "visible_individually",
    "new",
    "featured",
    "manage_stock",
    "guest_checkout",
    "allow_rma",
];

/// Coerces boolean product attribute values to JSON booleans before handing
/// the payload to `admin_crud`. The shared `set_attribute_in` only accepts
/// strict JSON booleans — an integer `1` silently becomes `false` there
/// (issue #45) — while MCP agents naturally send REST-style `1`/`0` or
/// "true"/"false" strings. MCP-scope mitigation only: the store-facing fix
/// (shared funnel + editor payload) is tracked separately in #45.
fn coerce_boolean_attributes(args: &mut Value) {
    let Some(attributes) = args.get_mut("attributes").and_then(Value::as_object_mut) else {
        return;
    };
    for (code, value) in attributes.iter_mut() {
        if !BOOLEAN_ATTRIBUTE_CODES.contains(&code.as_str()) {
            continue;
        }
        let coerced = match value {
            Value::Bool(boolean) => Some(*boolean),
            Value::Number(number) => Some(number.as_f64().unwrap_or(0.0) != 0.0),
            Value::String(text) => match text.trim().to_ascii_lowercase().as_str() {
                "1" | "true" | "yes" | "on" => Some(true),
                "0" | "false" | "no" | "off" | "" => Some(false),
                _ => None,
            },
            _ => None,
        };
        if let Some(boolean) = coerced {
            *value = Value::Bool(boolean);
        }
    }
}

fn parse_json_field(row: &mut db::RowMap, key: &str) {
    let Some(raw) = row.get(key).and_then(Value::as_str) else {
        return;
    };
    if let Ok(parsed) = larust_support::serde_json::from_str::<Value>(raw) {
        row.insert(key.to_string(), parsed);
    }
}

/// Tool catalogue advertised through `tools/list` and the OpenAPI document.
pub fn tools() -> Value {
    json!([
        {
            "name": "list_products",
            "title": "List products",
            "description": "List catalog products with optional text search and pagination.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Search by name or SKU." },
                    "locale": { "type": "string", "description": "Locale code; defaults to the channel default locale." },
                    "page": { "type": "integer", "minimum": 1, "default": 1 },
                    "per_page": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "get_product",
            "title": "Get product",
            "description": "Return the full product resource, including attributes, variants and images.",
            "inputSchema": {
                "type": "object",
                "properties": { "product_id": { "type": "integer" } },
                "required": ["product_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "list_orders",
            "title": "List orders",
            "description": "List orders filtered by status, order number or customer email.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "status": { "type": "string" },
                    "query": { "type": "string", "description": "Order increment id or customer email." },
                    "page": { "type": "integer", "minimum": 1, "default": 1 },
                    "per_page": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "get_order",
            "title": "Get order",
            "description": "Return the full order resource with items, addresses, payment, invoices, shipments, refunds and transactions.",
            "inputSchema": {
                "type": "object",
                "properties": { "order_id": { "type": "integer" } },
                "required": ["order_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "create_invoice",
            "title": "Create invoice",
            "description": "Create an invoice for every invoiceable item of an order.",
            "inputSchema": {
                "type": "object",
                "properties": { "order_id": { "type": "integer" } },
                "required": ["order_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "cancel_order",
            "title": "Cancel order",
            "description": "Cancel the order, release reserved stock and recompute its state.",
            "inputSchema": {
                "type": "object",
                "properties": { "order_id": { "type": "integer" } },
                "required": ["order_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "list_customers",
            "title": "List customers",
            "description": "List customers with optional search by name or email.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "page": { "type": "integer", "minimum": 1, "default": 1 },
                    "per_page": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "list_transactions",
            "title": "List order transactions",
            "description": "List payment, authorization, refund and dispute transactions for an order.",
            "inputSchema": {
                "type": "object",
                "properties": { "order_id": { "type": "integer" } },
                "required": ["order_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "list_refunds",
            "title": "List refunds",
            "description": "List refunds, optionally filtered by order.",
            "inputSchema": {
                "type": "object",
                "properties": { "order_id": { "type": "integer" } },
                "additionalProperties": false
            }
        },
        {
            "name": "sales_summary",
            "title": "Sales summary",
            "description": "Aggregate order count, sales, invoiced and refunded totals for an optional date range.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "from": { "type": "string", "description": "Start date (YYYY-MM-DD)." },
                    "to": { "type": "string", "description": "End date (YYYY-MM-DD)." }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "list_categories",
            "title": "List categories",
            "description": "List the category tree (flat, ordered by nested-set position) with translated names.",
            "inputSchema": {
                "type": "object",
                "properties": { "locale": { "type": "string", "description": "Locale code; defaults to the channel default locale." } },
                "additionalProperties": false
            }
        },
        {
            "name": "get_category",
            "title": "Get category",
            "description": "Return one category with all of its translations.",
            "inputSchema": {
                "type": "object",
                "properties": { "category_id": { "type": "integer" } },
                "required": ["category_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "list_attribute_families",
            "title": "List attribute families",
            "description": "List the attribute families available when creating products.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        },
        {
            "name": "list_attributes",
            "title": "List attributes",
            "description": "List product attributes and their types/flags, used to fill the attributes object of create_product.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        },
        {
            "name": "get_customer",
            "title": "Get customer",
            "description": "Return a customer profile with recent orders, addresses and review/wishlist counts.",
            "inputSchema": {
                "type": "object",
                "properties": { "customer_id": { "type": "integer" } },
                "required": ["customer_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "list_invoices",
            "title": "List invoices",
            "description": "List invoices, optionally filtered by order.",
            "inputSchema": {
                "type": "object",
                "properties": { "order_id": { "type": "integer" } },
                "additionalProperties": false
            }
        },
        {
            "name": "get_invoice",
            "title": "Get invoice",
            "description": "Return one invoice with its line items.",
            "inputSchema": {
                "type": "object",
                "properties": { "invoice_id": { "type": "integer" } },
                "required": ["invoice_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "list_shipments",
            "title": "List shipments",
            "description": "List shipments, optionally filtered by order.",
            "inputSchema": {
                "type": "object",
                "properties": { "order_id": { "type": "integer" } },
                "additionalProperties": false
            }
        },
        {
            "name": "get_shipment",
            "title": "Get shipment",
            "description": "Return one shipment with its line items.",
            "inputSchema": {
                "type": "object",
                "properties": { "shipment_id": { "type": "integer" } },
                "required": ["shipment_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "list_cart_rules",
            "title": "List cart price rules",
            "description": "List cart price rules (coupons/promotions) with status, discount and usage counters.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        },
        {
            "name": "get_cart_rule",
            "title": "Get cart price rule",
            "description": "Return one cart rule with its translations, channels and coupon codes.",
            "inputSchema": {
                "type": "object",
                "properties": { "rule_id": { "type": "integer" } },
                "required": ["rule_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "create_cart_rule",
            "title": "Create cart price rule",
            "description": "Create a cart price rule (promotion/coupon). Required: name. Optional: status (1 active / 0 inactive), starts_from, ends_till (YYYY-MM-DD), coupon_type (1 no coupon / 2 coupon), coupon_code, condition_type, conditions (object), action_type (by_percent|by_fixed|buy_x_get_y), discount_amount, sort. Channels and customer groups default to all.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "description": { "type": "string" },
                    "status": { "type": "integer", "enum": [0, 1] },
                    "starts_from": { "type": "string" },
                    "ends_till": { "type": "string" },
                    "coupon_type": { "type": "integer", "enum": [1, 2] },
                    "coupon_code": { "type": "string" },
                    "use_auto_generation": { "type": "integer", "enum": [0, 1] },
                    "condition_type": { "type": "integer" },
                    "conditions": { "type": "object" },
                    "action_type": { "type": "string" },
                    "discount_amount": { "type": "number" },
                    "sort": { "type": "integer" }
                },
                "required": ["name"],
                "additionalProperties": false
            }
        },
        {
            "name": "update_cart_rule",
            "title": "Update cart price rule",
            "description": "Update an EXISTING cart price rule with a partial payload: only the provided fields change (unknown fields are rejected). Typical use: deactivate a rule (status 0), set ends_till, change discount_amount or action_type. If coupon_code arrives and coupon_type is 2, the primary coupon is replaced.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "rule_id": { "type": "integer" },
                    "name": { "type": "string" },
                    "description": { "type": "string" },
                    "status": { "type": "integer", "enum": [0, 1] },
                    "starts_from": { "type": "string" },
                    "ends_till": { "type": "string" },
                    "coupon_type": { "type": "integer", "enum": [1, 2] },
                    "coupon_code": { "type": "string" },
                    "condition_type": { "type": "integer" },
                    "conditions": { "type": "object" },
                    "action_type": { "type": "string" },
                    "discount_amount": { "type": "number" },
                    "sort": { "type": "integer" }
                },
                "required": ["rule_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "delete_cart_rule",
            "title": "Delete cart price rule",
            "description": "Permanently delete a cart price rule and its coupons/pivots. Destructive: confirm with the administrator before calling.",
            "inputSchema": {
                "type": "object",
                "properties": { "rule_id": { "type": "integer" } },
                "required": ["rule_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "list_catalog_rules",
            "title": "List catalog price rules",
            "description": "List catalog price rules with status, discount and active window.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        },
        {
            "name": "get_catalog_rule",
            "title": "Get catalog price rule",
            "description": "Return one catalog rule with its channels and the products it has been applied to.",
            "inputSchema": {
                "type": "object",
                "properties": { "rule_id": { "type": "integer" } },
                "required": ["rule_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "create_catalog_rule",
            "title": "Create catalog price rule",
            "description": "Create a catalog price rule (storefront price discount). Required: name. Optional: status (1 active / 0 inactive), starts_from, ends_till, condition_type, conditions (object), action_type (by_percent|by_fixed|to_percent|to_fixed), discount_amount, sort. Catalog prices are reindexed after the change.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "description": { "type": "string" },
                    "status": { "type": "integer", "enum": [0, 1] },
                    "starts_from": { "type": "string" },
                    "ends_till": { "type": "string" },
                    "condition_type": { "type": "integer" },
                    "conditions": { "type": "object" },
                    "action_type": { "type": "string" },
                    "discount_amount": { "type": "number" },
                    "sort": { "type": "integer" }
                },
                "required": ["name"],
                "additionalProperties": false
            }
        },
        {
            "name": "update_catalog_rule",
            "title": "Update catalog price rule",
            "description": "Update an EXISTING catalog price rule with a partial payload: only the provided fields change (unknown fields are rejected). Typical use: deactivate a rule (status 0), set ends_till, change discount_amount. Catalog prices are reindexed after the change.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "rule_id": { "type": "integer" },
                    "name": { "type": "string" },
                    "description": { "type": "string" },
                    "status": { "type": "integer", "enum": [0, 1] },
                    "starts_from": { "type": "string" },
                    "ends_till": { "type": "string" },
                    "condition_type": { "type": "integer" },
                    "conditions": { "type": "object" },
                    "action_type": { "type": "string" },
                    "discount_amount": { "type": "number" },
                    "sort": { "type": "integer" }
                },
                "required": ["rule_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "delete_catalog_rule",
            "title": "Delete catalog price rule",
            "description": "Permanently delete a catalog price rule and reindex catalog prices. Destructive: confirm with the administrator before calling.",
            "inputSchema": {
                "type": "object",
                "properties": { "rule_id": { "type": "integer" } },
                "required": ["rule_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "list_cms_pages",
            "title": "List CMS pages",
            "description": "List CMS pages with their translated title and URL key.",
            "inputSchema": {
                "type": "object",
                "properties": { "locale": { "type": "string", "description": "Locale code; defaults to the channel default locale." } },
                "additionalProperties": false
            }
        },
        {
            "name": "get_cms_page",
            "title": "Get CMS page",
            "description": "Return one CMS page with all translations and channel assignments.",
            "inputSchema": {
                "type": "object",
                "properties": { "page_id": { "type": "integer" } },
                "required": ["page_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "list_channels",
            "title": "List channels",
            "description": "List store channels with their translated names and currency/locale defaults.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        },
        {
            "name": "list_locales",
            "title": "List locales",
            "description": "List configured locales.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        },
        {
            "name": "list_currencies",
            "title": "List currencies",
            "description": "List configured currencies.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        },
        {
            "name": "list_tax_rates",
            "title": "List tax rates",
            "description": "List tax rates with their country/state/ZIP scope.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        },
        {
            "name": "list_inventory_sources",
            "title": "List inventory sources",
            "description": "List inventory sources (warehouses) usable in stock and shipment tools.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        },
        {
            "name": "list_reviews",
            "title": "List product reviews",
            "description": "List product reviews, optionally filtered by status or product.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "status": { "type": "string", "description": "pending, approved or rejected." },
                    "product_id": { "type": "integer" },
                    "page": { "type": "integer", "minimum": 1, "default": 1 },
                    "per_page": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "low_stock_products",
            "title": "Low stock products",
            "description": "List visible products at or below a stock threshold.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "threshold": { "type": "integer", "minimum": 0, "default": 5 },
                    "per_page": { "type": "integer", "minimum": 1, "maximum": 200, "default": 50 },
                    "locale": { "type": "string", "description": "Locale code; defaults to the channel default locale." }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "get_product_stock",
            "title": "Get product stock",
            "description": "Return per-source stock levels for a product.",
            "inputSchema": {
                "type": "object",
                "properties": { "product_id": { "type": "integer" } },
                "required": ["product_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "create_product",
            "title": "Create product",
            "description": "Create a product and optionally apply its attributes, categories, images, links and stock in the same call.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "sku": { "type": "string" },
                    "type": { "type": "string", "description": "simple, configurable, virtual, downloadable, bundle or booking. Defaults to simple." },
                    "attribute_family_id": { "type": "integer", "default": 1 },
                    "super_attributes": { "type": "array", "items": { "type": "integer" } },
                    "locale": { "type": "string" },
                    "attributes": { "type": "object", "description": "{code: value}." },
                    "categories": { "type": "array", "items": { "type": "integer" } },
                    "images": { "type": "array", "items": { "type": "string" }, "description": "Storage paths, e.g. products/lamp.jpg." },
                    "links": { "type": "object" },
                    "inventories": { "type": "object", "description": "{inventory_source_id: qty}." }
                },
                "required": ["sku"],
                "additionalProperties": false
            }
        },
        {
            "name": "update_product",
            "title": "Update product",
            "description": "Update a product SKU, attributes (per locale), categories, images, related links and stock.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "product_id": { "type": "integer" },
                    "sku": { "type": "string" },
                    "locale": { "type": "string" },
                    "attributes": { "type": "object", "description": "{code: value}." },
                    "categories": { "type": "array", "items": { "type": "integer" } },
                    "images": { "type": "array", "items": { "type": "string" } },
                    "links": { "type": "object", "description": "{related|up_sells|cross_sells: [product_id]}." },
                    "inventories": { "type": "object", "description": "{inventory_source_id: qty}." }
                },
                "required": ["product_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "delete_product",
            "title": "Delete product",
            "description": "Delete a product by id. Destructive: prefer disabling it through attributes/status when possible.",
            "inputSchema": {
                "type": "object",
                "properties": { "product_id": { "type": "integer" } },
                "required": ["product_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "set_product_stock",
            "title": "Set product stock",
            "description": "Set a product's stock for one inventory source.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "product_id": { "type": "integer" },
                    "source_id": { "type": "integer", "default": 1 },
                    "quantity": { "type": "integer", "minimum": 0 }
                },
                "required": ["product_id", "quantity"],
                "additionalProperties": false
            }
        },
        {
            "name": "create_category",
            "title": "Create category",
            "description": "Create a category under a parent, with its translated name and SEO fields.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "parent_id": { "type": "integer", "default": 1 },
                    "locale": { "type": "string", "default": "en" },
                    "position": { "type": "integer" },
                    "status": { "type": "integer", "enum": [0, 1], "default": 1 },
                    "description": { "type": "string" },
                    "meta_title": { "type": "string" },
                    "meta_description": { "type": "string" }
                },
                "required": ["name"],
                "additionalProperties": false
            }
        },
        {
            "name": "update_category",
            "title": "Update category",
            "description": "Update a category's position/status and translated content.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "category_id": { "type": "integer" },
                    "locale": { "type": "string", "default": "en" },
                    "name": { "type": "string" },
                    "position": { "type": "integer" },
                    "status": { "type": "integer", "enum": [0, 1] },
                    "description": { "type": "string" },
                    "meta_title": { "type": "string" },
                    "meta_description": { "type": "string" }
                },
                "required": ["category_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "delete_category",
            "title": "Delete category",
            "description": "Delete a non-root category by id. Destructive.",
            "inputSchema": {
                "type": "object",
                "properties": { "category_id": { "type": "integer" } },
                "required": ["category_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "create_cms_page",
            "title": "Create CMS page",
            "description": "Create a CMS page (title, url key, HTML content and SEO metadata) for a locale.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "page_title": { "type": "string" },
                    "url_key": { "type": "string" },
                    "html_content": { "type": "string" },
                    "locale": { "type": "string", "default": "en" },
                    "meta_title": { "type": "string" },
                    "meta_description": { "type": "string" }
                },
                "required": ["page_title", "url_key"],
                "additionalProperties": false
            }
        },
        {
            "name": "update_cms_page",
            "title": "Update CMS page",
            "description": "Update a CMS page's translated content and metadata.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "page_id": { "type": "integer" },
                    "page_title": { "type": "string" },
                    "url_key": { "type": "string" },
                    "html_content": { "type": "string" },
                    "locale": { "type": "string", "default": "en" },
                    "meta_title": { "type": "string" },
                    "meta_description": { "type": "string" }
                },
                "required": ["page_id", "page_title", "url_key"],
                "additionalProperties": false
            }
        },
        {
            "name": "delete_cms_page",
            "title": "Delete CMS page",
            "description": "Delete a CMS page by id. Destructive.",
            "inputSchema": {
                "type": "object",
                "properties": { "page_id": { "type": "integer" } },
                "required": ["page_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "create_customer",
            "title": "Create customer",
            "description": "Create a customer account from the admin panel (password hashed, email unique).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "first_name": { "type": "string" },
                    "last_name": { "type": "string" },
                    "email": { "type": "string" },
                    "password": { "type": "string", "description": "At least 6 characters." },
                    "phone": { "type": "string" },
                    "customer_group_id": { "type": "integer", "default": 2 },
                    "status": { "type": "integer", "enum": [0, 1], "default": 1 },
                    "subscribed_to_news_letter": { "type": "integer", "enum": [0, 1], "default": 0 }
                },
                "required": ["first_name", "last_name", "email", "password"],
                "additionalProperties": false
            }
        },
        {
            "name": "update_customer",
            "title": "Update customer",
            "description": "Update basic customer profile fields (name, email, phone, group, status). Passwords are never changed here.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "customer_id": { "type": "integer" },
                    "first_name": { "type": "string" },
                    "last_name": { "type": "string" },
                    "email": { "type": "string" },
                    "phone": { "type": "string" },
                    "gender": { "type": "string" },
                    "date_of_birth": { "type": "string" },
                    "customer_group_id": { "type": "integer" },
                    "status": { "type": "integer", "enum": [0, 1] },
                    "subscribed_to_news_letter": { "type": "integer", "enum": [0, 1] }
                },
                "required": ["customer_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "add_order_comment",
            "title": "Add order comment",
            "description": "Append an internal comment to an order, optionally notifying the customer.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "order_id": { "type": "integer" },
                    "comment": { "type": "string" },
                    "customer_notified": { "type": "boolean", "default": false }
                },
                "required": ["order_id", "comment"],
                "additionalProperties": false
            }
        },
        {
            "name": "create_shipment",
            "title": "Create shipment",
            "description": "Create a shipment for an order, shipping all remaining items or the given quantities.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "order_id": { "type": "integer" },
                    "source_id": { "type": "integer", "default": 1 },
                    "items": { "type": "object", "description": "{order_item_id: qty} or {all: qty}." }
                },
                "required": ["order_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "create_refund",
            "title": "Create refund",
            "description": "Refund all refundable items or the given quantities. Stripe-backed payments are refunded through Stripe first.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "order_id": { "type": "integer" },
                    "items": { "type": "object", "description": "{order_item_id: qty} or {all: qty}." },
                    "adjustment_refund": { "type": "number", "default": 0 },
                    "adjustment_fee": { "type": "number", "default": 0 }
                },
                "required": ["order_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "save_configuration",
            "title": "Save configuration",
            "description": "Upsert global core configuration values by code, e.g. general.content.footer.copyright_content.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "values": { "type": "object", "description": "{config_code: value}.", "additionalProperties": true }
                },
                "required": ["values"],
                "additionalProperties": false
            }
        }
    ])
}

async fn list_products(args: &Value) -> ApiResult<Value> {
    let page = arg_i64(args, "page", 1).max(1);
    let per_page = arg_i64(args, "per_page", 20).clamp(1, 100);
    let search = arg_str(args, "query");
    let locale = tool_locale(args).await;
    let mut clauses = vec![
        "`pf`.`status` = 1".to_string(),
        "`pf`.`visible_individually` = 1".to_string(),
        "`pf`.`parent_id` IS NULL".to_string(),
        "`pf`.`name` IS NOT NULL".to_string(),
        "`pf`.`product_id` IN (SELECT `id` FROM `products`)".to_string(),
        "`pf`.`locale` = ?".to_string(),
    ];
    let mut binds: Vec<Value> = vec![Value::String(locale.clone())];
    if !search.is_empty() {
        clauses.push("(`pf`.`name` LIKE ? OR `pf`.`sku` LIKE ?)".to_string());
        binds.push(Value::String(format!("%{search}%")));
        binds.push(Value::String(format!("%{search}%")));
    }
    let where_sql = clauses.join(" AND ");
    let total = db::scalar_i64(
        &format!(
            "SELECT COUNT(DISTINCT `pf`.`product_id`) FROM `product_flat` `pf` WHERE {where_sql}"
        ),
        &binds,
    )
    .await?;
    let mut list_binds = binds;
    list_binds.push(Value::from(per_page));
    list_binds.push(Value::from((page - 1) * per_page));
    let rows = db::select(
        &format!(
            "SELECT DISTINCT `pf`.`product_id` AS `id`, `pf`.`name`, `pf`.`sku`, \
                    `pf`.`type`, `pf`.`price`, `pf`.`url_key`, `pf`.`base_image` \
             FROM `product_flat` `pf` WHERE {where_sql} \
             ORDER BY `pf`.`product_id` DESC LIMIT ? OFFSET ?"
        ),
        &list_binds,
    )
    .await?;
    let data: Vec<Value> = rows
        .into_iter()
        .map(|row| {
            let image = row["base_image"]
                .as_str()
                .map(str::trim)
                .filter(|path| !path.is_empty())
                .map(|path| json!({ "url": format!("/storage/{path}") }));
            json!({
                "id": row["id"],
                "name": row["name"],
                "sku": row["sku"],
                "type": row["type"],
                "price": row["price"],
                "url_key": row["url_key"],
                "base_image": image
            })
        })
        .collect();
    Ok(json!({
        "data": data,
        "meta": { "page": page, "per_page": per_page, "total": total, "locale": locale }
    }))
}

async fn list_orders(args: &Value) -> ApiResult<Value> {
    let page = arg_i64(args, "page", 1).max(1);
    let per_page = arg_i64(args, "per_page", 20).clamp(1, 100);
    let status = arg_str(args, "status");
    let search = arg_str(args, "query");
    let mut clauses: Vec<String> = Vec::new();
    let mut binds: Vec<Value> = Vec::new();
    if !status.is_empty() {
        clauses.push("`status` = ?".to_string());
        binds.push(Value::String(status));
    }
    if !search.is_empty() {
        clauses.push("(`increment_id` LIKE ? OR `customer_email` LIKE ?)".to_string());
        binds.push(Value::String(format!("%{search}%")));
        binds.push(Value::String(format!("%{search}%")));
    }
    let where_sql = if clauses.is_empty() {
        "1 = 1".to_string()
    } else {
        clauses.join(" AND ")
    };
    let total = db::scalar_i64(
        &format!("SELECT COUNT(*) FROM `orders` WHERE {where_sql}"),
        &binds,
    )
    .await?;
    let mut list_binds = binds;
    list_binds.push(Value::from(per_page));
    list_binds.push(Value::from((page - 1) * per_page));
    let rows = db::select(
        &format!(
            "SELECT `id`, `increment_id`, `status`, `payment_status`, `customer_email`, \
                    `customer_first_name`, `customer_last_name`, `base_grand_total`, \
                    `created_at` FROM `orders` WHERE {where_sql} \
             ORDER BY `id` DESC LIMIT ? OFFSET ?"
        ),
        &list_binds,
    )
    .await?;
    Ok(json!({
        "data": rows,
        "meta": { "page": page, "per_page": per_page, "total": total }
    }))
}

async fn list_customers(args: &Value) -> ApiResult<Value> {
    let page = arg_i64(args, "page", 1).max(1);
    let per_page = arg_i64(args, "per_page", 20).clamp(1, 100);
    let search = arg_str(args, "query");
    let mut clauses: Vec<String> = Vec::new();
    let mut binds: Vec<Value> = Vec::new();
    if !search.is_empty() {
        clauses.push(
            "(`first_name` LIKE ? OR `last_name` LIKE ? OR `email` LIKE ?)".to_string(),
        );
        binds.push(Value::String(format!("%{search}%")));
        binds.push(Value::String(format!("%{search}%")));
        binds.push(Value::String(format!("%{search}%")));
    }
    let where_sql = if clauses.is_empty() {
        "1 = 1".to_string()
    } else {
        clauses.join(" AND ")
    };
    let total = db::scalar_i64(
        &format!("SELECT COUNT(*) FROM `customers` WHERE {where_sql}"),
        &binds,
    )
    .await?;
    let mut list_binds = binds;
    list_binds.push(Value::from(per_page));
    list_binds.push(Value::from((page - 1) * per_page));
    let rows = db::select(
        &format!(
            "SELECT `id`, `first_name`, `last_name`, `email`, `status`, \
                    `customer_group_id`, `created_at` FROM `customers` \
             WHERE {where_sql} ORDER BY `id` DESC LIMIT ? OFFSET ?"
        ),
        &list_binds,
    )
    .await?;
    Ok(json!({
        "data": rows,
        "meta": { "page": page, "per_page": per_page, "total": total }
    }))
}

async fn list_transactions(order_id: i64) -> ApiResult<Value> {
    if order_id <= 0 {
        return Err(ApiError::bad_request("order_id is required."));
    }
    let rows = db::select(
        "SELECT * FROM `order_transactions` WHERE `order_id` = ? ORDER BY `id` DESC",
        &[Value::from(order_id)],
    )
    .await?;
    let data: Vec<Value> = rows
        .into_iter()
        .map(|mut row| {
            parse_json_field(&mut row, "data");
            Value::Object(row)
        })
        .collect();
    Ok(json!({ "order_id": order_id, "data": data }))
}

async fn list_refunds(order_id: i64) -> ApiResult<Value> {
    let rows = if order_id > 0 {
        db::select(
            "SELECT * FROM `refunds` WHERE `order_id` = ? ORDER BY `id` DESC",
            &[Value::from(order_id)],
        )
        .await?
    } else {
        db::select("SELECT * FROM `refunds` ORDER BY `id` DESC LIMIT 100", &[]).await?
    };
    Ok(json!({ "data": rows }))
}

async fn sales_summary(args: &Value) -> ApiResult<Value> {
    let from = arg_str(args, "from");
    let to = arg_str(args, "to");
    let mut clauses: Vec<String> = Vec::new();
    let mut binds: Vec<Value> = Vec::new();
    if !from.is_empty() {
        clauses.push("`created_at` >= ?".to_string());
        binds.push(Value::String(format!("{from} 00:00:00")));
    }
    if !to.is_empty() {
        clauses.push("`created_at` <= ?".to_string());
        binds.push(Value::String(format!("{to} 23:59:59")));
    }
    let where_sql = if clauses.is_empty() {
        "1 = 1".to_string()
    } else {
        clauses.join(" AND ")
    };
    let row = db::select_one(
        &format!(
            "SELECT COUNT(*) AS `orders`, \
                    COALESCE(SUM(`base_grand_total`), 0) AS `grand_total`, \
                    COALESCE(SUM(`base_grand_total_invoiced`), 0) AS `invoiced`, \
                    COALESCE(SUM(`base_grand_total_refunded`), 0) AS `refunded` \
             FROM `orders` WHERE {where_sql}"
        ),
        &binds,
    )
    .await?
    .unwrap_or_else(db::empty_row);
    Ok(json!({
        "from": from,
        "to": to,
        "orders": row["orders"],
        "grand_total": row["grand_total"],
        "invoiced": row["invoiced"],
        "refunded": row["refunded"]
    }))
}

// ---------------------------------------------------------------------------
// Catalog reads
// ---------------------------------------------------------------------------

async fn list_categories(args: &Value) -> ApiResult<Value> {
    let locale = tool_locale(args).await;
    let rows = db::select(
        "SELECT `c`.`id`, `c`.`parent_id`, `c`.`position`, `c`.`status`, `c`.`display_mode`, \
                `ct`.`name`, `ct`.`slug`, `ct`.`url_path`, `ct`.`description` \
         FROM `categories` `c` \
         LEFT JOIN `category_translations` `ct` ON `ct`.`category_id` = `c`.`id` AND `ct`.`locale` = ? \
         ORDER BY `c`.`_lft`, `c`.`id`",
        &[Value::String(locale.clone())],
    )
    .await?;
    Ok(json!({ "locale": locale, "data": rows }))
}

async fn get_category(category_id: i64) -> ApiResult<Value> {
    let category = db::find_by_id("categories", category_id)
        .await?
        .ok_or_else(|| ApiError::not_found("Category not found."))?;
    let translations = db::select(
        "SELECT * FROM `category_translations` WHERE `category_id` = ? ORDER BY `locale`",
        &[Value::from(category_id)],
    )
    .await?;
    Ok(json!({
        "category": category,
        "translations": translations
    }))
}

async fn list_attribute_families() -> ApiResult<Value> {
    let rows = db::select(
        "SELECT `id`, `code`, `name`, `status`, `is_user_defined` FROM `attribute_families` ORDER BY `id`",
        &[],
    )
    .await?;
    Ok(json!({ "data": rows }))
}

async fn list_attributes() -> ApiResult<Value> {
    let rows = db::select(
        "SELECT `id`, `code`, `admin_name`, `type`, `swatch_type`, `is_required`, \
                `is_unique`, `is_filterable`, `is_configurable`, `value_per_locale`, \
                `value_per_channel`, `default_value` \
         FROM `attributes` ORDER BY `id`",
        &[],
    )
    .await?;
    Ok(json!({ "data": rows }))
}

async fn get_customer(customer_id: i64) -> ApiResult<Value> {
    let mut customer = db::find_by_id("customers", customer_id)
        .await?
        .ok_or_else(|| ApiError::not_found("Customer not found."))?;
    for key in ["password", "api_token", "token", "remember_token"] {
        customer.remove(key);
    }
    let orders = db::select(
        "SELECT `id`, `increment_id`, `status`, `base_grand_total`, `created_at` \
         FROM `orders` WHERE `customer_id` = ? ORDER BY `id` DESC LIMIT 10",
        &[Value::from(customer_id)],
    )
    .await?;
    let addresses = db::select(
        "SELECT * FROM `addresses` WHERE `customer_id` = ? AND `address_type` = 'customer_address' ORDER BY `id` DESC",
        &[Value::from(customer_id)],
    )
    .await?;
    let reviews = db::select(
        "SELECT `id`, `title`, `rating`, `status`, `product_id`, `created_at` \
         FROM `product_reviews` WHERE `customer_id` = ? ORDER BY `id` DESC LIMIT 10",
        &[Value::from(customer_id)],
    )
    .await?;
    let wishlist_count = db::scalar_i64(
        "SELECT COUNT(*) FROM `wishlist_items` WHERE `customer_id` = ?",
        &[Value::from(customer_id)],
    )
    .await
    .unwrap_or(0);
    Ok(json!({
        "customer": customer,
        "orders": orders,
        "addresses": addresses,
        "reviews": reviews,
        "wishlist_count": wishlist_count
    }))
}

// ---------------------------------------------------------------------------
// Sales reads
// ---------------------------------------------------------------------------

async fn list_invoices(args: &Value) -> ApiResult<Value> {
    let order_id = arg_i64(args, "order_id", 0);
    let rows = if order_id > 0 {
        db::select(
            "SELECT `invoices`.*, `orders`.`increment_id` AS `order_increment_id`, \
                    `orders`.`customer_email` FROM `invoices` \
             LEFT JOIN `orders` ON `orders`.`id` = `invoices`.`order_id` \
             WHERE `invoices`.`order_id` = ? ORDER BY `invoices`.`id` DESC",
            &[Value::from(order_id)],
        )
        .await?
    } else {
        db::select(
            "SELECT `invoices`.*, `orders`.`increment_id` AS `order_increment_id`, \
                    `orders`.`customer_email` FROM `invoices` \
             LEFT JOIN `orders` ON `orders`.`id` = `invoices`.`order_id` \
             ORDER BY `invoices`.`id` DESC LIMIT 100",
            &[],
        )
        .await?
    };
    Ok(json!({ "data": rows }))
}

async fn get_invoice(invoice_id: i64) -> ApiResult<Value> {
    let invoice = db::find_by_id("invoices", invoice_id)
        .await?
        .ok_or_else(|| ApiError::not_found("Invoice not found."))?;
    let items = db::select(
        "SELECT * FROM `invoice_items` WHERE `invoice_id` = ? ORDER BY `id`",
        &[Value::from(invoice_id)],
    )
    .await?;
    Ok(json!({ "invoice": invoice, "items": items }))
}

async fn list_shipments(args: &Value) -> ApiResult<Value> {
    let order_id = arg_i64(args, "order_id", 0);
    let rows = if order_id > 0 {
        db::select(
            "SELECT `shipments`.*, `orders`.`increment_id` AS `order_increment_id` \
             FROM `shipments` LEFT JOIN `orders` ON `orders`.`id` = `shipments`.`order_id` \
             WHERE `shipments`.`order_id` = ? ORDER BY `shipments`.`id` DESC",
            &[Value::from(order_id)],
        )
        .await?
    } else {
        db::select(
            "SELECT `shipments`.*, `orders`.`increment_id` AS `order_increment_id` \
             FROM `shipments` LEFT JOIN `orders` ON `orders`.`id` = `shipments`.`order_id` \
             ORDER BY `shipments`.`id` DESC LIMIT 100",
            &[],
        )
        .await?
    };
    Ok(json!({ "data": rows }))
}

async fn get_shipment(shipment_id: i64) -> ApiResult<Value> {
    let shipment = db::find_by_id("shipments", shipment_id)
        .await?
        .ok_or_else(|| ApiError::not_found("Shipment not found."))?;
    let items = db::select(
        "SELECT * FROM `shipment_items` WHERE `shipment_id` = ? ORDER BY `id`",
        &[Value::from(shipment_id)],
    )
    .await?;
    Ok(json!({ "shipment": shipment, "items": items }))
}

// ---------------------------------------------------------------------------
// Marketing/content reads
// ---------------------------------------------------------------------------

async fn list_cart_rules() -> ApiResult<Value> {
    let rows = db::select(
        "SELECT `id`, `name`, `description`, `status`, `coupon_type`, `action_type`, \
                `discount_amount`, `starts_from`, `ends_till`, `times_used`, `sort_order` \
         FROM `cart_rules` ORDER BY `id` DESC",
        &[],
    )
    .await?;
    Ok(json!({ "data": rows }))
}

async fn get_cart_rule(rule_id: i64) -> ApiResult<Value> {
    let mut rule = db::find_by_id("cart_rules", rule_id)
        .await?
        .ok_or_else(|| ApiError::not_found("Cart rule not found."))?;
    parse_json_field(&mut rule, "conditions");
    let translations = db::select(
        "SELECT * FROM `cart_rule_translations` WHERE `cart_rule_id` = ? ORDER BY `locale`",
        &[Value::from(rule_id)],
    )
    .await?;
    let coupons = db::select(
        "SELECT `id`, `code`, `usage_limit`, `usage_per_customer`, `times_used`, `expired_at` \
         FROM `cart_rule_coupons` WHERE `cart_rule_id` = ? ORDER BY `id`",
        &[Value::from(rule_id)],
    )
    .await?;
    let channels = db::select(
        "SELECT `channel_id` FROM `cart_rule_channels` WHERE `cart_rule_id` = ?",
        &[Value::from(rule_id)],
    )
    .await?;
    Ok(json!({
        "rule": rule,
        "translations": translations,
        "coupons": coupons,
        "channels": channels
    }))
}

async fn list_catalog_rules() -> ApiResult<Value> {
    let rows = db::select(
        "SELECT `id`, `name`, `description`, `status`, `action_type`, `discount_amount`, \
                `starts_from`, `ends_till`, `sort_order` FROM `catalog_rules` ORDER BY `id` DESC",
        &[],
    )
    .await?;
    Ok(json!({ "data": rows }))
}

async fn get_catalog_rule(rule_id: i64) -> ApiResult<Value> {
    let mut rule = db::find_by_id("catalog_rules", rule_id)
        .await?
        .ok_or_else(|| ApiError::not_found("Catalog rule not found."))?;
    parse_json_field(&mut rule, "conditions");
    let channels = db::select(
        "SELECT `channel_id` FROM `catalog_rule_channels` WHERE `catalog_rule_id` = ?",
        &[Value::from(rule_id)],
    )
    .await?;
    let products = db::select(
        "SELECT `product_id`, `action_type`, `discount_amount`, `starts_from`, `ends_till` \
         FROM `catalog_rule_products` WHERE `catalog_rule_id` = ? ORDER BY `id` LIMIT 200",
        &[Value::from(rule_id)],
    )
    .await?;
    Ok(json!({ "rule": rule, "channels": channels, "products": products }))
}

async fn list_cms_pages(args: &Value) -> ApiResult<Value> {
    let locale = tool_locale(args).await;
    let rows = db::select(
        "SELECT `cp`.`id`, `cp`.`layout`, `cp`.`created_at`, `cp`.`updated_at`, \
                `ct`.`locale`, `ct`.`page_title`, `ct`.`url_key` \
         FROM `cms_pages` `cp` \
         LEFT JOIN `cms_page_translations` `ct` ON `ct`.`cms_page_id` = `cp`.`id` AND `ct`.`locale` = ? \
         ORDER BY `cp`.`id` DESC",
        &[Value::String(locale.clone())],
    )
    .await?;
    Ok(json!({ "locale": locale, "data": rows }))
}

async fn get_cms_page(page_id: i64) -> ApiResult<Value> {
    let page = db::find_by_id("cms_pages", page_id)
        .await?
        .ok_or_else(|| ApiError::not_found("Page not found."))?;
    let translations = db::select(
        "SELECT * FROM `cms_page_translations` WHERE `cms_page_id` = ? ORDER BY `locale`",
        &[Value::from(page_id)],
    )
    .await?;
    let channels = db::select(
        "SELECT `channel_id` FROM `cms_page_channels` WHERE `cms_page_id` = ?",
        &[Value::from(page_id)],
    )
    .await?;
    Ok(json!({ "page": page, "translations": translations, "channels": channels }))
}

// ---------------------------------------------------------------------------
// Store configuration reads
// ---------------------------------------------------------------------------

async fn list_channels(args: &Value) -> ApiResult<Value> {
    let locale = match args["locale"].as_str() {
        Some(locale) => locale.to_string(),
        None => core::default_locale_code().await,
    };
    let rows = db::select(
        "SELECT `c`.`id`, `c`.`code`, `c`.`timezone`, `c`.`theme`, `c`.`hostname`, \
                `c`.`logo`, `c`.`favicon`, `c`.`root_category_id`, `c`.`default_locale_id`, \
                `c`.`base_currency_id`, `ct`.`name`, `ct`.`description` \
         FROM `channels` `c` \
         LEFT JOIN `channel_translations` `ct` ON `ct`.`channel_id` = `c`.`id` AND `ct`.`locale` = ? \
         ORDER BY `c`.`id`",
        &[Value::String(locale.clone())],
    )
    .await?;
    Ok(json!({ "locale": locale, "data": rows }))
}

async fn list_locales() -> ApiResult<Value> {
    let rows = db::select(
        "SELECT `id`, `code`, `name`, `direction` FROM `locales` ORDER BY `id`",
        &[],
    )
    .await?;
    Ok(json!({ "data": rows }))
}

async fn list_currencies() -> ApiResult<Value> {
    let rows = db::select(
        "SELECT `id`, `code`, `name`, `symbol`, `decimal` FROM `currencies` ORDER BY `id`",
        &[],
    )
    .await?;
    Ok(json!({ "data": rows }))
}

async fn list_tax_rates() -> ApiResult<Value> {
    let rows = db::select("SELECT * FROM `tax_rates` ORDER BY `id`", &[]).await?;
    Ok(json!({ "data": rows }))
}

async fn list_inventory_sources() -> ApiResult<Value> {
    let rows = db::select(
        "SELECT `id`, `code`, `name`, `description`, `country`, `state`, `city`, \
                `priority`, `status` FROM `inventory_sources` ORDER BY `id`",
        &[],
    )
    .await?;
    Ok(json!({ "data": rows }))
}

async fn list_reviews(args: &Value) -> ApiResult<Value> {
    let page = arg_i64(args, "page", 1).max(1);
    let per_page = arg_i64(args, "per_page", 20).clamp(1, 100);
    let status = arg_str(args, "status");
    let product_id = arg_i64(args, "product_id", 0);
    let mut clauses: Vec<String> = Vec::new();
    let mut binds: Vec<Value> = Vec::new();
    if !status.is_empty() {
        clauses.push("`status` = ?".to_string());
        binds.push(Value::String(status));
    }
    if product_id > 0 {
        clauses.push("`product_id` = ?".to_string());
        binds.push(Value::from(product_id));
    }
    let where_sql = if clauses.is_empty() {
        "1 = 1".to_string()
    } else {
        clauses.join(" AND ")
    };
    let total = db::scalar_i64(
        &format!("SELECT COUNT(*) FROM `product_reviews` WHERE {where_sql}"),
        &binds,
    )
    .await?;
    let mut list_binds = binds;
    list_binds.push(Value::from(per_page));
    list_binds.push(Value::from((page - 1) * per_page));
    let rows = db::select(
        &format!(
            "SELECT `id`, `name`, `title`, `rating`, `comment`, `status`, `product_id`, \
                    `customer_id`, `created_at` FROM `product_reviews` WHERE {where_sql} \
             ORDER BY `id` DESC LIMIT ? OFFSET ?"
        ),
        &list_binds,
    )
    .await?;
    Ok(json!({
        "data": rows,
        "meta": { "page": page, "per_page": per_page, "total": total }
    }))
}

async fn low_stock_products(args: &Value) -> ApiResult<Value> {
    let threshold = arg_i64(args, "threshold", 5).max(0);
    let per_page = arg_i64(args, "per_page", 50).clamp(1, 200);
    let locale = tool_locale(args).await;
    let rows = db::select(
        "SELECT `pf`.`product_id` AS `id`, MIN(`pf`.`name`) AS `name`, MIN(`pf`.`sku`) AS `sku`, \
                MIN(`pf`.`type`) AS `type`, MIN(`pf`.`quantity`) AS `quantity`, \
                MIN(`pf`.`base_image`) AS `base_image` \
         FROM `product_flat` `pf` \
         WHERE `pf`.`parent_id` IS NULL AND `pf`.`status` = 1 \
               AND `pf`.`name` IS NOT NULL AND `pf`.`locale` = ? \
               AND `pf`.`quantity` <= ? \
         GROUP BY `pf`.`product_id` ORDER BY `quantity` ASC, `pf`.`product_id` DESC LIMIT ?",
        &[Value::String(locale.clone()), Value::from(threshold), Value::from(per_page)],
    )
    .await?;
    Ok(json!({ "threshold": threshold, "locale": locale, "data": rows }))
}

async fn get_product_stock(product_id: i64) -> ApiResult<Value> {
    if product_id <= 0 {
        return Err(ApiError::bad_request("product_id is required."));
    }
    let sources = db::select(
        "SELECT `pi`.`id`, `pi`.`inventory_source_id`, `pi`.`qty`, \
                `isrc`.`code` AS `source_code`, `isrc`.`name` AS `source_name` \
         FROM `product_inventories` `pi` \
         LEFT JOIN `inventory_sources` `isrc` ON `isrc`.`id` = `pi`.`inventory_source_id` \
         WHERE `pi`.`product_id` = ? ORDER BY `pi`.`inventory_source_id`",
        &[Value::from(product_id)],
    )
    .await?;
    let total: i64 = db::scalar_i64(
        "SELECT COALESCE(SUM(`qty`), 0) FROM `product_inventories` WHERE `product_id` = ?",
        &[Value::from(product_id)],
    )
    .await
    .unwrap_or(0);
    Ok(json!({ "product_id": product_id, "total": total, "sources": sources }))
}

// ---------------------------------------------------------------------------
// Admin writes
// ---------------------------------------------------------------------------

async fn create_product(args: &Value) -> ApiResult<Value> {
    let mut args = args.clone();
    coerce_boolean_attributes(&mut args);
    let product_id = crate::support::admin_crud::create_product(&args).await?;
    let product = products::detail(product_id).await;
    Ok(json!({ "product_id": product_id, "product": product }))
}

async fn update_product(args: &Value) -> ApiResult<Value> {
    let product_id = arg_i64(args, "product_id", 0);
    if product_id <= 0 {
        return Err(ApiError::bad_request("product_id is required."));
    }
    let mut args = args.clone();
    coerce_boolean_attributes(&mut args);
    crate::support::admin_crud::update_product(product_id, &args).await?;
    Ok(json!({
        "product_id": product_id,
        "product": products::detail(product_id).await
    }))
}

async fn delete_product(args: &Value) -> ApiResult<Value> {
    let product_id = arg_i64(args, "product_id", 0);
    if product_id <= 0 {
        return Err(ApiError::bad_request("product_id is required."));
    }
    crate::support::admin_crud::delete_product(product_id).await?;
    Ok(json!({ "product_id": product_id, "deleted": true }))
}

async fn set_product_stock(args: &Value) -> ApiResult<Value> {
    let product_id = arg_i64(args, "product_id", 0);
    if product_id <= 0 {
        return Err(ApiError::bad_request("product_id is required."));
    }
    if args["quantity"].as_i64().is_none() {
        return Err(ApiError::bad_request("quantity is required."));
    }
    let source_id = arg_i64(args, "source_id", 1);
    let quantity = arg_i64(args, "quantity", 0).max(0);
    crate::support::admin_crud::update_product(
        product_id,
        &json!({ "inventories": { source_id.to_string(): quantity } }),
    )
    .await?;
    get_product_stock(product_id).await
}

async fn create_category(args: &Value) -> ApiResult<Value> {
    let category_id = crate::support::admin_crud::create_category(args).await?;
    Ok(json!({ "category_id": category_id }))
}

async fn update_category(args: &Value) -> ApiResult<Value> {
    let category_id = arg_i64(args, "category_id", 0);
    if category_id <= 0 {
        return Err(ApiError::bad_request("category_id is required."));
    }
    let locale = match args["locale"].as_str() {
        Some(locale) => locale.to_string(),
        None => core::default_locale_code().await,
    };
    crate::support::admin_crud::update_category(category_id, &locale, args).await?;
    // Devolver el estado actualizado (issue #44): el agente verifica el
    // resultado sin encadenar una segunda llamada.
    let updated = get_category(category_id).await?;
    Ok(json!({ "category_id": category_id, "category": updated }))
}

async fn delete_category(args: &Value) -> ApiResult<Value> {
    let category_id = arg_i64(args, "category_id", 0);
    if category_id <= 0 {
        return Err(ApiError::bad_request("category_id is required."));
    }
    crate::support::admin_crud::delete_category(category_id).await?;
    Ok(json!({ "category_id": category_id, "deleted": true }))
}

async fn create_cms_page(args: &Value) -> ApiResult<Value> {
    let page_id = crate::support::admin_crud::create_cms_page(args).await?;
    Ok(json!({ "page_id": page_id }))
}

async fn update_cms_page(args: &Value) -> ApiResult<Value> {
    let page_id = arg_i64(args, "page_id", 0);
    if page_id <= 0 {
        return Err(ApiError::bad_request("page_id is required."));
    }
    crate::support::admin_crud::update_cms_page(page_id, args).await?;
    Ok(json!({ "page_id": page_id }))
}

async fn delete_cms_page(args: &Value) -> ApiResult<Value> {
    let page_id = arg_i64(args, "page_id", 0);
    if page_id <= 0 {
        return Err(ApiError::bad_request("page_id is required."));
    }
    crate::support::admin_crud::delete_cms_page(page_id).await?;
    Ok(json!({ "page_id": page_id, "deleted": true }))
}

async fn create_customer(args: &Value) -> ApiResult<Value> {
    let customer_id = crate::support::admin_crud::create_customer(args).await?;
    Ok(json!({ "customer_id": customer_id }))
}

async fn update_customer(args: &Value) -> ApiResult<Value> {
    let customer_id = arg_i64(args, "customer_id", 0);
    if customer_id <= 0 {
        return Err(ApiError::bad_request("customer_id is required."));
    }
    let allowed = [
        "first_name",
        "last_name",
        "email",
        "phone",
        "gender",
        "date_of_birth",
        "customer_group_id",
        "status",
        "subscribed_to_news_letter",
    ];
    let mut payload = larust_support::serde_json::Map::new();
    for key in allowed {
        if !args[key].is_null() {
            payload.insert(key.to_string(), args[key].clone());
        }
    }
    crate::support::admin_crud::update_customer(customer_id, &Value::Object(payload)).await?;
    Ok(json!({ "customer_id": customer_id }))
}

async fn add_order_comment(args: &Value, admin_id: i64) -> ApiResult<Value> {
    let order_id = arg_i64(args, "order_id", 0);
    if order_id <= 0 {
        return Err(ApiError::bad_request("order_id is required."));
    }
    let comment = arg_str(args, "comment");
    let comment_id = crate::support::admin_crud::add_order_comment(
        order_id,
        admin_id,
        &comment,
        args["customer_notified"].as_bool().unwrap_or(false),
    )
    .await?;
    Ok(json!({ "order_id": order_id, "comment_id": comment_id }))
}

async fn create_shipment_tool(args: &Value) -> ApiResult<Value> {
    let order_id = arg_i64(args, "order_id", 0);
    if order_id <= 0 {
        return Err(ApiError::bad_request("order_id is required."));
    }
    let source_id = arg_i64(args, "source_id", 1);
    let requested = args["items"].as_object().cloned().unwrap_or_default();
    let shipment = sales::create_shipment(order_id, source_id, &requested).await?;
    Ok(json!({ "shipment": shipment }))
}

async fn create_refund_tool(args: &Value) -> ApiResult<Value> {
    let order_id = arg_i64(args, "order_id", 0);
    if order_id <= 0 {
        return Err(ApiError::bad_request("order_id is required."));
    }
    let refund = crate::support::admin_crud::create_refund(order_id, args).await?;
    Ok(json!({ "refund": refund }))
}

async fn save_configuration(args: &Value) -> ApiResult<Value> {
    let Some(values) = args["values"].as_object() else {
        return Err(ApiError::bad_request("values is required."));
    };
    crate::support::admin_crud::save_configuration(values).await?;
    Ok(json!({ "saved": values.len() }))
}

/// Executes an MCP tool. Unknown names are rejected before reaching this
/// function by the controller (JSON-RPC `-32602`), so a missing match here is
/// also a bad request.
pub async fn call_tool(name: &str, args: &Value, admin_id: i64) -> ApiResult<Value> {
    match name {
        "list_products" => list_products(args).await,
        "get_product" => {
            let product_id = arg_i64(args, "product_id", 0);
            products::detail(product_id)
                .await
                .ok_or_else(|| ApiError::not_found("Product not found."))
        }
        "list_orders" => list_orders(args).await,
        "get_order" => sales::order_resource(arg_i64(args, "order_id", 0)).await,
        "create_invoice" => {
            let invoice = sales::create_invoice(arg_i64(args, "order_id", 0)).await?;
            Ok(json!({ "invoice": invoice }))
        }
        "cancel_order" => {
            let order_id = arg_i64(args, "order_id", 0);
            sales::cancel_order(order_id).await?;
            Ok(json!({ "order_id": order_id, "status": "canceled" }))
        }
        "list_customers" => list_customers(args).await,
        "list_transactions" => list_transactions(arg_i64(args, "order_id", 0)).await,
        "list_refunds" => list_refunds(arg_i64(args, "order_id", 0)).await,
        "sales_summary" => sales_summary(args).await,
        "list_categories" => list_categories(args).await,
        "get_category" => get_category(arg_i64(args, "category_id", 0)).await,
        "list_attribute_families" => list_attribute_families().await,
        "list_attributes" => list_attributes().await,
        "get_customer" => get_customer(arg_i64(args, "customer_id", 0)).await,
        "list_invoices" => list_invoices(args).await,
        "get_invoice" => get_invoice(arg_i64(args, "invoice_id", 0)).await,
        "list_shipments" => list_shipments(args).await,
        "get_shipment" => get_shipment(arg_i64(args, "shipment_id", 0)).await,
        "list_cart_rules" => list_cart_rules().await,
        "get_cart_rule" => get_cart_rule(arg_i64(args, "rule_id", 0)).await,
        "create_cart_rule" => create_cart_rule(args).await,
        "update_cart_rule" => update_cart_rule(args).await,
        "delete_cart_rule" => delete_cart_rule(arg_i64(args, "rule_id", 0)).await,
        "list_catalog_rules" => list_catalog_rules().await,
        "get_catalog_rule" => get_catalog_rule(arg_i64(args, "rule_id", 0)).await,
        "create_catalog_rule" => create_catalog_rule(args).await,
        "update_catalog_rule" => update_catalog_rule(args).await,
        "delete_catalog_rule" => delete_catalog_rule(arg_i64(args, "rule_id", 0)).await,
        "list_cms_pages" => list_cms_pages(args).await,
        "get_cms_page" => get_cms_page(arg_i64(args, "page_id", 0)).await,
        "list_channels" => list_channels(args).await,
        "list_locales" => list_locales().await,
        "list_currencies" => list_currencies().await,
        "list_tax_rates" => list_tax_rates().await,
        "list_inventory_sources" => list_inventory_sources().await,
        "list_reviews" => list_reviews(args).await,
        "low_stock_products" => low_stock_products(args).await,
        "get_product_stock" => get_product_stock(arg_i64(args, "product_id", 0)).await,
        "create_product" => create_product(args).await,
        "update_product" => update_product(args).await,
        "delete_product" => delete_product(args).await,
        "set_product_stock" => set_product_stock(args).await,
        "create_category" => create_category(args).await,
        "update_category" => update_category(args).await,
        "delete_category" => delete_category(args).await,
        "create_cms_page" => create_cms_page(args).await,
        "update_cms_page" => update_cms_page(args).await,
        "delete_cms_page" => delete_cms_page(args).await,
        "create_customer" => create_customer(args).await,
        "update_customer" => update_customer(args).await,
        "add_order_comment" => add_order_comment(args, admin_id).await,
        "create_shipment" => create_shipment_tool(args).await,
        "create_refund" => create_refund_tool(args).await,
        "save_configuration" => save_configuration(args).await,
        other => Err(ApiError::bad_request(format!("Unknown MCP tool: {other}"))),
    }
}

// ---------------------------------------------------------------------------
// Public MCP: storefront/catalog browsing for AI agents. No JWT required.
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct PublicContext {
    pub base_url: String,
    pub channel_id: i64,
    pub locale: String,
    pub currency: String,
    pub store_name: String,
}

pub fn public_tools() -> Value {
    json!([
        {
            "name": "get_store_info",
            "title": "Get store information",
            "description": "Return the store name, base URL, locales, currencies, navigation links and discovery resources (llms.txt, AI catalog, OpenAPI, public MCP).",
            "inputSchema": { "type": "object", "additionalProperties": false }
        },
        {
            "name": "list_categories",
            "title": "List categories",
            "description": "Return the visible category tree with names, slugs, URLs and nested children.",
            "inputSchema": { "type": "object", "additionalProperties": false }
        },
        {
            "name": "get_category",
            "title": "Get category",
            "description": "Return a category and its first visible products.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "category_id": { "type": "integer" },
                    "locale": { "type": "string", "description": "Locale code; must be one of the store locales, defaults to the channel default." }
                },
                "required": ["category_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "search_products",
            "title": "Search products",
            "description": "Search the public catalog by text, category, price and sort order. Returns product cards with prices, images and storefront URLs.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Search by product name or SKU." },
                    "category_id": { "type": "integer" },
                    "locale": { "type": "string", "description": "Locale code; must be one of the store locales, defaults to the channel default." },
                    "sort": {
                        "type": "string",
                        "enum": ["newest", "price_asc", "price_desc", "name_asc", "name_desc"]
                    },
                    "page": { "type": "integer", "minimum": 1, "default": 1 },
                    "per_page": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "get_product",
            "title": "Get product",
            "description": "Return a full public product resource by id, URL key or SKU, including variants, attributes and responsive images.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "product_id": { "type": "integer" },
                    "url_key": { "type": "string" },
                    "sku": { "type": "string" },
                    "locale": { "type": "string", "description": "Locale code; must be one of the store locales, defaults to the channel default." }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "get_product_reviews",
            "title": "Get product reviews",
            "description": "Return approved customer reviews for a product.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "product_id": { "type": "integer" },
                    "page": { "type": "integer", "minimum": 1, "default": 1 },
                    "per_page": { "type": "integer", "minimum": 1, "maximum": 50, "default": 10 }
                },
                "required": ["product_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "get_cms_page",
            "title": "Get CMS page",
            "description": "Return a public CMS page by URL key (for example terms-of-use or privacy-policy).",
            "inputSchema": {
                "type": "object",
                "properties": { "url_key": { "type": "string" } },
                "required": ["url_key"],
                "additionalProperties": false
            }
        },
        {
            "name": "get_home",
            "title": "Get home content",
            "description": "Return the configured home sections: hero slides, category carousels, product carousels, banners and services content.",
            "inputSchema": { "type": "object", "additionalProperties": false }
        },
        {
            "name": "get_site_guide",
            "title": "Get site guide",
            "description": "Return the navigation/discovery resources available to AI agents, including llms.txt, AI catalog, OpenAPI and MCP endpoints.",
            "inputSchema": { "type": "object", "additionalProperties": false }
        }
    ])
}

fn absolute_url(value: &str, base: &str) -> String {
    if value.starts_with("http://") || value.starts_with("https://") {
        value.to_string()
    } else if value.starts_with('/') {
        format!("{base}{value}")
    } else {
        format!("{base}/{value}")
    }
}

fn absolutize_srcset(value: &str, base: &str) -> String {
    value
        .split(", ")
        .filter_map(|candidate| {
            let mut parts = candidate.split_whitespace();
            let url = parts.next()?;
            let descriptor = parts.collect::<Vec<_>>().join(" ");
            Some(format!("{} {}", absolute_url(url, base), descriptor).trim().to_string())
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn absolutize_image_map(map: &mut larust_support::serde_json::Map<String, Value>, base: &str) {
    if let Some(url) = map.get("url").and_then(Value::as_str) {
        map.insert("url".into(), json!(absolute_url(url, base)));
    }
    if let Some(srcset) = map.get("srcset").and_then(Value::as_str) {
        map.insert("srcset".into(), json!(absolutize_srcset(srcset, base)));
    }
    if let Some(srcset) = map.get("avif_srcset").and_then(Value::as_str) {
        map.insert(
            "avif_srcset".into(),
            json!(absolutize_srcset(srcset, base)),
        );
    }
}

fn absolutize_product(mut product: Value, base: &str) -> Value {
    if let Some(object) = product.as_object_mut() {
        let id = object.get("id").cloned().unwrap_or(Value::Null);
        let url_key = object
            .get("url_key")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let path = if url_key.is_empty() {
            format!("/product/{id}")
        } else {
            format!("/product/{url_key}")
        };
        object.insert("url".into(), json!(absolute_url(&path, base)));
        object.insert(
            "api_url".into(),
            json!(format!("{base}/api/products/{id}")),
        );
        if let Some(image) = object.get_mut("base_image").and_then(Value::as_object_mut) {
            absolutize_image_map(image, base);
        }
        if let Some(images) = object.get_mut("images").and_then(Value::as_array_mut) {
            for image in images {
                if let Some(map) = image.as_object_mut() {
                    absolutize_image_map(map, base);
                }
            }
        }
    }
    product
}

async fn public_store_info(ctx: &PublicContext) -> ApiResult<Value> {
    let locales = db::select(
        "SELECT `l`.`code`, `l`.`name`, `l`.`direction` FROM `channel_locales` `cl` \
         INNER JOIN `locales` `l` ON `l`.`id` = `cl`.`locale_id` \
         WHERE `cl`.`channel_id` = ? ORDER BY `l`.`id`",
        &[Value::from(ctx.channel_id)],
    )
    .await
    .unwrap_or_default();
    let currencies = db::select(
        "SELECT `c`.`code`, `c`.`name`, `c`.`symbol` FROM `channel_currencies` `cc` \
         INNER JOIN `currencies` `c` ON `c`.`id` = `cc`.`currency_id` \
         WHERE `cc`.`channel_id` = ? ORDER BY `c`.`id`",
        &[Value::from(ctx.channel_id)],
    )
    .await
    .unwrap_or_default();

    Ok(json!({
        "name": ctx.store_name,
        "url": ctx.base_url,
        "base_url": ctx.base_url,
        "locale": ctx.locale,
        "currency": ctx.currency,
        "locales": locales,
        "currencies": currencies,
        "links": {
            "home": format!("{}/", ctx.base_url),
            "products": format!("{}/products", ctx.base_url),
            "search": format!("{}/search", ctx.base_url),
            "cart": format!("{}/cart", ctx.base_url),
            "account": format!("{}/account", ctx.base_url)
        },
        "discovery": {
            "llms_txt": format!("{}/llms.txt", ctx.base_url),
            "ai_catalog": format!("{}/ai-catalog.json", ctx.base_url),
            "openapi": format!("{}/api/openapi.json", ctx.base_url),
            "mcp_public": format!("{}/api/mcp/public", ctx.base_url),
            "mcp_admin": format!("{}/api/mcp", ctx.base_url)
        },
        "capabilities": [
            "catalog search",
            "category navigation",
            "product details",
            "product reviews",
            "CMS pages",
            "home content",
            "public MCP"
        ]
    }))
}

fn attach_children(
    parent: i64,
    map: &mut std::collections::HashMap<i64, Vec<Value>>,
    depth: usize,
) -> Vec<Value> {
    if depth > 6 {
        return Vec::new();
    }
    let mut nodes = map.remove(&parent).unwrap_or_default();
    for node in nodes.iter_mut() {
        let id = node["id"].as_i64().unwrap_or(0);
        let children = attach_children(id, map, depth + 1);
        node["children"] = Value::Array(children);
    }
    nodes
}

async fn public_categories(ctx: &PublicContext) -> ApiResult<Value> {
    let root_id = db::select_one(
        "SELECT `root_category_id` FROM `channels` WHERE `id` = ? LIMIT 1",
        &[Value::from(ctx.channel_id)],
    )
    .await?
    .and_then(|row| row["root_category_id"].as_i64())
    .unwrap_or(1);
    let rows = db::select(
        "SELECT `c`.`id`, `c`.`parent_id`, `c`.`position`, `ct`.`name`, `ct`.`slug`, `ct`.`url_path` \
         FROM `categories` `c` \
         LEFT JOIN `category_translations` `ct` ON `ct`.`category_id` = `c`.`id` AND `ct`.`locale` = ? \
         WHERE `c`.`status` = 1 ORDER BY `c`.`position`, `c`.`id`",
        &[Value::String(ctx.locale.clone())],
    )
    .await?;
    let mut children: std::collections::HashMap<i64, Vec<Value>> =
        std::collections::HashMap::new();
    let mut seen: std::collections::HashSet<i64> = std::collections::HashSet::new();
    let mut total = 0;
    for row in rows {
        let Some(id) = row["id"].as_i64() else {
            continue;
        };
        // La categoría raíz no forma parte del árbol devuelto (el árbol son
        // sus hijos), así que tampoco cuenta en `total`.
        if id == root_id {
            continue;
        }
        let parent = row["parent_id"].as_i64().unwrap_or(0);
        let name = row["name"].as_str().unwrap_or("");
        if name.trim().is_empty() {
            continue;
        }
        // Dedup por id: los JOIN con traducciones pueden multiplicar filas si
        // la tabla de traducciones tiene duplicados (ver migración 0024).
        if !seen.insert(id) {
            continue;
        }
        total += 1;
        children.entry(parent).or_default().push(json!({
            "id": id,
            "name": name,
            "slug": row["slug"],
            "url_path": row["url_path"],
            "url": format!("{}/category/{}", ctx.base_url, id),
            "children": []
        }));
    }
    let tree = attach_children(root_id, &mut children, 0);
    Ok(json!({
        "data": tree,
        "meta": {
            "root_category_id": root_id,
            "total": total,
            "locale": ctx.locale
        }
    }))
}

async fn public_search_products(ctx: &PublicContext, args: &Value) -> ApiResult<Value> {
    let page = arg_i64(args, "page", 1).max(1);
    let per_page = arg_i64(args, "per_page", 20).clamp(1, 100);
    let search = arg_str(args, "query");
    let category_id = arg_i64(args, "category_id", 0);
    let sort = arg_str(args, "sort");
    let mut clauses = vec![
        "`pf`.`status` = 1".to_string(),
        "`pf`.`visible_individually` = 1".to_string(),
        "`pf`.`parent_id` IS NULL".to_string(),
        "`pf`.`name` IS NOT NULL".to_string(),
        "`pf`.`locale` = ?".to_string(),
        "`pf`.`product_id` IN (SELECT `id` FROM `products`)".to_string(),
    ];
    let mut binds: Vec<Value> = vec![Value::String(ctx.locale.clone())];
    if !search.is_empty() {
        clauses.push("(`pf`.`name` LIKE ? OR `pf`.`sku` LIKE ?)".to_string());
        binds.push(Value::String(format!("%{search}%")));
        binds.push(Value::String(format!("%{search}%")));
    }
    if category_id > 0 {
        clauses.push(
            "`pf`.`product_id` IN (SELECT `product_id` FROM `product_categories` WHERE `category_id` = ?)"
                .to_string(),
        );
        binds.push(Value::from(category_id));
    }
    let where_sql = clauses.join(" AND ");
    let order_sql = match sort.as_str() {
        "newest" => "`pf`.`created_at` DESC, `pf`.`product_id` DESC",
        "price_asc" => "`pf`.`price` ASC, `pf`.`product_id` DESC",
        "price_desc" => "`pf`.`price` DESC, `pf`.`product_id` DESC",
        "name_asc" => "`pf`.`name` ASC, `pf`.`product_id` DESC",
        "name_desc" => "`pf`.`name` DESC, `pf`.`product_id` DESC",
        _ => "`pf`.`product_id` DESC",
    };
    let total = db::scalar_i64(
        &format!(
            "SELECT COUNT(DISTINCT `pf`.`product_id`) FROM `product_flat` `pf` WHERE {where_sql}"
        ),
        &binds,
    )
    .await?;
    let mut list_binds = binds;
    list_binds.push(Value::from(per_page));
    list_binds.push(Value::from((page - 1) * per_page));
    let rows = db::select(
        &format!(
            "SELECT DISTINCT `pf`.`product_id` AS `id` FROM `product_flat` `pf` \
             WHERE {where_sql} ORDER BY {order_sql} LIMIT ? OFFSET ?"
        ),
        &list_binds,
    )
    .await?;
    let mut data = Vec::new();
    for row in rows {
        if let Some(id) = row["id"].as_i64() {
            if let Some(card) = products::card_in(id, Some(&ctx.locale), Some(&ctx.currency)).await {
                data.push(absolutize_product(card, &ctx.base_url));
            }
        }
    }
    Ok(json!({
        "data": data,
        "meta": {
            "page": page,
            "per_page": per_page,
            "total": total,
            "sort": sort,
            "locale": ctx.locale,
            "currency": ctx.currency,
            "category_id": if category_id > 0 { json!(category_id) } else { Value::Null }
        }
    }))
}

async fn public_get_product(ctx: &PublicContext, args: &Value) -> ApiResult<Value> {
    let mut product_id = arg_i64(args, "product_id", 0);
    if product_id <= 0 {
        let sku = arg_str(args, "sku");
        let url_key = arg_str(args, "url_key");
        if sku.is_empty() && url_key.is_empty() {
            return Err(ApiError::bad_request(
                "Provide product_id, sku or url_key.",
            ));
        }
        product_id = db::select_one(
            "SELECT `pf`.`product_id` AS `id` FROM `product_flat` `pf` \
             WHERE `pf`.`locale` = ? AND (`pf`.`sku` = ? OR `pf`.`url_key` = ?) \
             ORDER BY `pf`.`parent_id` IS NOT NULL, `pf`.`product_id` LIMIT 1",
            &[
                Value::String(ctx.locale.clone()),
                Value::String(sku),
                Value::String(url_key),
            ],
        )
        .await?
        .and_then(|row| row["id"].as_i64())
        .unwrap_or(0);
    }
    if product_id <= 0 {
        return Err(ApiError::not_found("Product not found."));
    }
    match products::detail_in(product_id, Some(&ctx.locale), Some(&ctx.currency)).await {
        Some(product) => Ok(absolutize_product(product, &ctx.base_url)),
        None => Err(ApiError::not_found("Product not found.")),
    }
}

async fn public_category(ctx: &PublicContext, category_id: i64) -> ApiResult<Value> {
    if category_id <= 0 {
        return Err(ApiError::bad_request("category_id is required."));
    }
    let row = db::select_one(
        "SELECT `c`.`id`, `c`.`parent_id`, `ct`.`name`, `ct`.`slug`, `ct`.`url_path`, \
                `ct`.`description`, `ct`.`meta_title`, `ct`.`meta_description` \
         FROM `categories` `c` \
         LEFT JOIN `category_translations` `ct` ON `ct`.`category_id` = `c`.`id` AND `ct`.`locale` = ? \
         WHERE `c`.`id` = ? AND `c`.`status` = 1 LIMIT 1",
        &[Value::String(ctx.locale.clone()), Value::from(category_id)],
    )
    .await?
    .ok_or_else(|| ApiError::not_found("Category not found."))?;
    // Si el locale pedido no tiene traducción con nombre, se sirve la mejor
    // disponible (preferencia por el locale pedido, luego cualquiera con
    // nombre) en lugar de devolver `name: null` (issue #44).
    let row = if row["name"].as_str().map(str::trim).unwrap_or("").is_empty() {
        db::select_one(
            "SELECT `c`.`id`, `c`.`parent_id`, `ct`.`name`, `ct`.`slug`, `ct`.`url_path`, \
                    `ct`.`description`, `ct`.`meta_title`, `ct`.`meta_description` \
             FROM `categories` `c` \
             LEFT JOIN `category_translations` `ct` ON `ct`.`category_id` = `c`.`id` \
             WHERE `c`.`id` = ? AND `c`.`status` = 1 \
             ORDER BY (`ct`.`locale` = ?) DESC, `ct`.`name` IS NULL, `ct`.`id` LIMIT 1",
            &[Value::from(category_id), Value::String(ctx.locale.clone())],
        )
        .await?
        .unwrap_or(row)
    } else {
        row
    };
    let products = public_search_products(
        ctx,
        &json!({ "category_id": category_id, "per_page": 8 }),
    )
    .await?;
    Ok(json!({
        "category": {
            "id": row["id"],
            "parent_id": row["parent_id"],
            "name": row["name"],
            "slug": row["slug"],
            "url_path": row["url_path"],
            "description": row["description"],
            "meta_title": row["meta_title"],
            "meta_description": row["meta_description"],
            "url": format!("{}/category/{}", ctx.base_url, category_id)
        },
        "products": products["data"],
        "products_meta": products["meta"]
    }))
}

async fn public_product_reviews(ctx: &PublicContext, args: &Value) -> ApiResult<Value> {
    let product_id = arg_i64(args, "product_id", 0);
    if product_id <= 0 {
        return Err(ApiError::bad_request("product_id is required."));
    }
    let page = arg_i64(args, "page", 1).max(1);
    let per_page = arg_i64(args, "per_page", 10).clamp(1, 50);
    Ok(products::reviews(product_id, page, per_page).await)
}

async fn public_cms_page(ctx: &PublicContext, args: &Value) -> ApiResult<Value> {
    let url_key = arg_str(args, "url_key");
    if url_key.is_empty() {
        return Err(ApiError::bad_request("url_key is required."));
    }
    let page = db::select_one(
        "SELECT `cp`.`id`, `ct`.`page_title`, `ct`.`url_key`, `ct`.`html_content`, \
                `ct`.`meta_title`, `ct`.`meta_description`, `ct`.`meta_keywords` \
         FROM `cms_page_translations` `ct` \
         INNER JOIN `cms_pages` `cp` ON `cp`.`id` = `ct`.`cms_page_id` \
         WHERE `ct`.`url_key` = ? AND (`ct`.`locale` = ? OR `ct`.`locale` IS NULL) \
         ORDER BY `ct`.`locale` IS NULL, `ct`.`id` LIMIT 1",
        &[
            Value::String(url_key.clone()),
            Value::String(ctx.locale.clone()),
        ],
    )
    .await?
    .ok_or_else(|| ApiError::not_found("CMS page not found."))?;
    Ok(json!({
        "id": page["id"],
        "title": page["page_title"],
        "url_key": page["url_key"],
        "html_content": page["html_content"],
        "meta_title": page["meta_title"],
        "meta_description": page["meta_description"],
        "meta_keywords": page["meta_keywords"],
        "api_url": format!("{}/api/cms/page/{}", ctx.base_url, url_key)
    }))
}

async fn public_home(ctx: &PublicContext) -> ApiResult<Value> {
    let rows = db::select(
        "SELECT `ts`.`id`, `ts`.`type`, `ts`.`name`, `ts`.`sort_order`, `tst`.`options` \
         FROM `theme_sections` `ts` \
         LEFT JOIN `theme_section_translations` `tst` ON `tst`.`theme_section_id` = `ts`.`id` AND `tst`.`locale` = ? \
         WHERE `ts`.`status` = 1 AND `ts`.`channel_id` = ? ORDER BY `ts`.`sort_order`",
        &[Value::String(ctx.locale.clone()), Value::from(ctx.channel_id)],
    )
    .await?;
    let mut sections = Vec::new();
    for mut row in rows {
        if let Some(options) = row.get("options").and_then(Value::as_str) {
            row.insert(
                "options".into(),
                larust_support::serde_json::from_str::<Value>(options)
                    .unwrap_or(Value::Null),
            );
        }
        let mut value = Value::Object(row);
        if value["type"].as_str() == Some("image_carousel") {
            if let Some(slides) = value["options"]["slides"].as_array_mut() {
                for slide in slides {
                    if let Some(image) = slide["image"].as_str() {
                        let path = image.strip_prefix("/storage/").unwrap_or(image);
                        let alt = slide["title"].as_str().unwrap_or("");
                        let mut image_data = images::image_resource(path, alt);
                        if let Some(map) = image_data.as_object_mut() {
                            absolutize_image_map(map, &ctx.base_url);
                        }
                        slide["image_data"] = image_data;
                    }
                }
            }
        } else if let Some(image) = value["options"]["image"].as_str() {
            let path = image.strip_prefix("/storage/").unwrap_or(image);
            let alt = value["options"]["title"].as_str().unwrap_or("");
            let mut image_data = images::image_resource(path, alt);
            if let Some(map) = image_data.as_object_mut() {
                absolutize_image_map(map, &ctx.base_url);
            }
            value["options"]["image_data"] = image_data;
        }
        sections.push(value);
    }
    Ok(json!({ "data": sections }))
}

fn public_site_guide(ctx: &PublicContext) -> Value {
    json!({
        "store": ctx.store_name,
        "base_url": ctx.base_url,
        "llms_txt": format!("{}/llms.txt", ctx.base_url),
        "ai_catalog": format!("{}/ai-catalog.json", ctx.base_url),
        "openapi": format!("{}/api/openapi.json", ctx.base_url),
        "mcp_public": format!("{}/api/mcp/public", ctx.base_url),
        "mcp_admin": format!("{}/api/mcp", ctx.base_url),
        "navigation": {
            "home": format!("{}/", ctx.base_url),
            "products": format!("{}/products", ctx.base_url),
            "search": format!("{}/search", ctx.base_url),
            "cart": format!("{}/cart", ctx.base_url),
            "account": format!("{}/account", ctx.base_url)
        },
        "public_tools": [
            "get_store_info",
            "list_categories",
            "get_category",
            "search_products",
            "get_product",
            "get_product_reviews",
            "get_cms_page",
            "get_home",
            "get_site_guide"
        ],
        "notes": "Public tools are read-only and do not require authentication. Use search_products and get_product to browse the catalog, list_categories/get_category to navigate, and get_home for current offers. The admin MCP at /api/mcp requires an admin JWT."
    })
}

/// Contexto efectivo de una llamada pública: si el agente pasa `locale`,
/// se valida contra los locales habilitados del canal y se aplica; en caso
/// contrario (o si no es válido) se mantiene el del canal (issue #44).
async fn effective_public_context(ctx: &PublicContext, args: &Value) -> PublicContext {
    let requested = arg_str(args, "locale");
    if requested.is_empty() {
        return ctx.clone();
    }
    let valid = core::channel_locales(ctx.channel_id)
        .await
        .map(|locales| {
            locales
                .iter()
                .any(|locale| locale["code"].as_str() == Some(requested.as_str()))
        })
        .unwrap_or(false);
    let mut effective = ctx.clone();
    if valid {
        effective.locale = requested;
    }
    effective
}

pub async fn call_public_tool(name: &str, args: &Value, ctx: &PublicContext) -> ApiResult<Value> {
    let ctx = &effective_public_context(ctx, args).await;
    match name {
        "get_store_info" => public_store_info(ctx).await,
        "list_categories" => public_categories(ctx).await,
        "get_category" => public_category(ctx, arg_i64(args, "category_id", 0)).await,
        "search_products" => public_search_products(ctx, args).await,
        "get_product" => public_get_product(ctx, args).await,
        "get_product_reviews" => public_product_reviews(ctx, args).await,
        "get_cms_page" => public_cms_page(ctx, args).await,
        "get_home" => public_home(ctx).await,
        "get_site_guide" => Ok(public_site_guide(ctx)),
        other => Err(ApiError::bad_request(format!("Unknown public MCP tool: {other}"))),
    }
}

// ----------------------------------------------------------------------
// Escritura de reglas de precio (issue #85): el agente y el MCP admin
// obtienen CRUD completo sobre cart/catalog rules con la MISMA lógica que
// los controllers HTTP (pivotes por defecto, cupón primario y reindexado
// de precios del catálogo). Update con WHITELIST de columnas.
// ----------------------------------------------------------------------

use crate::controllers::admin_cart_rule_controller::{save_pivots, save_primary_coupon};

const CART_RULE_FIELDS: &[&str] = &[
    "name",
    "description",
    "starts_from",
    "ends_till",
    "status",
    "coupon_type",
    "use_auto_generation",
    "usage_per_customer",
    "uses_per_coupon",
    "condition_type",
    "conditions",
    "end_other_rules",
    "action_type",
    "discount_amount",
    "discount_quantity",
    "discount_step",
    "apply_to_shipping",
    "free_shipping",
];

const CATALOG_RULE_FIELDS: &[&str] = &[
    "name",
    "description",
    "starts_from",
    "ends_till",
    "status",
    "condition_type",
    "conditions",
    "action_type",
    "discount_amount",
    "sort_order",
];

/// Fila con solo los campos permitidos presentes en `args` (review #85:
/// nunca pasa el body crudo a SQL).
fn whitelisted_row(args: &Value, fields: &[&str]) -> Map<String, Value> {
    let mut row = Map::new();
    for field in fields {
        if let Some(value) = args.get(*field) {
            if !value.is_null() {
                row.insert((*field).to_string(), value.clone());
            }
        }
    }
    row
}

async fn create_cart_rule(args: &Value) -> ApiResult<Value> {
    let name = args["name"]
        .as_str()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| ApiError::unprocessable("The name field is required."))?;
    let rule_id = db::insert(
        "cart_rules",
        &json!({
            "name": name,
            "description": args.get("description").cloned().unwrap_or(Value::Null),
            "starts_from": args.get("starts_from").cloned().unwrap_or(Value::Null),
            "ends_till": args.get("ends_till").cloned().unwrap_or(Value::Null),
            "status": args["status"].as_i64().unwrap_or(1),
            "coupon_type": args["coupon_type"].as_i64().unwrap_or(1),
            "use_auto_generation": args["use_auto_generation"].as_i64().unwrap_or(0),
            "usage_per_customer": args.get("usage_per_customer").cloned().unwrap_or(Value::Null),
            "uses_per_coupon": args.get("uses_per_coupon").cloned().unwrap_or(Value::Null),
            "times_used": 0,
            "condition_type": args["condition_type"].as_i64().unwrap_or(1),
            "conditions": args.get("conditions").cloned().unwrap_or(Value::Null),
            "end_other_rules": 0,
            "action_type": args["action_type"].as_str().unwrap_or("by_percent"),
            "discount_amount": args["discount_amount"].as_f64().unwrap_or(0.0),
            "discount_quantity": 1,
            "discount_step": 1,
            "apply_to_shipping": 0,
            "free_shipping": 0,
            "sort_order": args["sort"].as_i64().unwrap_or(0),
            "created_at": db::now_db(),
            "updated_at": db::now_db(),
        }),
    )
    .await?;
    save_pivots(rule_id, args).await;
    save_primary_coupon(rule_id, args).await;
    Ok(json!({"id": rule_id, "created": true, "name": name}))
}

async fn update_cart_rule(args: &Value) -> ApiResult<Value> {
    let rule_id = arg_i64(args, "rule_id", 0);
    let existing = db::find_by_id("cart_rules", rule_id).await?;
    let Some(existing_row) = existing else {
        return Err(ApiError::not_found("Cart rule not found."));
    };
    let mut row = whitelisted_row(args, CART_RULE_FIELDS);
    // El schema expone `sort`; la columna es `sort_order` (review PR #86).
    if let Some(sort) = args.get("sort") {
        if !sort.is_null() {
            row.insert("sort_order".into(), sort.clone());
        }
    }
    // Estado efectivo para el cupón: fila existente + campos enviados.
    // `save_primary_coupon` decide con `coupon_type` del body, así que el
    // tipo debe resolverse combinando payload y fila existente — si la regla
    // ya era coupon_type=2 y solo llega coupon_code, el cupón SÍ se
    // sustituye (review PR #86).
    let mut effective = existing_row.clone();
    for (key, value) in &row {
        effective.insert(key.clone(), value.clone());
    }
    for field in [
        "coupon_code",
        "coupon_type",
        "use_auto_generation",
        "uses_per_coupon",
        "usage_per_customer",
        "ends_till",
    ] {
        if let Some(value) = args.get(field) {
            effective.insert(field.to_string(), value.clone());
        }
    }
    let touches_coupon = ["coupon_code", "coupon_type", "use_auto_generation"]
        .iter()
        .any(|field| args.get(*field).is_some());
    // Un payload de solo cupón es válido: no toca columnas de cart_rules.
    if row.is_empty() && !touches_coupon {
        return Err(ApiError::unprocessable(
            "Provide at least one updatable field.",
        ));
    }
    if !row.is_empty() {
        row.insert("updated_at".into(), json!(db::now_db()));
        db::update("cart_rules", rule_id, &row).await?;
    }
    // Pivotes SOLO si el payload trae segmentación: save_pivots borra y
    // recrea con defaults, así que incondicional reseteaba canales/grupos
    // en cada actualización parcial (review PR #86).
    if args.get("channels").is_some() || args.get("customer_groups").is_some() {
        save_pivots(rule_id, args).await;
    }
    if touches_coupon {
        save_primary_coupon(rule_id, &Value::Object(effective)).await;
    }
    let mut fields: Vec<String> = row.keys().cloned().collect();
    if touches_coupon {
        fields.push("coupon".into());
    }
    Ok(json!({"rule_id": rule_id, "updated": true, "fields": fields}))
}

async fn delete_cart_rule(rule_id: i64) -> ApiResult<Value> {
    let existing = db::find_by_id("cart_rules", rule_id).await?;
    if existing.is_none() {
        return Err(ApiError::not_found("Cart rule not found."));
    }
    // La fila raíz se borra PRIMERO y los errores se PROPAGAN: si el DELETE
    // raíz fallara, la regla no quedaría viva sin sus cupones/pivotes
    // (review PR #86). El cascade por FK no se aplica en sqlite, por eso la
    // limpieza de dependientes es explícita.
    db::delete("cart_rules", rule_id).await?;
    for table in [
        "cart_rule_translations",
        "cart_rule_coupons",
        "cart_rule_channels",
        "cart_rule_customer_groups",
        "cart_rule_customers",
    ] {
        db::execute(
            &format!("DELETE FROM `{table}` WHERE `cart_rule_id` = ?"),
            &[Value::from(rule_id)],
        )
        .await?;
    }
    Ok(json!({"rule_id": rule_id, "deleted": true}))
}

async fn create_catalog_rule(args: &Value) -> ApiResult<Value> {
    let name = args["name"]
        .as_str()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| ApiError::unprocessable("The name field is required."))?;
    let rule_id = db::insert(
        "catalog_rules",
        &json!({
            "name": name,
            "description": args.get("description").cloned().unwrap_or(Value::Null),
            "starts_from": args.get("starts_from").cloned().unwrap_or(Value::Null),
            "ends_till": args.get("ends_till").cloned().unwrap_or(Value::Null),
            "status": args["status"].as_i64().unwrap_or(1),
            "condition_type": args["condition_type"].as_i64().unwrap_or(1),
            "conditions": args.get("conditions").cloned().unwrap_or(Value::Null),
            "action_type": args["action_type"].as_str().unwrap_or("by_percent"),
            "discount_amount": args["discount_amount"].as_f64().unwrap_or(0.0),
            "sort_order": args["sort"].as_i64().unwrap_or(0),
            "created_at": db::now_db(),
            "updated_at": db::now_db(),
        }),
    )
    .await?;
    catalog_rules::save_pivots(rule_id, args).await;
    catalog_rules::reindex_all().await?;
    Ok(json!({"id": rule_id, "created": true, "name": name}))
}

async fn update_catalog_rule(args: &Value) -> ApiResult<Value> {
    let rule_id = arg_i64(args, "rule_id", 0);
    let existing = db::find_by_id("catalog_rules", rule_id).await?;
    if existing.is_none() {
        return Err(ApiError::not_found("Catalog rule not found."));
    }
    let mut row = whitelisted_row(args, CATALOG_RULE_FIELDS);
    // El schema expone `sort` por coherencia con el panel; la columna es sort_order.
    if let Some(sort) = args.get("sort") {
        if !sort.is_null() {
            row.insert("sort_order".into(), sort.clone());
        }
    }
    if row.is_empty() {
        return Err(ApiError::unprocessable("Provide at least one updatable field."));
    }
    row.insert("updated_at".into(), json!(db::now_db()));
    db::update("catalog_rules", rule_id, &row).await?;
    let touches_pivots = args
        .as_object()
        .map(|object| {
            object
                .keys()
                .any(|key| key == "channels" || key == "customer_groups")
        })
        .unwrap_or(false);
    catalog_rules::save_pivots(rule_id, args).await;
    // Reindex solo cuando cambian campos que afectan al precio, y con el
    // error propagado (review PR #86).
    let price_fields = [
        "status",
        "condition_type",
        "conditions",
        "action_type",
        "discount_amount",
        "starts_from",
        "ends_till",
        "sort_order",
    ];
    if price_fields.iter().any(|field| row.contains_key(*field)) || touches_pivots {
        catalog_rules::reindex_all().await?;
    }
    Ok(json!({"rule_id": rule_id, "updated": true, "fields": row.keys().cloned().collect::<Vec<_>>()}))
}

async fn delete_catalog_rule(rule_id: i64) -> ApiResult<Value> {
    let existing = db::find_by_id("catalog_rules", rule_id).await?;
    if existing.is_none() {
        return Err(ApiError::not_found("Catalog rule not found."));
    }
    // La fila raíz PRIMERO (errores propagados), luego dependientes y
    // reindexado con error propagado: sin esto, un fallo dejaba o la regla
    // desvalada o índices con el descuento de una regla borrada
    // (review PR #86).
    db::delete("catalog_rules", rule_id).await?;
    for table in [
        "catalog_rule_products",
        "catalog_rule_product_prices",
        "catalog_rule_channels",
        "catalog_rule_customer_groups",
    ] {
        db::execute(
            &format!("DELETE FROM `{table}` WHERE `catalog_rule_id` = ?"),
            &[Value::from(rule_id)],
        )
        .await?;
    }
    catalog_rules::reindex_all().await?;
    Ok(json!({"rule_id": rule_id, "deleted": true}))
}
