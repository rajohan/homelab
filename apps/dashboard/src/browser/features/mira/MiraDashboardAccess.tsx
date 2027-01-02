import type { MiraDashboardProfile } from "@homelab/contracts/mira";
import {
    Badge,
    Button,
    FeedDisclosure,
    InventoryToolbar,
    queryRefresh,
    QueryStatus,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Cable, Settings2, ShieldCheck } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { DashboardPermissionEditor } from "./DashboardPermissionEditor";
import { dashboardPermissions, knownPermission } from "./dashboardPermissions";

/** Show which Dashboard permissions are available before the job and specialist restrictions apply.
 * @returns Live connection status, the permission list and the operator-only profile editor.
 */
export function MiraDashboardAccess() {
    const [editing, setEditing] = useState<MiraDashboardProfile>();
    const query = useQuery({
        queryKey: ["operations", "mira", "agents", "dashboard"],
        queryFn: ({ signal }) => api.mira.agents.dashboard.query(undefined, { signal }),
        ...queryRefresh("normal"),
        retry: false,
        gcTime: 0,
    });
    const profile = query.isError ? undefined : query.data;
    const separate = !!profile?.version;
    let status = <Badge>Not set up</Badge>;
    if (profile && !profile.ready) status = <Badge tone="warning">Not connected</Badge>;
    else if (profile?.enabled) status = <Badge tone="positive">Enabled</Badge>;
    else if (separate) status = <Badge>Paused</Badge>;
    const count = profile?.capabilities.length ?? 0;
    let button = profile?.account ? "Separate access" : "Set up";
    if (separate) button = "Edit permissions";
    return (
        <>
            <InventoryToolbar
                icon={ShieldCheck}
                title="Dashboard"
                badge={profile && status}
                primary={
                    profile && (
                        <Button
                            size="sm"
                            variant="secondary"
                            icon={Settings2}
                            title={button}
                            aria-label={button}
                            disabled={!profile.ready && !separate}
                            onClick={() => setEditing(profile)}
                        >
                            <span className="hidden @min-[29rem]/inventory-tools:inline">
                                {button}
                            </span>
                        </Button>
                    )
                }
            >
                <QueryStatus
                    query={query}
                    source="Mira access"
                    label="Checking permissions…"
                />
            </InventoryToolbar>
            {profile && (separate || profile.account) && (
                <FeedDisclosure
                    icon={<Cable className="text-primary-400" />}
                    title={
                        profile.account
                            ? "API account · " + profile.account
                            : "Separate access"
                    }
                    detail={count + (count === 1 ? " permission" : " permissions")}
                >
                    <ul className="grid min-w-0 grid-cols-[repeat(auto-fit,minmax(min(100%,17rem),1fr))] gap-2 text-sm wrap-anywhere">
                        {profile.capabilities.map((code) => (
                            <li key={code} className="flex items-center gap-2 p-1">
                                <ShieldCheck
                                    aria-hidden="true"
                                    className="shrink-0 text-primary-400"
                                    size={15}
                                />
                                {knownPermission(code)
                                    ? dashboardPermissions[code].label
                                    : code}
                            </li>
                        ))}
                    </ul>
                </FeedDisclosure>
            )}
            {editing && (
                <DashboardPermissionEditor
                    profile={editing}
                    onClose={() => setEditing(undefined)}
                />
            )}
        </>
    );
}
