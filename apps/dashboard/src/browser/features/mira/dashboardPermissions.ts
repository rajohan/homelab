import { capabilityDetails } from "@homelab/contracts/permissions";

// The same grant can protect a narrower operation when used inside a run.
export const dashboardPermissions = {
    ...capabilityDetails,
    "schedules:read": {
        ...capabilityDetails["schedules:read"],
        group: "Job schedules",
        label: "View job schedules",
    },
    "schedules:write": {
        ...capabilityDetails["schedules:write"],
        group: "Job schedules",
        label: "Manage job schedules",
    },
    "mira:schedules:read": {
        group: "Mira schedules",
        label: "Read schedules",
        description:
            "View prompts and triggers, inspect mail scope and preview test events.",
    },
    "mira:schedules:edit": {
        group: "Mira schedules",
        label: "Edit schedules",
        description: "Ask to add a paused schedule or change an existing one.",
    },
    "mira:schedules:switch": {
        group: "Mira schedules",
        label: "Pause and resume schedules",
        description:
            "Ask to change a schedule’s status without changing integration access.",
    },
    "mira:schedules:run": {
        group: "Mira schedules",
        label: "Run schedules",
        description: "Ask to run a saved version once, including while paused.",
    },
    "mira:schedules:delete": {
        group: "Mira schedules",
        label: "Delete schedules",
        description: "Ask to retire a schedule and interrupt queued work.",
    },
    "mira:team:read": {
        group: "Team",
        label: "Read team setup",
        description: "View specialist instructions, flow steps and channel membership.",
    },
    "mira:team:profiles": {
        group: "Team",
        label: "Edit specialists",
        description:
            "Ask to create or edit profiles while keeping their existing permissions.",
    },
    "mira:team:flows": {
        group: "Team",
        label: "Edit flows",
        description: "Ask to create or edit saved work and review steps.",
    },
    "mira:team:channels": {
        group: "Team",
        label: "Edit channels",
        description: "Ask to change a channel’s purpose, leader or members.",
    },
    "mira:team:delete": {
        group: "Team",
        label: "Remove team items",
        description:
            "Ask to delete a specialist, flow or channel. Channel threads stay in Chat.",
    },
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
        description: "Ask to deploy a prepared version or cancel a waiting release.",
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
