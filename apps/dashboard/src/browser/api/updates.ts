import type {
    deploymentPauseSchema,
    deploymentPolicySchema,
    DeploymentPolicySummary,
    HomelabRelease,
} from "@homelab/contracts/deployment";
import type { MiraComputerSummary } from "@homelab/contracts/miraComputers";
import type { TableCursor } from "@homelab/contracts/tableSort";
import type {
    UpdateBatchPlan,
    updateBatchRequestSchema,
    updateBatchScopeSchema,
    UpdateControl,
    updateListSchema,
    UpdatePolicy,
    updatePolicyGroupSchema,
    updatePolicySchema,
    updateRequestSchema,
    UpdateSourceStatus,
} from "@homelab/contracts/updates";
import type { InferInput } from "valibot";

import { mutation, query } from "./mcp";
import type { RecordId } from "./types";

export const updates = {
    releases: {
        deployment: {
            policy: mutation<InferInput<typeof deploymentPolicySchema>, { ok: boolean }>(
                "ops_releases_deployment_policy"
            ),
            pause: mutation<InferInput<typeof deploymentPauseSchema>, { ok: boolean }>(
                "ops_releases_deployment_pause"
            ),
            overview: query<
                void,
                {
                    targets: {
                        id: string;
                        label: string;
                        policy: DeploymentPolicySummary;
                        version: string | null;
                        revision: string | null;
                        repair: {
                            canStop: boolean;
                        } | null;
                        publication: {
                            version: string;
                            state: "failed" | "publishing" | "unverified";
                            buildUrl: string | null;
                        } | null;
                    }[];
                    history: {
                        id: string;
                        target: string;
                        version: string;
                        state: string;
                        phase: string;
                        message: string | null;
                        active: boolean;
                    }[];
                }
            >("ops_releases_deployment_overview"),
            stopMira: mutation<
                {
                    target: string;
                    revision: string;
                    requestId: string;
                },
                { readonly id: string }
            >("ops_releases_deployment_stopMira"),
            request: mutation<
                {
                    target: string;
                    revision: string;
                    requestId: string;
                },
                { readonly id: string }
            >("ops_releases_deployment_request"),
            cancel: mutation<RecordId, { readonly id: string }>(
                "ops_releases_deployment_cancel"
            ),
        },
        dependencies: query<
            void,
            {
                configured: boolean;
                snapshot: {
                    value: {
                        fingerprint: string;
                        items: {
                            id: string;
                            name: string;
                            url: string;
                            pinned: string;
                            available: string | null;
                            status: "available" | "current" | "unknown";
                        }[];
                    };
                    capturedAt: string;
                    fresh: boolean;
                } | null;
                pending: {
                    id: string;
                    name: string;
                    pinned: string;
                    url: string;
                    available: null;
                    status: "unknown";
                }[];
            }
        >("ops_releases_dependencies"),
        overview: query<
            void,
            {
                configured: boolean;
                dashboard: string;
                workers: {
                    version: string;
                    online: boolean;
                    heartbeatAt: string;
                }[];
                auth: {
                    name: string;
                    version: string;
                    image: string;
                    capturedAt: string;
                    stale: boolean;
                }[];
                mira: {
                    version: string;
                    ready: boolean;
                    online: boolean;
                } | null;
                computersAvailable: boolean;
                computers: MiraComputerSummary[];
                release: {
                    value: HomelabRelease;
                    capturedAt: string;
                    fresh: boolean;
                } | null;
            }
        >("ops_releases_overview"),
    },
    updates: {
        check: mutation<{ requestId: string }, { readonly id: string }>(
            "ops_updates_check"
        ),
        prepare: mutation<
            {
                requestId: string;
                source?: string | undefined;
                target?: string | undefined;
            },
            { readonly id: string }
        >("ops_updates_prepare"),
        plan: query<
            {
                target: string;
                item: string;
            },
            {
                item: {
                    id: string;
                    name: string;
                    kind: "application" | "container" | "os" | "runtime";
                    installed: string;
                    available: string | null;
                    status: "available" | "current" | "unknown";
                    security: boolean;
                    held: boolean;
                    release?:
                        | "adguard-home"
                        | "adguardhome-sync"
                        | "alertmanager"
                        | "alloy"
                        | "blackbox-exporter"
                        | "bun"
                        | "code-server"
                        | "codex"
                        | "github-cli"
                        | "loki"
                        | "nextcloud"
                        | "node"
                        | "node-exporter"
                        | "openclaw"
                        | "pgadmin"
                        | "pve-exporter"
                        | "smartctl-exporter"
                        | "traefik"
                        | "victoriametrics"
                        | undefined;
                    image?: string | undefined;
                    pinned?: boolean | undefined;
                    availableImage?: string | undefined;
                    installedVersion?: string | undefined;
                    availableVersion?: string | undefined;
                    digestOnly?: boolean | undefined;
                    candidateVerified?: boolean | undefined;
                    availableChecksum?: string | undefined;
                    imageTag?: string | undefined;
                    platform?:
                        | {
                              os: string;
                              architecture: string;
                              variant?: string | undefined;
                          }
                        | undefined;
                };
                control: UpdateControl;
            }
        >("ops_updates_plan"),
        batchPlan: query<InferInput<typeof updateBatchScopeSchema>, UpdateBatchPlan>(
            "ops_updates_batchPlan"
        ),
        batchRequest: mutation<
            InferInput<typeof updateBatchRequestSchema>,
            {
                id: string;
                ids: string[];
            }
        >("ops_updates_batchRequest"),
        policies: query<void, UpdatePolicy[]>("ops_updates_policies"),
        policyGroup: mutation<
            InferInput<typeof updatePolicyGroupSchema>,
            { readonly updated: number }
        >("ops_updates_policyGroup"),
        policy: mutation<InferInput<typeof updatePolicySchema>, { updated: boolean }>(
            "ops_updates_policy"
        ),
        request: mutation<InferInput<typeof updateRequestSchema>, RecordId>(
            "ops_updates_request"
        ),
        inventory: query<void, UpdateSourceStatus[]>("ops_updates_inventory"),
        list: query<
            InferInput<typeof updateListSchema>,
            {
                items: {
                    id: string;
                    name: string;
                    kind: "application" | "container" | "os" | "runtime";
                    installed: string;
                    available: string | null;
                    status: "available" | "current" | "unknown";
                    security: boolean;
                    held: boolean;
                    release?:
                        | "adguard-home"
                        | "adguardhome-sync"
                        | "alertmanager"
                        | "alloy"
                        | "blackbox-exporter"
                        | "bun"
                        | "code-server"
                        | "codex"
                        | "github-cli"
                        | "loki"
                        | "nextcloud"
                        | "node"
                        | "node-exporter"
                        | "openclaw"
                        | "pgadmin"
                        | "pve-exporter"
                        | "smartctl-exporter"
                        | "traefik"
                        | "victoriametrics"
                        | undefined;
                    image?: string | undefined;
                    pinned?: boolean | undefined;
                    availableImage?: string | undefined;
                    installedVersion?: string | undefined;
                    availableVersion?: string | undefined;
                    digestOnly?: boolean | undefined;
                    candidateVerified?: boolean | undefined;
                    availableChecksum?: string | undefined;
                    imageTag?: string | undefined;
                    platform?:
                        | {
                              os: string;
                              architecture: string;
                              variant?: string | undefined;
                          }
                        | undefined;
                    control: UpdateControl | null;
                    manualReview: boolean;
                }[];
                stale: boolean;
                nextSortCursor: TableCursor | null;
                nextCursor: string | null;
            }
        >("ops_updates_list"),
    },
};
