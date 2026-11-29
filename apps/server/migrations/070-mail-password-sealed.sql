-- E-Mail settings SMTP password encrypted at rest (INTERFACE-034; ADMINISTRATION-008 "match the expected result": encrypts the secrets
-- it keeps and leaves backups to disk or database-server encryption). password_sealed holds AES-256-GCM output under
-- the server's key, which lives outside the database (SAM_SECRET_KEY_FILE): "v1:<key id>:<hex of nonce, ciphertext
-- and tag>". The older column `password` held the password as plain text. It stays only so that a database or backup
-- from before this migration can be upgraded: `sam-server migrate` encrypts each such value into password_sealed and
-- empties `password` in the same transaction as this migration (without the key it refuses and changes nothing), and
-- restore does the same for an older backup after checking it against its manifest. SAM never writes a value into
-- `password` again, a read refuses a row that still has one, and the server does not start while any remains.
ALTER TABLE sam_mail_settings
    ADD COLUMN password_sealed text CHECK (password_sealed ~ '^v1:[0-9a-f]{16}:([0-9a-f]{2}){29,}$'),
    ADD CONSTRAINT sam_mail_settings_one_password CHECK (password IS NULL OR password_sealed IS NULL);
COMMENT ON COLUMN sam_mail_settings.password IS
    'Plain-text SMTP password from before encryption at rest; emptied by the upgrade and by restore, never written by SAM.';
COMMENT ON COLUMN sam_mail_settings.password_sealed IS
    'SMTP password encrypted with the server key named by SAM_SECRET_KEY_FILE; never returned by any route.';
