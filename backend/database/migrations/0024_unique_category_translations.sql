-- Deduplicar `category_translations` y dar unicidad (category_id, locale):
-- los seeds repetidos multiplicaban filas porque `insert_ignore` no filtra
-- sin un índice UNIQUE (misma causa que `channel_translations` en 0021).
DELETE FROM `category_translations` WHERE `id` NOT IN (
    SELECT MIN(`id`) FROM `category_translations` GROUP BY `category_id`, `locale`
);
CREATE UNIQUE INDEX IF NOT EXISTS `category_translations_category_locale_unique`
    ON `category_translations` (`category_id`, `locale`);
