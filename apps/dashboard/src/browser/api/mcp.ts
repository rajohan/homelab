import type { Client } from "@modelcontextprotocol/client";

import { version } from "../../../../../package.json";

const connections = new Map<boolean, Promise<Client>>();
function connect(passive: boolean) {
    const existing = connections.get(passive);
    if (existing) return existing;
    const connection = import("@modelcontextprotocol/client")
        .then(async ({ Client, StreamableHTTPClientTransport }) => {
            const client = new Client(
                { name: "homelab-dashboard", version },
                { versionNegotiation: { mode: "auto" } }
            );
            const transport = new StreamableHTTPClientTransport(
                new URL("/api/mcp", location.origin),
                {
                    requestInit: {
                        credentials: "same-origin",
                        redirect: "error",
                        headers: passive ? { "x-homelab-passive": "1" } : {},
                    },
                    fetch: async (url, init) => {
                        const response = await fetch(url, init);
                        if (
                            response.status === 401 ||
                            response.status === 403 ||
                            response.status >= 500
                        ) {
                            const message =
                                response.status === 401
                                    ? "Sign in to continue."
                                    : "The dashboard request could not be completed.";
                            throw new DashboardError(message, response.status);
                        }
                        return response;
                    },
                }
            );
            await client.connect(transport);
            return client;
        })
        .catch((error: unknown) => {
            connections.delete(passive);
            throw error;
        });
    connections.set(passive, connection);
    return connection;
}
/** Fetch the positions of streams visible to the signed-in operator in one passive read.
 * @param signal - Cancel the request when its observing view is unmounted.
 * @returns The committed position per event stream.
 */
export async function readEventPositions(
    signal: AbortSignal
): Promise<Record<string, string>> {
    const client = await connect(true);
    const response = await client.readResource(
        { uri: "homelab://events/positions" },
        { signal }
    );
    const first = response.contents[0];
    if (!first || !("text" in first) || typeof first.text !== "string")
        throw new Error("Event positions are unavailable.");
    const positions: unknown = JSON.parse(first.text);
    if (
        !positions ||
        typeof positions !== "object" ||
        Array.isArray(positions) ||
        !Object.values(positions).every(
            (value) => typeof value === "string" && /^\d+$/u.test(value)
        )
    )
        throw new Error("Invalid event positions.");
    return positions as Record<string, string>;
}

export class DashboardError extends Error {
    readonly status: number | undefined;

    /** Preserve the operator-facing error and its HTTP status.
     * @param message - Public explanation returned by the dashboard.
     * @param status - HTTP status from the tool or transport.
     */
    constructor(message: string, status?: number) {
        super(message);
        this.name = "DashboardError";
        this.status = status;
    }
}

type ToolInput<T> = undefined extends T ? T | void : T;
type Options = { signal?: AbortSignal | null };
async function call<Output>(
    name: string,
    input: object | void,
    passive: boolean,
    options?: Options
) {
    const signal = options?.signal ?? undefined;
    signal?.throwIfAborted();
    const client = await connect(passive);
    signal?.throwIfAborted();
    const response = await client.callTool(
        { name, arguments: { ...input } },
        signal ? { signal } : {}
    );
    const result = response.structuredContent;
    if (!result || typeof result !== "object")
        throw new DashboardError("The dashboard returned an invalid response.");
    if (response.isError || !("result" in result)) {
        throw new DashboardError(
            "message" in result && typeof result.message === "string"
                ? result.message
                : "The dashboard operation could not be completed.",
            "status" in result && typeof result.status === "number"
                ? result.status
                : undefined
        );
    }
    return result.result as Output;
}

/** Bind a passive dashboard read to its advertised MCP tool.
 * @param name - Tool name in the native server catalog.
 * @returns An operation that accepts the tool input and optional cancellation signal.
 */
export function query<Input extends object | void, Output>(name: string) {
    return {
        query: (input: ToolInput<Input>, options?: Options) =>
            call<Output>(name, input, true, options),
    };
}

/** Bind an operator action to its advertised MCP tool.
 * @param name - Tool name in the native server catalog.
 * @returns An operation that submits the action once with the current operator session.
 */
export function mutation<Input extends object | void, Output>(name: string) {
    return {
        mutate: (input: ToolInput<Input>, options?: Options) =>
            call<Output>(name, input, false, options),
    };
}
