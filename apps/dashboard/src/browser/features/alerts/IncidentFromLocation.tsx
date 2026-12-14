import { ErrorNotice, LoadingState, Modal } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { useNavigate, useSearch } from "@tanstack/react-router";
import * as v from "valibot";

import { api } from "../../api/client";
import { useLinkedDialogFocus } from "../../layout/useLinkedDialogFocus";
import { IncidentDetails } from "./IncidentDetails";
import { incidentLocation } from "./incidentLocation";
import { incidentSummary } from "./incidentQueries";

/** Open one incident from a notification or bookmarked occurrence and return to its feed on close.
 * @returns The selected detail dialog, including lookup and missing-record states.
 */
export function IncidentFromLocation() {
    const params = v.parse(incidentLocation, useSearch({ from: "/alerts" }));
    const navigate = useNavigate({ from: "/alerts" });
    const focus = params.notice ?? params.incident;
    const kind = params.notice ? "notification" : "incident";
    const occurrence = useQuery({
        queryKey: ["operations", "alerts", "occurrence", kind, focus],
        enabled: Boolean(focus),
        queryFn: ({ signal }) =>
            api.alerts.occurrence.query({ kind, id: focus ?? "" }, { signal }),
        retry: false,
        refetchInterval: focus ? 15_000 : false,
    });
    useLinkedDialogFocus(focus && (occurrence.data?.id ?? focus), "incident");
    const current = useQuery({
        ...incidentSummary,
        enabled: Boolean(focus) && occurrence.data?.state !== "resolved",
    });
    const unavailable =
        occurrence.isError ||
        current.isError ||
        !current.data?.capturedAt ||
        !current.data.configured ||
        current.data.stale;
    const close = () => {
        let view = params.view ?? "current";
        if (occurrence.data)
            view = occurrence.data.state === "resolved" ? "resolved" : "current";
        void navigate({
            to: "/alerts",
            search: { view },
            hash: view === "resolved" ? "resolved" : "incidents",
            resetScroll: false,
            hashScrollIntoView: false,
            replace: true,
        });
    };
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
                <Modal title="Incident details" onClose={close}>
                    {occurrence.isPending && (
                        <LoadingState label="Loading this incident…" />
                    )}
                    {occurrence.isError && <ErrorNotice error={occurrence.error} />}
                    {occurrence.isSuccess && (
                        <p className="text-sm text-primary-300">
                            This occurrence is no longer in the monitoring history.
                        </p>
                    )}
                </Modal>
            )}
        </>
    );
}
