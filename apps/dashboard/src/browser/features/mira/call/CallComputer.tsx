import type { MiraRun } from "@homelab/contracts/mira";
import { useState } from "react";

import { ComputerAccessDialog } from "../ComputerAccessDialog";
import { ComputerControl } from "../ComputerControl";
import { useComputerAccess } from "../useComputerAccess";

/** Keep the PC grant separate from the camera and video controls during a compact call.
 * @returns The same PC control and picker as the conversation behind the call.
 */
export function CallComputer({ run }: { readonly run: MiraRun | null }) {
    const sharing = useComputerAccess(run);
    const [open, setOpen] = useState(false);
    return (
        <>
            <ComputerControl
                sharing={sharing}
                showPicker
                onManage={() => setOpen(true)}
            />
            {open && (
                <ComputerAccessDialog
                    key={run?.id ?? "no-run"}
                    run={run}
                    sharing={sharing}
                    onClose={() => setOpen(false)}
                />
            )}
        </>
    );
}
