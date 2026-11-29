-- Keep the account key for authorship and reserve the name permanently.
ALTER TABLE sam_accounts ADD COLUMN deleted_at timestamptz;
ALTER TABLE sam_accounts ADD CONSTRAINT sam_deleted_account_has_no_credentials CHECK (
    deleted_at IS NULL OR (disabled AND token_digest IS NULL AND password_hash IS NULL)
);

CREATE FUNCTION sam_preserve_deleted_account() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.deleted_at IS NOT NULL THEN
        RAISE EXCEPTION 'The deleted SAM account name is reserved for history.' USING ERRCODE = '23514';
    END IF;
    IF TG_OP = 'DELETE' THEN
        RETURN OLD;
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER sam_preserve_deleted_account BEFORE UPDATE OR DELETE ON sam_accounts
    FOR EACH ROW EXECUTE FUNCTION sam_preserve_deleted_account();

-- Serialize new access assignments against deletion of their recipient. Historical
-- references to that same account key, including backup restore, remain valid.
CREATE FUNCTION sam_require_live_access_recipient() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    recipient text;
BEGIN
    IF TG_TABLE_NAME = 'sam_project_locks' THEN
        recipient := NEW.holder_account_id;
    ELSE
        recipient := NEW.account_id;
    END IF;
    PERFORM 1 FROM sam_accounts WHERE account_id = recipient AND deleted_at IS NULL FOR KEY SHARE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'Access requires a current SAM account.' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER sam_live_membership_recipient BEFORE INSERT OR UPDATE OF account_id ON sam_project_memberships
    FOR EACH ROW EXECUTE FUNCTION sam_require_live_access_recipient();
CREATE TRIGGER sam_live_admin_recipient BEFORE INSERT OR UPDATE OF account_id ON sam_admins
    FOR EACH ROW EXECUTE FUNCTION sam_require_live_access_recipient();
CREATE TRIGGER sam_live_eps_recipient BEFORE INSERT OR UPDATE OF account_id ON sam_eps_managers
    FOR EACH ROW EXECUTE FUNCTION sam_require_live_access_recipient();
CREATE TRIGGER sam_live_offline_recipient BEFORE INSERT OR UPDATE OF account_id ON sam_offline_accounts
    FOR EACH ROW EXECUTE FUNCTION sam_require_live_access_recipient();
CREATE TRIGGER sam_live_offline_session_recipient BEFORE INSERT OR UPDATE OF account_id ON sam_offline_sessions
    FOR EACH ROW EXECUTE FUNCTION sam_require_live_access_recipient();
CREATE TRIGGER sam_live_lock_recipient BEFORE INSERT OR UPDATE OF holder_account_id ON sam_project_locks
    FOR EACH ROW EXECUTE FUNCTION sam_require_live_access_recipient();
CREATE TRIGGER sam_live_session_recipient BEFORE INSERT OR UPDATE OF account_id ON sam_password_sessions
    FOR EACH ROW EXECUTE FUNCTION sam_require_live_access_recipient();
