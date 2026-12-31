import { createContext } from "react";

import type { LiveCall } from "./liveCall";

export type CallRequest = {
    readonly call: LiveCall;
    readonly save: boolean;
    readonly history: boolean;
};

type CallActions = {
    readonly call: LiveCall | undefined;
    readonly open: (request: CallRequest) => void;
    readonly dismiss: () => void;
};

/** Access to the one call owned by this signed-in dashboard tab. */
export const CallContext = createContext<CallActions>({
    call: undefined,
    open: () => {},
    dismiss: () => {},
});
