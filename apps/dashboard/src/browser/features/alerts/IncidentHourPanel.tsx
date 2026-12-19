import { ChoiceBar, Inspector } from "@homelab/ui";
import { ChartNoAxesColumn } from "lucide-react";
import { useState } from "react";

import { IncidentList } from "./IncidentList";
import {
    type IncidentHour,
    type IncidentTransition,
    useIncidentFeed,
} from "./incidentQueries";

/** Open the chosen side of an hourly bar and keep both transition lists within reach.
 * @param props - The original counts, exact interval, selected transition and navigation actions.
 * @returns An inspector with one paginated list and links to individual occurrences.
 */
export function IncidentHourPanel({
    hour,
    description,
    initial,
    onClose,
}: {
    readonly hour: IncidentHour;
    readonly description: string;
    readonly initial: IncidentTransition["kind"];
    readonly onClose: () => void;
}) {
    const [kind, setKind] = useState(initial);
    const feed = useIncidentFeed({ kind, start: hour.start });
    return (
        <Inspector
            icon={ChartNoAxesColumn}
            title="Incident activity"
            description={description}
            returnTo="incidents"
            onClose={onClose}
        >
            <div className="incident-workspace space-y-3">
                <ChoiceBar
                    fullWidth
                    options={[
                        { value: "opened", label: "Opened", count: hour.opened },
                        { value: "resolved", label: "Resolved", count: hour.resolved },
                    ]}
                    label="Incident activity"
                    value={kind}
                    onChange={setKind}
                />
                <IncidentList
                    key={kind}
                    feed={feed}
                    empty={`No incidents ${kind} during this hour.`}
                />
            </div>
        </Inspector>
    );
}
