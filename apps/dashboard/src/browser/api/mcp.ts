import { type HttpContracts, httpOperations } from "@homelab/contracts/generated/http";
import { checkEventPositionsOutput } from "@homelab/contracts/generated/httpValidators";
import type { ToolContracts } from "@homelab/contracts/generated/tools";
import type { Client } from "@modelcontextprotocol/client";
import { config } from "zod/v4/core";

import { version } from "../../../../../package.json";

// Select interpreted validation before the lazy MCP import constructs its schemas.
config({ jitless: true });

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
): Promise<HttpContracts["eventPositions"]["output"]> {
    const client = await connect(true);
    const response = await client.readResource(
        { uri: httpOperations.eventPositions.resourceUri },
        { signal }
    );
    const first = response.contents[0];
    if (!first || !("text" in first) || typeof first.text !== "string")
        throw new Error("Event positions are unavailable.");
    const positions: unknown = JSON.parse(first.text);
    if (!checkEventPositionsOutput(positions))
        throw new Error("Invalid event positions.");
    return positions;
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

type ToolName = keyof ToolContracts;
type VerifiedTool = {
    [Name in ToolName]: "output" extends keyof ToolContracts[Name] ? Name : never;
}[ToolName];
// A JSON object omits undefined optional properties, including inside nested objects.
// Preserve required keys, union alternatives and the length constraints on tuples.
type RequestValue<T> = T extends readonly unknown[]
    ? { [Key in keyof T]: RequestValue<T[Key]> }
    : T extends object
      ? keyof T extends never
          ? Record<string, never>
          : {
                [Key in keyof T]:
                    | RequestValue<T[Key]>
                    | (Record<string, never> extends Pick<T, Key> ? undefined : never);
            }
      : T;
// Ordinary dashboard requests always read the complete domain result.
type ArgumentsOf<Name extends ToolName> = RequestValue<ToolContracts[Name]["input"]> &
    ("resultPage" extends keyof ToolContracts[Name]["input"]
        ? { resultPage?: never }
        : object);
type ResultOf<Name extends VerifiedTool> = ToolContracts[Name] extends {
    unpagedOutput: infer Output;
}
    ? Output
    : ToolContracts[Name] extends { operatorOutput: infer Output }
      ? Output
      : ToolContracts[Name] extends { output: infer Output }
        ? Output
        : never;
type ToolInput<Name extends VerifiedTool> =
    Record<string, never> extends ArgumentsOf<Name>
        ? ArgumentsOf<Name> | void
        : ArgumentsOf<Name>;
type Options = { signal?: AbortSignal | null };
async function call<Name extends VerifiedTool>(
    name: Name,
    input: ToolInput<Name>,
    passive: boolean,
    options?: Options
) {
    if (input && "resultPage" in input && input.resultPage !== undefined)
        throw new DashboardError("The dashboard requires the complete tool result.");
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
    return result.result as ResultOf<Name>;
}

/** Bind a passive dashboard read to the domain contract published by its server.
 * @param name - The deployed MCP tool name.
 * @returns A query typed with the tool's arguments and unwrapped result.
 */
export function query<Name extends VerifiedTool>(name: Name) {
    return {
        query: (input: ToolInput<Name>, options?: Options) =>
            call(name, input, true, options),
    };
}

/** Bind an operator action to the domain contract published by its server.
 * @param name - The deployed MCP tool name.
 * @returns A mutation typed with the tool's arguments and unwrapped result.
 */
export function mutation<Name extends VerifiedTool>(name: Name) {
    return {
        mutate: (input: ToolInput<Name>, options?: Options) =>
            call(name, input, false, options),
    };
}

/** Bind a change the dashboard makes on its own, such as marking the messages on screen
 * read. Like a passive read it does not count as the operator's activity, so an untouched
 * dashboard still signs out when it is idle.
 * @param name - The deployed MCP tool name.
 * @returns A mutation typed with the tool's arguments and unwrapped result.
 */
export function backgroundMutation<Name extends VerifiedTool>(name: Name) {
    return {
        mutate: (input: ToolInput<Name>, options?: Options) =>
            call(name, input, true, options),
    };
}
