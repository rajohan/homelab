import type {
    maintenanceBatchRequestSchema,
    maintenanceRequestSchema,
} from "@homelab/contracts/maintenance";
import type {
    notificationBulkSchema,
    NotificationPage,
    notificationPageSchema,
} from "@homelab/contracts/notifications";
import type {
    AutomationAccount,
    AutomationCredential,
    createAutomationSchema,
    JobState,
    JobSummary,
    pageSchema,
    runFilterSchema,
    runJobSchema,
    scheduleConfigurationSchema,
    scheduleStateSchema,
    ScheduleSummary,
    scheduleUpdateSchema,
    updateAutomationSchema,
    versionedIdSchema,
    WorkerControl,
    workerControlSchema,
} from "@homelab/contracts/operations";
import type { Capability } from "@homelab/contracts/permissions";
import type { ResourceClass } from "@homelab/contracts/schedules";
import type { TableCursor } from "@homelab/contracts/tableSort";
import type { InferInput } from "valibot";

import { mutation, query } from "./mcp";
import type { RecordId } from "./types";

export const operations = {
    maintenance: {
        controllerStatus: query<
            RecordId | undefined,
            {
                label: string;
                phase: "refused" | "submitted" | "unverified" | "verified" | "waiting";
                started: string;
            } | null
        >("ops_maintenance_controllerStatus"),
        batchStatus: query<
            RecordId | undefined,
            {
                id: string;
                phase: "attention" | "complete" | "running" | "waiting";
                requestedAt: string;
                total: number;
                completed: number;
                skipped: number;
                skippedServices: {
                    target: string;
                    label: string;
                    reason: string;
                }[];
                failed: number;
                notAttempted: number;
                followUp: {
                    target: string;
                    label: string;
                    reason: string;
                }[];
                pending: number;
                active: string | null;
                activeSteps: {
                    target: string;
                    message: string;
                }[];
            } | null
        >("ops_maintenance_batchStatus"),
        plans: query<
            void,
            {
                target: string;
                label: string;
                impact: string;
                kind: "host" | "service";
                revision: string;
                capturedAt: string | null;
                proxmox: boolean;
                host: {
                    id: string;
                    label: string;
                };
                source: string;
                inspectTarget: string;
                fleetEvidence: "check-failed" | "measured" | "not-installed" | null;
                discovered: boolean;
                unit: string | null;
                allowed: boolean;
                external: boolean;
                reason: string | null;
                serviceEvidence:
                    | "check-failed"
                    | "measured"
                    | "not-installed"
                    | "stopped"
                    | null;
                observed: boolean;
                active: "active" | "inactive" | null;
                lastReportedRequired: boolean | null;
                lastReportedAt: string | null;
                required: boolean | null;
            }[]
        >("ops_maintenance_plans"),
        restartAll: mutation<InferInput<typeof maintenanceBatchRequestSchema>, RecordId>(
            "ops_maintenance_restartAll"
        ),
        request: mutation<
            InferInput<typeof maintenanceRequestSchema>,
            { readonly id: string }
        >("ops_maintenance_request"),
    },
    jobs: {
        activity: query<
            void,
            {
                runs: JobSummary[];
                restarts: (Pick<
                    JobSummary,
                    "createdAt" | "finishedAt" | "id" | "label" | "message" | "state"
                > & {
                    kind: "batch" | "controller";
                })[];
            }
        >("ops_jobs_activity"),
        list: query<
            InferInput<typeof runFilterSchema>,
            | {
                  runs: JobSummary[];
                  nextCursor: null;
                  nextSortCursor: TableCursor | null;
              }
            | {
                  runs: JobSummary[];
                  nextSortCursor: null;
                  nextCursor: string | null;
              }
        >("ops_jobs_list"),
        detail: query<
            {
                before?: string | undefined;
                limit?: number | undefined;
                id: string;
            },
            {
                run: {
                    id: string;
                    action: string;
                    label: string;
                    resourceClass: ResourceClass;
                    state: JobState;
                    attempt: number;
                    attemptLimit: number;
                    requestedBy: string;
                    createdAt: string;
                    startedAt: string | null;
                    finishedAt: string | null;
                    message: string | null;
                    cancelRequested: boolean;
                    resourceKeys: string[];
                    timeoutMs: number;
                    retrySafe: boolean;
                    lastProgressAt: string | null;
                    responding: boolean;
                    results: {
                        label: string;
                        operation:
                            | "host-restart"
                            | "restart-not-started"
                            | "service-restart"
                            | "update";
                        installed: string | null;
                        health: "not-checked" | "passed" | "preserved-stopped";
                        rebootRequired: boolean | null;
                        warnings: string[];
                    }[];
                };
                events: {
                    id: string;
                    actor: string;
                    action: string;
                    message: string | null;
                    createdAt: string;
                }[];
                nextCursor: string | null;
            }
        >("ops_jobs_detail"),
        run: mutation<InferInput<typeof runJobSchema>, { readonly id: string }>(
            "ops_jobs_run"
        ),
        cancel: mutation<RecordId, { ok: boolean }>("ops_jobs_cancel"),
    },
    schedules: {
        list: query<void, ScheduleSummary[]>("ops_schedules_list"),
        preview: query<
            InferInput<typeof scheduleConfigurationSchema>,
            { occurrences: string[] }
        >("ops_schedules_preview"),
        update: mutation<InferInput<typeof scheduleUpdateSchema>, { ok: boolean }>(
            "ops_schedules_update"
        ),
        setEnabled: mutation<InferInput<typeof scheduleStateSchema>, { ok: boolean }>(
            "ops_schedules_setEnabled"
        ),
    },
    worker: {
        overview: query<
            void,
            {
                workers: {
                    id: string;
                    version: string;
                    heartbeatAt: string;
                    startedAt: string;
                    capacity: number;
                    reservedCapacity: number;
                    active: number;
                    draining: boolean;
                    online: boolean;
                }[];
                counts: {
                    state: string;
                    count: number;
                }[];
                control: WorkerControl;
                oldestQueuedAt: string | null;
            }
        >("ops_worker_overview"),
        setPaused: mutation<InferInput<typeof workerControlSchema>, { ok: boolean }>(
            "ops_worker_setPaused"
        ),
    },
    automation: {
        list: query<
            InferInput<typeof pageSchema>,
            {
                accounts: AutomationAccount[];
                credentials: AutomationCredential[];
                availableCapabilities: Capability[];
                nextCursor: string | null;
            }
        >("automation_list"),
        create: mutation<
            InferInput<typeof createAutomationSchema>,
            {
                readonly credentialId: string;
                readonly token: string;
                readonly id: string;
            }
        >("automation_create"),
        rotate: mutation<
            {
                id: string;
                version: number;
                expiresAt: number | null;
            },
            {
                credentialId: string;
                token: string;
            }
        >("automation_rotate"),
        permissions: mutation<InferInput<typeof updateAutomationSchema>, { ok: boolean }>(
            "automation_permissions"
        ),
        revoke: mutation<
            {
                id: string;
                version: number;
                credentialId: string;
            },
            { ok: boolean }
        >("automation_revoke"),
        disable: mutation<InferInput<typeof versionedIdSchema>, { ok: boolean }>(
            "automation_disable"
        ),
    },
    notifications: {
        restartBatch: query<
            RecordId,
            {
                id: string;
                phase: "attention" | "complete" | "running" | "waiting";
                requestedAt: string;
                total: number;
                completed: number;
                skipped: number;
                skippedServices: {
                    target: string;
                    label: string;
                    reason: string;
                }[];
                failed: number;
                notAttempted: number;
                followUp: {
                    target: string;
                    label: string;
                    reason: string;
                }[];
                pending: number;
                active: string | null;
                activeSteps: {
                    target: string;
                    message: string;
                }[];
            } | null
        >("ops_notifications_restartBatch"),
        list: query<InferInput<typeof notificationPageSchema>, NotificationPage>(
            "ops_notifications_list"
        ),
        acknowledge: mutation<
            {
                id: string;
                action: "dismiss" | "read" | "unread";
            },
            { ok: boolean }
        >("ops_notifications_acknowledge"),
        acknowledgeBatch: mutation<
            InferInput<typeof notificationBulkSchema>,
            {
                readonly affected: number;
                readonly remaining: boolean;
            }
        >("ops_notifications_acknowledgeBatch"),
    },
};
