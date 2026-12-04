import type {
    MiraAutomation,
    miraAutomationInputSchema,
    miraAutomationUpdateSchema,
    miraConversationReadSchema,
    miraEnableSchema,
    MiraMemory,
    miraMemoryInputSchema,
    miraMemoryUpdateSchema,
    miraPageSchema,
    miraProgressInputSchema,
    MiraReport,
    miraReportFilterSchema,
    miraReportInputSchema,
    MiraRunSummary,
    miraStateChangeSchema,
    MiraSwitch,
    MiraTask,
    miraTaskBoardFilterSchema,
    miraTaskInputSchema,
    miraTaskReviewInputSchema,
    miraTaskRunInputSchema,
    miraTaskUpdateSchema,
} from "@homelab/contracts/mira";
import type {
    calendarCreateSchema,
    CalendarEvent,
    calendarRangeSchema,
    calendarUpdateSchema,
} from "@homelab/contracts/miraCalendar";
import type {
    MiraImprovementGrant,
    miraImprovementGrantSchema,
    miraImprovementResolveSchema,
} from "@homelab/contracts/miraImprovement";
import type {
    MiraSkillDocument,
    miraSkillReadSchema,
    MiraSkillSummary,
} from "@homelab/contracts/miraSkills";
import type { versionedIdSchema } from "@homelab/contracts/operations";
import type {
    AvailableSourceUpdate,
    prepareSourceUpdatesSchema,
} from "@homelab/contracts/sourceDependencies";
import type { InferInput } from "valibot";

import { mutation, query } from "./mcp";
import type { CursorPage, RecordId } from "./types";

export const miraWork = {
    calendar: {
        get: query<RecordId, CalendarEvent | null>("calendar_get"),
        list: query<
            InferInput<typeof calendarRangeSchema>,
            {
                items: CalendarEvent[];
                next: {
                    id: string;
                    startsAt: string;
                } | null;
            }
        >("calendar_list"),
        create: mutation<
            InferInput<typeof calendarCreateSchema>,
            {
                id: string;
                version: number;
            }
        >("calendar_create"),
        update: mutation<
            InferInput<typeof calendarUpdateSchema>,
            {
                id: string;
                version: number;
            }
        >("calendar_update"),
        delete: mutation<InferInput<typeof versionedIdSchema>, void>("calendar_delete"),
    },
    tasks: {
        references: query<{ numbers: number[] }, number[]>("tasks_references"),
        prepareDependency: mutation<
            InferInput<typeof prepareSourceUpdatesSchema>,
            {
                id: string;
                number: number;
                created: boolean;
            }
        >("mira_source_prepare"),
        sourceRefresh: query<
            RecordId,
            {
                version: number;
                number: number;
                key: string;
                previous: AvailableSourceUpdate[];
                next: AvailableSourceUpdate[];
            } | null
        >("mira_source_offer"),
        acceptSourceRefresh: mutation<
            {
                id: string;
                version: number;
                key: string;
                requestId: string;
            },
            {
                id: string;
                conversationId: string;
            }
        >("mira_source_accept"),
        read: query<RecordId, MiraTask>("tasks_read"),
        execution: query<
            InferInput<typeof miraConversationReadSchema>,
            {
                rows: MiraRunSummary[];
                nextCursor: string | null;
                version: number;
                conversationId: string | null;
                reviewRunId: string | null;
            }
        >("mira_task_work_history"),
        reviewRun: mutation<InferInput<typeof miraTaskReviewInputSchema>, void>(
            "mira_task_work_review"
        ),
        run: mutation<
            InferInput<typeof miraTaskRunInputSchema>,
            {
                id: string;
                conversationId: string;
            }
        >("mira_task_work_start"),
        list: query<
            InferInput<typeof miraTaskBoardFilterSchema>,
            | {
                  rows: MiraTask[];
                  nextCursor: string | null;
              }
            | {
                  rows: {
                      title: string;
                      autoStart?: boolean | undefined;
                      description: string;
                      status: "blocked" | "done" | "in_progress" | "todo";
                      assignee: "mira" | "operator";
                      priority: "high" | "low" | "normal" | "urgent";
                      labels: string[];
                      dueAt: string | null;
                      completionCriteria: string;
                      conversationId: string | null;
                      number: number;
                      completedAt: string | null;
                      id: string;
                      version: number;
                      createdAt: string;
                      updatedAt: string;
                  }[];
                  nextCursor: {
                      rank: number;
                      at: string;
                      id: string;
                  } | null;
              }
        >("tasks_list"),
        create: mutation<
            InferInput<typeof miraTaskInputSchema>,
            {
                id: string;
                number: number;
                created: boolean;
            }
        >("tasks_create"),
        update: mutation<
            InferInput<typeof miraTaskUpdateSchema>,
            {
                id: string;
                number: number;
                created: boolean;
            }
        >("tasks_update"),
        delete: mutation<InferInput<typeof versionedIdSchema>, void>("tasks_delete"),
        progress: query<
            InferInput<typeof miraConversationReadSchema>,
            {
                rows: {
                    id: string;
                    actor: string;
                    content: string;
                    createdAt: string;
                }[];
                nextCursor: string | null;
            }
        >("tasks_progress"),
        addProgress: mutation<InferInput<typeof miraProgressInputSchema>, RecordId>(
            "tasks_addProgress"
        ),
    },
    reports: {
        list: query<InferInput<typeof miraReportFilterSchema>, CursorPage<MiraReport>>(
            "mira_reports_list"
        ),
        read: query<
            RecordId,
            MiraReport & {
                deleted: boolean;
            }
        >("mira_reports_read"),
        create: mutation<InferInput<typeof miraReportInputSchema>, RecordId>(
            "mira_reports_create"
        ),
        change: mutation<InferInput<typeof miraStateChangeSchema>, void>(
            "mira_reports_change"
        ),
    },
    memory: {
        list: query<InferInput<typeof miraPageSchema>, CursorPage<MiraMemory>>(
            "mira_memory_list"
        ),
        create: mutation<InferInput<typeof miraMemoryInputSchema>, RecordId>(
            "mira_memory_create"
        ),
        update: mutation<InferInput<typeof miraMemoryUpdateSchema>, RecordId>(
            "mira_memory_update"
        ),
        delete: mutation<InferInput<typeof versionedIdSchema>, void>(
            "mira_memory_delete"
        ),
    },
    improvements: {
        resolve: mutation<InferInput<typeof miraImprovementResolveSchema>, void>(
            "mira_improvements_resolve"
        ),
        grant: query<RecordId, MiraImprovementGrant>("mira_improvements_grant"),
        allow: mutation<
            InferInput<typeof miraImprovementGrantSchema>,
            MiraImprovementGrant
        >("mira_improvements_allow"),
    },
    automations: {
        presets: mutation<void, { created: number }>("mira_automations_presets"),
        run: mutation<
            {
                id: string;
                requestId: string;
            },
            {
                readonly id: string;
                readonly conversationId: string;
            }
        >("mira_automations_run"),
        delete: mutation<InferInput<typeof versionedIdSchema>, void>(
            "mira_automations_delete"
        ),
        list: query<InferInput<typeof miraPageSchema>, CursorPage<MiraAutomation>>(
            "mira_automations_list"
        ),
        create: mutation<
            InferInput<typeof miraAutomationInputSchema>,
            { readonly id: string }
        >("mira_automations_create"),
        update: mutation<
            InferInput<typeof miraAutomationUpdateSchema>,
            { readonly id: string }
        >("mira_automations_update"),
    },
    skills: {
        list: query<void, MiraSkillSummary[]>("mira_skills_list"),
        read: query<InferInput<typeof miraSkillReadSchema>, MiraSkillDocument>(
            "mira_skills_read"
        ),
    },
    integrations: query<
        void,
        {
            key: string;
            title: string;
            description: string;
            configured: boolean;
            ready: boolean;
            message: string | null;
            lastSuccessAt: string | null;
        }[]
    >("mira_integrations"),
    controls: {
        list: query<void, MiraSwitch[]>("mira_controls_list"),
        setEnabled: mutation<InferInput<typeof miraEnableSchema>, void>(
            "mira_controls_set"
        ),
    },
};
