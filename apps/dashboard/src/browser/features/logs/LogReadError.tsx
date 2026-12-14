import { Button, Notice } from "@homelab/ui";
import { RotateCw } from "lucide-react";

/** Show a failed log read beside the filters while keeping earlier records available.
 * @returns The read error and a retry that preserves the live switch.
 */
export function LogReadError({
    error,
    busy,
    retry,
}: {
    readonly error: Error;
    readonly busy: boolean;
    readonly retry: () => void;
}) {
    return (
        <Notice tone="danger">
            <div className="flex flex-wrap items-center gap-2">
                <span className="min-w-0 flex-1 basis-48">{error.message}</span>
                <Button
                    size="sm"
                    variant="secondary"
                    icon={RotateCw}
                    busy={busy}
                    onClick={retry}
                >
                    Try again
                </Button>
            </div>
        </Notice>
    );
}
