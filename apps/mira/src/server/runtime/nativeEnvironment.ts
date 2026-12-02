import * as v from "valibot";

import type { RpcProcess } from "./rpcProcess";

/** Short-lived route supplied by the trusted Main workspace broker for one conversation. */
export interface NativeEnvironment {
    id: string;
    url: string;
    cwd: string;
    bearer: string;
}

export const environmentBindingSchema = v.object({
    environmentId: v.string(),
    cwd: v.string(),
    runtimeWorkspaceRoots: v.array(v.string()),
});
export type EnvironmentBinding = v.InferOutput<typeof environmentBindingSchema>;

/** Register only a loopback route to the credential-free Main worktree and verify its identity before inference.
 * @param connection - Private stdin/stdout connection to this run's new app-server.
 * @param descriptor - Trusted broker route. Its bearer is never sent to the model.
 * @returns The nonsecret scope to bind explicitly on every model turn.
 */
export async function registerNativeEnvironment(
    connection: RpcProcess,
    descriptor: NativeEnvironment
): Promise<EnvironmentBinding> {
    const { id, cwd, url, bearer } = descriptor;
    const endpoint = URL.parse(url);
    if (
        !id.startsWith("main-") ||
        !v.is(v.pipe(v.string(), v.uuid()), id.slice(5)) ||
        !v.is(v.pipe(v.string(), v.uuid()), bearer) ||
        cwd !== "/workspace/repo" ||
        !endpoint?.port ||
        url !== `ws://127.0.0.1:${endpoint.port}/exec`
    )
        throw new Error("Invalid Main workspace registration.");
    await connection.request("environment/add", {
        environmentId: id,
        execServerUrl: url,
        authBearerToken: bearer,
        connectTimeoutMs: 10_000,
    });
    v.parse(
        v.object({
            cwd: v.literal(`file://${cwd}`),
            shell: v.object({ name: v.literal("bash") }),
        }),
        await connection.request("environment/info", { environmentId: id })
    );
    v.parse(
        v.object({ status: v.literal("ready") }),
        await connection.request("environment/status", { environmentId: id })
    );
    return { environmentId: id, cwd, runtimeWorkspaceRoots: [cwd] };
}

/** Check the app-server acknowledged the exact worktree or its read-only resume defaults.
 * @param bindings - Environment ids and roots returned by the pinned app-server.
 * @param controller - Empty local directory used for the read-only thread.
 * @param remote - Optional isolated worktree, registered in this process only.
 * @param resumed - Codex 0.172 reconstructs default scopes at resume before the explicit per-turn binding.
 */
export function assertThreadEnvironments(
    bindings: EnvironmentBinding[],
    controller: string,
    remote: EnvironmentBinding | undefined,
    resumed: boolean
) {
    const matches = (entry: EnvironmentBinding, id: string, cwd: string) =>
        entry.environmentId === id &&
        entry.cwd === cwd &&
        entry.runtimeWorkspaceRoots.length === 1 &&
        entry.runtimeWorkspaceRoots[0] === cwd;
    if (
        remote &&
        bindings.length === 1 &&
        matches(bindings[0]!, remote.environmentId, remote.cwd)
    )
        return;
    if (
        (!remote || resumed) &&
        bindings.length === (remote ? 2 : 1) &&
        bindings.some((entry) => matches(entry, "local", controller)) &&
        (!remote ||
            bindings.some((entry) => matches(entry, remote.environmentId, controller)))
    )
        return;
    throw new Error("Codex returned an unexpected thread environment.");
}
