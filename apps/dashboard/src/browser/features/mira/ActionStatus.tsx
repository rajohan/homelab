import { Badge } from "@homelab/ui";

import { miraStatusTone } from "./statusTone";

/** Use the same action labels for the chat, review panel and Jobs history.
 * @returns A state with an explicit review request only when the action is ready.
 */
export function ActionStatus({
    state,
    cleaning,
}: {
    readonly state: string;
    readonly cleaning?: boolean;
}) {
    if (state === "draft") {
        if (cleaning) return <Badge tone="info">Cleaning up</Badge>;
        return <Badge tone="warning">Review</Badge>;
    }
    return (
        <Badge tone={miraStatusTone(state)}>
            {state.charAt(0).toUpperCase() + state.slice(1).replaceAll("_", " ")}
        </Badge>
    );
}
