import { setTimeout as delay } from "node:timers/promises";

import type { MiraActivity, MiraModel } from "@homelab/contracts/mira";
import type { MiraSkillId } from "@homelab/contracts/miraSkills";
import * as v from "valibot";

import type { AgentUpdate } from "../data/subagents";
import { assertRuntimeIsolation } from "./configuration";
import { type GeneratedImage, imageGenerationEventSchema } from "./generatedImage";
import {
    assertThreadEnvironments,
    type EnvironmentBinding,
    type NativeEnvironment,
    registerNativeEnvironment,
} from "./nativeEnvironment";
import {
    nativeSkillGuidance,
    nativeSkillInputs,
    type NativeSkills,
    readNativeSkills,
} from "./nativeSkills";
import {
    accountSchema,
    canCallFromChild,
    completedSchema,
    deltaSchema,
    initializeSchema,
    modelsSchema,
    nativeChildThreadSchema,
    type RuntimeEvent,
    type RuntimeInput,
    type RuntimeTool,
    runtimeToolCallLimit,
    threadSchema,
    toolCallSchema,
    type TurnResult,
    turnSchema,
} from "./protocol";
import { completedProviderActivity, type ProviderActivity } from "./providerActivity";
import { classifyProviderFailure, ProviderRequestError } from "./providerFailure";
import { RuntimeResponseError } from "./responseError";
import {
    inlineImages,
    inspectRolloutContext,
    type RolloutContext,
    visualContextBytes,
    visualContextImages,
} from "./rolloutContext";
import { RpcProcess, type RpcProcessOptions } from "./rpcProcess";
import { assertSkillCatalog } from "./skillCatalog";
import {
    childMessageUpdate,
    collaborationUpdates,
    readChildTurnMessages,
} from "./subagentActivity";
import {
    assertNoCustomSkills,
    assertSystemSkills,
    readSystemSkills,
} from "./systemSkills";
import { runtimeContentItems, type RuntimeToolResult } from "./toolResult";

export type { NativeEnvironment } from "./nativeEnvironment";

interface ActiveTurn {
    threadId: string;
    id: string | null;
    controller: AbortController;
    calls: Set<string>;
    acknowledged: PromiseWithResolvers<string>;
    completed: boolean;
    imageBytes: number;
    images: number;
    contextMaintenance: boolean;
    onActivity?: ((activity: MiraActivity) => void) | undefined;
    reviewers: Map<
        string,
        { ready: Promise<void>; owned: Promise<boolean>; controller: AbortController }
    >;
}

/** A single-turn Codex adapter with explicit tools and no implicit approval grants. */
export class CodexRuntime {
    private readonly workspace: string;
    private readonly webSearch: boolean;
    private readonly interactiveChat: boolean;
    private readonly allowNativeWorkspace: boolean;
    private readonly imageGeneration: boolean;
    private readonly connection: RpcProcess;
    private environment: EnvironmentBinding | undefined;
    private readonly threads = new Map<string, RuntimeTool<RuntimeToolResult>[]>();
    private readonly emptyThreads = new Set<string>();
    private active: ActiveTurn | null = null;
    private compacting = false;
    private readonly home: string;
    private readonly nativeSkills: NativeSkills;
    private readonly nativeGuidance: string;
    private readonly contextSizes = new Map<string, { count: number; bytes: number }>();

    private constructor(
        options: Omit<RpcProcessOptions, "onRequest">,
        webSearch: boolean,
        nativeSkills: NativeSkills,
        enabledSkills: readonly MiraSkillId[],
        imageGeneration: boolean,
        interactiveChat: boolean,
        allowNativeWorkspace: boolean
    ) {
        this.nativeSkills = nativeSkills;
        this.nativeGuidance = nativeSkillGuidance(options.command, enabledSkills);
        this.webSearch = webSearch;
        this.interactiveChat = interactiveChat;
        this.allowNativeWorkspace = allowNativeWorkspace;
        this.imageGeneration = imageGeneration;
        this.workspace = options.cwd;
        this.home = options.env.CODEX_HOME ?? "";
        this.connection = new RpcProcess({
            ...options,
            ...(imageGeneration ? { maxFrameBytes: 36 * 1024 * 1024 } : {}),
            onRequest: (event, signal) => this.handleRequest(event, signal),
        });
    }

    /**
     * Initialize the private runtime handshake before accepting any operations.
     * @param options - Isolated child executable, environment and workspace.
     * @param interactiveChat - Enable interactive chat features such as sleeping and child reviewers.
     * @param enabledSkills - Current owner's enabled release-owned native skills, empty for login and service probes.
     * @param imageGeneration - Enable native images only when this manual run can persist their outputs.
     * @param webSearch - Enable the provider's read-only web search for chat or reporting.
     * @param allowNativeWorkspace - Eligible operator chat or task, independently authorized again by the Main broker.
     * @returns An initialized adapter; initialization failure always reaps the child.
     */
    static async connect(
        options: Omit<RpcProcessOptions, "onRequest">,
        interactiveChat = false,
        enabledSkills: readonly MiraSkillId[] = [],
        imageGeneration = false,
        webSearch = interactiveChat,
        allowNativeWorkspace = false
    ): Promise<CodexRuntime> {
        if (!options.env.CODEX_HOME)
            throw new Error("Mira requires an explicit Codex home.");
        await assertNoCustomSkills(options.env.CODEX_HOME);
        const systemSkills = await readSystemSkills(options.command);
        const nativeSkills = await readNativeSkills(options.command, enabledSkills);
        const runtime = new CodexRuntime(
            options,
            webSearch,
            nativeSkills,
            enabledSkills,
            imageGeneration,
            interactiveChat,
            allowNativeWorkspace
        );
        try {
            const initialized = v.parse(
                initializeSchema,
                await runtime.connection.request("initialize", {
                    clientInfo: {
                        name: "homelab_mira",
                        title: "Homelab Mira",
                        version: "0.1.0",
                    },
                    capabilities: { experimentalApi: true },
                })
            );
            if (
                !options.env.CODEX_HOME ||
                initialized.codexHome !== options.env.CODEX_HOME
            )
                throw new Error("Mira runtime did not accept its isolated Codex home.");
            await assertSystemSkills(options.env.CODEX_HOME, systemSkills);
            runtime.connection.notify("initialized", {});
            assertRuntimeIsolation(
                await runtime.connection.request("config/read", {
                    includeLayers: false,
                    cwd: options.cwd,
                })
            );
            await runtime.connection.request("skills/extraRoots/set", {
                extraRoots: nativeSkills.roots,
            });
            assertSkillCatalog(
                await runtime.connection.request("skills/list", {
                    cwds: [options.cwd],
                    forceReload: true,
                }),
                options.env.CODEX_HOME,
                options.cwd,
                systemSkills,
                nativeSkills.skills
            );
            await assertSystemSkills(options.env.CODEX_HOME, systemSkills);
            return runtime;
        } catch (error) {
            await runtime.close();
            throw error;
        }
    }

    /**
     * Read authentication without exposing account identity or credentials.
     * @param refreshToken - Ask Codex to renew its managed credentials before reading.
     * @returns Whether ChatGPT authentication exists and its reported plan.
     */
    async account(
        refreshToken = false
    ): Promise<{ authenticated: boolean; plan: string | null }> {
        const { account } = v.parse(
            accountSchema,
            await this.connection.request("account/read", { refreshToken })
        );
        return {
            authenticated: account?.type === "chatgpt",
            plan: account?.planType ?? null,
        };
    }

    /** Complete the provider's device-code flow without moving credentials into the dashboard.
     * @param present - Persist only the verification URL and one-time user code.
     * @param signal - Cancel when the operator stops the request or its deadline expires.
     * @returns Whether the provider confirmed login; callers must still verify connectivity.
     */
    async login(
        present: (code: { verificationUrl: string; userCode: string }) => Promise<void>,
        signal: AbortSignal
    ): Promise<boolean> {
        const completed = Promise.withResolvers<boolean>();
        void completed.promise.catch(() => {});
        let loginId: string | null = null;
        const early = new Map<string, boolean>();
        const unsubscribe = this.connection.subscribe((event) => {
            if (event.method !== "account/login/completed") return;
            const result = v.safeParse(
                v.object({ loginId: v.nullable(v.string()), success: v.boolean() }),
                event.params
            );
            if (!result.success || !result.output.loginId) return;
            if (result.output.loginId === loginId)
                completed.resolve(result.output.success);
            else if (early.size < 4)
                early.set(result.output.loginId, result.output.success);
        });
        const abort = () => completed.reject(new Error("ChatGPT sign-in interrupted."));
        signal.addEventListener("abort", abort, { once: true });
        this.connection.signal.addEventListener("abort", abort, { once: true });
        try {
            signal.throwIfAborted();
            const code = v.parse(
                v.object({
                    type: v.literal("chatgptDeviceCode"),
                    loginId: v.string(),
                    verificationUrl: v.pipe(v.string(), v.url(), v.maxLength(2048)),
                    userCode: v.pipe(v.string(), v.minLength(1), v.maxLength(64)),
                }),
                await this.connection.request("account/login/start", {
                    type: "chatgptDeviceCode",
                })
            );
            const url = new URL(code.verificationUrl);
            if (
                url.protocol !== "https:" ||
                url.hostname !== "auth.openai.com" ||
                url.username ||
                url.password ||
                url.port
            )
                throw new Error("Unexpected ChatGPT sign-in URL.");
            loginId = code.loginId;
            if (early.has(loginId)) completed.resolve(early.get(loginId));
            signal.throwIfAborted();
            await present({
                verificationUrl: code.verificationUrl,
                userCode: code.userCode,
            });
            return await completed.promise;
        } finally {
            unsubscribe();
            signal.removeEventListener("abort", abort);
            this.connection.signal.removeEventListener("abort", abort);
            if (signal.aborted && loginId) {
                await this.connection
                    .request("account/login/cancel", { loginId })
                    .catch(() => {});
            }
        }
    }

    /** Read the provider's quota windows without returning account or billing identity.
     * @returns Validated usage percentages and reset times, or no windows when unavailable.
     */
    async quota() {
        const window = v.nullish(
            v.object({
                usedPercent: v.pipe(v.number(), v.finite()),
                windowDurationMins: v.nullish(v.number()),
                resetsAt: v.nullish(v.number()),
            })
        );
        const snapshot = v.object({ primary: window, secondary: window });
        const result = v.parse(
            v.object({
                rateLimits: snapshot,
                rateLimitsByLimitId: v.nullish(v.record(v.string(), snapshot)),
            }),
            await this.connection.request("account/rateLimits/read", {})
        );
        const buckets = result.rateLimitsByLimitId
            ? Object.entries(result.rateLimitsByLimitId)
            : [["codex", result.rateLimits] as const];
        return buckets.flatMap(([name, limits]) =>
            [limits.primary, limits.secondary].flatMap((entry, index) =>
                entry
                    ? [
                          {
                              label: `${name} · ${entry.windowDurationMins ? `${entry.windowDurationMins / 60}h` : ["Primary", "Secondary"][index]}`,
                              remainingPercent: Math.max(
                                  0,
                                  Math.min(100, 100 - entry.usedPercent)
                              ),
                              resetsAt: entry.resetsAt
                                  ? new Date(entry.resetsAt * 1000).toISOString()
                                  : null,
                          },
                      ]
                    : []
            )
        );
    }

    /**
     * List advertised model choices; actual inference must still prove access.
     * @returns The paginated model catalog.
     */
    async models(): Promise<MiraModel[]> {
        const models: MiraModel[] = [];
        const cursors = new Set<string>();
        let cursor: string | null = null;
        do {
            const page: v.InferOutput<typeof modelsSchema> = v.parse(
                modelsSchema,
                await this.connection.request("model/list", { cursor, limit: 100 })
            );
            models.push(...page.data);
            cursor = page.nextCursor;
            if (cursor && (cursors.has(cursor) || cursors.size >= 20))
                throw new Error("Mira model inventory pagination did not terminate.");
            if (cursor) cursors.add(cursor);
        } while (cursor);
        return models;
    }

    private threadConfig() {
        const reviewers = this.interactiveChat || Boolean(this.environment);
        return {
            web_search: this.webSearch ? "live" : "disabled",
            "features.sleep_tool": this.interactiveChat,
            "features.multi_agent": reviewers,
            "features.multi_agent_v2": reviewers,
            "features.multi_agent_v2_dynamic_tools": reviewers,
            "features.image_generation": this.imageGeneration,
            "features.shell_tool": Boolean(this.environment),
            "features.unified_exec": Boolean(this.environment),
        };
    }

    /**
     * Create a read-only controller thread with the caller's tools and optional isolated worktree.
     * @param model - Explicit model identifier selected from the runtime catalog.
     * @param workspace - Empty pilot directory, separate from runtime credentials.
     * @param tools - Trusted host tools; their handlers validate arguments and authority.
     * @param instructions - Trusted server instructions for the selected product workflow.
     * @returns The provider thread reference, not the product conversation identifier.
     */
    async startThread(
        model: string,
        workspace: string,
        tools: RuntimeTool<RuntimeToolResult>[],
        instructions = "You are Mira in a synthetic runtime qualification. Use only the supplied qualification tools and the runtime code-mode helpers for invoking tools and displaying their results. Render returned image data URLs with the image helper to inspect them; never print encoded image bytes. Do not inspect files, access websites or use other tools. Do not delegate. Follow the user's synthetic test instructions."
    ): Promise<string> {
        if (workspace !== this.workspace)
            throw new Error("Mira thread workspace differs from its isolated workspace.");
        const result = v.parse(
            threadSchema,
            await this.connection.request("thread/start", {
                model,
                allowProviderModelFallback: false,
                cwd: workspace,
                sandbox: "read-only",
                config: this.threadConfig(),
                ...(this.environment ? { environments: [this.environment] } : {}),
                approvalPolicy: "untrusted",
                developerInstructions: [instructions, this.nativeGuidance]
                    .filter(Boolean)
                    .join("\n\n"),
                dynamicTools: tools.map(({ name, description, inputSchema }) => ({
                    type: "function",
                    name,
                    description,
                    inputSchema,
                })),
            })
        );
        if (result.cwd !== this.workspace)
            throw new Error("Mira runtime changed the thread workspace.");
        assertThreadEnvironments(
            result.thread.environments,
            this.workspace,
            this.environment,
            false
        );
        this.threads.set(result.thread.id, tools);
        this.emptyThreads.add(result.thread.id);
        return result.thread.id;
    }

    /**
     * Reopen a stored provider thread while re-establishing host-side tool authority.
     * @param threadId - Previously recorded provider reference.
     * @param tools - Current trusted registry; stored tool declarations cannot authorize calls.
     * @param instructions - Policy already bound to this thread; callers must rotate threads when policy changes.
     * @returns Completion after the runtime has restored the thread.
     */
    async resumeThread(
        threadId: string,
        tools: RuntimeTool<RuntimeToolResult>[],
        instructions?: string
    ): Promise<void> {
        const result = v.parse(
            threadSchema,
            await this.connection.request("thread/resume", {
                threadId,
                ...(instructions === undefined
                    ? {}
                    : {
                          developerInstructions: [instructions, this.nativeGuidance]
                              .filter(Boolean)
                              .join("\n\n"),
                      }),
                excludeTurns: true,
                cwd: this.workspace,
                sandbox: "read-only",
                config: this.threadConfig(),
                approvalPolicy: "untrusted",
            })
        );
        if (result.cwd !== this.workspace)
            throw new Error("Mira runtime changed the restored workspace.");
        if (result.thread.id !== threadId)
            throw new Error("Mira restored an unexpected thread.");
        assertThreadEnvironments(
            result.thread.environments,
            this.workspace,
            this.environment,
            true
        );
        this.threads.set(threadId, tools);
        this.emptyThreads.delete(threadId);
    }

    /** Bind an idle chat to the worktree it requested and resume the same provider history.
     * @param threadId - The current registered conversation immediately after its completed read-only turn.
     * @param descriptor - A new, trusted lease from the code workspace broker.
     * @param signal - Stop opening the worktree immediately if its operator run ends.
     * @returns When the original thread is ready for its first native worktree turn.
     */
    async enableWorkspace(
        threadId: string,
        descriptor: NativeEnvironment,
        signal: AbortSignal
    ): Promise<void> {
        const tools = this.threads.get(threadId);
        if (
            !this.allowNativeWorkspace ||
            !tools ||
            this.active ||
            this.compacting ||
            this.environment
        )
            throw new Error("A Main workspace requires an idle registered chat.");
        signal.throwIfAborted();
        const abort = () => {
            void this.close().catch(() => {});
        };
        signal.addEventListener("abort", abort, { once: true });
        this.threads.delete(threadId);
        try {
            this.environment = await registerNativeEnvironment(
                this.connection,
                descriptor
            );
            v.parse(
                v.object({ status: v.literal("unsubscribed") }),
                await this.connection.request("thread/unsubscribe", { threadId })
            );
            await this.resumeThread(threadId, tools);
            signal.throwIfAborted();
        } catch (error) {
            await this.close();
            throw error;
        } finally {
            signal.removeEventListener("abort", abort);
        }
    }

    /**
     * Subscribe this client to a verified child once Codex has persisted its rollout.
     * @param threadId - Child already bound to this parent and registered for cleanup.
     * @param signal - Parent turn lifetime, including teardown.
     */
    private async attachReviewer(threadId: string, signal: AbortSignal): Promise<void> {
        for (let pause = 25; ; pause = Math.min(1000, pause * 2)) {
            signal.throwIfAborted();
            try {
                const attached = v.parse(
                    this.environment ? nativeChildThreadSchema : threadSchema,
                    await this.connection.request("thread/resume", {
                        threadId,
                        excludeTurns: true,
                    })
                );
                if (
                    attached.thread.id !== threadId ||
                    attached.cwd !== (this.environment?.cwd ?? this.workspace)
                )
                    throw new Error("Unexpected reviewer attachment.");
                assertThreadEnvironments(
                    attached.thread.environments,
                    this.workspace,
                    this.environment,
                    false
                );
                return;
            } catch (error) {
                // A started child can be visible to thread/read before its rollout exists.
                if (!(error instanceof RuntimeResponseError && error.threadMissing))
                    throw error;
                await delay(pause, undefined, { signal });
            }
        }
    }

    /**
     * Inspect only the persisted context belonging to this established private thread.
     * @param threadId - Registered provider reference from the owned conversation.
     * @returns Read-only native checkpoint and visual-size metadata.
     */
    async readContext(threadId: string): Promise<RolloutContext | null> {
        if (this.active || this.compacting || !this.threads.has(threadId))
            throw new Error("Context inspection requires an idle registered thread.");
        // Codex can return a rollout path before creating its file. A thread started
        // here has no historical input until we submit a turn or import context.
        if (this.emptyThreads.has(threadId)) return null;
        const { thread } = v.parse(
            v.object({
                thread: v.object({
                    id: v.literal(threadId),
                    path: v.nullish(v.string()),
                }),
            }),
            await this.connection.request("thread/read", { threadId })
        );
        if (!thread.path) return null;
        const context = await inspectRolloutContext(this.home, threadId, thread.path);
        this.contextSizes.set(threadId, {
            count: context.images,
            bytes: context.imageBytes,
        });
        return context;
    }

    /**
     * Import preserved native items into an idle replacement without executing historical tools.
     * @param threadId - Newly registered replacement, not yet published as the conversation.
     * @param items - Validated original context in chronological order.
     * @returns Acknowledgement after each bounded protocol frame has been accepted.
     */
    async importContext(
        threadId: string,
        items: Record<string, unknown>[]
    ): Promise<void> {
        if (this.active || this.compacting || !this.threads.has(threadId))
            throw new Error("Context import requires an idle registered thread.");
        if (items.length > 0) this.emptyThreads.delete(threadId);
        let batch: Record<string, unknown>[] = [],
            bytes = 0;
        for (const item of items) {
            const length = Buffer.byteLength(JSON.stringify(item));
            if (length > 3 * 1024 * 1024)
                throw new Error("Provider context item exceeds its import limit.");
            if (bytes + length > 3 * 1024 * 1024 && batch.length > 0) {
                await this.connection.request("thread/inject_items", {
                    threadId,
                    items: batch,
                });
                batch = [];
                bytes = 0;
            }
            batch.push(item);
            bytes += length;
        }
        if (batch.length > 0)
            await this.connection.request("thread/inject_items", {
                threadId,
                items: batch,
            });
    }

    /**
     * Stream one bounded turn and distinguish completion from interruption or failure.
     * @param threadId - Thread established by this adapter.
     * @param text - User input for this turn.
     * @param options - Optional deadline (null disables the elapsed-time limit), cancellation and synchronous text observer.
     * @returns The final provider outcome and collected text. Interruption retires this connection; resume through a new adapter.
     */
    async turn(
        threadId: string,
        text: string,
        options: {
            signal?: AbortSignal;
            skillText?: string;
            timeoutMs?: number | null;
            onDelta?: (delta: string, messageId?: string) => void;
            onMessage?: (text: string, messageId: string, completed: boolean) => void;
            onStarted?: (turnId: string) => Promise<void>;
            onReviewerStarted?: (threadId: string) => Promise<void>;
            onSubagent?: (parentTurn: string, update: AgentUpdate) => Promise<void>;
            attachments?: RuntimeInput[];
            onActivity?: (activity: MiraActivity) => void;
            onProviderActivity?: (
                turnId: string,
                item: ProviderActivity
            ) => Promise<void>;
            onImage?: (image: GeneratedImage) => Promise<void>;
            settings?: {
                model: string;
                effort: string | null;
                serviceTier: string | null;
            };
        } = {}
    ): Promise<TurnResult> {
        if (this.active || this.compacting)
            throw new Error("Mira already has an active turn.");
        if (!this.threads.has(threadId))
            throw new Error("Mira thread has not been established.");
        options.signal?.throwIfAborted();
        this.emptyThreads.delete(threadId);
        const controller = new AbortController();
        const active: ActiveTurn = {
            threadId,
            id: null,
            controller,
            calls: new Set(),
            acknowledged: Promise.withResolvers<string>(),
            completed: false,
            imageBytes: this.contextSizes.get(threadId)?.bytes ?? 0,
            images: this.contextSizes.get(threadId)?.count ?? 0,
            contextMaintenance: false,
            onActivity: options.onActivity,
            reviewers: new Map(),
        };
        void active.acknowledged.promise.catch(() => {});
        this.active = active;
        let output = "";
        let imageSaves = Promise.resolve();
        let activitySaves = Promise.resolve();
        const pendingAssignments = new Map<
            string,
            { item: AgentUpdate; turnId: string }
        >();
        const saveChild = (item: AgentUpdate, parentId?: string) => {
            const reviewer = active.reviewers.get(item.threadId);
            const save = options.onSubagent;
            if (!reviewer || !save) return;
            activitySaves = activitySaves
                .then(async () => {
                    const parent = await active.acknowledged.promise;
                    if ((!parentId || parent === parentId) && (await reviewer.owned))
                        return save(parent, item);
                    return;
                })
                .catch(() => process.emitWarning("Unable to save subagent activity."));
        };
        const recoveredTurns = new Set<string>();
        const recoverMessages = async (parentTurn: string, child: string) => {
            if (!options.onSubagent || this.connection.signal.aborted) return;
            for await (const messages of readChildTurnMessages(
                (method, params) => this.connection.request(method, params),
                parentTurn,
                child,
                recoveredTurns
            )) {
                await options.onSubagent(parentTurn, { threadId: child, messages });
            }
        };
        let observedItems = 0;
        const generatedImages = new Set<string>();
        let lastMessageId: string | null = null;
        const messages = new Map<string, { text: string; completed: boolean }>();
        let thinking = "";
        let thinkingOffset = 0;
        let thinkingItem: string | null = null;
        const completion = Promise.withResolvers<TurnResult>();
        // The notification can arrive before the turn/start response.
        const unsubscribe = this.connection.subscribe((event) => {
            // V2 reports agent activity on the parent. Child turn notifications need
            // not be subscribed on this connection, so verify the live turn at dispatch.
            if (
                options.onReviewerStarted &&
                (this.interactiveChat || this.environment) &&
                (event.method === "item/started" || event.method === "item/completed")
            ) {
                const activity = v.safeParse(
                    v.object({
                        threadId: v.literal(threadId),
                        turnId: v.string(),
                        item: v.object({
                            type: v.literal("subAgentActivity"),
                            kind: v.picklist([
                                "started",
                                "completed",
                                "interrupted",
                                "interacted",
                            ]),
                            agentThreadId: v.pipe(v.string(), v.uuid()),
                            agentPath: v.optional(v.string()),
                            reasoningEffort: v.nullish(v.string()),
                            model: v.nullish(v.string()),
                        }),
                    }),
                    event.params
                );
                if (activity.success) {
                    const { item, turnId } = activity.output;
                    if (
                        item.agentThreadId === threadId ||
                        (active.id && turnId !== active.id)
                    )
                        return;
                    if (
                        item.kind === "started" &&
                        !active.reviewers.has(item.agentThreadId) &&
                        !active.completed &&
                        !controller.signal.aborted
                    ) {
                        const register = options.onReviewerStarted;
                        const owned = Promise.withResolvers<boolean>();
                        const ready = active.acknowledged.promise.then(
                            async (parentTurn) => {
                                if (parentTurn !== turnId)
                                    throw new Error("Reviewer belongs to another turn.");
                                const metadata = await this.connection.request(
                                    "thread/read",
                                    {
                                        threadId: item.agentThreadId,
                                        includeTurns: false,
                                    }
                                );
                                v.parse(
                                    v.object({
                                        thread: v.object({
                                            id: v.literal(item.agentThreadId),
                                            parentThreadId: v.literal(threadId),
                                            cwd: v.literal(
                                                this.environment?.cwd ?? this.workspace
                                            ),
                                            modelProvider: v.literal("openai"),
                                        }),
                                    }),
                                    metadata
                                );
                                owned.resolve(true);
                                await register(item.agentThreadId);
                                return this.attachReviewer(
                                    item.agentThreadId,
                                    controller.signal
                                );
                            }
                        );
                        void ready.catch(() => {
                            owned.resolve(false);
                            if (
                                this.environment &&
                                !active.completed &&
                                !controller.signal.aborted
                            )
                                void this.close();
                        });
                        active.reviewers.set(item.agentThreadId, {
                            ready,
                            owned: owned.promise,
                            controller: new AbortController(),
                        });
                    }
                    const reviewer = active.reviewers.get(item.agentThreadId);
                    if (reviewer) {
                        const name = item.agentPath?.split("/").findLast(Boolean);
                        saveChild(
                            {
                                threadId: item.agentThreadId,
                                state:
                                    item.kind === "started" || item.kind === "interacted"
                                        ? "running"
                                        : item.kind,
                                ...(name ? { name: name.slice(0, 160) } : {}),
                                ...(item.reasoningEffort
                                    ? { effort: item.reasoningEffort }
                                    : {}),
                                ...(item.model
                                    ? { model: item.model.slice(0, 128) }
                                    : {}),
                            },
                            turnId
                        );
                        const pending = pendingAssignments.get(item.agentThreadId);
                        if (pending) {
                            if (pending.turnId === turnId)
                                saveChild(pending.item, turnId);
                            pendingAssignments.delete(item.agentThreadId);
                        }
                        if (
                            (item.kind === "completed" || item.kind === "interrupted") &&
                            event.method === "item/completed" &&
                            options.onSubagent
                        ) {
                            activitySaves = activitySaves
                                .then(async () => {
                                    if (
                                        (await active.acknowledged.promise) === turnId &&
                                        (await reviewer.owned)
                                    )
                                        return recoverMessages(
                                            turnId,
                                            item.agentThreadId
                                        );
                                    return;
                                })
                                .catch(() =>
                                    process.emitWarning(
                                        "Unable to read completed subagent output."
                                    )
                                );
                        }
                        if (item.kind === "completed" || item.kind === "interrupted")
                            reviewer.controller.abort();
                        else if (reviewer.controller.signal.aborted)
                            active.reviewers.set(item.agentThreadId, {
                                ...reviewer,
                                controller: new AbortController(),
                            });
                    }
                    return;
                }
            }
            if (event.method === "item/started") {
                const item = v.safeParse(
                    v.object({
                        threadId: v.string(),
                        turnId: v.string(),
                        item: v.object({ type: v.string() }),
                    }),
                    event.params
                );
                if (
                    item.success &&
                    item.output.threadId === threadId &&
                    (!active.id || item.output.turnId === active.id)
                ) {
                    if (item.output.item.type === "contextCompaction")
                        options.onActivity?.({ phase: "compacting", tool: null });
                    if (item.output.item.type === "reasoning")
                        options.onActivity?.({ phase: "thinking", tool: null });
                    if (item.output.item.type === "webSearch")
                        options.onActivity?.({ phase: "tool", tool: "web_search" });
                    if (item.output.item.type === "imageGeneration")
                        options.onActivity?.({ phase: "tool", tool: "image_gen" });
                    if (item.output.item.type === "sleep")
                        options.onActivity?.({ phase: "working", tool: "clock.sleep" });
                }
            } else if (event.method === "item/completed") {
                const parsed = v.safeParse(
                    v.object({
                        threadId: v.string(),
                        turnId: v.string(),
                        item: v.looseObject({ type: v.string() }),
                    }),
                    event.params
                );
                if (!parsed.success) return;
                const child = active.reviewers.get(parsed.output.threadId);
                const parentItem =
                    parsed.output.threadId === threadId &&
                    (!active.id || parsed.output.turnId === active.id);
                if (!parentItem && !child) return;
                if (options.onSubagent && child) {
                    const update = childMessageUpdate(
                        parsed.output.turnId,
                        parsed.output.item
                    );
                    if (update)
                        saveChild({
                            threadId: parsed.output.threadId,
                            messages: [update],
                        });
                }
                if (
                    options.onSubagent &&
                    parentItem &&
                    parsed.output.item.type === "collabAgentToolCall"
                ) {
                    for (const entry of collaborationUpdates(
                        threadId,
                        parsed.output.item
                    )) {
                        if (active.reviewers.has(entry.threadId))
                            saveChild(entry, parsed.output.turnId);
                        else if (pendingAssignments.size < 64)
                            pendingAssignments.set(entry.threadId, {
                                item: entry,
                                turnId: parsed.output.turnId,
                            });
                    }
                }
                if (
                    options.onProviderActivity &&
                    observedItems < runtimeToolCallLimit &&
                    (parsed.output.item.type === "webSearch" ||
                        parsed.output.item.type === "commandExecution" ||
                        (this.environment && parsed.output.item.type === "fileChange"))
                ) {
                    const { turnId, threadId: sourceThread } = parsed.output;
                    const item = completedProviderActivity(parsed.output.item);
                    if (item) {
                        observedItems++;
                        const save = options.onProviderActivity;
                        activitySaves = activitySaves
                            .then(async () => {
                                const parentTurn = await active.acknowledged.promise;
                                if (child) {
                                    await child.ready;
                                    return save(parentTurn, {
                                        ...item,
                                        agentThreadId: sourceThread,
                                        id: `${sourceThread}:${turnId}:${item.id}`,
                                        record: {
                                            ...item.record,
                                            target: `${item.record.target} · subagent`,
                                        },
                                    });
                                }
                                return parentTurn === turnId
                                    ? save(turnId, item)
                                    : undefined;
                            })
                            .catch(() =>
                                process.emitWarning("Unable to save provider activity.")
                            );
                    }
                    return;
                }
                // Child prose and lifecycle belong to Codex collaboration, not the operator's reply.
                if (!parentItem) return;
                if (parsed.output.item.type === "contextCompaction") {
                    options.onActivity?.({ phase: "working", tool: null });
                    return;
                }
                if (parsed.output.item.type === "agentMessage") {
                    const { item } = v.parse(
                        v.object({
                            item: v.object({
                                id: v.string(),
                                text: v.pipe(v.string(), v.maxLength(256_000)),
                            }),
                        }),
                        event.params
                    );
                    if (messages.get(item.id)?.completed) return;
                    messages.set(item.id, { text: item.text, completed: true });
                    const reconciled = [...messages.values()]
                        .map((message) => message.text)
                        .join("\n\n");
                    if (reconciled.length > 256_000)
                        throw new Error("Mira output limit reached.");
                    output = reconciled;
                    lastMessageId = [...messages.keys()].at(-1) ?? null;
                    options.onMessage?.(item.text, item.id, true);
                    return;
                }
                if (parsed.output.item.type !== "imageGeneration") return;
                const image = v.parse(imageGenerationEventSchema, event.params).item;
                if (
                    image.status !== "completed" ||
                    image.failure ||
                    generatedImages.has(image.id)
                )
                    return;
                if (!this.imageGeneration || !options.onImage)
                    throw new Error("Image generation is unavailable for this run.");
                if (generatedImages.size >= 8)
                    throw new Error("Image generation limit reached.");
                generatedImages.add(image.id);
                imageSaves = imageSaves.then(() => options.onImage!(image));
                void imageSaves.catch((error: unknown) => {
                    completion.reject(error);
                    void this.close();
                });
            } else if (event.method === "item/reasoning/summaryTextDelta") {
                const delta = v.safeParse(
                    v.object({
                        ...deltaSchema.entries,
                        summaryIndex: v.optional(
                            v.pipe(v.number(), v.integer(), v.minValue(0)),
                            0
                        ),
                    }),
                    event.params
                );
                if (
                    !delta.success ||
                    delta.output.threadId !== threadId ||
                    (active.id && delta.output.turnId !== active.id)
                )
                    return;
                const part = delta.output;
                if (!part.delta) return;
                const section = `${part.turnId}:${part.itemId}:${part.summaryIndex}`;
                if (thinkingItem !== section) {
                    thinkingItem = section;
                    thinking = "";
                    thinkingOffset = 0;
                }
                // oxlint-disable-next-line typescript/no-misused-spread -- Preserve Unicode code points for PostgreSQL offsets.
                const characters = [...(thinking + part.delta)];
                thinkingOffset += Math.max(0, characters.length - 32_000);
                thinking = characters.slice(-32_000).join("");
                options.onActivity?.({
                    phase: "thinking",
                    tool: null,
                    thinking,
                    thinkingId: section,
                    thinkingOffset,
                });
            } else if (event.method === "item/agentMessage/delta") {
                const delta = v.parse(deltaSchema, event.params);
                if (
                    delta.threadId !== threadId ||
                    (active.id && delta.turnId !== active.id)
                )
                    return;
                if (delta.delta.length === 0 || messages.get(delta.itemId)?.completed)
                    return;
                const message = (messages.get(delta.itemId)?.text ?? "") + delta.delta;
                messages.set(delta.itemId, { text: message, completed: false });
                // Keep aggregate text for context and expose item boundaries for the transcript.
                const separator =
                    lastMessageId !== null && lastMessageId !== delta.itemId
                        ? "\n\n"
                        : "";
                const chunk = separator + delta.delta;
                if (output.length + chunk.length > 256_000)
                    throw new Error("Mira output limit reached.");
                options.onActivity?.({ phase: "replying", tool: null });
                lastMessageId = delta.itemId;
                output = [...messages.values()].map((entry) => entry.text).join("\n\n");
                options.onDelta?.(chunk, delta.itemId);
                options.onMessage?.(message, delta.itemId, false);
            } else if (event.method === "turn/completed") {
                const result = v.parse(completedSchema, event.params);
                if (
                    active.reviewers.has(result.threadId) &&
                    result.turn.status !== "inProgress"
                )
                    saveChild({ threadId: result.threadId, state: result.turn.status });
                if (
                    result.threadId !== threadId ||
                    (active.id && result.turn.id !== active.id)
                )
                    return;
                if (result.turn.status === "inProgress")
                    throw new Error("Invalid terminal status.");
                active.completed = true;
                completion.resolve({
                    id: result.turn.id,
                    status: result.turn.status,
                    text: output,
                    ...(active.contextMaintenance ? { contextMaintenance: true } : {}),
                    ...(result.turn.status === "failed"
                        ? { failure: classifyProviderFailure(result.turn.error) }
                        : {}),
                });
            }
        });
        const disconnect = () =>
            completion.reject(
                new Error(
                    "Mira runtime disconnected during the turn; outcome needs reconciliation."
                )
            );
        this.connection.signal.addEventListener("abort", disconnect, { once: true });
        // Attach a rejection handler before any await; disconnect may race turn/start.
        void completion.promise.catch(() => {});
        const abort = () => {
            controller.abort();
            if (active.id)
                void this.interrupt().catch(() => {
                    void this.close();
                });
        };
        options.signal?.addEventListener("abort", abort, { once: true });
        if (options.signal?.aborted) abort();
        const deadline =
            options.timeoutMs === null
                ? undefined
                : setTimeout(() => {
                      completion.reject(
                          new Error(
                              "Mira turn exceeded its deadline; reconcile before retrying."
                          )
                      );
                      void this.close();
                  }, options.timeoutMs ?? 120_000);
        try {
            const started = v.parse(
                turnSchema,
                await this.connection.request("turn/start", {
                    threadId,
                    ...options.settings,
                    ...(this.environment
                        ? {
                              environments: [this.environment],
                              approvalPolicy: "never",
                              sandboxPolicy: {
                                  type: "externalSandbox",
                                  networkAccess: "restricted",
                              },
                          }
                        : {
                              environments: [
                                  {
                                      environmentId: "local",
                                      cwd: this.workspace,
                                      runtimeWorkspaceRoots: [this.workspace],
                                  },
                              ],
                              approvalPolicy: "untrusted",
                              sandboxPolicy: { type: "readOnly", networkAccess: false },
                          }),
                    summary: "auto",
                    input: [
                        { type: "text", text, text_elements: [] },
                        ...nativeSkillInputs(
                            options.skillText ?? "",
                            this.nativeSkills.skills
                        ),
                        ...(options.attachments ?? []),
                    ],
                })
            );
            active.id = started.turn.id;
            await options.onStarted?.(started.turn.id);
            active.acknowledged.resolve(started.turn.id);
            if (controller.signal.aborted) await this.interrupt();
            const result = await completion.promise;
            await imageSaves;
            if (result.id !== active.id)
                throw new Error("Mira returned an unexpected turn.");
            // Retire the native code host as well; a cancelled cell must never survive into another run.
            if (result.status === "interrupted") await this.close();
            return result;
        } finally {
            clearTimeout(deadline);
            unsubscribe();
            controller.abort();
            active.acknowledged.reject(new Error("Mira turn did not start."));
            await activitySaves;
            await Promise.allSettled(
                [...active.reviewers].map(async ([id, reviewer]) => {
                    reviewer.controller.abort();
                    await reviewer.ready.catch(() => {});
                    if (!(await reviewer.owned)) return;
                    try {
                        if (active.id) await recoverMessages(active.id, id);
                    } catch {
                        process.emitWarning(
                            "Unable to recover the complete subagent transcript."
                        );
                    } finally {
                        await this.connection.request("thread/delete", { threadId: id });
                    }
                })
            );
            options.signal?.removeEventListener("abort", abort);
            this.connection.signal.removeEventListener("abort", disconnect);
            this.active = null;
        }
    }

    /**
     * Ask Codex to compact its own context between completed turns; never interrupt tools.
     * @param threadId - Established, idle provider thread.
     * @param signal - Run cancellation, also enforced while the provider compacts.
     * @returns Completion only after the matching compaction item and successful terminal turn.
     */
    async compactThread(threadId: string, signal: AbortSignal): Promise<void> {
        if (this.active || this.compacting || !this.threads.has(threadId))
            throw new Error("Context maintenance requires an idle registered thread.");
        signal.throwIfAborted();
        this.emptyThreads.delete(threadId);
        this.compacting = true;
        const completed = Promise.withResolvers<void>();
        void completed.promise.catch(() => {});
        let turnId: string | null = null;
        let compacted = false;
        const cancel = () =>
            completed.reject(new Error("Context maintenance was interrupted."));
        const unsubscribe = this.connection.subscribe((event) => {
            const value = v.safeParse(
                v.object({
                    threadId: v.string(),
                    turnId: v.optional(v.string()),
                    item: v.optional(v.object({ type: v.string() })),
                }),
                event.params
            );
            if (!value.success || value.output.threadId !== threadId) return;
            if (
                event.method === "item/started" &&
                value.output.item?.type === "contextCompaction"
            )
                turnId = value.output.turnId ?? null;
            if (
                event.method === "item/completed" &&
                value.output.item?.type === "contextCompaction" &&
                value.output.turnId === turnId
            )
                compacted = true;
            if (event.method === "turn/completed") {
                const result = v.parse(completedSchema, event.params);
                if (result.turn.status === "failed") {
                    completed.reject(
                        new ProviderRequestError(
                            classifyProviderFailure(result.turn.error)
                        )
                    );
                } else if (
                    result.turn.status === "completed" &&
                    compacted &&
                    result.turn.id === turnId
                ) {
                    completed.resolve();
                } else completed.reject(new ProviderRequestError("incomplete"));
            }
        });
        signal.addEventListener("abort", cancel, { once: true });
        this.connection.signal.addEventListener("abort", cancel, { once: true });
        try {
            await this.connection.request("thread/compact/start", { threadId });
            if (signal.aborted || this.connection.signal.aborted) cancel();
            await completed.promise;
        } catch (error) {
            await this.close();
            throw error;
        } finally {
            unsubscribe();
            signal.removeEventListener("abort", cancel);
            this.connection.signal.removeEventListener("abort", cancel);
            this.compacting = false;
        }
    }

    /**
     * Append operator guidance to exactly the current provider turn.
     * @param threadId - Previously acknowledged provider thread.
     * @param turnId - Expected active turn; never inferred from a late notification.
     * @param text - Server-created guidance referencing a verified human task edit.
     * @param skillText - Raw current operator message for explicit skill selection; excludes recalled context.
     * @returns True only after a matching provider acknowledgement, or false if the turn already ended.
     */
    async steer(
        threadId: string,
        turnId: string,
        text: string,
        skillText = ""
    ): Promise<boolean> {
        const active = this.active;
        if (
            !active ||
            active.completed ||
            active.controller.signal.aborted ||
            active.threadId !== threadId ||
            active.id !== turnId
        )
            return false;
        const result = v.parse(
            v.object({ turnId: v.string() }),
            await this.connection.request("turn/steer", {
                threadId,
                expectedTurnId: turnId,
                input: [
                    { type: "text", text, text_elements: [] },
                    ...nativeSkillInputs(skillText, this.nativeSkills.skills),
                ],
            })
        );
        if (result.turnId !== turnId)
            throw new Error("Mira steering was acknowledged by an unexpected turn.");
        return true;
    }

    /**
     * Remove one persisted runtime conversation after its product deletion is committed.
     * @param threadId - Stored provider identity from an owned, deleted product conversation.
     * @returns Completion when removed or already absent; other failures remain retryable.
     */
    async deleteThread(threadId: string): Promise<void> {
        if (this.active || this.threads.has(threadId))
            throw new Error("Use a fresh runtime connection for conversation cleanup.");
        try {
            v.parse(
                v.object({}),
                await this.connection.request("thread/delete", { threadId })
            );
        } catch (error) {
            if (!(error instanceof RuntimeResponseError && error.threadMissing))
                throw error;
        }
    }

    /**
     * Permanently retire an idle predecessor only after the product reference was replaced.
     * @param threadId - Registered predecessor, never the new current conversation reference.
     * @returns Deletion acknowledgement; failures remain in the durable retirement queue.
     */
    async retireThread(threadId: string): Promise<void> {
        if (this.active || this.compacting || !this.threads.has(threadId))
            throw new Error("Only an idle registered predecessor may be retired.");
        await this.connection.request("thread/delete", { threadId });
        this.threads.delete(threadId);
        this.emptyThreads.delete(threadId);
        this.contextSizes.delete(threadId);
    }

    /** Request interruption of the current turn; completion still comes from the runtime. */
    async interrupt(): Promise<void> {
        const active = this.active;
        if (!active?.id) return;
        active.controller.abort();
        await this.connection.request("turn/interrupt", {
            threadId: active.threadId,
            turnId: active.id,
        });
    }

    /** Reap the runtime without changing any other Codex or OpenClaw process. */
    async close(): Promise<void> {
        this.active?.controller.abort();
        await this.connection.close();
    }

    private async handleRequest(
        event: RuntimeEvent,
        signal: AbortSignal
    ): Promise<unknown> {
        if (
            event.method === "item/commandExecution/requestApproval" ||
            event.method === "item/fileChange/requestApproval"
        )
            return { decision: "decline" };
        if (event.method === "item/permissions/requestApproval")
            return { permissions: {}, scope: "turn" };
        if (event.method !== "item/tool/call")
            throw new Error("Unsupported runtime request.");
        const call = v.parse(toolCallSchema, event.params);
        const active = this.active;
        if (!active) throw new Error("No active Mira run.");
        const acknowledgedId = await active.acknowledged.promise;
        const reviewer = active.reviewers.get(call.threadId);
        if (reviewer) {
            await reviewer.ready;
            reviewer.controller.signal.throwIfAborted();
            const turns = await this.connection.request("thread/turns/list", {
                threadId: call.threadId,
                limit: 1,
                itemsView: "notLoaded",
            });
            v.parse(
                v.object({
                    data: v.tuple([
                        v.object({
                            id: v.literal(call.turnId),
                            status: v.literal("inProgress"),
                        }),
                    ]),
                }),
                turns
            );
        }
        const callId = reviewer ? `${call.threadId}:${call.callId}` : call.callId;
        if (
            this.active !== active ||
            active.completed ||
            active.controller.signal.aborted ||
            (reviewer
                ? reviewer.controller.signal.aborted
                : active.threadId !== call.threadId || acknowledgedId !== call.turnId) ||
            active.calls.has(callId)
        )
            throw new Error("Tool call does not belong to the active run.");
        if (active.calls.size >= runtimeToolCallLimit)
            return {
                success: false,
                contentItems: [
                    {
                        type: "inputText",
                        text: "This turn reached its tool-call limit. No new action was sent. Summarize completed work and explain what remains.",
                    },
                ],
            };
        if (active.contextMaintenance)
            return {
                success: false,
                contentItems: [
                    {
                        type: "inputText",
                        text: "No action was sent: this model turn needs context maintenance. Finish this reply with the verified progress and remaining work. The host will compact the context and continue the same task automatically; do not ask the operator to restart.",
                    },
                ],
            };
        const tool = this.threads
            .get(active.threadId)
            ?.find((entry) => entry.name === call.tool);
        if (!tool || (reviewer && !canCallFromChild(tool)))
            throw new Error("Tool is not registered for this run.");
        active.calls.add(callId);
        const turnSignal = AbortSignal.any([
            signal,
            active.controller.signal,
            ...(reviewer ? [reviewer.controller.signal] : []),
        ]);
        turnSignal.throwIfAborted();
        try {
            active.onActivity?.({ phase: "tool", tool: tool.name });
            const result = await tool.execute(call.arguments, turnSignal, {
                callId,
                threadId: call.threadId,
                turnId: call.turnId,
                ...(reviewer ? { reviewer: true } : {}),
            });
            turnSignal.throwIfAborted();
            const contentItems = runtimeContentItems(result);
            // Child-only tool results do not occupy context in the parent.
            if (reviewer) return { success: true, contentItems };
            const images = inlineImages(contentItems);
            active.imageBytes += images.bytes;
            active.images += images.count;
            if (
                active.imageBytes >= visualContextBytes ||
                active.images >= visualContextImages
            ) {
                active.contextMaintenance = true;
                contentItems.push({
                    type: "inputText",
                    text: "Context maintenance is due after this confirmed result. Finish this model turn with a concise account of verified progress, important observed facts, and remaining work. The host will compact and continue the same task automatically. Do not perform another action or ask the operator to restart.",
                });
            }
            return { success: true, contentItems };
        } catch {
            return {
                success: false,
                contentItems: [
                    { type: "inputText", text: "Mira tool did not complete." },
                ],
            };
        } finally {
            active.onActivity?.({ phase: "working", tool: null });
        }
    }
}
