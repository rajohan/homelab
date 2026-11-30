import { miraChatSettingsSchema } from "@homelab/contracts/mira";
import {
    miraBrowserAccessListSchema,
    miraBrowserAccessStopSchema,
    miraBrowserAttachSchema,
    miraBrowserConsoleSchema,
    miraBrowserDownloadPermissionSchema,
    miraBrowserHumanCommandSchema,
    miraBrowserProfileDeleteSchema,
    miraBrowserTransferSchema,
} from "@homelab/contracts/miraBrowser";
import {
    listMiraBrowserAccess,
    openChatBrowser,
    stopMiraBrowserAccess,
} from "@homelab/mira/data/browserAccess";
import {
    enqueueMiraBrowserHumanCommand,
    readMiraBrowserConsole,
    setBrowserDownloadPermission,
    transferMiraBrowserControl,
} from "@homelab/mira/data/browserConsole";
import { attachMiraBrowserFile } from "@homelab/mira/data/browserFileAttachments";
import {
    deleteMiraBrowserProfile,
    listMiraBrowserProfiles,
} from "@homelab/mira/data/browserProfiles";
import { listMiraBrowserUploads } from "@homelab/mira/data/browserUploads";
import { type MiraContext, MiraFailure } from "@homelab/mira/data/context";
import * as v from "valibot";

import { runOperation, trpc } from "../api/trpc";
import {
    authorizeAutomationAdministration,
    authorizedOperations,
} from "../operations/authorization";
import type { OperationsContext } from "../operations/context";
import { OperationFailure } from "../operations/errors";
import { browserWorkspace } from "./browserWorkspace";

function execute<T>(
    context: OperationsContext,
    mutation: boolean,
    operation: (mira: MiraContext) => Promise<T>
) {
    return runOperation(async () => {
        const { operations, principal } = authorizedOperations(context, "jobs:read");
        if (principal.kind !== "human")
            throw new OperationFailure(
                "FORBIDDEN",
                "Browser access requires a signed-in operator."
            );
        if (mutation) await authorizeAutomationAdministration(context);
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

export const miraBrowserRouter = trpc.router({
    open: trpc.procedure
        .input(
            v.strictObject({
                conversationId: v.pipe(v.string(), v.uuid()),
                initialSettings: v.exactOptional(miraChatSettingsSchema),
                resumeFrom: v.exactOptional(v.pipe(v.string(), v.uuid())),
            })
        )
        .mutation(({ ctx, input }) =>
            execute(ctx, true, (mira) =>
                openChatBrowser(
                    mira,
                    input.conversationId,
                    input.initialSettings,
                    input.resumeFrom
                )
            )
        ),
    downloadPermission: trpc.procedure
        .input(miraBrowserDownloadPermissionSchema)
        .mutation(({ ctx, input }) =>
            execute(ctx, true, async (mira) => {
                if (input.origin) {
                    const state = await browserWorkspace(
                        mira,
                        input.id,
                        await readMiraBrowserConsole(mira, { id: input.id }),
                        ctx.operations?.miraFilesDirectory
                    );
                    const selected = state.tabs?.items.find(
                        (tab) => tab.id === state.tabs?.selectedId
                    )?.url;
                    if (
                        !selected ||
                        new URL(selected).origin !== input.origin ||
                        state.epoch !== input.epoch
                    )
                        throw new OperationFailure(
                            "CONFLICT",
                            "The selected website changed. Review the current tab before allowing chat attachments."
                        );
                }
                await setBrowserDownloadPermission(mira, input);
            })
        ),
    profiles: trpc.procedure.query(({ ctx }) =>
        execute(ctx, false, listMiraBrowserProfiles)
    ),
    deleteProfile: trpc.procedure
        .input(miraBrowserProfileDeleteSchema)
        .mutation(({ ctx, input }) =>
            execute(ctx, true, (mira) => deleteMiraBrowserProfile(mira, input))
        ),
    uploads: trpc.procedure
        .input(miraBrowserConsoleSchema)
        .query(({ ctx, input }) =>
            execute(ctx, false, (mira) => listMiraBrowserUploads(mira, input))
        ),
    attach: trpc.procedure
        .input(miraBrowserAttachSchema)
        .mutation(({ ctx, input }) =>
            execute(ctx, true, (mira) => attachMiraBrowserFile(mira, input))
        ),
    console: trpc.procedure.input(miraBrowserConsoleSchema).query(({ ctx, input }) =>
        execute(ctx, false, async (mira) => {
            const state = await browserWorkspace(
                mira,
                input.id,
                await readMiraBrowserConsole(mira, input),
                ctx.operations?.miraFilesDirectory
            );
            const linked = ctx.browserNavigation;
            if (linked && state.controller === "human" && state.placement === "windows")
                state.verification = await linked.windows.pending(
                    mira.owner,
                    input.id,
                    state.epoch,
                    linked.proof
                );
            return state;
        })
    ),
    transfer: trpc.procedure.input(miraBrowserTransferSchema).mutation(({ ctx, input }) =>
        execute(ctx, true, async (mira) => {
            await transferMiraBrowserControl(mira, input);
            ctx.browserNavigation?.windows.release(mira.owner, input.id, input.epoch);
        })
    ),
    command: trpc.procedure
        .input(miraBrowserHumanCommandSchema)
        .mutation(({ ctx, input }) =>
            execute(ctx, false, async (mira) => {
                if (ctx.browserNavigation && input.operation.method === "tabs") {
                    const answer = await ctx.browserNavigation.windows.dashboard(
                        mira,
                        input,
                        await ctx.browserNavigation.proof()
                    );
                    if (answer) return answer;
                }
                await authorizeAutomationAdministration(ctx);
                if (
                    input.operation.method === "download" &&
                    input.operation.destination === "device"
                )
                    throw new OperationFailure(
                        "BAD_REQUEST",
                        "Open the download from the active browser pane."
                    );
                await enqueueMiraBrowserHumanCommand(mira, input);
                return { status: "accepted" as const };
            })
        ),
    verification: trpc.procedure
        .input(
            v.object({
                id: v.pipe(v.string(), v.uuid()),
                wait: v.optional(v.boolean()),
            })
        )
        .query(({ ctx, input, signal }) =>
            execute(ctx, false, async (mira) => {
                const linked = ctx.browserNavigation;
                if (!linked) return null;
                const proof = await linked.proof();
                if (input.wait)
                    await linked.windows.waitForCompletion(
                        mira.owner,
                        input.id,
                        proof,
                        signal
                    );
                return linked.windows.inspect(mira, input.id, proof);
            })
        ),
    resolveVerification: trpc.procedure
        .input(v.strictObject({ id: v.pipe(v.string(), v.uuid()), approve: v.boolean() }))
        .mutation(({ ctx, input }) =>
            execute(ctx, false, async (mira) => {
                const linked = ctx.browserNavigation;
                if (!linked)
                    throw new OperationFailure(
                        "FORBIDDEN",
                        "Sign in to confirm this browser action."
                    );
                return linked.windows.resolve(
                    mira,
                    input.id,
                    input.approve,
                    await linked.proof()
                );
            })
        ),
    list: trpc.procedure.input(miraBrowserAccessListSchema).query(({ ctx, input }) =>
        execute(ctx, false, async (mira) => {
            const grants = await listMiraBrowserAccess(mira, input);
            const linked = ctx.browserNavigation;
            return Promise.all(
                grants.map(async (grant) => ({
                    ...grant,
                    verification:
                        input &&
                        linked &&
                        (grant.state === "active" || grant.state === "held")
                            ? await linked.windows.pending(
                                  mira.owner,
                                  grant.id,
                                  null,
                                  linked.proof
                              )
                            : null,
                }))
            );
        })
    ),
    stop: trpc.procedure.input(miraBrowserAccessStopSchema).mutation(({ ctx, input }) =>
        execute(ctx, false, async (mira) => {
            await stopMiraBrowserAccess(mira, input);
            ctx.browserNavigation?.windows.release(mira.owner, input.id);
        })
    ),
});
