import type { MiraRun } from "@homelab/contracts/mira";

import { ComputerControl } from "../ComputerControl";
import { useComputerAccess } from "../useComputerAccess";

/** Keep the PC grant separate from the camera and video controls during a compact call.
 * @returns A stop control only while the current call has an active or pending PC session.
 */
export function CallComputer({ run }: { readonly run: MiraRun | null }) {
    const sharing = useComputerAccess(run);
    return <ComputerControl sharing={sharing} />;
}
