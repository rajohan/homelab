import type { MiraActivity, MiraMessagePart } from "@homelab/contracts/mira";
import {
    chatgptStatusMessage,
    type MiraChatgptStatus,
} from "@homelab/contracts/miraChatgpt";
import type { SQL } from "bun";

import { runtimeEnvironment } from "../config/environment";
import { recordProviderActivity } from "../data/chatActivity";
import { resolveMiraChatSettings } from "../data/chatSettings";
import { acknowledgeChatSteering, claimChatSteering } from "../data/chatSteering";
import { readMiraComputerReadiness } from "../data/computerWait";
import { MiraFailure } from "../data/context";
import { daytonaPermission } from "../data/daytona";
import { readLiveAssistanceGuidance } from "../data/liveAssistance";
import {
    deferMiraRun,
    finishMiraRun,
    type MiraClaim,
    renewMiraRun,
    saveMiraActivity,
    saveMiraDelta,
} from "../data/queue";
import { readMiraRecallContext, readMiraRecallPolicy } from "../data/recall";
import { isMiraReportRun } from "../data/reportAccess";
import { listMiraSkills, miraSkillsRepositoryOnly } from "../data/skills";
import { recordSubagent } from "../data/subagents";
import { acknowledgeTaskSteering, readTaskSteering } from "../data/taskSteering";
import type { AgentMailReadConfiguration } from "../integrations/agentmail/configuration";
import type { MiraDashboardConfiguration } from "../integrations/dashboard/connection";
import type { DaytonaBinding } from "../integrations/daytona/configuration";
import type {
    GitHubBinding,
    GitHubConfiguration,
} from "../integrations/github/configuration";
import type { HereNowReadConfiguration } from "../integrations/herenow/configuration";
import type { MoltbookReadConfiguration } from "../integrations/moltbook/configuration";
import type { MiraOperationsConfiguration } from "../operations/configuration";
import {
    miraInstructions as instructions,
    miraInstructionsHash,
} from "../persona/instructions";
import { inspectChatgpt } from "../runtime/chatgptConnection";
import { CodexRuntime } from "../runtime/codexRuntime";
import { pilotArguments, type PilotConfig } from "../runtime/configuration";
import { readGeneratedImage } from "../runtime/generatedImage";
import { providerFailureMessage, ProviderRequestError } from "../runtime/providerFailure";
import { RuntimeResponseError } from "../runtime/responseError";
import { createMiraToolRouter } from "../runtime/toolRouter";
import { type LocalCodeBinding, localCodePermission } from "../sandbox/localBinding";
import { openWorkspaceBridge, type WorkspaceBridge } from "../sandbox/workspaceBridge";
import { miraSkillCatalogHash } from "../skills/catalog";
import { prepareMiraAttachments } from "./attachments";
import { readMiraTurnInput } from "./context";
import { maintainMiraContext } from "./contextMaintenance";
import { saveGeneratedMiraAttachment } from "./generatedFiles";
import { waitForLiveAssistance } from "./liveAssistance";
import { createMiraTools } from "./tools";

export { miraInstructionsHash } from "../persona/instructions";

/**
 * Execute one fenced chat turn independently of the dashboard request and worker queue.
 * @param client - Dedicated agent database pool.
 * @param config - Validated canonical native runtime configuration.
 * @param run - Durable claim whose lease is renewed during inference.
 * @param stopping - Executor shutdown signal, translated into provider interruption.
 * @param filesDirectory - Explicit shared attachment volume, absent until provisioned.
 * @param agentMail - Optional inbox settings, never forwarded to the model child.
 * @param hereNow - Optional scoped website metadata settings; credentials stay in the executor.
 * @param moltbook - Optional social read settings, retained only by the service.
 * @param github - Optional GitHub mapping and dedicated read credential, retained only in the service closure.
 * @param localCode - Optional Main mapping; the run freezes its target before inference.
 * @param operations - Explicit owner-bound host administration settings.
 * @param dashboard - Owner-bound dashboard machine credential for operational tools.
 * @param onConnectionFailure - Refresh provider health when preflight cannot verify ChatGPT.
 * @param daytona - Nonsecret cloud mapping for local drafts and result reads.
 * @returns Completion after recording the observed terminal outcome and reaping the child.
 */
export async function executeMiraTurn(
    client: SQL,
    config: PilotConfig,
    run: MiraClaim,
    stopping: AbortSignal,
    filesDirectory?: string,
    agentMail?: AgentMailReadConfiguration,
    moltbook?: MoltbookReadConfiguration,
    hereNow?: HereNowReadConfiguration,
    daytona?: DaytonaBinding,
    github?: GitHubBinding | GitHubConfiguration,
    localCode?: LocalCodeBinding,
    operations?: MiraOperationsConfiguration,
    onConnectionFailure?: (status: MiraChatgptStatus) => void,
    dashboard?: MiraDashboardConfiguration
): Promise<void> {
    const controller = new AbortController();
    const deadline = new AbortController();
    const deadlineAt =
        run.budgetSeconds === 0
            ? null
            : (run.deadlineAt ?? Date.now() + run.budgetSeconds * 1000);
    const timer =
        deadlineAt === null
            ? undefined
            : setTimeout(() => deadline.abort(), Math.max(0, deadlineAt - Date.now()));
    const signal = AbortSignal.any([stopping, controller.signal, deadline.signal]);
    let runtime: CodexRuntime | undefined;
    let workspace: WorkspaceBridge | undefined;
    let workspaceRequested = false;
    let workspaceActive = false;
    let cleanup: Promise<void> | undefined;
    const finishWorkspace = () =>
        (cleanup ??= (async () => {
            workspace?.close();
            try {
                await runtime?.close();
            } finally {
                await workspace?.release();
            }
        })());
    let providerThread: string | undefined;
    let providerTurn: string | undefined;
    let steeringFailed = false;
    let assistance = false;
    let assistanceIdle = false;
    let assistanceFinished = false;
    let replyLimitFailure: MiraFailure | undefined;
    const transport = new AbortController();
    let stopTransportTimer: ReturnType<typeof setTimeout> | undefined;
    const stopTransport = () => {
        // Active turns need a short window to acknowledge interruption; host tools stop immediately.
        if (providerTurn) stopTransportTimer = setTimeout(() => transport.abort(), 5000);
        else transport.abort();
    };
    signal.addEventListener("abort", stopTransport, { once: true });
    if (signal.aborted) stopTransport();
    let attachments: Awaited<ReturnType<typeof prepareMiraAttachments>> | undefined;
    let activity: MiraActivity = { phase: "preparing", tool: null };
    const completedNotes: MiraActivity[] = [];
    const flushActivity = (current: MiraActivity) =>
        saveMiraActivity(client, run, current, completedNotes.splice(0));
    let savedActivity = "";
    let text = "";
    const parts: MiraMessagePart[] = [];
    let persisted = "";
    let savedParts = "";
    let updating = false;
    let renewing = false;
    let renewal: Promise<void> = Promise.resolve();
    let update: Promise<void> = Promise.resolve();
    const interval = setInterval(() => {
        if (renewing) return;
        renewing = true;
        renewal = renewMiraRun(client, run)
            .then(async (allowed) => {
                if (!allowed) {
                    controller.abort();
                    return;
                }
                if (!runtime || !providerThread || !providerTurn || signal.aborted)
                    return;
                const edit = await readTaskSteering(client, run);
                if (signal.aborted) return;
                if (edit) {
                    let accepted: boolean;
                    try {
                        accepted = await runtime.steer(
                            providerThread,
                            providerTurn,
                            `The operator updated task ${run.taskId} while you were working (change ${edit.id}). Read its current title, description, completion criteria and latest progress now. Adapt this ongoing work to the update; preserve completed work and do not restart from scratch. The update does not grant new external permissions.`
                        );
                    } catch (error) {
                        steeringFailed = true;
                        throw error;
                    }
                    if (!accepted) return;
                    if (!(await acknowledgeTaskSteering(client, run, edit.id)))
                        controller.abort();
                }
                if (signal.aborted) return;
                const guidance = await claimChatSteering(client, run);
                if (!guidance) return;
                let accepted: boolean;
                try {
                    accepted = await runtime.steer(
                        providerThread,
                        providerTurn,
                        `New message from the operator while you were working (message ${guidance.id}). Adapt the current work to this message and preserve completed work:\n\n${guidance.content}`,
                        guidance.content
                    );
                } catch (error) {
                    steeringFailed = true;
                    throw error;
                }
                if (accepted) assistanceFinished = false;
                if (!(await acknowledgeChatSteering(client, run, guidance.id, accepted)))
                    controller.abort();
                return;
            })
            .catch(() => controller.abort())
            .finally(() => {
                renewing = false;
            });
    }, 5000);
    const flush = setInterval(() => {
        if (
            updating ||
            (completedNotes.length === 0 &&
                persisted === text &&
                savedParts === JSON.stringify(parts) &&
                savedActivity === JSON.stringify(activity))
        )
            return;
        updating = true;
        const snapshot = text;
        const currentActivity = activity;
        const currentParts = parts.map((part) => ({ ...part }));
        update = Promise.all([
            saveMiraDelta(client, run, snapshot, currentParts),
            flushActivity(currentActivity),
        ])
            .then(([textAccepted, activityAccepted]) => {
                if (textAccepted && activityAccepted) {
                    persisted = snapshot;
                    savedParts = JSON.stringify(currentParts);
                    savedActivity = JSON.stringify(currentActivity);
                } else controller.abort();
                return;
            })
            .catch(() => controller.abort())
            .finally(() => {
                updating = false;
            });
    }, 250);
    try {
        signal.throwIfAborted();
        let record = await readMiraTurnInput(client, run, false);
        const automaticModel = config.model;
        const operatorWork =
            run.manual &&
            !run.automationId &&
            !run.calendarEventId &&
            !run.taskAssessment;
        const interactiveChat = operatorWork && !run.taskId;
        const nativeImages = interactiveChat && Boolean(filesDirectory);
        const webSearch = operatorWork || isMiraReportRun(run);
        const skillContext = {
            client,
            owner: run.owner,
            actor: `mira:${run.id}`,
            run: { id: run.id, leaseToken: run.leaseToken },
        };
        const repositoryOnly = await miraSkillsRepositoryOnly(skillContext);
        const skillCatalog = await listMiraSkills(skillContext, repositoryOnly);
        const nativeSkills = skillCatalog
            .filter((skill) => !run.calendarEventId && skill.control.enabled)
            .map((skill) => skill.id)
            .toSorted();
        activity = { phase: "connecting", tool: null };
        runtime = await CodexRuntime.connect(
            {
                command: config.command,
                args: pilotArguments(),
                cwd: config.workspace,
                env: runtimeEnvironment(config),
                signal: transport.signal,
            },
            interactiveChat,
            nativeSkills,
            nativeImages,
            webSearch,
            operatorWork
        );
        const verified = await inspectChatgpt(runtime, false);
        if (verified.status.state !== "connected") {
            clearInterval(flush);
            clearInterval(interval);
            await Promise.all([update, renewal]);
            onConnectionFailure?.(verified.status);
            if (
                await deferMiraRun(
                    client,
                    run,
                    chatgptStatusMessage(verified.status.state)
                )
            )
                return;
            throw new ProviderRequestError("authentication");
        }
        activity = { phase: "preparing", tool: null };
        const models = verified.models;
        const settings = resolveMiraChatSettings(models, record.settings, automaticModel);
        const selectedModel = models.find((entry) => entry.model === settings.model)!;
        const computerAssistance =
            run.manual &&
            !run.automationId &&
            !run.taskId &&
            selectedModel.inputModalities.includes("image");
        const recall = await readMiraRecallPolicy(client, run);
        const recallHash =
            recall.memory && recall.history
                ? miraInstructionsHash
                : new Bun.CryptoHasher("sha256")
                      .update(miraInstructionsHash)
                      .update(JSON.stringify(recall))
                      .digest("hex");
        const cloud =
            daytona?.owner === run.owner &&
            (await daytonaPermission(client, daytona)) !== null
                ? daytona
                : undefined;
        if (
            operatorWork &&
            localCode?.owner === run.owner &&
            (await localCodePermission(client, localCode)) !== null
        )
            workspace = await openWorkspaceBridge(run, signal);
        const turnWorkspace = workspace;
        const turnInstructions = instructions;

        const policyHash = new Bun.CryptoHasher("sha256")
            .update(recallHash)
            .update(`code-jobs:main:daytona:${Boolean(cloud)}`)
            .update("native-main-workspace-v1:" + Boolean(turnWorkspace))
            .update(miraSkillCatalogHash)
            .update(JSON.stringify(nativeSkills))
            .update(
                `native-images:${nativeImages}:web-search:${webSearch}:sleep:${interactiveChat}:child-workspace:1`
            )
            .digest("hex");

        record = await readMiraTurnInput(
            client,
            run,
            selectedModel.inputModalities.includes("image")
        );
        if (record.providerThread && record.providerPolicyHash !== policyHash) {
            // Native cold resume can retain old instructions. Rebuild product context instead.
            signal.throwIfAborted();
            await runtime.deleteThread(record.providerThread);
            const cleared = await client<
                { id: string }[]
            >`UPDATE mira_conversations SET provider_thread=NULL,provider_policy_hash=NULL,provider_context_ready=false WHERE id=${run.conversationId} AND owner=${run.owner} AND provider_thread=${record.providerThread} AND EXISTS (SELECT 1 FROM mira_runs WHERE id=${run.id} AND state='running' AND NOT cancel_requested AND lease_token=${run.leaseToken} AND lease_expires_at>clock_timestamp()) RETURNING id`;
            if (!cleared[0]) throw new Error("Run lease lost during policy renewal.");
            record = await readMiraTurnInput(
                client,
                run,
                selectedModel.inputModalities.includes("image")
            );
        }
        const tools = createMiraToolRouter(
            createMiraTools(
                client,
                run,
                filesDirectory,
                agentMail,
                moltbook,
                hereNow,
                cloud,
                github,
                localCode,
                operations,
                dashboard,
                computerAssistance
                    ? () => {
                          assistanceFinished = true;
                      }
                    : undefined,
                turnWorkspace
                    ? {
                          prepare: async (toolSignal) => {
                              const prepared = await turnWorkspace.prepare(toolSignal);
                              workspaceRequested = true;
                              return { ...prepared, requiresNextTurn: !workspaceActive };
                          },
                          snapshot: (commit, toolSignal) =>
                              turnWorkspace.snapshot(commit, toolSignal),
                      }
                    : undefined
            )
                .map((tool) => {
                    if (!computerAssistance || tool.name !== "mira_computer_observe")
                        return tool;
                    return {
                        ...tool,
                        execute: async (...args: Parameters<typeof tool.execute>) => {
                            const result = await tool.execute(...args);
                            // Only an actual observation starts continued assistance.
                            // Retained consent or an ordinary chat never starts screen work.
                            if (
                                typeof result !== "string" &&
                                result.content.some((item) => item.type === "image")
                            )
                                assistance = true;
                            return result;
                        },
                    };
                })
                .filter(
                    (tool) =>
                        (recall.memory || !tool.name.startsWith("mira_memory_")) &&
                        (recall.history || tool.name !== "mira_history_search") &&
                        (recall.conversation ||
                            (tool.name !== "mira_conversation_history" &&
                                tool.name !== "mira_history_read")) &&
                        (selectedModel.inputModalities.includes("image") ||
                            (!tool.name.startsWith("mira_computer_") &&
                                !tool.name.startsWith("mira_browser_")))
                ),
            record.providerThread !== null
        );
        let threadId = record.providerThread;
        if (threadId) {
            try {
                await runtime.resumeThread(threadId, tools, turnInstructions);
            } catch (error) {
                if (!(error instanceof RuntimeResponseError) || !error.threadMissing)
                    throw error;
                const cleared = await client<
                    { id: string }[]
                >`UPDATE mira_conversations SET provider_thread=NULL,provider_policy_hash=NULL,provider_context_ready=false WHERE id=${run.conversationId} AND owner=${run.owner} AND provider_thread=${threadId} AND EXISTS (SELECT 1 FROM mira_runs WHERE id=${run.id} AND state='running' AND NOT cancel_requested AND lease_token=${run.leaseToken} AND lease_expires_at>clock_timestamp()) RETURNING id`;
                if (!cleared[0])
                    throw new Error("Run lease lost during conversation recovery.", {
                        cause: error,
                    });
                record = await readMiraTurnInput(
                    client,
                    run,
                    selectedModel.inputModalities.includes("image")
                );
                threadId = null;
            }
        }
        attachments = await prepareMiraAttachments(
            { client, owner: run.owner, actor: `mira:${run.id}` },
            {
                directory: filesDirectory,
                home: config.codexHome,
                ids: record.attachmentIds,
                signal,
            }
        );
        if (
            attachments.inputs.some((input) => input.type === "localImage") &&
            !selectedModel.inputModalities.includes("image")
        )
            throw new MiraFailure(
                "BAD_REQUEST",
                "The selected model does not support images. Choose another model in Chat settings."
            );
        if (!threadId) {
            const model = settings.model;
            threadId = await runtime.startThread(
                model,
                config.workspace,
                tools,
                turnInstructions
            );
            const stored = await client<
                { id: string }[]
            >`UPDATE mira_conversations SET provider_thread = ${threadId}, provider_policy_hash = ${policyHash}, provider_context_ready = false, model = ${model} WHERE id = ${run.conversationId} AND EXISTS (SELECT 1 FROM mira_runs WHERE id = ${run.id} AND state = 'running' AND lease_token = ${run.leaseToken} AND lease_expires_at > now()) RETURNING id`;
            if (!stored[0]) throw new Error("Run lease lost.");
        }
        const recorded = await client<
            { id: string }[]
        >`UPDATE mira_runs SET effective_settings = ${JSON.stringify(settings)}::text::jsonb WHERE id = ${run.id} AND state = 'running' AND NOT cancel_requested AND lease_token = ${run.leaseToken} AND lease_expires_at > now() RETURNING id`;
        if (!recorded[0]) throw new Error("Run lease lost.");
        providerThread = threadId;
        const recallContext = await readMiraRecallContext(client, run);
        const initialPrompt = `${recallContext}\n\n${record.content}`;
        const assistanceInstruction =
            "For requested computer assistance, an actual screen observation enables continued help after replies while access remains active. Retained computer consent alone is not an instruction to observe or act. Use mira_live_assistance_finish when the task ends or the operator asks you to stop working; this finishes the work but keeps the approved computer connection open. All existing permissions still apply.";
        let nextPrompt =
            initialPrompt + (computerAssistance ? `\n\n${assistanceInstruction}` : "");
        let continuation = false;
        let result: Awaited<ReturnType<CodexRuntime["turn"]>>;
        for (;;) {
            activity = { ...activity, phase: "preparing", tool: null };
            threadId = await maintainMiraContext({
                client,
                run,
                runtime,
                threadId,
                model: settings.model,
                workspace: config.workspace,
                tools,
                instructions: turnInstructions,
                signal,
                // Retire the preceding reply's images before the next model turn,
                // never keep a completed reply running for provider maintenance.
                expireImages: !continuation,
                onCompacting: () => {
                    activity = { ...activity, phase: "compacting", tool: null };
                },
            });
            providerThread = threadId;
            activity = { ...activity, phase: "working", tool: null };
            const guidance = continuation ? await claimChatSteering(client, run) : null;
            const messageParts = new Map<
                string,
                { part: MiraMessagePart; length: number }
            >();
            assistanceIdle = false;
            result = await runtime.turn(
                threadId,
                nextPrompt +
                    (guidance ? `\n\nNew operator message:\n${guidance.content}` : ""),
                {
                    signal,
                    skillText: continuation
                        ? (guidance?.content ?? "")
                        : record.operatorText,
                    settings,
                    attachments: continuation ? [] : attachments.inputs,
                    timeoutMs:
                        deadlineAt === null ? null : Math.max(1, deadlineAt - Date.now()),
                    onReviewerStarted: async (childId) => {
                        if (!operatorWork || (!interactiveChat && !workspaceActive))
                            throw new Error(
                                "Delegation requires operator chat or an active task workspace."
                            );
                        const rows = await client<
                            { id: string }[]
                        >`UPDATE mira_conversations SET provider_retired_threads=CASE WHEN provider_retired_threads @> ${JSON.stringify([childId])}::text::jsonb THEN provider_retired_threads ELSE provider_retired_threads || ${JSON.stringify([childId])}::text::jsonb END,provider_purge_retry_at=NULL WHERE id=${run.conversationId} AND owner=${run.owner} AND provider_thread=${threadId} AND EXISTS (SELECT 1 FROM mira_runs WHERE id=${run.id} AND state='running' AND NOT cancel_requested AND lease_token=${run.leaseToken} AND lease_expires_at>clock_timestamp()) RETURNING id`;
                        if (!rows[0])
                            throw new Error("Reviewer registration lost its run lease.");
                    },
                    onStarted: async (turnId) => {
                        await client.begin(async (query) => {
                            const accepted = await query<
                                { id: string }[]
                            >`UPDATE mira_runs SET provider_turn=${turnId} WHERE id=${run.id} AND state='running' AND NOT cancel_requested AND lease_token=${run.leaseToken} AND lease_expires_at>clock_timestamp() RETURNING id`;
                            if (!accepted[0]) {
                                assistanceIdle = assistance;
                                controller.abort();
                                throw new Error(
                                    "Run lease lost before turn acknowledgement."
                                );
                            }
                            await query`UPDATE mira_conversations SET provider_context_ready=true WHERE id=${run.conversationId} AND provider_thread=${threadId}`;
                        });
                        if (
                            guidance &&
                            !(await acknowledgeChatSteering(
                                client,
                                run,
                                guidance.id,
                                true
                            ))
                        )
                            throw new Error(
                                "Guidance acknowledgement lost its run lease."
                            );
                        providerTurn = turnId;
                    },
                    onImage: async (image) => {
                        signal.throwIfAborted();
                        const generated = await readGeneratedImage(
                            config.codexHome,
                            image
                        );
                        await saveGeneratedMiraAttachment(
                            client,
                            run,
                            filesDirectory,
                            generated,
                            signal
                        );
                    },
                    ...(operatorWork
                        ? {
                              onProviderActivity: (turnId, item) =>
                                  recordProviderActivity(client, run, turnId, item),
                              onSubagent: (turnId, item) =>
                                  recordSubagent(client, run, turnId, item),
                          }
                        : {}),
                    onActivity: (next) => {
                        // Several summary sections can finish between two display updates.
                        if (
                            next.thinkingId &&
                            activity.thinkingId &&
                            next.thinkingId !== activity.thinkingId
                        ) {
                            completedNotes.push(activity);
                        }
                        const thinking = next.thinking ?? activity.thinking;
                        activity = {
                            ...activity,
                            ...next,
                            ...(thinking ? { thinking } : {}),
                        };
                    },
                    onMessage: (message, itemId, completed) => {
                        let entry = messageParts.get(itemId);
                        const separator = !entry && text ? "\n\n" : "";
                        // oxlint-disable-next-line typescript/no-misused-spread -- Match PostgreSQL Unicode code point offsets.
                        const characters = [...text];
                        // oxlint-disable-next-line typescript/no-misused-spread -- Match PostgreSQL Unicode code point offsets.
                        const replacement = [...message];
                        if (
                            characters.length +
                                separator.length +
                                replacement.length -
                                (entry?.length ?? 0) >
                            256_000
                        ) {
                            replyLimitFailure = new MiraFailure(
                                "PRECONDITION_FAILED",
                                "Mira reached its reply limit. Review the conversation before continuing."
                            );
                            throw replyLimitFailure;
                        }
                        if (!entry) {
                            if (parts.length >= (assistance ? 1024 : 256))
                                throw new Error("Mira reply limit reached.");
                            if (separator) characters.push("\n", "\n");
                            const part: MiraMessagePart = {
                                id: Bun.randomUUIDv7(),
                                offset: characters.length,
                                createdAt: new Date().toISOString(),
                                completed: false,
                            };
                            parts.push(part);
                            entry = { part, length: 0 };
                            messageParts.set(itemId, entry);
                        }
                        const difference = replacement.length - entry.length;
                        const offset = entry.part.offset;
                        // Final provider text is authoritative, including corrections to earlier parts.
                        text =
                            characters.slice(0, offset).join("") +
                            message +
                            characters.slice(offset + entry.length).join("");
                        let following = false;
                        for (const part of parts) {
                            if (following) part.offset += difference;
                            if (part === entry.part) following = true;
                        }
                        entry.length = replacement.length;
                        entry.part.completed = completed;
                    },
                }
            );
            providerTurn = undefined;
            if (assistance && result.status === "completed") {
                await update;
                if (!(await saveMiraDelta(client, run, text, parts)))
                    throw new Error("Run lease lost while saving completed replies.");
                persisted = text;
            }
            await renewal;
            if (steeringFailed)
                throw new Error("Message delivery could not be confirmed.");
            if (
                turnWorkspace &&
                workspaceRequested &&
                !workspaceActive &&
                result.status === "completed"
            ) {
                await runtime.enableWorkspace(
                    threadId,
                    turnWorkspace.environment,
                    signal
                );
                workspaceActive = true;
                nextPrompt =
                    "Continue the same operator task. Native Codex terminal, Git and file editing are now connected to /workspace/repo on Main. Read its AGENTS.md and inspect the checkout before editing. When delegating, give each native Codex subagent its own files and task in the shared checkout and inspect the combined diff. To publish a verified change, capture it with mira_code_workspace_snapshot, run mira_code_edit and use the existing GitHub workflow.";
                continuation = true;
                continue;
            }
            if (
                result.contextMaintenance &&
                result.status === "completed" &&
                !assistanceFinished
            ) {
                nextPrompt =
                    "Continue the same operator task after context maintenance. Preserve verified progress, decisions and remaining work. Do not repeat completed actions. Obtain a fresh observation before further screen input. All current permissions still apply.";
                continuation = true;
                continue;
            }
            if (!assistance || assistanceFinished || result.status !== "completed") break;
            assistanceIdle = true;
            activity = { ...activity, phase: "working", tool: null };
            const pending = await readLiveAssistanceGuidance(client, run);
            if (pending.yieldForAttachments || pending.uncertain) break;
            const access = () =>
                readMiraComputerReadiness({
                    client,
                    owner: run.owner,
                    actor: `mira:${run.id}`,
                    run: { id: run.id, leaseToken: run.leaseToken },
                });
            if (!(await waitForLiveAssistance(access, signal, deadlineAt))) break;
            const updates = await readLiveAssistanceGuidance(client, run);
            if (updates.yieldForAttachments || updates.uncertain) break;
            const reminder =
                "Continue the operator's live computer assistance using a fresh observation. Preserve prior instructions and completed work. Give a new concise reply only when useful. Stop with mira_live_assistance_finish if the operator requested it or the task has ended.";
            nextPrompt = reminder;
            continuation = true;
        }
        await finishWorkspace();
        clearInterval(interval);
        await renewal;
        if (steeringFailed) throw new Error("Message delivery could not be confirmed.");
        clearInterval(flush);
        await update;
        // A short provider reply may finish between flush ticks; persist its last summary too.
        await flushActivity(activity);
        if (assistanceIdle) {
            const [current] = await client<
                { cancelled: boolean }[]
            >`SELECT cancel_requested AS cancelled FROM mira_runs WHERE id=${run.id} AND owner=${run.owner} AND lease_token=${run.leaseToken}`;
            if (current?.cancelled) result = { ...result, status: "interrupted" };
        }
        await finishMiraRun(client, run, {
            state: result.status,
            text,
            parts,
            message:
                result.status === "failed"
                    ? providerFailureMessage(result.failure ?? "unknown")
                    : null,
            providerTurn: result.id,
        });
    } catch (error) {
        await finishWorkspace().catch(() => {});
        clearInterval(flush);
        await update;
        // A transport error can also arrive between display updates.
        await flushActivity(activity).catch(() => false);
        let message =
            "The reply could not be verified. Review this run before continuing; actions were not replayed.";
        if (deadline.signal.aborted)
            message =
                "Maximum run time exceeded during preparation or execution. Review this run before continuing.";
        else if (replyLimitFailure) message = replyLimitFailure.message;
        else if (error instanceof MiraFailure) message = error.message;
        else if (error instanceof ProviderRequestError) message = error.message;
        let state: "completed" | "interrupted" | "needs_attention" = "needs_attention";
        if (signal.aborted || assistanceIdle) {
            const [current] = await client<
                { cancelled: boolean }[]
            >`SELECT cancel_requested AS cancelled FROM mira_runs WHERE id=${run.id} AND owner=${run.owner} AND lease_token=${run.leaseToken}`;
            // A requested stop can close the transport before the provider acknowledges it.
            // finishMiraRun still promotes any uncertain tool receipt to needs_attention.
            if (current?.cancelled) state = "interrupted";
            else if (assistanceIdle && (deadline.signal.aborted || stopping.aborted))
                state = "completed";
        }
        await finishMiraRun(client, run, {
            state,
            text,
            parts,
            message: state === "needs_attention" ? message : null,
        });
    } finally {
        clearTimeout(timer);
        clearTimeout(stopTransportTimer);
        signal.removeEventListener("abort", stopTransport);
        clearInterval(flush);
        clearInterval(interval);
        await Promise.allSettled([update, renewal]);
        await Promise.allSettled([finishWorkspace(), attachments?.cleanup()]);
    }
}
