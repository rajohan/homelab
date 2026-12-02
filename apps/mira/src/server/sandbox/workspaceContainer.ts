import { type Duplex, type Readable, Transform, Writable } from "node:stream";
import { pipeline } from "node:stream/promises";

import {
    attachBrowserContainer,
    attachWorkspaceExec,
    browserDockerFrames,
} from "../browsing/attach";
import { type BrowserDockerRequest } from "../browsing/docker";
import { verifyBrowserEgress } from "../browsing/egress";
import type { LocalCodeBinding } from "./localBinding";
import { localCodeContainerSpec } from "./localContainer";
import { readWorkspaceSnapshotIssue } from "./workspaceSnapshotIssue";

const immutable = /^[a-f0-9]{64}$/;
const label = "io.homelab.mira.workspace-host";
const checkpoint = ["/usr/bin/python3", "-I", "/opt/homelab/workspace-checkpoint.py"];
const socketName = (binding: LocalCodeBinding) => `mira-workspace-${binding.hostId}`;

function engineId(value: unknown) {
    const id = (value as { Id?: unknown } | null)?.Id;
    if (typeof id !== "string" || !immutable.test(id))
        throw new Error("Missing workspace engine receipt.");
    return id;
}

interface Engine {
    socketPath: string;
    call: BrowserDockerRequest;
    binding: LocalCodeBinding;
}

/** Own one ephemeral, resource-limited guest; every command is a fixed argv selected by the trusted broker. */
export class WorkspaceContainer {
    private id?: string;
    private lifetime?: Duplex;
    private readonly engine: Engine;
    private readonly run: string;
    /** Bind a fixed Engine connection to one verified run; creation waits for explicit preparation.
     * @param engine - The trusted host's private Docker configuration.
     * @param run - The authenticated run ID used for ownership receipts.
     */
    constructor(engine: Engine, run: string) {
        this.engine = engine;
        this.run = run;
    }

    /** Create the non-root workspace, fetch its qualified public source, and detach all networks before model access.
     * @param revision - Original checkpoint commit or the initial public main ref.
     * @param signal - Live run cancellation and provisioning deadline.
     * @returns The exact installed revision, obtained from the fresh trusted checkout.
     */
    async prepare(revision: string, signal: AbortSignal) {
        const { call, binding, socketPath } = this.engine;
        const spec = localCodeContainerSpec(
            { socketPath, imageId: binding.imageId, egress: binding.egress },
            this.run
        );
        await verifyBrowserEgress(call, binding.egress);
        signal.throwIfAborted();
        const result = await call(
            "POST",
            `/containers/create?name=${socketName(binding)}`,
            {
                ...spec,
                WorkingDir: "/tmp",
                Entrypoint: ["/usr/bin/timeout"],
                // Docker closes stdin on broker disconnect. The guest exits and is
                // auto-removed even when the broker is killed before its finally runs.
                Cmd: [
                    "--signal=KILL",
                    "7200s",
                    "/usr/bin/python3",
                    "-I",
                    "-c",
                    "import sys; sys.stdin.buffer.read(1)",
                ],
                Labels: {
                    [label]: binding.hostId,
                    "io.homelab.mira.workspace-run": this.run,
                },
                Env: [
                    "HOME=/tmp",
                    "TMPDIR=/tmp",
                    "GIT_CONFIG_NOSYSTEM=1",
                    "GIT_CONFIG_GLOBAL=/dev/null",
                    "GIT_TERMINAL_PROMPT=0",
                    "CI=true",
                ],
                AttachStdout: false,
                HostConfig: {
                    ...spec.HostConfig,
                    AutoRemove: true,
                    Tmpfs: {
                        ...spec.HostConfig.Tmpfs,
                        "/workspace":
                            "rw,nosuid,nodev,exec,size=4g,mode=0700,uid=1000,gid=1000",
                    },
                },
            }
        );
        if (result.status !== 201)
            throw new Error("The private workspace slot is busy or unavailable.");
        this.id = engineId(result.body);
        signal.throwIfAborted();
        this.lifetime = await attachBrowserContainer(socketPath, this.id, signal);
        this.lifetime.on("error", () => {
            this.lifetime?.destroy();
        });
        const started = await call("POST", `/containers/${this.id}/start`);
        if (started.status !== 204) throw new Error("Workspace startup failed.");
        await verifyBrowserEgress(call, binding.egress, this.id);
        const proxy = "http://mira-egress:3128";
        const output = await this.collect(
            [...checkpoint, "bootstrap", revision],
            128,
            signal,
            [
                "https_proxy=" + proxy,
                "http_proxy=" + proxy,
                "HTTPS_PROXY=" + proxy,
                "HTTP_PROXY=" + proxy,
            ]
        );
        const commit = output.toString("utf8").trim();
        if (
            !/^[0-9a-f]{40}$/.test(commit) ||
            (revision !== "refs/heads/main" && revision !== commit)
        )
            throw new Error("Workspace checkout could not be verified.");
        const detached = await call(
            "POST",
            `/networks/${binding.egress.networkId}/disconnect`,
            {
                Container: this.id,
                Force: false,
            }
        );
        if (detached.status !== 200)
            throw new Error("Workspace network disconnect failed.");
        await this.verifyOffline();
        return commit;
    }

    /** Confirm the immutable guest still has no network endpoints before sending any operator or model input. */
    async verifyOffline(): Promise<void> {
        const reply = await this.engine.call("GET", `/containers/${this.id}/json`);
        const found = reply.body as {
            Id?: string;
            Image?: string;
            State?: { Running?: boolean };
            Config?: { Labels?: Record<string, string> };
            NetworkSettings?: { Networks?: Record<string, unknown> };
        } | null;
        const networks = found?.NetworkSettings?.Networks;
        if (
            reply.status !== 200 ||
            found?.Id !== this.id ||
            found?.Image !== this.engine.binding.imageId ||
            found?.Config?.Labels?.[label] !== this.engine.binding.hostId ||
            found?.Config?.Labels?.["io.homelab.mira.workspace-run"] !== this.run ||
            !found?.State?.Running ||
            !networks ||
            Object.keys(networks).length > 0
        )
            throw new Error("The workspace is no longer isolated.");
    }

    private async exec(
        argv: string[],
        signal: AbortSignal,
        stdin = false,
        environment: string[] = [],
        cwd = "/tmp"
    ) {
        signal.throwIfAborted();
        const { call, socketPath } = this.engine;
        const result = await call("POST", `/containers/${this.id}/exec`, {
            User: "bun",
            WorkingDir: cwd,
            Cmd: argv,
            Env: environment,
            AttachStdout: true,
            AttachStdin: stdin,
            AttachStderr: false,
            Tty: false,
            Privileged: false,
        });
        if (result.status !== 201) throw new Error("Workspace command creation failed.");
        const id = engineId(result.body);
        const stream = await attachWorkspaceExec(socketPath, id, signal);
        return { id, stream };
    }

    private async checkedCommand(
        argv: string[],
        signal: AbortSignal,
        output: Writable,
        input?: Readable,
        env: string[] = [],
        cwd = "/tmp"
    ) {
        const { id, stream } = await this.exec(argv, signal, Boolean(input), env, cwd);
        const decoder = browserDockerFrames((bytes) => demux.push(bytes));
        const demux = new Transform({
            transform(chunk: Buffer, _encoding, callback) {
                try {
                    decoder(chunk);
                    callback();
                } catch {
                    callback(new Error("Invalid workspace output."));
                }
            },
        });
        const stop = () => stream.destroy(new Error("Workspace command interrupted."));
        signal.addEventListener("abort", stop, { once: true });
        try {
            signal.throwIfAborted();
            const reading = pipeline(stream, demux, output, { signal });
            const writing = input
                ? pipeline(input, stream, { end: true, signal })
                : Promise.resolve();
            await Promise.all([reading, writing]);
            const receipt = await this.engine.call("GET", `/exec/${id}/json`);
            const exit = receipt.body as {
                Running?: boolean;
                ExitCode?: number;
                ContainerID?: string;
            } | null;
            if (
                receipt.status !== 200 ||
                exit?.Running !== false ||
                exit?.ExitCode !== 0 ||
                exit.ContainerID !== this.id
            )
                throw new Error("Workspace command did not complete.");
        } finally {
            signal.removeEventListener("abort", stop);
            stream.destroy();
        }
    }

    private async collect(
        argv: string[],
        limit: number,
        signal: AbortSignal,
        env: string[] = [],
        cwd = "/tmp"
    ) {
        const chunks: Buffer[] = [];
        let size = 0;
        await this.checkedCommand(
            argv,
            signal,
            new Writable({
                write(chunk: Buffer, _encoding, callback) {
                    size += chunk.length;
                    if (size > limit) {
                        callback(new Error("Workspace result is too large."));
                        return;
                    }
                    chunks.push(Buffer.from(chunk));
                    callback();
                },
            }),
            undefined,
            env,
            cwd
        );
        return Buffer.concat(chunks);
    }

    /** Restore one bounded, trusted-storage checkpoint inside the already offline sandbox.
     * @param input - Compressed archive kept for this account and conversation.
     * @param signal - Permanent startup cancellation.
     */
    async restore(input: Readable, signal: AbortSignal) {
        await this.checkedCommand(
            [...checkpoint, "restore"],
            signal,
            new Writable({
                write(_bytes, _encoding, cb) {
                    cb();
                },
            }),
            input
        );
    }

    /** Stream a complete checkpoint into a size-bounded writer; a failing archive never replaces the previous copy.
     * @param output - Broker-owned temporary file sink.
     * @param signal - Overall collection deadline.
     */
    async save(output: Writable, signal: AbortSignal) {
        await this.checkedCommand([...checkpoint, "save"], signal, output);
    }

    /** Start the upstream JSON-lines server in the offline checkout with no model or provider credentials.
     * @param signal - The live authorized run.
     * @returns Docker's multiplexed stdout and private stdin.
     */
    async connect(signal: AbortSignal): Promise<Duplex> {
        const command = await this.exec(
            ["/app/mira/runtime/codex", "exec-server", "--listen", "stdio://"],
            signal,
            true,
            [],
            "/workspace/repo"
        );
        return command.stream;
    }

    /** Collect a bounded Git edit plan relative to the caller's reviewed commit.
     * @param commit - Strict, full lowercase Git object ID.
     * @param signal - Live run and request deadline.
     * @returns Complete validated JSON text suitable for the private Mira tool.
     */
    async snapshot(commit: string, signal: AbortSignal) {
        if (!/^[0-9a-f]{40}$/.test(commit)) throw new Error("Invalid base revision.");
        const output = await this.collect(
            [
                "/usr/local/bin/bun",
                "--no-env-file",
                "/opt/homelab/workspace-snapshot.js",
                commit,
            ],
            1_048_577,
            signal,
            [],
            "/workspace/repo"
        );
        const text = new TextDecoder("utf-8", { fatal: true }).decode(output).trimEnd();
        const issue = readWorkspaceSnapshotIssue(JSON.parse(text));
        if (issue) throw issue;
        return text;
    }

    /** Release this immutable receipt even if authorization has just expired. */
    async close() {
        if (!this.id) return;
        try {
            const removed = await this.engine.call(
                "DELETE",
                `/containers/${this.id}?force=1&v=1`
            );
            if (![204, 404].includes(removed.status))
                throw new Error("Workspace cleanup could not be verified.");
        } finally {
            this.lifetime?.destroy();
        }
    }
}

/** Remove the previous host process's owned slot after a crash, before acquiring its private socket.
 * @param engine - Trusted host identity and local Docker transport.
 */
export async function recoverWorkspaceContainer(engine: Engine) {
    const reply = await engine.call(
        "GET",
        `/containers/${socketName(engine.binding)}/json`
    );
    if (reply.status === 404) return;
    const found = reply.body as {
        Id?: string;
        Config?: { Labels?: Record<string, string> };
        Name?: string;
    } | null;
    if (
        reply.status !== 200 ||
        !found ||
        found.Name !== "/" + socketName(engine.binding) ||
        found.Config?.Labels?.[label] !== engine.binding.hostId
    )
        throw new Error("Workspace slot ownership changed.");
    const removed = await engine.call(
        "DELETE",
        `/containers/${engineId(found)}?force=1&v=1`
    );
    if (![204, 404].includes(removed.status))
        throw new Error("Workspace recovery failed.");
}
