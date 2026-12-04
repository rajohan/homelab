import type { SystemStatus } from "@homelab/contracts";
import type {
    Incident,
    incidentPageSchema,
    RuleInventory,
} from "@homelab/contracts/alerts";
import type {
    applicationIntentSchema,
    ManagedApplication,
} from "@homelab/contracts/applications";
import type {
    BackupCatalog,
    BackupInventory,
    BackupSnapshot,
    snapshotPageSchema,
} from "@homelab/contracts/backups";
import type {
    InfrastructureHistory,
    InfrastructureInventory,
    ResourceAvailability,
} from "@homelab/contracts/infrastructure";
import type { LogPage } from "@homelab/contracts/logs";
import type { InfrastructureSnapshot } from "@homelab/contracts/operations";
import type { TableCursor } from "@homelab/contracts/tableSort";
import type { InferInput } from "valibot";

import { mutation, query } from "./mcp";

export const monitoring = {
    alerts: {
        occurrence: query<
            {
                kind: "incident" | "notification";
                id: string;
            },
            Incident | null
        >("ops_alerts_occurrence"),
        rules: query<
            void,
            {
                configured: boolean;
                inventory: RuleInventory | null;
                stale: boolean;
            }
        >("ops_alerts_rules"),
        list: query<
            InferInput<typeof incidentPageSchema>,
            {
                readonly configured: boolean;
                readonly capturedAt: string | null;
                readonly stale: boolean;
                readonly counts: {
                    state: string;
                    count: number;
                }[];
                readonly incidents: Incident[];
                readonly nextSortCursor: TableCursor | null;
                readonly nextCursor: {
                    id: string;
                    resolvedAt?: string;
                } | null;
            }
        >("ops_alerts_list"),
    },
    backups: {
        catalog: query<
            void,
            {
                configured: boolean;
                inventory: Omit<BackupCatalog, "snapshots"> | null;
                stale: boolean;
            }
        >("ops_backups_catalog"),
        snapshots: query<
            InferInput<typeof snapshotPageSchema>,
            {
                snapshots: BackupSnapshot[];
                nextSortCursor: TableCursor | null;
                stale: boolean;
                nextCursor: string | null;
            }
        >("ops_backups_snapshots"),
        inventory: query<
            void,
            {
                configured: boolean;
                inventory: BackupInventory | null;
                stale: boolean;
            }
        >("ops_backups_inventory"),
    },
    infrastructure: {
        availability: query<
            {
                kind:
                    | "application"
                    | "diskHealth"
                    | "filesystem"
                    | "host"
                    | "network"
                    | "service"
                    | "storage";
                id: string;
            },
            ResourceAvailability
        >("ops_infrastructure_availability"),
        applicationHistory: query<
            {
                id: string;
                range: "1h" | "24h" | "6h" | "7d";
            },
            InfrastructureHistory
        >("ops_infrastructure_applicationHistory"),
        summary: query<void, InfrastructureSnapshot | null>("ops_infrastructure_summary"),
        inventory: query<
            void,
            {
                configured: boolean;
                inventory: InfrastructureInventory | null;
            }
        >("ops_infrastructure_inventory"),
        history: query<
            {
                id: string;
                range: "1h" | "24h" | "6h" | "7d";
                network: string | null;
                disk: string | null;
            },
            InfrastructureHistory
        >("ops_infrastructure_history"),
    },
    applications: {
        logs: query<
            {
                host: string;
                container: string;
                range?: "15m" | "1h" | "24h" | "6h" | "7d" | undefined;
                search?: string | undefined;
                cursor?:
                    | {
                          since: string;
                          before: string;
                      }
                    | undefined;
            },
            LogPage
        >("ops_applications_logs"),
        inventory: query<
            void,
            {
                configured: boolean;
                fresh: boolean;
                inventory: {
                    capturedAt: string;
                    hosts: {
                        id: string;
                        label: string;
                        available: boolean;
                        applications: ManagedApplication[];
                    }[];
                } | null;
                logHosts: string[];
                projects: {
                    host: string;
                    name: string;
                    revision: string;
                }[];
            }
        >("ops_applications_inventory"),
        request: mutation<
            InferInput<typeof applicationIntentSchema>,
            { readonly id: string }
        >("ops_applications_request"),
    },
    system: {
        weather: query<
            void,
            {
                location: string;
                temperature: number;
                code: number;
                daylight: boolean;
                fetchedAt: number;
                days: {
                    date: string;
                    code: number;
                    low: number;
                    high: number;
                }[];
            }
        >("system_weather"),
        status: query<void, SystemStatus>("system_status"),
    },
};
