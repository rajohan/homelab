import { queryRefresh } from "@homelab/ui";
import { queryOptions } from "@tanstack/react-query";

import { api } from "../../api/client";

/** Authorized questions and reviews shared by Overview and conversation links. */
export const operatorInbox = queryOptions({
    queryKey: ["operations", "mira", "proposals", "inbox"],
    queryFn: ({ signal }) => api.mira.proposals.inbox.query(undefined, { signal }),
    ...queryRefresh("normal"),
});
