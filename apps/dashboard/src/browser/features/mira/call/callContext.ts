import { createContext } from "react";

import type { LiveCall } from "./liveCall";

type CallActions = {
    readonly call: LiveCall | undefined;
    readonly open: (call: LiveCall) => void;
    readonly dismiss: () => void;
};

/** Access to the one call owned by this signed-in dashboard tab. */
export const CallContext = createContext<CallActions>({
    call: undefined,
    open: () => {},
    dismiss: () => {},
});
