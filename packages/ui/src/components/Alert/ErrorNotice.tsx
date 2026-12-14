import { isCancellation } from "../../lib/isCancellation";
import { Notice } from "./Notice";

/**
 * Report explicit cancellations politely and announce failures immediately.
 * @returns The component's rendered content for its current state.
 */
export function ErrorNotice({ error }: { error: unknown }) {
    return (
        <Notice tone={isCancellation(error) ? "neutral" : "danger"}>
            {error instanceof Error ? error.message : "The request failed."}
        </Notice>
    );
}
