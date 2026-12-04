import type {
    MiraAttachment,
    MiraChatSettings,
    miraChatSettingsUpdateSchema,
    MiraConversation,
    miraConversationPageSchema,
    miraConversationReadSchema,
    MiraMessage,
    MiraRun,
    miraRunListSchema,
    miraRunReadSchema,
    MiraRunResolution,
    miraRunResolveSchema,
    MiraRunSummary,
    miraStateChangeSchema,
    MiraToolReceipt,
    MiraWorkspaceRequest,
} from "@homelab/contracts/mira";
import type { MiraChatFileEntry } from "@homelab/contracts/miraChatChanges";
import type {
    MiraChatCommand,
    MiraChatCommandOutput,
} from "@homelab/contracts/miraChatCommand";
import type { TableCursor } from "@homelab/contracts/tableSort";
import type { InferInput } from "valibot";

import { mutation, query } from "./mcp";
import type { CursorPage, RecordId } from "./types";

export const miraChat = {
    files: {
        list: query<{ before?: string }, CursorPage<MiraAttachment>>("mira_files_list"),
        metadata: query<{ ids: string[] }, MiraAttachment[]>("mira_files_metadata"),
    },
    status: query<
        void,
        {
            online: boolean;
            ready: boolean;
            model: string | null;
            version: string | null;
            message: string | null;
        }
    >("mira_runtime_status"),
    models: query<
        void,
        {
            quotas: {
                provider: "chatgpt";
                observedAt: string;
                windows: {
                    label: string;
                    remainingPercent: number;
                    resetsAt: string | null;
                }[];
            }[];
            models: {
                model: string;
                isDefault: boolean;
                displayName: string;
                description: string;
                defaultReasoningEffort: string | null;
                supportedReasoningEfforts: {
                    reasoningEffort: string;
                    description: string;
                }[];
                defaultServiceTier: string | null;
                serviceTiers: {
                    id: string;
                    name: string;
                    description: string;
                }[];
                inputModalities: ("image" | "text")[];
            }[];
            defaultModel: string | null;
            fresh: boolean;
        }
    >("mira_runtime_models"),
    chatFiles: query<
        {
            id: string;
            before?:
                | {
                      id: string;
                      createdAt: string;
                  }
                | undefined;
        },
        {
            rows: (MiraChatFileEntry & {
                id: string;
                createdAt: string;
            })[];
            nextCursor: {
                createdAt: string;
                id: string;
            } | null;
        }
    >("mira_files_changes"),
    subagents: query<
        {
            id: string;
            before?: string | undefined;
        },
        {
            rows: {
                id: string;
                name: string;
                state: string;
            }[];
            nextCursor: string | null;
        }
    >("mira_activity_subagents"),
    subagent: query<
        {
            id: string;
            agent: string;
            after?:
                | {
                      turn: string;
                      position: number;
                      id: string;
                  }
                | undefined;
        },
        {
            id: string;
            runId: string;
            threadId: string;
            name: string;
            model: string | null;
            effort: string | null;
            state: string;
            assignment: string | null;
            reply: string | null;
            messages: {
                id: string;
                turn: string;
                position: number;
                role: "user" | "assistant";
                content: string;
            }[];
            nextCursor: {
                turn: string;
                position: number;
                id: string;
            } | null;
        }
    >("mira_activity_subagent"),
    activity: query<
        {
            id: string;
            kind: "notes" | "timeline" | "tools";
            agentThreadId?: string | undefined;
            before?: string | undefined;
        },
        {
            rows: {
                kind: "tool" | "note";
                tool: string;
                state: string;
                filePath: string | null;
                command: MiraChatCommand | null;
                createdAt: string;
                message: string | null;
                id: string;
            }[];
            total: number;
            nextCursor: string | null;
        }
    >("mira_activity_list"),
    activityCommand: query<
        {
            id: string;
            receiptId: string;
        },
        MiraChatCommandOutput
    >("mira_activity_output"),
    conversations: {
        settings: mutation<InferInput<typeof miraChatSettingsUpdateSchema>, void>(
            "mira_runtime_settings"
        ),
        list: query<
            InferInput<typeof miraConversationPageSchema>,
            {
                rows: MiraConversation[];
                nextCursor: {
                    id: string;
                    updatedAt: string;
                } | null;
            }
        >("mira_conversations_list"),
        create: mutation<
            {
                title: string;
                id?: string | undefined;
            },
            { readonly id: string }
        >("mira_conversations_create"),
        read: query<
            InferInput<typeof miraConversationReadSchema>,
            {
                conversation: MiraConversation & {
                    settings: MiraChatSettings;
                };
                tools: {
                    id: string;
                    tool: string;
                    state: string;
                    message: string | null;
                    createdAt: string;
                    finishedAt: string | null;
                }[];
                messages: MiraMessage[];
                run:
                    | (MiraRun &
                          Pick<
                              {
                                  model: string | null;
                                  effort: string | null;
                                  serviceTier: string | null;
                                  useMemory?: boolean | undefined;
                                  useHistory?: boolean | undefined;
                                  executionTarget?: "main" | undefined;
                              },
                              "effort" | "model" | "serviceTier"
                          > & {
                              settingsResolved: boolean;
                              workspaceRequest: MiraWorkspaceRequest | null;
                          })
                    | null;
                nextCursor: string | null;
            }
        >("mira_conversations_read"),
        rename: mutation<
            {
                id: string;
                version: number;
                title: string;
            },
            void
        >("mira_conversations_rename"),
        change: mutation<InferInput<typeof miraStateChangeSchema>, void>(
            "mira_conversations_change"
        ),
        send: mutation<
            {
                sourceComputer?: string;
                conversationId: string;
                requestId: string;
                text: string;
                attachmentIds?: string[] | undefined;
                initialSettings?: {
                    model: string | null;
                    effort: string | null;
                    serviceTier: string | null;
                    useMemory?: boolean | undefined;
                    useHistory?: boolean | undefined;
                    executionTarget?: "daytona" | "main" | undefined;
                };
            },
            RecordId
        >("mira_chat_send"),
    },
    runs: {
        resolve: mutation<InferInput<typeof miraRunResolveSchema>, MiraRunResolution>(
            "mira_runs_resolve"
        ),
        read: query<
            InferInput<typeof miraRunReadSchema>,
            {
                run: MiraRunSummary & {
                    needsFollowup: boolean;
                };
                rows: MiraToolReceipt[];
                nextCursor: string | null;
            }
        >("mira_runs_read"),
        list: query<
            InferInput<typeof miraRunListSchema>,
            {
                rows: MiraRunSummary[];
                nextCursor: TableCursor | null;
            }
        >("mira_runs_list"),
        cancel: mutation<RecordId, void>("mira_runs_cancel"),
    },
};
