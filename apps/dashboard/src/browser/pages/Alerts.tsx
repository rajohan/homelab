import { PageHeader, SectionViews } from "@homelab/ui";
import { useSearch } from "@tanstack/react-router";
import { BellRing } from "lucide-react";
import * as v from "valibot";

import { AlertsPanel } from "../features/alerts/AlertsPanel";
import { IncidentFromLocation } from "../features/alerts/IncidentFromLocation";
import { incidentLocation } from "../features/alerts/incidentLocation";
import { RecurringIncidents } from "../features/alerts/RecurringIncidents";
import { RulesPanel } from "../features/alerts/RulesPanel";
import { AutomationLink } from "../features/mira/AutomationLink";

/**
 * Keep the alerts integration inside the common dashboard layout.
 * @returns The page heading and independent alerts view.
 */
export function Alerts() {
    const { view } = v.parse(incidentLocation, useSearch({ from: "/alerts" }));
    return (
        <>
            <PageHeader
                actions={
                    <AutomationLink
                        event="incident_opened"
                        sections={{ resolved: "incident_resolved", rules: null }}
                    />
                }
                icon={BellRing}
                title="Incidents"
            />
            <SectionViews
                label="Incident sections"
                defaultSection={view === "resolved" ? "resolved" : "incidents"}
                sections={[
                    {
                        id: "incidents",
                        list: true,
                        label: "Current incidents",
                        content: <AlertsPanel state="current" />,
                    },
                    {
                        id: "resolved",
                        list: true,
                        label: "Resolution history",
                        content: <AlertsPanel state="resolved" />,
                    },
                    {
                        id: "recurring",
                        list: true,
                        label: "Recurring",
                        content: <RecurringIncidents />,
                    },
                    {
                        id: "rules",
                        list: true,
                        label: "Monitoring rules",
                        content: <RulesPanel />,
                    },
                ]}
            />
            <IncidentFromLocation />
        </>
    );
}
