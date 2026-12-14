import { queryOptions } from "@tanstack/react-query";

import { api } from "../../api/client";

/** Shared voice availability for the composer and Chat settings. */
export const voiceModels = queryOptions({
    queryKey: ["operations", "mira", "voice-models"],
    queryFn: ({ signal }) => api.mira.voice.models.query(undefined, { signal }),
    staleTime: 60_000,
});
