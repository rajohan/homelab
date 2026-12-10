-- The message an operator's chat reply suggests they send next, which the composer
-- offers until they write their own.
SET LOCAL lock_timeout = '15s';

ALTER TABLE mira_messages ADD COLUMN suggestion text;
ALTER TABLE mira_messages ADD CONSTRAINT mira_messages_suggestion_length
    CHECK (length(suggestion) <= 500);
