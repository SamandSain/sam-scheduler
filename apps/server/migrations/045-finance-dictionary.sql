-- SAM enterprise funding source dictionary (RESOURCES-012): one shared, revisioned document, the same one the
-- standalone workspace keeps (sam_domain::finance_dictionary). The sources, their parents and default shares live
-- in the payload; the server validates it before it is stored. Revision 0 is the empty dictionary and is not
-- stored. A project's funding source may name an entry; changing this document never rewrites a project.
CREATE TABLE sam_finance_dictionary (
    only_row boolean PRIMARY KEY DEFAULT true CHECK (only_row),
    revision bigint NOT NULL CHECK (revision > 0),
    payload jsonb NOT NULL,
    sha256 text NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    updated_by text NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT statement_timestamp()
);
