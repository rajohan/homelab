import type {
    miraActionPageSchema,
    MiraProposal,
    miraProposalDecisionSchema,
    miraQuestionAnswerSchema,
} from "@homelab/contracts/mira";
import type {
    miraCodeApproveSchema,
    miraCodeFilterSchema,
    MiraCodePublication,
    miraCodeSaveSchema,
} from "@homelab/contracts/miraCode";
import type {
    miraDaytonaApproveSchema,
    miraDaytonaFilterSchema,
    MiraDaytonaJob,
    MiraDaytonaRecovery,
    miraDaytonaResolveSchema,
    miraDaytonaSaveSchema,
} from "@homelab/contracts/miraDaytona";
import type {
    miraMailApproveSchema,
    MiraMailDraft,
    miraMailFilterSchema,
    miraMailSaveSchema,
} from "@homelab/contracts/miraMail";
import type {
    MiraPublication,
    miraPublicationApproveSchema,
    miraPublicationFilterSchema,
    miraPublicationSaveSchema,
} from "@homelab/contracts/miraPublication";
import type {
    miraSocialApproveSchema,
    MiraSocialDraft,
    miraSocialFilterSchema,
    miraSocialSaveSchema,
    miraSocialVerifySchema,
} from "@homelab/contracts/miraSocial";
import type { versionedIdSchema } from "@homelab/contracts/operations";
import type { InferInput } from "valibot";

import { mutation, query } from "./mcp";
import type { CursorPage, RecordId } from "./types";

export const miraActions = {
    daytona: {
        recovery: query<RecordId, MiraDaytonaRecovery>("mira_daytona_recovery"),
        resolveCleanup: mutation<
            InferInput<typeof miraDaytonaResolveSchema>,
            MiraDaytonaJob
        >("mira_daytona_resolveCleanup"),
        list: query<
            InferInput<typeof miraDaytonaFilterSchema>,
            CursorPage<MiraDaytonaJob>
        >("mira_daytona_list"),
        read: query<RecordId, MiraDaytonaJob>("mira_daytona_read"),
        input: query<
            RecordId,
            {
                id: string;
                name: string;
                sha256: string;
            }
        >("mira_daytona_input"),
        save: mutation<InferInput<typeof miraDaytonaSaveSchema>, MiraDaytonaJob>(
            "mira_daytona_save"
        ),
        approve: mutation<InferInput<typeof miraDaytonaApproveSchema>, MiraDaytonaJob>(
            "mira_daytona_approve"
        ),
        cancel: mutation<InferInput<typeof versionedIdSchema>, MiraDaytonaJob>(
            "mira_daytona_cancel"
        ),
    },
    social: {
        list: query<
            InferInput<typeof miraSocialFilterSchema>,
            CursorPage<MiraSocialDraft>
        >("mira_social_list"),
        save: mutation<InferInput<typeof miraSocialSaveSchema>, MiraSocialDraft>(
            "mira_social_save"
        ),
        approve: mutation<InferInput<typeof miraSocialApproveSchema>, MiraSocialDraft>(
            "mira_social_approve"
        ),
        verify: mutation<InferInput<typeof miraSocialVerifySchema>, MiraSocialDraft>(
            "mira_social_verify"
        ),
        cancel: mutation<InferInput<typeof versionedIdSchema>, void>(
            "mira_social_cancel"
        ),
    },
    code: {
        read: query<RecordId, MiraCodePublication>("mira_code_read"),
        list: query<
            InferInput<typeof miraCodeFilterSchema>,
            CursorPage<MiraCodePublication>
        >("mira_code_list"),
        save: mutation<InferInput<typeof miraCodeSaveSchema>, MiraCodePublication>(
            "mira_code_save"
        ),
        approve: mutation<InferInput<typeof miraCodeApproveSchema>, MiraCodePublication>(
            "mira_code_approve"
        ),
        cancel: mutation<InferInput<typeof versionedIdSchema>, void>("mira_code_cancel"),
        inspect: mutation<InferInput<typeof versionedIdSchema>, void>(
            "mira_code_inspect"
        ),
        source: query<
            RecordId,
            {
                contentHash: string;
                plan: {
                    version: 1;
                    commit: string;
                    files: (
                        | {
                              path: string;
                              beforeSha256: string | null;
                              content: string | null;
                          }
                        | {
                              path: string;
                              beforeSha256: string;
                              splices: {
                                  start: number;
                                  deleteCount: number;
                                  insert: string;
                              }[];
                          }
                    )[];
                };
            }
        >("mira_code_source"),
    },
    publications: {
        list: query<
            InferInput<typeof miraPublicationFilterSchema>,
            CursorPage<MiraPublication>
        >("mira_publications_list"),
        save: mutation<InferInput<typeof miraPublicationSaveSchema>, MiraPublication>(
            "mira_publications_save"
        ),
        approve: mutation<
            InferInput<typeof miraPublicationApproveSchema>,
            MiraPublication
        >("mira_publications_approve"),
        cancel: mutation<InferInput<typeof versionedIdSchema>, void>(
            "mira_publications_cancel"
        ),
    },
    mail: {
        list: query<InferInput<typeof miraMailFilterSchema>, CursorPage<MiraMailDraft>>(
            "mira_mail_drafts_list"
        ),
        save: mutation<InferInput<typeof miraMailSaveSchema>, MiraMailDraft>(
            "mira_mail_save"
        ),
        approve: mutation<InferInput<typeof miraMailApproveSchema>, MiraMailDraft>(
            "mira_mail_approve"
        ),
        cancel: mutation<InferInput<typeof versionedIdSchema>, void>("mira_mail_cancel"),
    },
    proposals: {
        actions: query<
            InferInput<typeof miraActionPageSchema>,
            {
                rows: {
                    id: string;
                    kind: "code" | "job" | "mail" | "publication" | "social";
                    state: string;
                    pending: boolean;
                    createdAt: string;
                }[];
                nextCursor: {
                    id: string;
                    kind: "code" | "job" | "mail" | "publication" | "social";
                    pending: boolean;
                    createdAt: string;
                } | null;
            }
        >("mira_proposals_actions"),
        action: query<
            {
                id: string;
                kind: "code" | "job" | "mail" | "publication" | "social";
            },
            | {
                  kind: "code";
                  draft: MiraCodePublication;
              }
            | {
                  kind: "job";
                  draft: MiraDaytonaJob;
              }
            | {
                  kind: "mail";
                  draft: MiraMailDraft;
              }
            | {
                  kind: "publication";
                  draft: MiraPublication;
              }
            | {
                  kind: "social";
                  draft: MiraSocialDraft;
              }
        >("mira_proposals_action"),
        answer: mutation<
            InferInput<typeof miraQuestionAnswerSchema>,
            { readonly state: "answered" }
        >("mira_proposals_answer"),
        list: query<RecordId, MiraProposal[]>("mira_proposals_list"),
        decide: mutation<
            InferInput<typeof miraProposalDecisionSchema>,
            { readonly state: "approved" | "rejected" }
        >("mira_proposals_decide"),
    },
};
