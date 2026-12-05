import type { MiraCodeJob } from "@homelab/contracts/miraCodeJobs";
export const codeJobTones: Record<
    MiraCodeJob["state"],
    "neutral" | "info" | "positive" | "warning" | "danger"
> = {
    draft: "neutral",
    queued: "info",
    running: "info",
    completed: "positive",
    failed: "danger",
    cancelled: "neutral",
    needs_attention: "warning",
};
export const codeJobCleanupLabels = {
    confirmed: "Confirmed",
    pending: "Pending",
    not_needed: "No sandbox requested",
} as const;
export const codeJobCleanupDescriptions = {
    confirmed: "Sandbox cleanup confirmed",
    pending: "Sandbox cleanup pending",
    not_needed: "No sandbox requested",
} as const;

export const codeJobPhaseLabels: Record<string, string> = {
    idle: "Awaiting review",
    admitted: "Preparing job",
    creating: "Starting sandbox",
    waiting: "Waiting for sandbox",
    opening: "Preparing job",
    inputs: "Copying inputs",
    uploading: "Copying inputs",
    ready: "Preparing command",
    submitting: "Starting command",
    executing: "Running command",
    collecting: "Saving results",
    cleaning: "Removing sandbox",
    closed: "Finished",
};
