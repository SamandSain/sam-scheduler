ALTER TABLE sam_company_objects
    ADD COLUMN retired boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT sam_company_object_retired_calendar CHECK (NOT retired OR kind = 'calendar');
