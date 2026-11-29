-- SAM currency dictionary (ADMINISTRATION-015, part 1): one shared, revisioned document, the same one the
-- standalone workspace keeps. The base currency and every exchange rate live inside the payload; the server
-- validates it (sam_domain::currencies) before it is stored. Stored money is never rewritten by the dictionary.
CREATE TABLE sam_currency_dictionary (
    only_row boolean PRIMARY KEY DEFAULT true CHECK (only_row),
    revision bigint NOT NULL CHECK (revision > 0),
    payload jsonb NOT NULL,
    sha256 text NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    updated_by text NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT statement_timestamp()
);
