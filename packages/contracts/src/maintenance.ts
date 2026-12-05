import type { ToolContracts } from "./generated/tools";

export type MaintenanceResult =
    ToolContracts["ops_jobs_detail"]["unpagedOutput"]["run"]["results"][number];

/** Operator-facing progress for a restart verified by an independent Proxmox controller. */
export const controllerRestartMessages = {
    waiting: "Waiting for active work to finish.",
    submitted: "Proxmox is verifying the restart.",
    verified: "Recovery verified by Proxmox.",
    refused: "Restart was not started.",
    unverified: "Recovery could not be verified. Inspect the target before retrying.",
} satisfies Record<
    NonNullable<
        ToolContracts["ops_maintenance_controllerStatus"]["unpagedOutput"]
    >["phase"],
    string
>;
