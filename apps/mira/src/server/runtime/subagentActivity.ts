import * as v from "valibot";

import type { AgentMessage, AgentUpdate } from "../data/subagents";

const childText = (s: string, max: number) =>
    s.length > max ? s.slice(0, max - 1) + "…" : s;
const childMessage = v.variant("type", [
    v.object({ id: v.string(), type: v.literal("agentMessage"), text: v.string() }),
    v.object({
        id: v.string(),
        type: v.literal("userMessage"),
        content: v.array(v.unknown()),
    }),
]);

/** Extract a public message and its stable identity from a child turn.
 * @param turnId - Codex turn containing the item.
 * @param input - A live or persisted Codex thread item.
 * @returns Text from a user or agent message; tools and reasoning have separate visibility rules.
 */
export function childMessageUpdate(turnId: string, input: unknown): AgentMessage | null {
    const parsed = v.safeParse(childMessage, input);
    if (!parsed.success) return null;
    const item = parsed.output;
    const content =
        item.type === "agentMessage"
            ? item.text
            : item.content
                  .flatMap((part) => {
                      const value = v.safeParse(
                          v.object({ type: v.literal("text"), text: v.string() }),
                          part
                      );
                      return value.success ? [value.output.text] : [];
                  })
                  .join("\n");
    return content.trim()
        ? {
              turnId,
              itemId: item.id,
              role: item.type === "agentMessage" ? "assistant" : "user",
              content,
          }
        : null;
}

/** Project Codex's parent-side collaboration tool results when supplied in addition to lifecycle events.
 * @param parent - Expected parent thread.
 * @param input - Completed collaboration tool item.
 * @returns Public updates by receiver. The caller independently verifies every child before saving.
 */
export function collaborationUpdates(parent: string, input: unknown): AgentUpdate[] {
    const parsed = v.safeParse(
        v.object({
            type: v.literal("collabAgentToolCall"),
            senderThreadId: v.literal(parent),
            tool: v.string(),
            receiverThreadIds: v.array(v.pipe(v.string(), v.uuid())),
            prompt: v.nullish(v.string()),
            agentsStates: v.record(
                v.string(),
                v.object({ status: v.string(), message: v.nullish(v.string()) })
            ),
        }),
        input
    );
    if (!parsed.success) return [];
    const { receiverThreadIds, prompt, tool, agentsStates } = parsed.output;
    return receiverThreadIds.flatMap((threadId) => {
        const state = agentsStates[threadId];
        const assignment =
            tool === "spawnAgent" || tool === "followupTask" ? prompt : null;
        const message = state?.message;
        if (!assignment && !message) return [];
        return [
            {
                threadId,
                ...(assignment ? { assignment: childText(assignment, 8000) } : {}),
                ...(message ? { reply: childText(message, 32_000) } : {}),
                ...(state?.status === "errored" ? { state: "failed" as const } : {}),
            },
        ];
    });
}

async function* pages<T>(
    read: (
        cursor: string | null
    ) => Promise<{ data: T[]; nextCursor?: string | null | undefined }>
) {
    let cursor: string | null = null;
    do {
        const page = await read(cursor);
        yield page.data;
        cursor = page.nextCursor ?? null;
    } while (cursor);
}

const turnsPage = v.object({
    data: v.array(
        v.object({
            id: v.string(),
            rootTurnId: v.nullish(v.string()),
            status: v.string(),
        })
    ),
    nextCursor: v.nullish(v.string()),
});

/** Replay all public messages attributable to this delegation, in bounded pages.
 * @param request - Read-only Codex app-server transport.
 * @param parentTurn - Acknowledged root turn of this delegation.
 * @param child - Verified direct child thread.
 * @param recovered - Terminal turns whose full transcript has already been saved during this run.
 * @yields {AgentMessage[]} Messages with canonical item positions, so live events and recovery converge.
 */
export async function* readChildTurnMessages(
    request: (method: string, params: Record<string, unknown>) => Promise<unknown>,
    parentTurn: string,
    child: string,
    recovered: Set<string>
): AsyncGenerator<AgentMessage[]> {
    const turns = pages(async (cursor) =>
        v.parse(
            turnsPage,
            await request("thread/turns/list", {
                threadId: child,
                limit: 50,
                itemsView: "summary",
                sortDirection: "asc",
                cursor,
            })
        )
    );
    for await (const group of turns)
        for (const turn of group) {
            if (
                turn.id === parentTurn ||
                turn.rootTurnId !== parentTurn ||
                recovered.has(turn.id)
            )
                continue;
            let position = 0;
            const schema = v.object({
                data: v.array(
                    v.object({ turnId: v.literal(turn.id), item: v.unknown() })
                ),
                nextCursor: v.nullish(v.string()),
            });
            const items = pages(async (cursor) =>
                v.parse(
                    schema,
                    await request("thread/items/list", {
                        threadId: child,
                        turnId: turn.id,
                        limit: 50,
                        sortDirection: "asc",
                        cursor,
                        deferOutput: { commandExecution: true, mcpToolCall: true },
                    })
                )
            );
            for await (const entries of items) {
                const messages = entries.flatMap(({ item }) => {
                    const index = position++;
                    const message = childMessageUpdate(turn.id, item);
                    return message ? [{ ...message, position: index }] : [];
                });
                if (messages.length > 0) yield messages;
            }
            if (
                position > 0 &&
                ["completed", "interrupted", "failed"].includes(turn.status)
            )
                recovered.add(turn.id);
        }
}
