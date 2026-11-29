-- Explicit sibling order for EPS nodes. NULL means "not placed in the order": such a node follows the
-- ordered ones among its siblings, sorted by ID (the original behaviour, so existing rows are unchanged).
ALTER TABLE sam_migration_eps_nodes ADD COLUMN position integer CHECK (position IS NULL OR position >= 0);
