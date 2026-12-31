CREATE TABLE public.mira_voice_preferences (
    owner text PRIMARY KEY,
    voice text NOT NULL CHECK (length(voice) BETWEEN 1 AND 32),
    live_model text NOT NULL CHECK (length(live_model) BETWEEN 1 AND 120)
);

-- One spoken turn is a normal message. A delegation and a retried save
-- can refer to the same words without inserting them twice.
ALTER TABLE public.mira_messages ADD COLUMN speech_id uuid;
CREATE UNIQUE INDEX mira_messages_speech ON public.mira_messages (conversation_id,speech_id)
    WHERE speech_id IS NOT NULL;
