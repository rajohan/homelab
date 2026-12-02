import {
    miraActionKindSchema,
    miraActionPageSchema,
    miraAutomationInputSchema,
    miraAutomationUpdateSchema,
    miraChatSettingsSchema,
    miraChatSettingsUpdateSchema,
    miraConversationInputSchema,
    miraConversationPageSchema,
    miraConversationReadSchema,
    miraEnableSchema,
    miraMemoryInputSchema,
    miraMemoryUpdateSchema,
    miraMessageInputSchema,
    miraPageSchema,
    miraProgressInputSchema,
    miraProposalDecisionSchema,
    miraQuestionAnswerSchema,
    miraReportFilterSchema,
    miraReportInputSchema,
    miraRunListSchema,
    miraRunReadSchema,
    miraRunResolveSchema,
    miraStateChangeSchema,
    miraTaskBoardFilterSchema,
    miraTaskInputSchema,
    miraTaskReferencesSchema,
    miraTaskReviewInputSchema,
    miraTaskRunInputSchema,
    miraTaskUpdateSchema,
} from "@homelab/contracts/mira";
import {
    calendarCreateSchema,
    calendarRangeSchema,
    calendarUpdateSchema,
} from "@homelab/contracts/miraCalendar";
import { miraChatFileCursorSchema } from "@homelab/contracts/miraChatChanges";
import {
    miraCodeApproveSchema,
    miraCodeFilterSchema,
    miraCodeSaveSchema,
} from "@homelab/contracts/miraCode";
import {
    miraDaytonaApproveSchema,
    miraDaytonaFilterSchema,
    miraDaytonaResolveSchema,
    miraDaytonaSaveSchema,
} from "@homelab/contracts/miraDaytona";
import {
    miraImprovementGrantSchema,
    miraImprovementResolveSchema,
} from "@homelab/contracts/miraImprovement";
import {
    miraMailApproveSchema,
    miraMailFilterSchema,
    miraMailSaveSchema,
} from "@homelab/contracts/miraMail";
import {
    miraPublicationApproveSchema,
    miraPublicationFilterSchema,
    miraPublicationSaveSchema,
} from "@homelab/contracts/miraPublication";
import { miraSkillReadSchema } from "@homelab/contracts/miraSkills";
import {
    miraSocialApproveSchema,
    miraSocialFilterSchema,
    miraSocialSaveSchema,
    miraSocialVerifySchema,
} from "@homelab/contracts/miraSocial";
import { miraVoiceNames } from "@homelab/contracts/miraVoice";
import { idSchema, versionedIdSchema } from "@homelab/contracts/operations";
import {
    availableSourceUpdates,
    matchSourceUpdates,
    prepareSourceUpdatesSchema,
} from "@homelab/contracts/sourceDependencies";
import {
    listMiraActionRequests,
    readMiraActionRequest,
} from "@homelab/mira/data/actionRequests";
import {
    deleteMiraAutomation,
    installMiraPresets,
    runMiraAutomationNow,
} from "@homelab/mira/data/automationActions";
import {
    listMiraAutomations,
    listMiraSwitches,
    saveMiraAutomation,
    setMiraEnabled,
} from "@homelab/mira/data/automations";
import {
    deleteCalendarEvent,
    getCalendarEvent,
    listCalendar,
    saveCalendarEvent,
} from "@homelab/mira/data/calendar";
import { readActivityCommand, readChatActivity } from "@homelab/mira/data/chatActivity";
import { readChatFiles } from "@homelab/mira/data/chatFiles";
import {
    cancelChatgptLogin,
    readChatgptConnection,
    requestChatgptLogin,
} from "@homelab/mira/data/chatgpt";
import { listMiraModels, saveMiraChatSettings } from "@homelab/mira/data/chatSettings";
import { sendMiraMessage } from "@homelab/mira/data/chatSteering";
import {
    approveMiraCode,
    cancelMiraCode,
    inspectMiraCode,
    listMiraCode,
    readMiraCode,
    saveMiraCode,
} from "@homelab/mira/data/code";
import { readCodeSource } from "@homelab/mira/data/codeSource";
import { type MiraContext, MiraFailure } from "@homelab/mira/data/context";
import {
    cancelRun,
    changeConversation,
    createConversation,
    listConversations,
    readConversation,
    renameConversation,
} from "@homelab/mira/data/conversations";
import {
    approveMiraDaytona,
    cancelMiraDaytona,
    daytonaInputDescriptor,
    listMiraDaytona,
    readMiraDaytona,
    saveMiraDaytona,
} from "@homelab/mira/data/daytona";
import {
    readMiraDaytonaRecovery,
    resolveMiraDaytonaCleanup,
} from "@homelab/mira/data/daytonaRecovery";
import {
    changeReport,
    createReport,
    deleteMemory,
    listMemory,
    listReportPreviews,
    listReports,
    readReport,
    saveMemory,
} from "@homelab/mira/data/documents";
import { listMiraFiles, miraFileMetadata } from "@homelab/mira/data/files";
import { listMiraIntegrations } from "@homelab/mira/data/integrations";
import {
    approveMiraMail,
    cancelMiraMail,
    listMiraMail,
    saveMiraMail,
} from "@homelab/mira/data/mail";
import {
    answerMiraQuestion,
    decideMiraProposal,
    listMiraProposals,
} from "@homelab/mira/data/proposals";
import {
    approveMiraPublication,
    cancelMiraPublication,
    listMiraPublications,
    saveMiraPublication,
} from "@homelab/mira/data/publications";
import { readMiraRun } from "@homelab/mira/data/runHistory";
import { resolveMiraRun } from "@homelab/mira/data/runResolution";
import { inspectMiraSkill, listMiraSkills } from "@homelab/mira/data/skills";
import {
    approveMiraSocial,
    cancelMiraSocial,
    listMiraSocial,
    saveMiraSocial,
    verifyMiraSocial,
} from "@homelab/mira/data/social";
import {
    acceptSourceTaskRefresh,
    readSourceTaskRefresh,
    sourceTaskPins,
    sourceTaskTitle,
} from "@homelab/mira/data/sourceTaskRefresh";
import { sourcePreparationKey } from "@homelab/mira/data/sourceUpdates";
import { listSubagents, readSubagent } from "@homelab/mira/data/subagents";
import { readTaskExecution, runMiraTask } from "@homelab/mira/data/taskExecution";
import { reviewTaskRun } from "@homelab/mira/data/taskRecovery";
import {
    addTaskProgress,
    deleteTask,
    existingTaskNumbers,
    listBoardTasks,
    readTask,
    saveTask,
    taskProgress,
} from "@homelab/mira/data/tasks";
import {
    readImprovementGrant,
    resolveImprovement,
    saveImprovementGrant,
} from "@homelab/mira/improvement/policy";
import { agentMailBindingHash } from "@homelab/mira/integrations/agentmail/configuration";
import { daytonaBindingHash } from "@homelab/mira/integrations/daytona/configuration";
import { githubBindingHash } from "@homelab/mira/integrations/github/configuration";
import { hereNowBindingHash } from "@homelab/mira/integrations/herenow/configuration";
import { moltbookBindingHash } from "@homelab/mira/integrations/moltbook/configuration";
import { localCodeBindingHash } from "@homelab/mira/sandbox/localBinding";
import * as v from "valibot";

import { runOperation, trpc } from "../api/trpc";
import { requireCapability } from "../automation/authentication";
import { buildDependencySnapshot } from "../integrations/releases/dependencies";
import { authorizedOperations, requireFreshOperator } from "../operations/authorization";
import type { OperationsContext } from "../operations/context";
import { OperationFailure } from "../operations/errors";
import { miraBrowserRouter } from "./browserRoutes";
import { miraComputerRouter } from "./computerRoutes";
import { listMiraRunHistory } from "./runHistory";
import { connectVoice, readVoiceModels } from "./voice";

function execute<T>(
    context: OperationsContext,
    operation: (mira: MiraContext) => Promise<T>
): Promise<T> {
    return runOperation(async () => {
        const { operations, principal } = authorizedOperations(context, "jobs:read");
        if (principal.kind !== "human")
            throw new OperationFailure(
                "FORBIDDEN",
                "Mira requires a signed-in operator."
            );
        try {
            return await operation({
                client: operations.client,
                owner: principal.id,
                actor: `human:${principal.id}`,
            });
        } catch (error) {
            if (error instanceof MiraFailure)
                throw new OperationFailure(error.code, error.message);
            throw error;
        }
    });
}

function executeWork<T>(
    context: OperationsContext,
    operation: (mira: MiraContext) => Promise<T>
) {
    return execute(context, async (mira) => {
        await requireFreshOperator(context);
        return operation(mira);
    });
}

const subagentRead = v.strictObject({
    id: idSchema,
    agent: idSchema,
    after: v.optional(
        v.strictObject({
            turn: idSchema,
            position: v.pipe(
                v.number(),
                v.integer(),
                v.minValue(0),
                v.maxValue(2_147_483_647)
            ),
            id: idSchema,
        })
    ),
});
const record = v.strictObject({ id: idSchema });
const voiceOffer = {
    model: v.pipe(v.string(), v.maxLength(120)),
    voice: v.picklist(miraVoiceNames),
    sdp: v.pipe(v.string(), v.minLength(1), v.maxLength(65_536)),
};
export const miraRouter = trpc.router({
    voice: trpc.router({
        models: trpc.procedure.query(({ ctx }) =>
            execute(ctx, () => {
                authorizedOperations(ctx, "jobs:run");
                return readVoiceModels(ctx.operations?.miraOpenaiApiKey);
            })
        ),
        preview: trpc.procedure
            .input(v.strictObject(voiceOffer))
            .mutation(({ ctx, input }) =>
                execute(ctx, () => {
                    authorizedOperations(ctx, "jobs:run");
                    return connectVoice(
                        ctx.operations?.miraOpenaiApiKey,
                        input.model,
                        input.voice,
                        input.sdp,
                        true
                    );
                })
            ),
        connect: trpc.procedure
            .input(
                v.strictObject({
                    conversationId: idSchema,
                    ...voiceOffer,
                })
            )
            .mutation(({ ctx, input }) =>
                execute(ctx, async (mira) => {
                    authorizedOperations(ctx, "jobs:run");
                    const [chat] = await mira.client<
                        { id: string }[]
                    >`SELECT id FROM mira_conversations WHERE id=${input.conversationId} AND owner=${mira.owner} AND deleted_at IS NULL AND archived_at IS NULL`;
                    if (!chat)
                        throw new MiraFailure(
                            "NOT_FOUND",
                            "Open an active conversation before starting voice."
                        );
                    return connectVoice(
                        ctx.operations?.miraOpenaiApiKey,
                        input.model,
                        input.voice,
                        input.sdp
                    );
                })
            ),
    }),
    chatgpt: trpc.router({
        status: trpc.procedure.query(({ ctx }) =>
            execute(ctx, async (mira) => ({
                ...(await readChatgptConnection(mira)),
                canManage:
                    ctx.principal?.capabilities.includes("worker:control") === true &&
                    ctx.principal.capabilities.includes("jobs:run"),
            }))
        ),
        login: trpc.procedure.mutation(({ ctx }) =>
            execute(ctx, (mira) => {
                const { principal } = authorizedOperations(ctx, "worker:control");
                requireCapability(principal, "jobs:run");
                return requestChatgptLogin(mira);
            })
        ),
        cancel: trpc.procedure.input(record).mutation(({ ctx, input }) =>
            execute(ctx, (mira) => {
                authorizedOperations(ctx, "worker:control");
                return cancelChatgptLogin(mira, input.id);
            })
        ),
    }),
    computers: miraComputerRouter,
    browser: miraBrowserRouter,
    daytona: trpc.router({
        recovery: trpc.procedure
            .input(record)
            .query(({ ctx, input }) =>
                execute(ctx, (mira) => readMiraDaytonaRecovery(mira, input.id))
            ),
        resolveCleanup: trpc.procedure
            .input(miraDaytonaResolveSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => resolveMiraDaytonaCleanup(mira, input))
            ),
        list: trpc.procedure
            .input(miraDaytonaFilterSchema)
            .query(({ ctx, input }) =>
                execute(ctx, (mira) => listMiraDaytona(mira, input))
            ),
        read: trpc.procedure
            .input(record)
            .query(({ ctx, input }) =>
                execute(ctx, (mira) => readMiraDaytona(mira.client, mira.owner, input.id))
            ),
        input: trpc.procedure
            .input(record)
            .query(({ ctx, input }) =>
                execute(ctx, (mira) => daytonaInputDescriptor(mira, input.id))
            ),
        save: trpc.procedure
            .input(miraDaytonaSaveSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) =>
                    saveMiraDaytona(
                        mira,
                        input,
                        input.executionTarget === "main"
                            ? ctx.operations?.localCodeBinding
                            : ctx.operations?.daytonaBinding
                    )
                )
            ),
        approve: trpc.procedure
            .input(miraDaytonaApproveSchema)
            .mutation(({ ctx, input }) =>
                executeWork(ctx, (mira) =>
                    approveMiraDaytona(
                        mira,
                        input,
                        input.executionTarget === "main"
                            ? ctx.operations?.localCodeBinding
                            : ctx.operations?.daytonaBinding
                    )
                )
            ),
        cancel: trpc.procedure
            .input(versionedIdSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => cancelMiraDaytona(mira, input))
            ),
    }),
    social: trpc.router({
        list: trpc.procedure
            .input(miraSocialFilterSchema)
            .query(({ ctx, input }) =>
                execute(ctx, (mira) => listMiraSocial(mira, input))
            ),
        save: trpc.procedure
            .input(miraSocialSaveSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) =>
                    saveMiraSocial(mira, input, ctx.operations?.moltbookBinding)
                )
            ),
        approve: trpc.procedure
            .input(miraSocialApproveSchema)
            .mutation(({ ctx, input }) =>
                executeWork(ctx, (mira) =>
                    approveMiraSocial(mira, input, ctx.operations?.moltbookBinding)
                )
            ),
        verify: trpc.procedure
            .input(miraSocialVerifySchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) =>
                    verifyMiraSocial(mira, input, ctx.operations?.moltbookBinding)
                )
            ),
        cancel: trpc.procedure
            .input(versionedIdSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => cancelMiraSocial(mira, input))
            ),
    }),
    code: trpc.router({
        read: trpc.procedure
            .input(record)
            .query(({ ctx, input }) =>
                execute(ctx, (mira) => readMiraCode(mira.client, mira.owner, input.id))
            ),
        list: trpc.procedure
            .input(miraCodeFilterSchema)
            .query(({ ctx, input }) => execute(ctx, (mira) => listMiraCode(mira, input))),
        save: trpc.procedure
            .input(miraCodeSaveSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) =>
                    saveMiraCode(mira, input, ctx.operations?.githubBinding)
                )
            ),
        approve: trpc.procedure
            .input(miraCodeApproveSchema)
            .mutation(({ ctx, input }) =>
                executeWork(ctx, (mira) =>
                    approveMiraCode(
                        mira,
                        input,
                        ctx.operations?.githubBinding,
                        ctx.operations?.miraFilesDirectory
                    )
                )
            ),
        cancel: trpc.procedure
            .input(versionedIdSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => cancelMiraCode(mira, input))
            ),
        inspect: trpc.procedure
            .input(versionedIdSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => inspectMiraCode(mira, input))
            ),
        source: trpc.procedure.input(record).query(({ ctx, input }) =>
            execute(ctx, async (mira) => {
                const draft = await readMiraCode(mira.client, mira.owner, input.id);
                const source = await readCodeSource(
                    mira,
                    draft.content,
                    draft.conversationId,
                    ctx.operations?.miraFilesDirectory
                );
                return { contentHash: draft.contentHash, plan: source.plan };
            })
        ),
    }),
    publications: trpc.router({
        list: trpc.procedure
            .input(miraPublicationFilterSchema)
            .query(({ ctx, input }) =>
                execute(ctx, (mira) => listMiraPublications(mira, input))
            ),
        save: trpc.procedure
            .input(miraPublicationSaveSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) =>
                    saveMiraPublication(mira, input, ctx.operations?.hereNowBinding)
                )
            ),
        approve: trpc.procedure
            .input(miraPublicationApproveSchema)
            .mutation(({ ctx, input }) =>
                executeWork(ctx, (mira) =>
                    approveMiraPublication(
                        mira,
                        input,
                        ctx.operations?.hereNowBinding,
                        ctx.operations?.miraFilesDirectory
                    )
                )
            ),
        cancel: trpc.procedure
            .input(versionedIdSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => cancelMiraPublication(mira, input))
            ),
    }),
    mail: trpc.router({
        list: trpc.procedure
            .input(miraMailFilterSchema)
            .query(({ ctx, input }) => execute(ctx, (mira) => listMiraMail(mira, input))),
        save: trpc.procedure
            .input(miraMailSaveSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) =>
                    saveMiraMail(mira, input, ctx.operations?.agentMailHook)
                )
            ),
        approve: trpc.procedure
            .input(miraMailApproveSchema)
            .mutation(({ ctx, input }) =>
                executeWork(ctx, (mira) =>
                    approveMiraMail(
                        mira,
                        input,
                        ctx.operations?.agentMailHook,
                        ctx.operations?.miraFilesDirectory
                    )
                )
            ),
        cancel: trpc.procedure
            .input(versionedIdSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => cancelMiraMail(mira, input))
            ),
    }),
    proposals: trpc.router({
        actions: trpc.procedure
            .input(miraActionPageSchema)
            .query(({ ctx, input }) =>
                execute(ctx, (mira) =>
                    listMiraActionRequests(mira, input.id, input.before)
                )
            ),
        action: trpc.procedure
            .input(
                v.object({
                    id: idSchema,
                    kind: miraActionKindSchema,
                })
            )
            .query(({ ctx, input }) =>
                execute(ctx, (mira) => readMiraActionRequest(mira, input.kind, input.id))
            ),
        answer: trpc.procedure
            .input(miraQuestionAnswerSchema)
            .mutation(({ ctx, input }) =>
                executeWork(ctx, (mira) => answerMiraQuestion(mira, input))
            ),
        list: trpc.procedure
            .input(record)
            .query(({ ctx, input }) =>
                execute(ctx, (mira) => listMiraProposals(mira, input.id))
            ),
        decide: trpc.procedure
            .input(miraProposalDecisionSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, async (mira) => {
                    const current = input.approve
                        ? await requireFreshOperator(ctx)
                        : undefined;
                    const [proposal] = await mira.client<
                        { tool: string }[]
                    >`SELECT t.tool FROM mira_tool_receipts t JOIN mira_runs r ON r.id=t.run_id WHERE t.id=${input.id} AND r.owner=${mira.owner}`;
                    let hostVerified = false;
                    if (current && proposal?.tool === "mira_homelab_command") {
                        requireCapability(current, "updates:apply");
                        requireCapability(current, "jobs:run");
                        hostVerified = true;
                    }
                    return decideMiraProposal(mira, input, hostVerified);
                })
            ),
    }),
    files: trpc.router({
        list: trpc.procedure
            .input(miraPageSchema)
            .query(({ ctx, input }) =>
                execute(ctx, (mira) => listMiraFiles(mira, input.before))
            ),
        metadata: trpc.procedure
            .input(v.pipe(v.array(idSchema), v.maxLength(100)))
            .query(({ ctx, input }) =>
                execute(ctx, (mira) => miraFileMetadata(mira, input))
            ),
    }),
    status: trpc.procedure.query(({ ctx }) =>
        execute(ctx, async ({ client }) => {
            const [runtime] = await client<
                {
                    ready: boolean;
                    model: string | null;
                    version: string;
                    message: string | null;
                    fresh: boolean;
                }[]
            >`SELECT ready, model, version, message, heartbeat_at > now() - interval '30 seconds' AS fresh FROM mira_runtime_status WHERE id = 1`;
            return {
                online: runtime?.fresh === true,
                ready: runtime?.ready === true && runtime.fresh,
                model: runtime?.model ?? null,
                version: runtime?.version ?? null,
                message: runtime?.fresh
                    ? runtime.message
                    : "Mira is not connected. Messages remain queued until the executor is ready.",
            };
        })
    ),
    models: trpc.procedure.query(({ ctx }) => execute(ctx, listMiraModels)),
    chatFiles: trpc.procedure
        .input(
            v.strictObject({ id: idSchema, before: v.optional(miraChatFileCursorSchema) })
        )
        .query(({ ctx, input }) =>
            execute(ctx, (mira) => readChatFiles(mira, input.id, input.before))
        ),
    subagents: trpc.procedure
        .input(v.strictObject({ id: idSchema, before: v.optional(idSchema) }))
        .query(({ ctx, input }) => execute(ctx, (mira) => listSubagents(mira, input))),
    subagent: trpc.procedure
        .input(subagentRead)
        .query(({ ctx, input }) => execute(ctx, (mira) => readSubagent(mira, input))),
    activity: trpc.procedure
        .input(
            v.strictObject({
                id: idSchema,
                kind: v.picklist(["tools", "notes", "timeline"]),
                agentThreadId: v.optional(idSchema),
                before: v.optional(idSchema),
            })
        )
        .query(({ ctx, input }) => execute(ctx, (mira) => readChatActivity(mira, input))),
    activityCommand: trpc.procedure
        .input(v.strictObject({ id: idSchema, receiptId: idSchema }))
        .query(({ ctx, input }) =>
            execute(ctx, (mira) => readActivityCommand(mira, input))
        ),
    conversations: trpc.router({
        settings: trpc.procedure
            .input(miraChatSettingsUpdateSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => saveMiraChatSettings(mira, input))
            ),
        list: trpc.procedure
            .input(miraConversationPageSchema)
            .query(({ ctx, input }) =>
                execute(ctx, (mira) => listConversations(mira, input))
            ),
        create: trpc.procedure
            .input(
                v.strictObject({
                    ...miraConversationInputSchema.entries,
                    id: v.optional(idSchema),
                })
            )
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => createConversation(mira, input.title, input.id))
            ),
        read: trpc.procedure
            .input(miraConversationReadSchema)
            .query(({ ctx, input }) =>
                execute(ctx, (mira) => readConversation(mira, input.id, input.before))
            ),
        rename: trpc.procedure
            .input(
                v.strictObject({
                    ...versionedIdSchema.entries,
                    ...miraConversationInputSchema.entries,
                })
            )
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => renameConversation(mira, input))
            ),
        change: trpc.procedure
            .input(miraStateChangeSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => changeConversation(mira, input))
            ),
        send: trpc.procedure
            .input(
                v.strictObject({
                    ...miraMessageInputSchema.entries,
                    initialSettings: v.exactOptional(miraChatSettingsSchema),
                })
            )
            .mutation(({ ctx, input: { initialSettings, ...message } }) =>
                executeWork(ctx, (mira) =>
                    sendMiraMessage(mira, message, initialSettings)
                )
            ),
    }),
    runs: trpc.router({
        resolve: trpc.procedure
            .input(miraRunResolveSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => resolveMiraRun(mira, input))
            ),
        read: trpc.procedure
            .input(miraRunReadSchema)
            .query(({ ctx, input }) =>
                execute(ctx, (mira) => readMiraRun(mira, input.id, input.before))
            ),
        list: trpc.procedure
            .input(miraRunListSchema)
            .query(({ ctx, input }) =>
                execute(ctx, (mira) => listMiraRunHistory(mira, input))
            ),
        cancel: trpc.procedure
            .input(record)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => cancelRun(mira, input.id))
            ),
    }),
    calendar: trpc.router({
        get: trpc.procedure
            .input(record)
            .query(({ ctx, input }) =>
                execute(ctx, (mira) => getCalendarEvent(mira, input.id))
            ),
        list: trpc.procedure
            .input(calendarRangeSchema)
            .query(({ ctx, input }) => execute(ctx, (mira) => listCalendar(mira, input))),
        create: trpc.procedure
            .input(calendarCreateSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => saveCalendarEvent(mira, input))
            ),
        update: trpc.procedure
            .input(calendarUpdateSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => saveCalendarEvent(mira, input))
            ),
        delete: trpc.procedure
            .input(versionedIdSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => deleteCalendarEvent(mira, input))
            ),
    }),
    tasks: trpc.router({
        references: trpc.procedure
            .input(miraTaskReferencesSchema)
            .query(({ ctx, input }) =>
                execute(ctx, (mira) => existingTaskNumbers(mira, input))
            ),
        prepareDependency: trpc.procedure
            .input(prepareSourceUpdatesSchema)
            .mutation(({ ctx, input }) =>
                executeWork(ctx, async (mira) => {
                    const { operations, principal } = authorizedOperations(
                        ctx,
                        "updates:read"
                    );
                    requireCapability(principal, "jobs:run");
                    const repository = operations.releaseRepository;
                    const snapshot = await buildDependencySnapshot(mira.client);
                    const selected = snapshot?.fresh
                        ? matchSourceUpdates(
                              input,
                              availableSourceUpdates(snapshot.value.items)
                          )
                        : null;
                    if (!repository || !selected || selected.length === 0)
                        throw new OperationFailure(
                            "CONFLICT",
                            "The available dependency updates changed. Refresh and review the versions again."
                        );
                    const updates = selected.toSorted((a, b) =>
                        a.dependency.localeCompare(b.dependency)
                    );
                    const title = sourceTaskTitle(updates);
                    const changes = sourceTaskPins(updates);
                    const preparationKey = sourcePreparationKey(
                        mira.owner,
                        repository,
                        updates
                    );
                    return saveTask(
                        mira,
                        {
                            title,
                            description: `In an isolated checkout of ${repository}, prepare these source dependency updates together:\n${changes}\nVerify each upstream release and update its pins. For NuGet packages, use mira_dependency_package to read the official artifact SHA-256. For bundled skills, use mira_skill_update_plan with the selected versions and the current main commit; include the edit plan for other pins when preparing a mixed batch. For other code changes use the native Main workspace and capture them with mira_code_workspace_snapshot. Check the resulting edit plan with mira_code_edit on Main. After successful checks and cleanup, use mira_github_create_pr to open one pull request for the operator. Record its URL on the task. Leave merge, release and deployment to the operator.`,
                            completionCriteria:
                                "Record the open pull request URL, changed pins and verification results.",
                            assignee: "mira",
                            priority: "normal",
                            status: "todo",
                            autoStart: true,
                            labels: ["dependencies"],
                            conversationId: null,
                            dueAt: null,
                        },
                        { key: preparationKey, updates }
                    );
                })
            ),

        sourceRefresh: trpc.procedure.input(record).query(({ ctx, input }) =>
            execute(ctx, async (mira) => {
                const { operations, principal } = authorizedOperations(ctx, "jobs:read");
                if (
                    !principal.capabilities.includes("updates:read") ||
                    !principal.capabilities.includes("jobs:run")
                )
                    return null;
                return operations.releaseRepository
                    ? readSourceTaskRefresh(mira, input.id, operations.releaseRepository)
                    : null;
            })
        ),
        acceptSourceRefresh: trpc.procedure
            .input(
                v.strictObject({
                    ...versionedIdSchema.entries,
                    key: idSchema,
                    requestId: idSchema,
                })
            )
            .mutation(({ ctx, input }) =>
                executeWork(ctx, async (mira) => {
                    const { operations, principal } = authorizedOperations(
                        ctx,
                        "updates:read"
                    );
                    requireCapability(principal, "jobs:run");
                    if (!operations.releaseRepository)
                        throw new OperationFailure(
                            "CONFLICT",
                            "The release repository is not configured."
                        );
                    return acceptSourceTaskRefresh(
                        mira,
                        input,
                        operations.releaseRepository
                    );
                })
            ),
        read: trpc.procedure
            .input(record)
            .query(({ ctx, input }) => execute(ctx, (mira) => readTask(mira, input.id))),
        execution: trpc.procedure
            .input(miraConversationReadSchema)
            .query(({ ctx, input }) =>
                execute(ctx, (mira) => readTaskExecution(mira, input.id, input.before))
            ),
        reviewRun: trpc.procedure
            .input(miraTaskReviewInputSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => reviewTaskRun(mira, input))
            ),
        run: trpc.procedure
            .input(miraTaskRunInputSchema)
            .mutation(({ ctx, input }) =>
                executeWork(ctx, (mira) => runMiraTask(mira, input))
            ),
        list: trpc.procedure
            .input(miraTaskBoardFilterSchema)
            .query(({ ctx, input }) =>
                execute(ctx, (mira) => listBoardTasks(mira, input))
            ),
        create: trpc.procedure
            .input(miraTaskInputSchema)
            .mutation(({ ctx, input }) =>
                (input.assignee === "mira" &&
                    input.status !== "done" &&
                    input.status !== "blocked"
                    ? executeWork
                    : execute)(ctx, (mira) => saveTask(mira, input))
            ),
        update: trpc.procedure
            .input(miraTaskUpdateSchema)
            .mutation(({ ctx, input }) =>
                (input.assignee === "mira" &&
                    input.status !== "done" &&
                    input.status !== "blocked"
                    ? executeWork
                    : execute)(ctx, (mira) => saveTask(mira, input))
            ),
        delete: trpc.procedure
            .input(versionedIdSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => deleteTask(mira, input.id, input.version))
            ),
        progress: trpc.procedure
            .input(miraConversationReadSchema)
            .query(({ ctx, input }) =>
                execute(ctx, (mira) => taskProgress(mira, input.id, input.before))
            ),
        addProgress: trpc.procedure
            .input(miraProgressInputSchema)
            .mutation(({ ctx, input }) =>
                executeWork(ctx, (mira) =>
                    addTaskProgress(mira, input.taskId, input.text)
                )
            ),
    }),
    reports: trpc.router({
        history: trpc.procedure
            .input(miraReportFilterSchema)
            .query(({ ctx, input }) =>
                execute(ctx, (mira) => listReportPreviews(mira, input))
            ),
        list: trpc.procedure
            .input(miraReportFilterSchema)
            .query(({ ctx, input }) => execute(ctx, (mira) => listReports(mira, input))),
        read: trpc.procedure
            .input(record)
            .query(({ ctx, input }) =>
                execute(ctx, (mira) => readReport(mira, input.id))
            ),
        create: trpc.procedure
            .input(miraReportInputSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => createReport(mira, input))
            ),
        change: trpc.procedure
            .input(miraStateChangeSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => changeReport(mira, input))
            ),
    }),
    memory: trpc.router({
        list: trpc.procedure
            .input(miraPageSchema)
            .query(({ ctx, input }) => execute(ctx, (mira) => listMemory(mira, input))),
        create: trpc.procedure
            .input(miraMemoryInputSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => saveMemory(mira, input))
            ),
        update: trpc.procedure
            .input(miraMemoryUpdateSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => saveMemory(mira, input))
            ),
        delete: trpc.procedure
            .input(versionedIdSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => deleteMemory(mira, input.id, input.version))
            ),
    }),
    improvements: trpc.router({
        resolve: trpc.procedure
            .input(miraImprovementResolveSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => resolveImprovement(mira, input))
            ),
        grant: trpc.procedure.input(record).query(({ ctx, input }) =>
            execute(ctx, (mira) =>
                readImprovementGrant(mira, input.id, {
                    daytona: ctx.operations?.daytonaBinding,
                    localCode: ctx.operations?.localCodeBinding,
                    github: ctx.operations?.githubBinding,
                })
            )
        ),
        allow: trpc.procedure
            .input(miraImprovementGrantSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) =>
                    saveImprovementGrant(mira, input, {
                        daytona: ctx.operations?.daytonaBinding,
                        localCode: ctx.operations?.localCodeBinding,
                        github: ctx.operations?.githubBinding,
                    })
                )
            ),
    }),
    automations: trpc.router({
        presets: trpc.procedure.mutation(({ ctx }) => execute(ctx, installMiraPresets)),
        run: trpc.procedure
            .input(v.strictObject({ id: idSchema, requestId: idSchema }))
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) =>
                    runMiraAutomationNow(mira, input.id, input.requestId)
                )
            ),
        delete: trpc.procedure
            .input(versionedIdSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) =>
                    deleteMiraAutomation(mira, input.id, input.version)
                )
            ),
        list: trpc.procedure
            .input(miraPageSchema)
            .query(({ ctx, input }) =>
                execute(ctx, (mira) => listMiraAutomations(mira, input.before))
            ),
        create: trpc.procedure
            .input(miraAutomationInputSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => saveMiraAutomation(mira, input))
            ),
        update: trpc.procedure
            .input(miraAutomationUpdateSchema)
            .mutation(({ ctx, input }) =>
                execute(ctx, (mira) => saveMiraAutomation(mira, input))
            ),
    }),
    skills: trpc.router({
        list: trpc.procedure.query(({ ctx }) => execute(ctx, listMiraSkills)),
        read: trpc.procedure
            .input(miraSkillReadSchema)
            .query(({ ctx, input }) =>
                execute(ctx, () => Promise.resolve(inspectMiraSkill(input)))
            ),
    }),
    integrations: trpc.procedure.query(({ ctx }) =>
        execute(ctx, (mira) =>
            listMiraIntegrations(
                mira,
                ctx.operations?.agentMailHook,
                ctx.operations?.moltbookBinding,
                ctx.operations?.hereNowBinding,
                ctx.operations?.daytonaBinding,
                ctx.operations?.githubBinding,
                ctx.operations?.localCodeBinding
            )
        )
    ),
    controls: trpc.router({
        list: trpc.procedure.query(({ ctx }) => execute(ctx, listMiraSwitches)),
        setEnabled: trpc.procedure.input(miraEnableSchema).mutation(({ ctx, input }) =>
            execute(ctx, async (mira) => {
                const binding = ctx.operations?.agentMailHook;
                const moltbook = ctx.operations?.moltbookBinding;
                const hereNow = ctx.operations?.hereNowBinding;
                const daytona = ctx.operations?.daytonaBinding;
                const github = ctx.operations?.githubBinding;
                const localCode = ctx.operations?.localCodeBinding;
                if (
                    [
                        "integration:agentmail",
                        "integration:moltbook",
                        "integration:moltbook-publish",
                        "integration:here-now",
                        "integration:daytona",
                        "integration:github",
                        "code:main",
                    ].includes(input.key) &&
                    input.enabled
                ) {
                    const statuses = await listMiraIntegrations(
                        mira,
                        binding,
                        moltbook,
                        hereNow,
                        daytona,
                        github,
                        localCode
                    );
                    const status = statuses.find((item) => item.key === input.key);
                    if (!status?.ready)
                        throw new MiraFailure(
                            "PRECONDITION_FAILED",
                            status?.message ??
                                "The integration must be configured and connected before enabling it."
                        );
                }
                let hash: string | undefined;
                if (
                    ["integration:moltbook", "integration:moltbook-publish"].includes(
                        input.key
                    ) &&
                    moltbook?.owner === mira.owner
                )
                    hash = moltbookBindingHash(moltbook);
                else if (
                    input.key === "integration:agentmail" &&
                    binding?.owner === mira.owner
                )
                    hash = agentMailBindingHash(binding);
                else if (
                    input.key === "integration:here-now" &&
                    hereNow?.owner === mira.owner
                )
                    hash = hereNowBindingHash(hereNow);
                if (input.key === "integration:daytona" && daytona?.owner === mira.owner)
                    hash = daytonaBindingHash(daytona);
                if (input.key === "integration:github" && github?.owner === mira.owner)
                    hash = githubBindingHash(github);
                if (input.key === "code:main" && localCode?.owner === mira.owner)
                    hash = localCodeBindingHash(localCode);
                return setMiraEnabled(mira, input, hash);
            })
        ),
    }),
});
