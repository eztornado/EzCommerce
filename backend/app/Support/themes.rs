//! Temas de la tienda conocidos por el backend (#48).
//!
//! Los temas viven como CÓDIGO en la SPA: la fuente de verdad es el registro
//! `AVAILABLE_THEMES` de `frontend-react/src/themes/registry.ts`. El backend
//! solo mantiene esta lista espejo para (1) validar el `theme_code` al crear
//! secciones de Appearance (evita secciones huérfanas) y (2) normalizar el
//! tema del canal en `GET /api/core/home` (evita homes vacíos si el canal
//! guarda un código que ya no existe).
//!
//! Añadir un tema = carpeta `frontend-react/src/themes/<code>/` + línea en el
//! registro del frontend + entrada aquí.

/// Temas instalados (espejo de `registry.ts`).
pub const AVAILABLE_THEMES: &[&str] = &["default", "demo"];

/// Normaliza un código de tema con el mismo fallback que el frontend
/// (`resolveThemeCode`): NULL, vacío o desconocido → 'default'.
pub fn resolve_theme_code(code: Option<&str>) -> &'static str {
    let trimmed = code.map(str::trim).unwrap_or("");
    AVAILABLE_THEMES
        .iter()
        .copied()
        .find(|theme| *theme == trimmed)
        .unwrap_or("default")
}
