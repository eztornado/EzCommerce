//! CSV RFC 4180 compartido: parseo y escapado para el módulo Data Transfer
//! y futuros importadores. El export entrecomilla los campos con separador,
//! comillas o saltos; el import los restaura, de modo que el roundtrip
//! export → import es fiel (antes el import partía con `split(',')` y
//! corrompía las filas exportadas con comas o comillas).

/// Parsea texto CSV (RFC 4180) con delimitador configurable: campos
/// entrecomillados con separadores/saltos dentro y comillas dobles
/// escapadas. Devuelve cabecera + filas; las filas totalmente vacías se
/// descartan y el BOM UTF-8 de la cabecera se elimina.
pub fn parse_delimited(text: &str, delimiter: char) -> Vec<Vec<String>> {
    let mut records: Vec<Vec<String>> = Vec::new();
    let mut record: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();

    if chars.peek() == Some(&'\u{feff}') {
        chars.next();
    }

    while let Some(character) = chars.next() {
        if in_quotes {
            if character == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(character);
            }
            continue;
        }
        match character {
            '"' => in_quotes = true,
            character if character == delimiter => record.push(std::mem::take(&mut field)),
            '\r' => {}
            '\n' => {
                record.push(std::mem::take(&mut field));
                if record.iter().any(|cell| !cell.trim().is_empty()) {
                    records.push(record);
                }
                record = Vec::new();
            }
            character => field.push(character),
        }
    }
    if !field.is_empty() || !record.is_empty() {
        record.push(field);
        if record.iter().any(|cell| !cell.trim().is_empty()) {
            records.push(record);
        }
    }
    records
}

/// Escapa un valor para una fila CSV: entrecomilla cuando contiene el
/// separador (coma), comillas o saltos, doblando las comillas interiores.
pub fn escape(value: &str) -> String {
    if value.contains(',') || value.contains('"') || value.contains('\n') || value.contains('\r') {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

/// Escapa un valor de origen controlado por el usuario final (nombres,
/// emails) neutralizando además los prefijos de fórmula (`=`, `+`, `-`,
/// `@`, tab, CR): al abrir el CSV en Excel/Sheets, un `=HYPERLINK(...)`
/// guardado como nombre se ejecutaría como fórmula (inyección CSV).
pub fn escape_safe(value: &str) -> String {
    if value.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        escape(&format!("'{value}"))
    } else {
        escape(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_quoted_fields_with_embedded_delimiters() {
        let csv = "sku,name,price\nSKU-1,\"Taza, grande\",9.90\nSKU-2,\"Bolso bandolera Mickey & Minnie\",60.97\n";
        let records = parse_delimited(csv, ',');
        assert_eq!(records.len(), 3);
        assert_eq!(records[1][1], "Taza, grande");
        assert_eq!(records[1].len(), 3);
        assert_eq!(records[2][1], "Bolso bandolera Mickey & Minnie");
    }

    #[test]
    fn parses_escaped_quotes_crlf_and_bom() {
        let csv = "\u{feff}sku,name\r\nSKU-1,\"Taza \"\"Aventura\"\" 320 ml\"\r\n";
        let records = parse_delimited(csv, ',');
        assert_eq!(records.len(), 2);
        assert_eq!(records[0][0], "sku");
        assert_eq!(records[1][1], "Taza \"Aventura\" 320 ml");
    }

    #[test]
    fn parses_multiline_quoted_field_and_drops_empty_rows() {
        let csv = "sku,description\n\nSKU-1,\"Linea uno\nLinea dos\"\n\n";
        let records = parse_delimited(csv, ',');
        assert_eq!(records.len(), 2);
        assert_eq!(records[1][1], "Linea uno\nLinea dos");
    }

    #[test]
    fn parse_and_escape_roundtrip() {
        let name = "Taza, \"grande\" y\nchica";
        let row = vec!["SKU-1".to_string(), name.to_string(), "9.90".to_string()];
        let line = row
            .iter()
            .map(|cell| escape(cell))
            .collect::<Vec<_>>()
            .join(",");
        let records = parse_delimited(&line, ',');
        assert_eq!(records.len(), 1);
        assert_eq!(records[0], row);
    }

    #[test]
    fn parse_preserves_significant_spaces() {
        let records = parse_delimited("sku,name\nSKU-1, Taza con espacios \n", ',');
        // Sin coma ni comillas el valor va sin entrecomillar, pero el parser
        // no recorta: los espacios significativos sobreviven al roundtrip.
        assert_eq!(records[1][1], " Taza con espacios ");
    }

    #[test]
    fn escape_safe_neutralizes_formula_prefixes() {
        // Con comillas y comas dentro, escape() además entrecomilla la celda.
        assert_eq!(
            escape_safe("=HYPERLINK(\"http://evil\",\"x\")"),
            "\"'=HYPERLINK(\"\"http://evil\"\",\"\"x\"\")\""
        );
        assert_eq!(escape_safe("+34 600 000 000"), "'+34 600 000 000");
        assert_eq!(escape_safe("-50% dtto."), "'-50% dtto.");
        assert_eq!(escape_safe("@usuario"), "'@usuario");
        assert_eq!(escape_safe("Ana"), "Ana");
        // El resultado sigue siendo una celda CSV válida.
        let line = format!("1,{},ana@example.com", escape_safe("=1+1"));
        assert_eq!(parse_delimited(&line, ',')[0][1], "'=1+1");
    }
}
