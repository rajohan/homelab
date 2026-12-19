import { useNavigate, useSearch } from "@tanstack/react-router";
import * as v from "valibot";

import { useInspectorRoute } from "../../layout/useInspectorSelection";
import { incidentLocation } from "./incidentLocation";
import { LinkedIncident } from "./LinkedIncident";

/** Open one incident from a notification or bookmarked occurrence and return to its feed on close.
 * @returns The selected detail view, including lookup and missing-record states.
 */
export function IncidentFromLocation() {
    const params = v.parse(incidentLocation, useSearch({ from: "/alerts" }));
    const navigate = useNavigate({ from: "/alerts" });
    const focus = params.notice ?? params.incident;
    const kind = params.notice ? "notification" : "incident";

    useInspectorRoute(focus, () => {
        void navigate({
            to: "/alerts",
            search: {},
            hash: true,
            replace: true,
            resetScroll: false,
            hashScrollIntoView: false,
        });
    });
    return (
        <LinkedIncident
            fromFeed
            focus={focus}
            kind={kind}
            onClose={(state) => {
                const view = state ?? params.view ?? "current";
                void navigate({
                    to: "/alerts",
                    search: { view },
                    hash: view === "resolved" ? "resolved" : "incidents",
                    resetScroll: false,
                    hashScrollIntoView: false,
                    replace: true,
                });
            }}
        />
    );
}
