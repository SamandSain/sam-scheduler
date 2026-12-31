-- Spreadsheets whose headings SAM does not know (bring.rs): what a person said each column holds, by the file's name or its name in an archive,
-- and the names of those nobody has said it of yet.
ALTER TABLE sam_bring_files ADD COLUMN said jsonb NOT NULL DEFAULT '{}', ADD COLUMN unsaid jsonb NOT NULL DEFAULT '[]';
-- What was said once holds for every sheet with the same headings: `headings` is the SHA-256 of them.
CREATE TABLE sam_sheet_columns (
    headings text PRIMARY KEY CHECK (headings ~ '^[0-9a-f]{64}$'),
    columns jsonb NOT NULL,
    said_at timestamptz NOT NULL DEFAULT statement_timestamp()
);
