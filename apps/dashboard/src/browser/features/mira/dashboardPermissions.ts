import { capabilityDetails } from "@homelab/contracts/permissions";

// The same grant can protect a narrower operation when used inside a run.
export const dashboardPermissions = {
    ...capabilityDetails,
    "mira:jobs:submit": {
        group: "Jobs",
        label: "Run other registered jobs",
        description:
            "Queue checks and prepare releases with Run jobs and the job’s own permission.",
    },
    "updates:configure": {
        group: "Updates",
        label: "Run automatic updates",
        description:
            "Trigger existing policies with Run jobs and Run other registered jobs.",
    },
    "mira:deployments:manage": {
        group: "Releases",
        label: "Deploy and cancel releases",
        description:
            "Ask to deploy a prepared version, cancel a waiting release or recover a stalled executor.",
    },
    "mira:deployments:policy": {
        group: "Releases",
        label: "Change deployment policy",
        description: "Ask to change the release window, scope or pause state.",
    },
    "mira:updates:policy": {
        group: "Updates",
        label: "Change update policies",
        description: "Ask to change automatic updates for a target, host or fleet.",
    },
    "mira:updates:configuration": {
        group: "Updates",
        label: "Apply host configuration",
        description: "Ask to apply reviewed release files and restart affected services.",
    },
    "mira:updates:operator": {
        group: "Updates",
        label: "Install updates requiring confirmation",
        description:
            "Ask to install the latest version or update and restart the Home Assistant VM.",
    },
    "mira:maintenance:hosts": {
        group: "Maintenance",
        label: "Restart hosts and groups",
        description: "Ask to restart a host or the reviewed set of services.",
    },
    "mira:security:manage": {
        group: "Monitoring",
        label: "Manage Edge security",
        description:
            "Ask to change blocking, exemptions, lists or CrowdSec registration.",
    },
    "mira:notifications:phone": {
        group: "Notifications",
        label: "Manage phone alerts",
        description:
            "Read delivery status and ask to switch Pushover on or off for everyone.",
    },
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
    "mira:conversations:delete": {
        group: "Mira",
        label: "Delete other chats",
        description:
            "Delete a finished chat and its threads. Requires chat history in both chats.",
    },
    "mira:reports:delete": {
        group: "Mira",
        label: "Delete reports",
        description: "Remove report content and keep its references and run history.",
    },
    "tasks:delete": {
        group: "Tasks",
        label: "Delete tasks",
        description: "Remove task details, progress notes and linked code job content.",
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

export type DashboardPermission = keyof typeof dashboardPermissions;

/** Narrow server names before using local labels.
 * @param code - Permission returned by the dashboard.
 * @returns Whether the installed client can edit this permission.
 */
export function knownPermission(code: string): code is DashboardPermission {
    return Object.hasOwn(dashboardPermissions, code);
}
