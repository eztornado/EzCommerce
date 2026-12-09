-- Idioma japonés para la interfaz y corrección de la dirección del español.
update `locales` SET `direction` = 'ltr' WHERE `code` = 'es';

INSERT INTO `locales` (`code`, `name`, `direction`, `created_at`, `updated_at`)
SELECT 'ja', 'Japanese', 'ltr', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP
WHERE NOT EXISTS (SELECT 1 FROM `locales` WHERE `code` = 'ja');

-- El channel id=1 lo crea el seeder, pero `migrate` corre siempre antes que
-- `db:seed` (también en cada deploy), así que en instalaciones nuevas esta
-- migración se encuentra `channels` vacía y el INSERT siguiente viola la FK
-- `channel_locales_ibfk_1`. Se garantiza el channel mínimo con un insert
-- idempotente; sobre BDs ya sembradas es un no-op (y los campos que
-- referencian datos del seed los completa después el seeder).
INSERT INTO `channels` (`id`, `code`, `is_maintenance_on`, `created_at`, `updated_at`)
SELECT 1, 'default', 0, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP
WHERE NOT EXISTS (SELECT 1 FROM `channels` WHERE `id` = 1 OR `code` = 'default');

INSERT INTO `channel_locales` (`channel_id`, `locale_id`)
SELECT 1, `id` FROM `locales`
WHERE `code` = 'ja'
  AND NOT EXISTS (
    SELECT 1 FROM `channel_locales` WHERE `channel_id` = 1 AND `locale_id` = `locales`.`id`
  );
