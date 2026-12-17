import { PageHeader, SectionViews } from "@homelab/ui";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { PackageCheck } from "lucide-react";
import * as v from "valibot";

import { ConfigurationPanel } from "../features/configuration/ConfigurationPanel";
import { MaintenancePanel } from "../features/maintenance/MaintenancePanel";
import { RestartActivityDialog } from "../features/maintenance/RestartActivityDialog";
import { restartLocation } from "../features/maintenance/restartLocation";
import { AutomationLink } from "../features/mira/AutomationLink";
import { BuildDependencies } from "../features/releases/BuildDependencies";
import { ReleasesPanel } from "../features/releases/ReleasesPanel";
import { UpdatesPanel } from "../features/updates/UpdatesPanel";
import { useLinkedDialogFocus } from "../layout/useLinkedDialogFocus";

/**
 * Present software updates, confirmed maintenance and independently observed releases.
 * @returns The existing operations page with shared maintenance controls.
 */
export function Updates() {
    const { restartBatch } = v.parse(restartLocation, useSearch({ from: "/updates" }));
    useLinkedDialogFocus(restartBatch);
    const navigate = useNavigate({ from: "/updates" });
    return (
        <>
            <PageHeader
                actions={
                    <AutomationLink
                        event="security_update"
                        sections={{
                            configuration: "configuration_drift",
                            releases: null,
                            dependencies: null,
                            maintenance: null,
                        }}
                    />
                }
                icon={PackageCheck}
                title="Updates"
            />
            <SectionViews
                label="Updates sections"
                sections={[
                    {
                        id: "software",
                        list: true,
                        label: "Software",
                        content: <UpdatesPanel />,
                    },
                    {
                        id: "maintenance",
                        list: true,
                        label: "Restarts",
                        content: <MaintenancePanel />,
                    },
                    {
                        id: "configuration",
                        list: true,
                        label: "Configuration",
                        content: <ConfigurationPanel />,
                    },
                    { id: "releases", label: "Releases", content: <ReleasesPanel /> },
                    {
                        id: "dependencies",
                        list: true,
                        label: "Source dependencies",
                        content: <BuildDependencies />,
                    },
                ]}
            />
            {restartBatch && (
                <RestartActivityDialog
                    kind="notification"
                    id={restartBatch}
                    title="Service restarts need attention"
                    onClose={() =>
                        void navigate({
                            search: {},
                            hash: true,
                            hashScrollIntoView: false,
                            resetScroll: false,
                            replace: true,
                        })
                    }
                />
            )}
        </>
    );
}
