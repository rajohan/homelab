import { readFileSync } from "node:fs";

import type { UpdateSource } from "@homelab/contracts/updates";
import {
    type AgentMailHookConfiguration,
    agentMailHookConfiguration,
} from "@homelab/mira/integrations/agentmail/configuration";
import {
    type DaytonaBinding,
    daytonaBinding,
} from "@homelab/mira/integrations/daytona/configuration";
import {
    type GitHubBinding,
    githubBinding,
} from "@homelab/mira/integrations/github/configuration";
import {
    type HereNowBinding,
    hereNowBinding,
} from "@homelab/mira/integrations/herenow/configuration";
import {
    type MoltbookBinding,
    moltbookBinding,
} from "@homelab/mira/integrations/moltbook/configuration";
import {
    type LocalCodeBinding,
    localCodeEnvironment,
} from "@homelab/mira/sandbox/localBinding";
import * as v from "valibot";

import type { RulesConfiguration } from "../integrations/alerts/rules";
import type { AlertsConfiguration } from "../integrations/alerts/transport";
import {
    type ApplicationTarget,
    bindApplicationHosts,
    parseApplicationTargets,
} from "../integrations/applications/configuration";
import type { BackupCatalogConfiguration } from "../integrations/backups/catalog";
import type { LogsConfiguration } from "../integrations/logs/transport";
import { type MaintenanceTarget } from "../integrations/maintenance/configuration";
import { deploymentMaintenanceTargets } from "../integrations/maintenance/profile";
import {
    parseReleaseDeploymentTargets,
    type ReleaseDeploymentTarget,
} from "../integrations/releases/deploymentConfiguration";
import { releaseRepository } from "../integrations/releases/read";
import {
    loadUpdateTargets,
    type UpdateTarget,
} from "../integrations/updates/configuration";
import type { DockerHubCredential } from "../integrations/updates/registryRequest";

const storeSchema = v.strictObject({
    datastore: v.pipe(v.string(), v.regex(/^[a-zA-Z0-9_][a-zA-Z0-9_.-]{0,99}$/)),
    namespace: v.optional(
        v.pipe(
            v.string(),
            v.maxLength(256),
            v.regex(
                /^(?:[a-zA-Z0-9_][a-zA-Z0-9_.-]*(?:\/[a-zA-Z0-9_][a-zA-Z0-9_.-]*)*)?$/
            )
        ),
        ""
    ),
});

export interface OperationsConfiguration {
    readonly miraOpenaiApiKey?: string | undefined;
    readonly deploymentTargets?: readonly ReleaseDeploymentTarget[];
    readonly requireMiraDrain: boolean;
    readonly miraFilesDirectory?: string | undefined;
    readonly agentMailHook?: AgentMailHookConfiguration | undefined;
    readonly moltbookBinding?: MoltbookBinding | undefined;
    readonly hereNowBinding?: HereNowBinding | undefined;
    readonly githubBinding?: GitHubBinding | undefined;
    readonly daytonaBinding?: DaytonaBinding | undefined;
    readonly localCodeBinding?: LocalCodeBinding | undefined;
    readonly maintenanceTargets?: readonly MaintenanceTarget[];
    readonly releaseRepository?: string | undefined;
    readonly dockerHub?: DockerHubCredential | undefined;
    readonly githubToken?: string | undefined;
    readonly updateTargets?: readonly UpdateTarget[];
    readonly rules?: RulesConfiguration | undefined;
    readonly backupCatalog?: BackupCatalogConfiguration | undefined;
    readonly updateSources?: readonly UpdateSource[];
    readonly alerts?: AlertsConfiguration | undefined;
    readonly applicationTargets?: readonly ApplicationTarget[];
    readonly logs?: LogsConfiguration | undefined;
    readonly databaseUrl: string;
    readonly metricsUrl: string | undefined;
    readonly metricsToken: string | undefined;
    readonly concurrency: number;
    readonly retentionDays: number;
}

/**
 * Parse optional dashboard operations configuration without embedding deployment addresses.
 * @param environment - Scoped process environment values.
 * @returns Validated settings, or undefined when operations have not been provisioned.
 */
export function parseOperationsConfiguration(
    environment: Readonly<Record<string, string | undefined>>
): OperationsConfiguration | undefined {
    const databaseUrl = environment.HOMELAB_DASHBOARD_DATABASE_URL;
    if (!databaseUrl) return;
    const database = new URL(databaseUrl);
    if (
        !["postgres:", "postgresql:"].includes(database.protocol) ||
        !database.pathname ||
        database.pathname === "/"
    )
        throw new Error("A dashboard PostgreSQL database is required");
    const githubTokenFile = environment.HOMELAB_DASHBOARD_GITHUB_TOKEN_FILE;
    let githubToken: string | undefined;
    if (githubTokenFile) {
        try {
            githubToken = readFileSync(githubTokenFile, "utf8").trim();
        } catch {
            throw new Error("GitHub release credential could not be read");
        }
    }
    if (githubTokenFile && (!githubToken || !/^[A-Za-z0-9_]{20,255}$/.test(githubToken)))
        throw new Error("Invalid GitHub release credential");
    const dockerHubFile = environment.HOMELAB_DASHBOARD_DOCKER_HUB_CREDENTIAL_FILE;
    let dockerHub: DockerHubCredential | undefined;
    if (dockerHubFile) {
        try {
            dockerHub = v.parse(
                v.strictObject({
                    username: v.pipe(
                        v.string(),
                        v.regex(/^[a-zA-Z0-9][a-zA-Z0-9_.-]{1,99}$/)
                    ),
                    token: v.pipe(
                        v.string(),
                        v.minLength(10),
                        v.maxLength(1024),
                        v.regex(/^[\u0021-\u007E]+$/)
                    ),
                }),
                JSON.parse(readFileSync(dockerHubFile, "utf8")) as unknown
            );
        } catch {
            throw new Error("Docker Hub credential is missing or invalid");
        }
    }
    const metricsUrl = environment.HOMELAB_DASHBOARD_METRICS_URL;
    const logsUrl = environment.HOMELAB_DASHBOARD_LOGS_URL;
    const alertsUrl = environment.HOMELAB_DASHBOARD_ALERTMANAGER_URL;
    const rulesUrl = environment.HOMELAB_DASHBOARD_RULES_URL;
    const pbsUrl = environment.HOMELAB_DASHBOARD_PBS_URL;
    for (const address of [rulesUrl, pbsUrl]) {
        if (!address) continue;
        const target = new URL(address);
        if (
            !["http:", "https:"].includes(target.protocol) ||
            target.username ||
            target.password ||
            target.search ||
            target.hash
        )
            throw new Error("Monitoring URL must be a credential-free HTTP(S) base URL");
        if (
            address === pbsUrl &&
            target.protocol !== "https:" &&
            !(
                ["test", "development"].includes(environment.NODE_ENV ?? "") &&
                target.hostname === "127.0.0.1"
            )
        )
            throw new Error("Backup catalog requires HTTPS");
    }
    const pbsToken = environment.HOMELAB_DASHBOARD_PBS_TOKEN;
    if (
        pbsUrl &&
        (!pbsToken || !/^[^\s@!:=]+@[^\s@!:=]+![^\s@!:=]+:[^\s:]+$/.test(pbsToken))
    )
        throw new Error("Backup catalog requires a PBS audit token");
    const stores = v.parse(
        v.pipe(v.array(storeSchema), v.maxLength(20)),
        JSON.parse(environment.HOMELAB_DASHBOARD_PBS_STORES ?? "[]") as unknown
    );
    if (
        new Set(stores.map((store) => JSON.stringify(store))).size !== stores.length ||
        (pbsUrl && stores.length === 0)
    )
        throw new Error(
            "Backup catalog requires distinct explicit datastores/namespaces"
        );
    if (alertsUrl) {
        const target = new URL(alertsUrl);
        if (
            !["http:", "https:"].includes(target.protocol) ||
            target.username ||
            target.password ||
            target.search ||
            target.hash
        )
            throw new Error(
                "Alertmanager URL must be a credential-free HTTP(S) base URL"
            );
    }
    const excludedNames = v.parse(
        v.pipe(
            v.array(v.pipe(v.string(), v.minLength(1), v.maxLength(200))),
            v.maxLength(100)
        ),
        JSON.parse(
            environment.HOMELAB_DASHBOARD_ALERT_EXCLUDED_NAMES ?? '["Watchdog"]'
        ) as unknown
    );
    const updateSources: UpdateSource[] = v.parse(
        v.pipe(
            v.array(
                v.strictObject({
                    id: v.pipe(v.string(), v.regex(/^[a-z][a-z0-9-]{0,63}$/)),
                    label: v.pipe(v.string(), v.minLength(1), v.maxLength(100)),
                    publisher: v.pipe(v.string(), v.uuid()),
                })
            ),
            v.maxLength(100)
        ),
        JSON.parse(environment.HOMELAB_DASHBOARD_UPDATE_SOURCES ?? "[]") as unknown
    );
    if (
        new Set(updateSources.map((source) => source.id)).size !== updateSources.length ||
        new Set(updateSources.map((source) => source.publisher)).size !==
            updateSources.length
    )
        throw new Error("Update sources and publisher accounts must be unique");
    if (logsUrl) {
        const target = new URL(logsUrl);
        if (
            !["http:", "https:"].includes(target.protocol) ||
            target.username ||
            target.password ||
            target.search ||
            target.hash
        )
            throw new Error("Logs URL must be a credential-free HTTP(S) base URL");
    }
    if (metricsUrl) {
        const target = new URL(metricsUrl);
        if (
            !["http:", "https:"].includes(target.protocol) ||
            target.username ||
            target.password ||
            target.search ||
            target.hash
        )
            throw new Error("Metrics URL must be a credential-free HTTP(S) base URL");
    }
    const concurrency = Number(environment.HOMELAB_DASHBOARD_WORKER_CONCURRENCY ?? 3);
    const retentionDays = Number(environment.HOMELAB_DASHBOARD_JOB_RETENTION_DAYS ?? 30);
    if (
        !Number.isInteger(concurrency) ||
        concurrency < 1 ||
        concurrency > 16 ||
        !Number.isInteger(retentionDays) ||
        retentionDays < 1 ||
        retentionDays > 365
    )
        throw new Error("Invalid worker concurrency or retention policy");
    const updateTargets = loadUpdateTargets(
        environment.HOMELAB_DASHBOARD_UPDATE_TARGETS,
        environment.HOMELAB_DASHBOARD_UPDATE_TARGETS_FILE
    );
    const supervisorSources = new Set(
        updateTargets
            .filter((target) => target.driver.kind === "home-assistant")
            .map((target) => target.source)
    );
    for (const id of supervisorSources) {
        if (
            updateSources.some((source) => source.id === id) ||
            updateTargets.some(
                (target) =>
                    target.source === id && target.driver.kind !== "home-assistant"
            )
        )
            throw new Error(
                "Home Assistant inventory must have a dedicated worker-owned source"
            );
        updateSources.push({ id, label: "Home Assistant", publisher: null });
    }
    if (
        updateTargets.some(
            (target) => !updateSources.some((source) => source.id === target.source)
        )
    )
        throw new Error("Every update target requires a configured reporting source");
    const deploymentTargets = parseReleaseDeploymentTargets(
        environment.HOMELAB_DASHBOARD_DEPLOYMENT_TARGETS,
        updateTargets
    );
    const miraDeployed = v.parse(
        v.optional(v.picklist(["true", "false"])),
        environment.HOMELAB_DASHBOARD_MIRA_DEPLOYED
    );
    return {
        deploymentTargets,
        requireMiraDrain:
            deploymentTargets.some((target) => target.mira) ||
            (miraDeployed === undefined
                ? deploymentTargets.length === 0
                : miraDeployed === "true"),
        miraFilesDirectory: environment.HOMELAB_MIRA_FILES_DIR,
        miraOpenaiApiKey: environment.HOMELAB_MIRA_OPENAI_API_KEY || undefined,
        agentMailHook: agentMailHookConfiguration(environment),
        moltbookBinding: moltbookBinding(environment),
        hereNowBinding: hereNowBinding(environment),
        githubBinding: githubBinding(environment),
        daytonaBinding: daytonaBinding(environment),
        localCodeBinding: localCodeEnvironment(environment),
        maintenanceTargets: deploymentMaintenanceTargets(
            environment.HOMELAB_DASHBOARD_MAINTENANCE_TARGETS,
            updateTargets,
            environment.HOMELAB_DASHBOARD_MAINTENANCE_PROFILE
        ),
        releaseRepository: releaseRepository(
            environment.HOMELAB_DASHBOARD_RELEASE_REPOSITORY
        ),
        dockerHub,
        githubToken,
        updateTargets,
        rules: rulesUrl
            ? { url: rulesUrl, token: environment.HOMELAB_DASHBOARD_RULES_TOKEN }
            : undefined,
        backupCatalog:
            pbsUrl && pbsToken ? { url: pbsUrl, token: pbsToken, stores } : undefined,
        updateSources,
        alerts: alertsUrl
            ? {
                  url: alertsUrl,
                  token: environment.HOMELAB_DASHBOARD_ALERTMANAGER_TOKEN,
                  excludedNames,
              }
            : undefined,
        logs: logsUrl
            ? { url: logsUrl, token: environment.HOMELAB_DASHBOARD_LOGS_TOKEN }
            : undefined,
        applicationTargets: bindApplicationHosts(
            parseApplicationTargets(
                environment.HOMELAB_DASHBOARD_APPLICATION_TARGETS,
                ["test", "development"].includes(environment.NODE_ENV ?? "")
            ),
            updateTargets
        ),
        databaseUrl,
        metricsUrl,
        metricsToken: environment.HOMELAB_DASHBOARD_METRICS_TOKEN,
        concurrency,
        retentionDays,
    };
}
