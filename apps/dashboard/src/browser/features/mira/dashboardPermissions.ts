import { type Capability, capabilityDetails } from "@homelab/contracts/permissions";

// The same grant can protect a narrower operation when used inside a run.
export const dashboardPermissions: typeof capabilityDetails = {
    ...capabilityDetails,
    "mira:agents:read": {
        group: "Mira",
        label: "Search by specialist",
        description: "Match schedules and linked records by specialist name.",
    },
    "mira:conversations:read": {
        group: "Mira",
        label: "Show linked chat titles",
        description: "Include chat titles in run results when chat history is enabled.",
    },
    "updates:publish": {
        group: "Updates",
        label: "Collect update inventory",
        description: "Start the registered host collector with Read update inventory.",
    },
    "maintenance:restart": {
        group: "Maintenance",
        label: "Propose a service restart",
        description:
            "Requires Read update inventory, Run jobs and approval of the selected service.",
    },
};

/** Narrow server names before using local labels.
 * @param code - Permission returned by the dashboard.
 * @returns Whether the installed client can edit this permission.
 */
export function knownPermission(code: string): code is Capability {
    return Object.hasOwn(dashboardPermissions, code);
}
