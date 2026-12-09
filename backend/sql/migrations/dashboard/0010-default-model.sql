-- The model and thinking level the operator chose for work that names neither.
ALTER TABLE mira_runtime_status
    ADD COLUMN chosen_model text,
    ADD COLUMN chosen_effort text;
