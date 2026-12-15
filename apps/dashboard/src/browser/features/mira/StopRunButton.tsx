import { Button } from "@homelab/ui";
import { Square } from "lucide-react";

/**
 * Stop the run in progress, as the composer and an assignment's conversation offer it.
 * @returns A button that asks for the stop, or shows that the run is stopping.
 */
export function StopRunButton({
    stopping,
    pending,
    onStop,
}: {
    /** The run has been asked to stop and has not finished yet. */
    readonly stopping: boolean;
    /** The request to stop is under way. */
    readonly pending: boolean;
    readonly onStop: (() => void) | undefined;
}) {
    return (
        <Button
            variant="stop"
            className="@max-[20rem]/attachment-picker:size-11 @max-[20rem]/attachment-picker:px-0"
            title={stopping ? "Stopping" : "Stop"}
            busy={pending}
            disabled={stopping}
            onClick={onStop}
        >
            <Square size={16} aria-hidden="true" />
            <span className="@max-[20rem]/attachment-picker:sr-only">
                {stopping ? "Stopping" : "Stop"}
            </span>
        </Button>
    );
}
