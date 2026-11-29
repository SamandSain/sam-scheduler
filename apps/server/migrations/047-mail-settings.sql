-- SAM User E-Mail settings (INTERFACE-034): one revisioned settings document per account, with the SMTP password kept in
-- its own column that no read ever returns. sam_mail_capture is SAM's local mail capture: a test message is recorded
-- here and is never delivered anywhere. An account reads and writes only its own rows.
CREATE TABLE sam_mail_settings (
    account_id text PRIMARY KEY REFERENCES sam_accounts(account_id) ON DELETE CASCADE,
    revision bigint NOT NULL CHECK (revision > 0),
    payload jsonb NOT NULL,
    sha256 text NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    password text,
    updated_at timestamptz NOT NULL DEFAULT statement_timestamp()
);
CREATE TABLE sam_mail_capture (
    capture_id bigserial PRIMARY KEY,
    account_id text NOT NULL REFERENCES sam_accounts(account_id) ON DELETE CASCADE,
    from_address text NOT NULL,
    to_address text NOT NULL,
    subject text NOT NULL,
    body text NOT NULL,
    host text NOT NULL,
    port integer NOT NULL,
    security text NOT NULL,
    captured_at timestamptz NOT NULL DEFAULT statement_timestamp()
);
CREATE INDEX sam_mail_capture_account ON sam_mail_capture (account_id, capture_id DESC);
