-- Chats e históricos del agente de IA del panel (épica #78, issue #80).
-- Cada admin ve solo sus chats; las llamadas a herramientas quedan registradas
-- como filas role='tool' para trazabilidad de las escrituras.
CREATE TABLE IF NOT EXISTS `ai_chats` (
    `id` BIGINT PRIMARY KEY AUTOINCREMENT,
    `admin_id` BIGINT NOT NULL,
    `title` VARCHAR(255) NULL,
    `created_at` DATETIME NULL,
    `updated_at` DATETIME NULL
);
CREATE INDEX IF NOT EXISTS `ai_chats_admin_id_index` ON `ai_chats` (`admin_id`);

CREATE TABLE IF NOT EXISTS `ai_messages` (
    `id` BIGINT PRIMARY KEY AUTOINCREMENT,
    `chat_id` BIGINT NOT NULL,
    `role` VARCHAR(16) NOT NULL, -- user | assistant | tool
    `content` LONGTEXT NULL,
    `attachments` LONGTEXT NULL, -- JSON [{name, mime, url}]
    `tool_name` VARCHAR(64) NULL,
    `tool_args` LONGTEXT NULL,   -- JSON de los argumentos de la herramienta
    `created_at` DATETIME NULL
);
CREATE INDEX IF NOT EXISTS `ai_messages_chat_id_index` ON `ai_messages` (`chat_id`);
