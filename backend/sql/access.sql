-- Personal task and calendar grants belong to the operator who enabled them.
CREATE TABLE IF NOT EXISTS automation_personal_owners (
    account_id uuid PRIMARY KEY REFERENCES automation_accounts (id) ON DELETE CASCADE,
    owner uuid NOT NULL
);
