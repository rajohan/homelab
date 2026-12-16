import { EmptyState, Inspector, QueryStatus } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";

import { api } from "../../api/client";
import { useLinkedDialogFocus } from "../../layout/useLinkedDialogFocus";
import { useExpired } from "../operations/useExpired";
import { IncidentDetails } from "./IncidentDetails";
import { incidentSummary } from "./incidentQueries";

/** Resolve both an incident and the notification that points at its exact occurrence.
 * @param props - Lookup key and caller-specific return destination.
 * @returns The incident with its original freshness, error and missing states.
 */
export function LinkedIncident({
    focus,
    kind,
    fromFeed = false,
    onClose,
}: {
    readonly focus: string | undefined;
    readonly kind: "notification" | "incident";
    readonly fromFeed?: boolean;
    readonly onClose: (state?: "resolved" | "current") => void;
}) {
    const occurrence = useQuery({
        queryKey: ["operations", "alerts", "occurrence", kind, focus],
        enabled: Boolean(focus),
        queryFn: ({ signal }) =>
            api.alerts.occurrence.query({ kind, id: focus ?? "" }, { signal }),
        retry: false,
        refetchInterval: focus ? 15_000 : false,
    });
    useLinkedDialogFocus(
        fromFeed && focus ? (occurrence.data?.id ?? focus) : undefined,
        "incident"
    );
    const current = useQuery({
        ...incidentSummary,
        enabled: Boolean(focus) && occurrence.data?.state !== "resolved",
    });
    const expired = useExpired(
        Math.min(Date.parse(current.data?.capturedAt ?? ""), current.dataUpdatedAt) +
            180_000
    );
    const unavailable =
        expired ||
        occurrence.isError ||
        current.isError ||
        !current.data?.capturedAt ||
        !current.data.configured ||
        current.data.stale;

    function close() {
        if (!occurrence.data) {
            onClose();
            return;
        }
        onClose(occurrence.data.state === "resolved" ? "resolved" : "current");
    }
    return (
        <>
            {focus && occurrence.data && (
                <IncidentDetails
                    incident={occurrence.data}
                    unavailable={unavailable && occurrence.data.state !== "resolved"}
                    onClose={close}
                />
            )}
            {focus && !occurrence.data && (
                <Inspector title="Incident details" onClose={close}>
                    <QueryStatus query={occurrence} label="Loading this incident…" />
                    {occurrence.isSuccess && (
                        <EmptyState message="This occurrence is no longer in the monitoring history." />
                    )}
                </Inspector>
            )}
        </>
    );
}
