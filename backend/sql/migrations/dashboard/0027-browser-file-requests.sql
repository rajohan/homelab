-- A file control or download link the operator pressed in the page is kept apart from
-- what Mira last saw of it, so the operator can move a file while Mira works.
SET LOCAL lock_timeout = '15s';

ALTER TABLE mira_browser_consoles
    ADD COLUMN file_frame jsonb,
    ADD COLUMN file_frame_at timestamp with time zone,
    ADD CONSTRAINT mira_browser_console_file_frame CHECK
        ((file_frame IS NULL) = (file_frame_at IS NULL)),
    ADD CONSTRAINT mira_browser_console_file_size CHECK
        (file_frame IS NULL OR (jsonb_typeof(file_frame) = 'object' AND octet_length(file_frame::text) <= 65536));
