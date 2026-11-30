import { desktopBrowserFileChunkBytes } from "@homelab/contracts/miraDesktopBrowserDevice";
import type { SQL } from "bun";
import * as v from "valibot";

import { openBrowserConnection } from "../browsing/connection";
import {
    type BrowserContainerJournal,
    prepareBrowserContainer,
} from "../browsing/container";
import type {
    DesktopBrowserLink,
    DesktopBrowserRelay,
} from "../browsing/desktopBrowserRelay";
import { browserSlotSchema } from "../browsing/egress";
import { browserEngine } from "../browsing/engine";
import { openBrowserWorker } from "../browsing/process";
import { reconcileBrowserContainer } from "../browsing/reconciliation";
import { openBrowserSession } from "../browsing/session";
import { browserNetworkForOwner } from "../config/environment";
import { claimMiraBrowserAccess, requireMiraBrowserAccess } from "./browserAccess";
import {
    advanceMiraBrowserProcess,
    beginMiraBrowserProcessCleanup,
    claimMiraBrowserProcessRecovery,
    confirmMiraBrowserProcessCleanup,
    recordMiraBrowserProcessCleanup,
    renewMiraBrowserProcess,
    reserveMiraBrowserProcess,
} from "./browserProcesses";
import { prepareMiraBrowserProfile } from "./browserProfileHost";
import { readBrowserWorkspaceTabs } from "./browserWorkspaceTabs";
import type { MiraContext } from "./context";

export const browserHostConfigurationSchema = v.strictObject({
    hostId: v.pipe(v.string(), v.uuid()),
    socketPath: v.pipe(v.string(), v.minLength(1), v.maxLength(4096)),
    imageId: v.pipe(v.string(), v.regex(/^sha256:[a-f0-9]{64}$/)),
    networks: v.optional(
        v.pipe(
            v.array(browserSlotSchema),
            v.minLength(1),
            v.maxLength(2),
            v.check(
                (values) =>
                    new Set(values.map((item) => item.networkId)).size ===
                        values.length &&
                    new Set(values.map((item) => item.proxyId)).size === values.length
            )
        )
    ),
});
type Configuration = v.InferOutput<typeof browserHostConfigurationSchema>;
type Claim = Awaited<ReturnType<typeof reserveMiraBrowserProcess>>["claim"];
interface Dependencies {
    desktop?: DesktopBrowserRelay;
    open?: typeof openBrowserWorker;
    prepare?: typeof prepareBrowserContainer;
    reconcile?: typeof reconcileBrowserContainer;
}
async function cleanup(
    client: SQL,
    config: Configuration,
    claim: Claim,
    reconcile = reconcileBrowserContainer
) {
    if (claim.hostId !== config.hostId)
        throw new Error("Browser recovery belongs to a different host.");
    const record = await beginMiraBrowserProcessCleanup(client, claim);
    if (record.state === "removed") return;
    if (record.desktopConnectionId) {
        await confirmMiraBrowserProcessCleanup(client, claim, { kind: "device-fenced" });
        return;
    }
    if (!record.imageId) throw new Error("Missing server browser image identity.");
    const proof = await reconcile(
        { socketPath: config.socketPath, imageId: record.imageId },
        { id: record.id, phase: record.phase, containerId: record.containerId },
        async () => {
            await beginMiraBrowserProcessCleanup(client, claim);
        },
        async (containerId) => {
            await recordMiraBrowserProcessCleanup(client, claim, {
                kind: "discovered",
                containerId,
            });
        }
    );
    await confirmMiraBrowserProcessCleanup(client, claim, proof);
}

/**
 * Recover up to two expired processes belonging to this configured local Docker engine.
 * @param client - Trusted host database connection, never a model-facing API.
 * @param configuration - Stable host UUID, canonical local socket and installed image selection.
 * @param reconcile - Synthetic reconciliation replacement for isolated qualification only.
 * @returns Cleanup counts; unresolved creation retains its slot and never starts or replays work.
 */
export async function recoverMiraBrowserProcesses(
    client: SQL,
    configuration: unknown,
    reconcile = reconcileBrowserContainer
) {
    const config = v.parse(browserHostConfigurationSchema, configuration);
    await browserEngine({ socketPath: config.socketPath, imageId: config.imageId });
    let recovered = 0,
        unresolved = 0;
    for (let index = 0; index < 2; index++) {
        const record = await claimMiraBrowserProcessRecovery(client, config.hostId);
        if (!record) break;
        try {
            await cleanup(client, config, record.claim, reconcile);
            recovered++;
        } catch {
            unresolved++;
        }
    }
    return { recovered, unresolved };
}

/**
 * Consume one human grant and bind its durable process identity to the supervised Docker lifetime.
 * @param context - Trusted host retaining the original owner and executor lease, never model-selected.
 * @param id - Human-created grant ID, consumed once before reserving global process capacity.
 * @param configuration - Stable host UUID, local Engine socket and installed immutable image ID.
 * @param owner - Permanent host/run cancellation throughout startup, idle time and operations.
 * @param dependencies - Synthetic native factories for isolated qualification only.
 * @returns A guarded browser port; private grant/controller tokens never leave this boundary.
 */
export async function openMiraBrowserSession(
    context: MiraContext,
    id: string,
    configuration: unknown,
    owner: AbortSignal,
    dependencies: Dependencies = {}
) {
    owner.throwIfAborted();
    const config = v.parse(browserHostConfigurationSchema, configuration);
    const engineConfig = { socketPath: config.socketPath, imageId: config.imageId };
    const host: MiraContext = {
        client: context.client,
        owner: context.owner,
        actor: context.actor,
        ...(context.run ? { run: { ...context.run } } : {}),
    };
    await browserEngine(engineConfig);
    owner.throwIfAborted();
    // Grant consumption and process reservation commit together. A host crash
    // cannot strand an active grant without a recoverable process record.
    let desktop: DesktopBrowserLink | null = null;
    const { access, record } = await host.client
        .begin(async (query) => {
            await query`SELECT pg_advisory_xact_lock(hashtextextended('mira:browser:capacity',0))`;
            const access = await claimMiraBrowserAccess(
                { ...host, transaction: query },
                id
            );
            const connected = access.policy.connected === true;
            desktop =
                connected && browserNetworkForOwner(host.owner)
                    ? (dependencies.desktop?.reserve(host.owner, access.id) ?? null)
                    : null;
            const slots = config.networks?.filter(
                (slot) => (slot.network === "connected") === connected
            );
            if (
                !desktop &&
                ((connected && (!browserNetworkForOwner(host.owner) || !slots?.length)) ||
                    (slots && slots.length === 0))
            )
                throw new Error(
                    "A matching browser network is unavailable for this account."
                );
            const record = await reserveMiraBrowserProcess(
                host.client,
                {
                    accessId: access.id,
                    hostToken: access.hostToken,
                    hostId: config.hostId,
                    imageId: desktop ? null : config.imageId,
                    ...(desktop
                        ? { desktopConnectionId: desktop.device.connectionId }
                        : {}),
                    ...(slots && !desktop
                        ? { networkIds: slots.map((network) => network.networkId) }
                        : {}),
                },
                query
            );
            return { access, record };
        })
        .catch((error: unknown) => {
            desktop?.retire();
            throw error;
        });
    const browserLink = dependencies.desktop?.session(host.owner, access.id);
    const egress = config.networks?.find(
        (network) => network.networkId === record.networkId
    );
    const fixed = { ...engineConfig, ...(egress ? { egress } : {}) };
    const identity = { id: access.id, hostToken: access.hostToken };
    const checkControl = async () => {
        const permit = await requireMiraBrowserAccess(host, {
            ...identity,
            mode: "view",
        });
        return permit.controller === "human";
    };
    const { claim } = record;
    const journal: BrowserContainerJournal = {
        owner: record.id,
        creating: async () => {
            await advanceMiraBrowserProcess(host.client, claim, { phase: "creating" });
        },
        created: async (containerId) => {
            await advanceMiraBrowserProcess(host.client, claim, {
                phase: "created",
                containerId,
            });
        },
        rejected: async (status) => {
            await beginMiraBrowserProcessCleanup(host.client, claim);
            await recordMiraBrowserProcessCleanup(host.client, claim, {
                kind: "rejected",
                status,
            });
        },
        discovered: async (containerId) => {
            await beginMiraBrowserProcessCleanup(host.client, claim);
            await recordMiraBrowserProcessCleanup(host.client, claim, {
                kind: "discovered",
                containerId,
            });
        },
        starting: async () => {
            await renewMiraBrowserProcess(host.client, claim);
        },
        cleaning: async () => {
            await beginMiraBrowserProcessCleanup(host.client, claim);
        },
        cleaned: async (proof) => {
            await beginMiraBrowserProcessCleanup(host.client, claim);
            await confirmMiraBrowserProcessCleanup(host.client, claim, proof);
        },
    };
    let displayContainerId: string | undefined;
    const hostBinding =
        record.profileId && (!record.desktopConnectionId || browserLink)
            ? [
                  record.profileId,
                  browserLink ? "windows" : "server",
                  browserLink?.device.deviceId ?? config.hostId,
                  access.policy.origins.join(","),
              ].join(":")
            : null;
    const grant = {
        origins: access.policy.origins,
        initialUrl: access.policy.initialUrl,
        mode: access.policy.mode,
        ...(access.policy.mode === "control" && access.policy.origins.length === 1
            ? { uploads: true as const, downloads: true as const }
            : {}),
    };
    const restoring: (string | null)[] = [];
    const session = await openBrowserSession(
        async (signal) => {
            const restoredTabs = await readBrowserWorkspaceTabs(
                host.client,
                access.conversationId,
                hostBinding,
                access.policy.origins,
                access.policy.initialUrl
            );
            if (restoredTabs) restoring.push(...restoredTabs.urls);
            const initialGrant = { ...grant, ...(restoredTabs ? { restoredTabs } : {}) };
            if (record.desktopConnectionId) {
                if (!browserLink)
                    throw new Error("The selected Windows browser disconnected.");
                const worker = await openBrowserWorker(
                    null,
                    initialGrant,
                    signal,
                    () => ({
                        fileChunkBytes: desktopBrowserFileChunkBytes,
                        signal: browserLink.signal,
                        close: () => {
                            browserLink.retire();
                            return Promise.resolve();
                        },
                        request: (input, operation, timeout) => {
                            const request = v.parse(
                                v.strictObject({
                                    method: v.string(),
                                    params: v.unknown(),
                                }),
                                input
                            );
                            return browserLink.request(
                                request.method === "initialize"
                                    ? {
                                          ...request,
                                          params: {
                                              ...v.parse(
                                                  v.record(v.string(), v.unknown()),
                                                  request.params
                                              ),
                                              ownerId: host.owner,
                                              ...(record.profileId
                                                  ? {
                                                        savedProfileId: record.profileId,
                                                    }
                                                  : {}),
                                          },
                                      }
                                    : request,
                                operation,
                                checkControl,
                                timeout
                            );
                        },
                    })
                );
                await advanceMiraBrowserProcess(host.client, claim, {
                    phase: "created",
                    containerId: null,
                });
                return worker;
            }
            const profile = await prepareMiraBrowserProfile(host.client, claim);
            signal.throwIfAborted();
            return (dependencies.open ?? openBrowserWorker)(
                {
                    ...fixed,
                    ...(profile ? { profile: { id: profile.id } } : {}),
                },
                initialGrant,
                signal,
                (input, lifetime) =>
                    openBrowserConnection(input, lifetime, {
                        ...(profile ? { profile: profile.persistence } : {}),
                        prepare: async (input, lifetime) => {
                            const lease = await (
                                dependencies.prepare ?? prepareBrowserContainer
                            )(input, lifetime, undefined, journal);
                            displayContainerId = lease.id;
                            return lease;
                        },
                    })
            );
        },
        {
            check: async (mode) => {
                await renewMiraBrowserProcess(host.client, claim);
                const permit = await requireMiraBrowserAccess(host, {
                    ...identity,
                    mode,
                });
                browserLink?.synchronizeControl(
                    permit.controller === "human",
                    checkControl
                );
                return permit;
            },
            release: () => {
                browserLink?.retire();
                return cleanup(host.client, config, claim, dependencies.reconcile);
            },
        },
        owner
    ).catch((error: unknown) => {
        browserLink?.retire();
        throw error;
    });
    const loadingAddresses = new Map<string, string>();
    if (restoring.some(Boolean)) {
        try {
            // Both native engines initially report about:blank while a restored tab navigates.
            // Capture the identities before the host starts processing any workspace commands.
            const initial = await session.workspace(owner);
            if (initial && initial.items.length === restoring.length) {
                for (const [index, tab] of initial.items.entries()) {
                    const target = restoring[index];
                    if (!tab.url && target) loadingAddresses.set(tab.id, target);
                }
            }
        } catch (error) {
            await session.close();
            throw error;
        }
    }
    return {
        ...session,
        hostBinding,
        loadingAddresses,
        claim: { ...record.claim },
        display:
            displayContainerId || record.desktopConnectionId
                ? { processId: record.id, containerId: displayContainerId ?? null }
                : undefined,
    };
}
