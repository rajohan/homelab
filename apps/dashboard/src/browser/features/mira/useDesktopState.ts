import { useQuery } from "@tanstack/react-query";

import { hasDesktopBridge, requestDesktop } from "./desktopClient";
export const stateKey = ["mira", "desktop"] as const;

/** Share one local pairing and availability check across computer settings.
 * @param poll - Only the main desktop card schedules refreshes for the shared state.
 * @returns The native state query, disabled outside the Windows app.
 */
export function useDesktopState(poll = false) {
    return useQuery({
        queryKey: stateKey,
        queryFn: ({ signal }) => requestDesktop({ action: "state" }, signal),
        enabled: poll && hasDesktopBridge(),
        refetchInterval: 2000,
        retry: false,
    });
}
