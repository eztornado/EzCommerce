//! Data transfer: import/export CSV de productos. El export reutiliza el
//! CSV del datagrid; el import valida y crea productos + inventario por
//! chunks, reportando filas inválidas (mirrors `Webkul\DataTransfer`).
//! Ambos sentidos usan el parser/escapador RFC 4180 compartido
//! (`Support::csv`), de modo que el roundtrip export → import es fiel.

use larust_support::axum::http::StatusCode;
use larust_support::axum::response::IntoResponse;
use larust_support::axum::response::Response;
use larust_support::axum::Json;
use larust_support::serde_json::{json, Value};

use crate::support::auth;
use crate::support::csv;
use crate::support::db;
use crate::support::response::{csv_response, resource, validation_error};

pub struct AdminDataTransferController;

/// Primera columna esperada duplicada en la cabecera, si la hay (`position`
/// solo mapea la primera aparición y el resto de celdas se perderían).
fn duplicated_column(header: &[String]) -> Option<String> {
    ["sku", "name", "price", "quantity", "status"]
        .iter()
        .find(|column| {
            header
                .iter()
                .filter(|entry| entry.as_str() == **column)
                .count()
                > 1
        })
        .map(|column| column.to_string())
}

/// Mapea una fila CSV del formato de productos a los campos del import.
/// `name` llega sin recortar (el trim rompería el roundtrip con espacios
/// significativos del export), pero una celda en blanco devuelve `None`
/// para que el consumidor caiga al SKU en vez de insertar un nombre vacío.
/// Los campos técnicos se normalizan antes de parsear números.
fn map_product_row(
    cells: &[String],
    columns: (
        Option<usize>,
        Option<usize>,
        Option<usize>,
        Option<usize>,
        Option<usize>,
    ),
) -> Value {
    let (sku_i, name_i, price_i, qty_i, status_i) = columns;
    let raw = |i: Option<usize>| -> Option<String> {
        i.and_then(|i| cells.get(i))
            .map(|value| value.to_string())
            .filter(|value| !value.trim().is_empty())
    };
    let trimmed = |i: Option<usize>| -> Option<String> {
        i.and_then(|i| cells.get(i))
            .map(|value| value.trim().to_string())
    };
    json!({
        "sku": trimmed(sku_i),
        "name": raw(name_i),
        "price": trimmed(price_i).and_then(|value| value.parse::<f64>().ok()),
        "quantity": trimmed(qty_i).and_then(|value| value.parse::<i64>().ok()),
        "status": trimmed(status_i).and_then(|value| value.parse::<i64>().ok()),
    })
}

impl AdminDataTransferController {
    /// `POST /api/admin/data-transfer/products/export` - CSV de productos
    /// visibles: sku,name,price,quantity,status,url_key,type.
    pub async fn export_products(admin: auth::Admin) -> Response {
        let _ = admin;
        let rows = db::select(
            "SELECT `p`.`sku`, `p`.`type`, `pf`.`name`, `pf`.`price`, `pf`.`url_key`, `pf`.`status`, \
                    COALESCE(`pfi`.`qty`, 0) AS quantity \
             FROM `products` `p` \
             LEFT JOIN `product_flat` `pf` ON `pf`.`product_id` = `p`.`id` \
             LEFT JOIN `product_inventory_indices` `pfi` ON `pfi`.`product_id` = `p`.`id` \
             WHERE `p`.`parent_id` IS NULL ORDER BY `p`.`id`",
            &[],
        )
        .await
        .unwrap_or_default();

        let mut csv = String::from("sku,name,type,price,quantity,status,url_key\n");
        for row in rows {
            csv.push_str(&format!(
                "{},{},{},{},{},{},{}\n",
                csv::escape(row["sku"].as_str().unwrap_or_default()),
                csv::escape(row["name"].as_str().unwrap_or_default()),
                csv::escape(row["type"].as_str().unwrap_or_default()),
                row["price"].as_f64().unwrap_or(0.0),
                row["quantity"].as_i64().unwrap_or(0),
                row["status"].as_i64().unwrap_or(0),
                csv::escape(row["url_key"].as_str().unwrap_or_default()),
            ));
        }

        (
            StatusCode::OK,
            [
                (
                    larust_support::axum::http::header::CONTENT_TYPE,
                    "text/csv; charset=utf-8",
                ),
                (
                    larust_support::axum::http::header::CONTENT_DISPOSITION,
                    "attachment; filename=\"products.csv\"",
                ),
            ],
            csv,
        )
            .into_response()
    }

    /// `POST /api/admin/data-transfer/products/import` - `{csv: "sku,name,..."}`
    /// o `{rows: [{sku, name, price, quantity, status}]}`. Validación por
    /// filas: las inválidas no interrumpen el proceso y se reportan.
    pub async fn import_products(admin: auth::Admin, Json(body): Json<Value>) -> Response {
        let _ = admin;
        let now = db::now_db();

        let rows: Vec<Value> = if let Some(csv_text) = body["csv"].as_str() {
            // RFC 4180: campos entrecomillados con separadores/saltos dentro
            // y comillas escapadas; BOM de la cabecera eliminado.
            let records = csv::parse_delimited(csv_text, ',');
            let Some(header_record) = records.first() else {
                return validation_error(vec![(
                    "csv".into(),
                    "The CSV is empty or malformed.".into(),
                )]);
            };
            let header: Vec<String> = header_record
                .iter()
                .map(|cell| cell.trim().to_lowercase())
                .collect();
            // Una columna esperada repetida (dos `name`, habitual al editar
            // la cabecera en un editor de hojas) mapearía la misma posición y
            // descartaría la segunda celda en silencio: se rechaza el CSV.
            if let Some(column) = duplicated_column(&header) {
                return validation_error(vec![(
                    "csv".into(),
                    format!("The CSV header contains the duplicated column \"{column}\"."),
                )]);
            }
            let index = |column: &str| header.iter().position(|entry| entry == column);
            let (sku_i, name_i, price_i, qty_i, status_i) = (
                index("sku"),
                index("name"),
                index("price"),
                index("quantity"),
                index("status"),
            );
            records
                .iter()
                .skip(1)
                .map(|cells| map_product_row(cells, (sku_i, name_i, price_i, qty_i, status_i)))
                .collect()
        } else {
            body["rows"].as_array().cloned().unwrap_or_default()
        };

        let mut processed = 0i64;
        let mut invalid_rows_count = 0i64;
        let mut errors: Vec<Value> = Vec::new();

        for (position, row) in rows.iter().enumerate() {
            let Some(sku) = row["sku"].as_str().map(str::trim).filter(|s| !s.is_empty()) else {
                invalid_rows_count += 1;
                errors.push(json!({"row": position + 1, "error": "The sku field is required."}));
                continue;
            };
            let exists = db::select_one(
                "SELECT `id` FROM `products` WHERE `sku` = ? LIMIT 1",
                &[Value::String(sku.to_string())],
            )
            .await
            .ok()
            .flatten();
            if exists.is_some() {
                invalid_rows_count += 1;
                errors.push(
                    json!({"row": position + 1, "error": format!("The sku {sku} already exists.")}),
                );
                continue;
            }

            let price = row["price"].as_f64().unwrap_or(0.0);
            let quantity = row["quantity"].as_i64().unwrap_or(0);
            let status = row["status"].as_i64().unwrap_or(1);
            let name = row["name"].as_str().unwrap_or(sku).to_string();

            match db::insert(
                "products",
                &json!({
                    "sku": sku,
                    "type": "simple",
                    "attribute_family_id": 1,
                    "created_at": now,
                    "updated_at": now,
                }),
            )
            .await
            {
                Ok(product_id) => {
                    // Atributos base + inventario + flat/índices.
                    for (code, value) in [
                        ("sku", Value::String(sku.to_string())),
                        ("name", Value::String(name.clone())),
                        ("price", json!(price)),
                        ("status", json!(status)),
                        ("visible_individually", json!(1)),
                        ("manage_stock", json!(1)),
                    ] {
                        let attribute_id: i64 = db::scalar_i64(
                            "SELECT `id` FROM `attributes` WHERE `code` = ? LIMIT 1",
                            &[Value::String(code.to_string())],
                        )
                        .await
                        .unwrap_or(0);
                        if attribute_id == 0 {
                            continue;
                        }
                        let value_json = if code == "price" || code == "manage_stock" {
                            json!({"float_value": value.as_f64().unwrap_or(0.0)})
                        } else if code == "status" || code == "visible_individually" {
                            json!({"boolean_value": value.as_i64().unwrap_or(0)})
                        } else {
                            json!({"text_value": value.as_str().unwrap_or_default()})
                        };
                        let mut payload = value_json;
                        payload["product_id"] = json!(product_id);
                        payload["attribute_id"] = json!(attribute_id);
                        let _ = db::insert("product_attribute_values", &payload).await;
                    }
                    let _ = db::insert(
                        "product_inventories",
                        &json!({
                            "qty": quantity,
                            "product_id": product_id,
                            "inventory_source_id": 1,
                            "created_at": now,
                            "updated_at": now,
                        }),
                    )
                    .await;
                    crate::support::products::refresh_flat(product_id).await;
                    processed += 1;
                }
                Err(error) => {
                    invalid_rows_count += 1;
                    errors.push(json!({"row": position + 1, "error": error.to_string()}));
                }
            }
        }

        resource(
            json!({
                "state": if invalid_rows_count > 0 { "completed_with_errors" } else { "completed" },
                "processed_rows_count": processed,
                "invalid_rows_count": invalid_rows_count,
                "errors": errors,
            }),
            format!("{processed} rows imported, {invalid_rows_count} invalid."),
        )
    }

    /// `GET /api/admin/data-transfer/export-customers` - CSV de clientes.
    pub async fn export_customers(admin: auth::Admin) -> Response {
        let _ = admin;
        let rows = db::select(
            "SELECT `id`, `first_name`, `last_name`, `email`, `status`, `customer_group_id` \
             FROM `customers` ORDER BY `id`",
            &[],
        )
        .await
        .unwrap_or_default();
        let mut csv = String::from("id,first_name,last_name,email,status,group_id\n");
        for row in &rows {
            // Datos controlados por el cliente al registrarse: se neutralizan
            // los prefijos de fórmula además del escapado CSV.
            csv.push_str(&format!(
                "{},{},{},{},{},{}\n",
                row["id"].as_i64().unwrap_or(0),
                csv::escape_safe(row["first_name"].as_str().unwrap_or_default()),
                csv::escape_safe(row["last_name"].as_str().unwrap_or_default()),
                csv::escape_safe(row["email"].as_str().unwrap_or_default()),
                row["status"].as_i64().unwrap_or(0),
                row["customer_group_id"].as_i64().unwrap_or(0),
            ));
        }
        csv_response(&csv, "customers.csv")
    }

    /// `GET /api/admin/data-transfer/export-orders` - CSV de pedidos.
    pub async fn export_orders(admin: auth::Admin) -> Response {
        let _ = admin;
        let rows = db::select(
            "SELECT `increment_id`, `status`, `customer_email`, `base_grand_total`, \
                    `base_tax_amount`, `base_shipping_amount`, `created_at` \
             FROM `orders` ORDER BY `id`",
            &[],
        )
        .await
        .unwrap_or_default();
        let mut csv = String::from(
            "increment_id,status,customer_email,grand_total,tax,shipping,created_at\n",
        );
        for row in &rows {
            csv.push_str(&format!(
                "{},{},{},{:.2},{:.2},{:.2},{}\n",
                csv::escape(row["increment_id"].as_str().unwrap_or_default()),
                csv::escape(row["status"].as_str().unwrap_or_default()),
                // Email controlado por el cliente: también anti-fórmula.
                csv::escape_safe(row["customer_email"].as_str().unwrap_or_default()),
                row["base_grand_total"].as_f64().unwrap_or(0.0),
                row["base_tax_amount"].as_f64().unwrap_or(0.0),
                row["base_shipping_amount"].as_f64().unwrap_or(0.0),
                csv::escape(row["created_at"].as_str().unwrap_or_default()),
            ));
        }
        csv_response(&csv, "orders.csv")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_blank_name_as_missing_for_sku_fallback() {
        let cells = vec![
            "SKU-1".to_string(),
            "   ".to_string(),
            "9.90".to_string(),
            "3".to_string(),
            "1".to_string(),
        ];
        let row = map_product_row(&cells, (Some(0), Some(1), Some(2), Some(3), Some(4)));
        // name en blanco → null: el consumidor cae al SKU, nunca «nombre vacío».
        assert!(row["name"].is_null(), "row: {row}");
        assert_eq!(row["sku"], "SKU-1");
        assert_eq!(row["price"], 9.90);
        assert_eq!(row["quantity"], 3);
        assert_eq!(row["status"], 1);
    }

    #[test]
    fn maps_row_preserving_significant_name_spaces() {
        let cells = vec![
            "SKU-1".to_string(),
            " Taza con espacios ".to_string(),
            "9.90".to_string(),
            "0".to_string(),
            "1".to_string(),
        ];
        let row = map_product_row(&cells, (Some(0), Some(1), Some(2), Some(3), Some(4)));
        // Con contenido, el valor va sin recortar (roundtrip con el export).
        assert_eq!(row["name"], " Taza con espacios ");
        assert_eq!(row["quantity"], 0);
    }
}

#[cfg(test)]
mod duplicated_column_tests {
    use super::*;

    #[test]
    fn detects_duplicated_expected_column() {
        let header = vec![
            "sku".to_string(),
            "name".to_string(),
            "name".to_string(),
            "price".to_string(),
            "quantity".to_string(),
            "status".to_string(),
        ];
        assert_eq!(duplicated_column(&header), Some("name".to_string()));
    }

    #[test]
    fn accepts_header_without_duplicates() {
        let header = vec![
            "sku".to_string(),
            "name".to_string(),
            "price".to_string(),
            "quantity".to_string(),
            "status".to_string(),
        ];
        assert_eq!(duplicated_column(&header), None);
    }
}
