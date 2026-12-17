import { isCancellation } from "../../lib/isCancellation";
import { Notice } from "./Notice";

/**
 * Report explicit cancellations politely and announce failures immediately.
 * @param props - The original failure and an optional source for independent reads.
 * @returns A polite cancellation or an urgent failure.
 */
export function ErrorNotice({
    error,
    source,
}: {
    error: unknown;
    source?: string | undefined;
}) {
    return (
        <Notice tone={isCancellation(error) ? "neutral" : "danger"}>
            {source && <span className="block font-semibold">{source}</span>}
            {error instanceof Error ? error.message : "The request failed."}
        </Notice>
    );
}
