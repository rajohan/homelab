import { execFile } from "node:child_process";
import { once } from "node:events";
import { existsSync, type Stats, unwatchFile, watchFile } from "node:fs";
import {
    access,
    copyFile,
    mkdtemp,
    open,
    realpath,
    rm,
    rmdir,
    writeFile,
} from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import path from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

import postgres from "postgres";

import { startProcess } from "./process";

const windows = process.platform === "win32";
const nativeName = (name: string) => (windows ? `${name}.exe` : name);

type PreviewProgram = "homelab-auth" | "homelab-db" | "homelab-backend";
const programOverrides: Record<PreviewProgram, string | undefined> = {
    "homelab-auth": process.env.HOMELAB_PREVIEW_AUTH_BINARY,
    "homelab-db": process.env.HOMELAB_PREVIEW_DB_BINARY,
    "homelab-backend": process.env.HOMELAB_PREVIEW_RUST_BINARY,
};
const repositoryRoot = fileURLToPath(new URL("../../", import.meta.url));

/** Locate a preview executable in the workspace or at its explicitly supplied absolute path.
 * @param name - Cargo package and binary name.
 * @returns Absolute executable path.
 */
export function previewProgram(name: PreviewProgram) {
    const binary =
        programOverrides[name] ??
        path.join(repositoryRoot, "target/debug", nativeName(name));
    if (!path.isAbsolute(binary))
        throw new Error("Choose an absolute Rust executable path.");
    return binary;
}

/** Incrementally build the native programs a developer has not supplied separately.
 * @param programs - Binaries needed by this preview.
 */
export async function buildPreviewPrograms(programs: PreviewProgram[]) {
    const local = programs.filter((name) => !programOverrides[name]);
    if (local.length === 0) return;
    const child = startProcess(
        "cargo",
        [
            "build",
            "--locked",
            "--target-dir",
            "target",
            ...local.flatMap((name) => ["-p", name]),
        ],
        {
            cwd: repositoryRoot,
            stdio: ["ignore", "inherit", "inherit"],
        }
    );
    if ((await child.exited) !== 0) throw new Error("Rust development build failed.");
}

async function command(
    [binary, ...args]: [string, ...string[]],
    label: string,
    capture = false
) {
    try {
        if (capture) {
            const { stdout } = await promisify(execFile)(binary, args, {
                windowsHide: true,
            });
            return stdout;
        }
        // pg_ctl starts a persistent server. Do not give its descendants pipe handles
        // whose lifetime would keep the short-lived command waiting for EOF on Windows.
        const process = startProcess(binary, args, { stdio: "ignore" });
        if ((await process.exited) !== 0) throw new Error(label);
        return "";
    } catch {
        throw new Error(`Disposable preview ${label} failed.`);
    }
}

async function restrictAccess(target: string, directory = true) {
    // mkdtemp creates mode 0700 on POSIX. Windows requires an explicit private ACL.
    if (windows) {
        const who = await command(
            ["whoami", "/user", "/fo", "csv", "/nh"],
            "identity check",
            true
        );
        const sid = /S-1-(?:\d+-)+\d+/i.exec(who)?.[0];
        if (!sid) throw new Error("Could not identify the current Windows account.");
        const grant = directory ? "(OI)(CI)F" : "F";
        await command(
            [
                "icacls",
                target,
                "/inheritance:r",
                "/grant:r",
                `*${sid}:${grant}`,
                `*S-1-5-18:${grant}`,
            ],
            "private directory setup"
        );
    }
}

/**
 * Create a private working directory unique to the native preview.
 * @returns The shared files directory and cleanup for this run.
 */
export async function previewFiles() {
    const parent = await realpath(tmpdir());
    const dir = await mkdtemp(path.join(parent, "homelab-dev-files-"));
    const close = async () => {
        const actual = await realpath(dir);
        if (actual !== dir || path.dirname(actual) !== parent)
            throw new Error("Unexpected preview files directory.");
        await rm(actual, { recursive: true, force: true, maxRetries: 5 });
    };
    try {
        await restrictAccess(dir);
        return { dir, close };
    } catch (error) {
        await close();
        throw error;
    }
}

/**
 * Initialize an empty development database with the production baseline command.
 * @param component - Service whose schema will be created.
 * @param database - The newly created development database's connection URL.
 */
export async function initializeRustDatabase(
    component: "identity" | "dashboard",
    database: string
) {
    const binary = previewProgram("homelab-db");
    const child = startProcess(binary, [component, "init"], {
        env: {
            ...(windows ? { SystemRoot: process.env.SystemRoot } : {}),
            DATABASE_URL: database,
        },
        stdio: "ignore",
        windowsHide: true,
    });
    if ((await child.exited) !== 0)
        throw new Error(`Could not initialize the ${component} development schema.`);
}

/** Issue an ordinary scoped demo machine token into a private file for a local MCP client.
 * @param file - New absolute file under the operator's private preview directory.
 * @param issue - Mint a machine credential using the preview operator.
 * @param stop - Request orderly child, credential and temporary database cleanup.
 * @returns Cleanup that removes this launch's private file and stop marker.
 */
export async function issuePreviewToken(
    file: string,
    issue: () => Promise<string>,
    stop: () => void
) {
    if (!path.isAbsolute(file))
        throw new Error("Choose an absolute preview credential path.");
    const marker = `${file}.stop`;
    if (existsSync(marker)) throw new Error("Choose a fresh preview credential path.");
    const output = await open(file, "wx", 0o600);
    try {
        try {
            await restrictAccess(file, false);
            await output.writeFile(await issue(), "utf8");
        } finally {
            await output.close();
        }
    } catch (error) {
        await rm(file, { force: true });
        throw error;
    }
    const onMarker = (stat: Stats) => {
        if (stat.isFile()) stop();
    };
    watchFile(marker, { interval: 500, persistent: false }, onMarker);
    return async () => {
        unwatchFile(marker, onMarker);
        await Promise.all([rm(file, { force: true }), rm(marker, { force: true })]);
    };
}

/** Create a fresh, password-protected loopback cluster with the operator's development PostgreSQL binaries.
 * @param bin - Absolute directory containing initdb and pg_ctl.
 * @param password - Random per-preview PostgreSQL role password.
 * @returns Authentication database URL and cleanup for this cluster only.
 */
export async function startPortablePostgres(bin: string, password: string) {
    if (!path.isAbsolute(bin))
        throw new Error("--postgres-bin must be an absolute directory.");
    const pgctl = path.join(bin, nativeName("pg_ctl"));
    const init = path.join(bin, nativeName("initdb"));
    await Promise.all([access(pgctl), access(init)]);
    const temp = await realpath(tmpdir());
    const root = await mkdtemp(path.join(temp, "homelab-dev-pg-"));
    const data = path.join(root, "data");
    const pwfile = path.join(root, "init-password");
    const close = async () => {
        if (existsSync(path.join(data, "postmaster.pid"))) {
            await command(
                [pgctl, "-D", data, "-m", "fast", "-w", "-t", "30", "stop"],
                "database shutdown"
            );
        }
        const actual = await realpath(root);
        if (
            path.dirname(actual) !== temp ||
            !path.basename(actual).startsWith("homelab-dev-pg-")
        ) {
            throw new Error("Unexpected temporary database directory.");
        }
        await rm(actual, {
            recursive: true,
            force: true,
            maxRetries: 5,
            retryDelay: 200,
        });
    };
    try {
        await restrictAccess(root);
        await writeFile(pwfile, `${password}\n`, { flag: "wx", mode: 0o600 });
        try {
            await command(
                [
                    init,
                    "-D",
                    data,
                    "--auth=scram-sha-256",
                    "--encoding=UTF8",
                    "--locale=C",
                    "--username=homelab_dev",
                    `--pwfile=${pwfile}`,
                    "--no-instructions",
                ],
                "database initialization"
            );
        } finally {
            await rm(pwfile, { force: true });
        }
        const reservation = createServer();
        reservation.listen(0, "127.0.0.1");
        await once(reservation, "listening");
        const address = reservation.address();
        if (!address || typeof address === "string")
            throw new Error("Missing loopback port.");
        const port = address.port;
        await new Promise<void>((resolve, reject) =>
            reservation.close((error) => (error ? reject(error) : resolve()))
        );
        await command(
            [
                pgctl,
                "-D",
                data,
                "-l",
                path.join(root, "postgres.log"),
                "-w",
                "-t",
                "30",
                "-o",
                `-h 127.0.0.1 -p ${port} -c unix_socket_directories=`,
                "start",
            ],
            "database startup"
        );
        const url = new URL(`postgres://homelab_dev@127.0.0.1:${port}/postgres`);
        url.password = password;
        const sql = postgres(url.href);
        try {
            await sql`CREATE DATABASE homelab_auth_dev`;
        } finally {
            await sql.end();
        }
        url.pathname = "/homelab_auth_dev";
        return { url: url.href, close };
    } catch (error) {
        await close();
        throw error;
    }
}

/** Start a set of isolated development processes from one staged Rust binary.
 * @param name - Workspace crate producing the executable.
 * @param env - Only the configuration needed by this process.
 * @param commands - Foreground service, optionally followed by a worker using the same executable.
 * @param health - Local readiness endpoint of the foreground service.
 * @returns Cleanup for every process and this launcher's staging directory.
 */
export async function startRustServices(
    name: "homelab-auth" | "homelab-backend",
    env: Record<string, string>,
    commands: string[][],
    health: string
) {
    const binary = previewProgram(name);
    await access(binary);
    const staged = windows
        ? await mkdtemp(path.join(tmpdir(), "homelab-dev-rust-"))
        : null;
    const executable = staged ? path.join(staged, nativeName(name)) : binary;
    const unstage = async () => {
        if (staged) {
            await rm(executable, { force: true });
            await rmdir(staged);
        }
    };
    const spawn = (args: string[]) =>
        startProcess(executable, args, {
            env: {
                ...(windows ? { SystemRoot: process.env.SystemRoot } : {}),
                ...(name === "homelab-backend" && args[0] === "worker"
                    ? {
                          DATABASE_URL: env.DATABASE_URL,
                          HOMELAB_MIRA_FILES_DIR: env.HOMELAB_MIRA_FILES_DIR,
                      }
                    : env),
            },
            stdio: "ignore",
            windowsHide: true,
        });
    const children: ReturnType<typeof spawn>[] = [];
    const close = async () => {
        for (const child of children) {
            if (child.child.exitCode === null) child.child.kill();
        }
        await Promise.all(children.map((child) => child.exited));
        await unstage();
    };
    try {
        if (staged) {
            await restrictAccess(staged);
            await copyFile(binary, executable);
        }
        for (const args of commands) children.push(spawn(args));
        for (let attempt = 0; attempt < 100; attempt++) {
            if (children.some((child) => child.child.exitCode !== null)) break;
            const response = await fetch(health, {
                signal: AbortSignal.timeout(600),
            }).catch(() => null);
            if (response?.ok && children.every((child) => child.child.exitCode === null))
                return close;
            await sleep(100);
        }
        throw new Error(
            `${name} did not become ready. Check its build, database, web assets and loopback port.`
        );
    } catch (error) {
        await close();
        throw error;
    }
}
