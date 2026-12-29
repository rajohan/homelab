import type { ToolContracts } from "@homelab/contracts/generated/tools";

import { api } from "../../api/client";
import { useJobOperation } from "../jobs/useJobOperation";

type Control = ToolContracts["ops_security_control"]["input"];
type Observe = ToolContracts["ops_security_observe"]["input"];

/** Queue one verified change and keep its dialog pending until Edge has measured the result.
 * @returns The mutation, which fails with Edge's own words when the effect was not confirmed.
 */
export function useSecurityChange() {
    return useJobOperation(
        (input: Control, signal) => api.security.control.mutate(input, { signal }),
        true
    );
}

/** Queue the return to Observe, which needs a signed-in operator and no fresh status.
 * @returns The mutation, pending until Traefik has confirmed that nothing is refused.
 */
export function useSecurityObserve() {
    return useJobOperation(
        (input: Observe, signal) => api.security.observe.mutate(input, { signal }),
        true
    );
}
