import { generateKeyPairSync, randomBytes } from "node:crypto";
import { fileURLToPath } from "node:url";

import { SQL } from "bun";

import { buildIdentityWeb } from "./buildIdentityWeb";
import { buildWeb } from "./buildWeb";
import { startDevelopmentBrowserBridge } from "./devBrowser";
import {
    developmentTotpCode,
    seedPreviewIdentity,
    seedPreviewMachine,
    seedPreviewNotifications,
    startPreviewMail,
} from "./development/identityFixture";
import {
    buildPreviewPrograms,
    initializeRustDatabase,
    issuePreviewToken,
    previewFiles,
    startPortablePostgres,
    startRustServices,
} from "./development/rustPreview";

async function docker(...arguments_: string[]): Promise<string> {
    const child = Bun.spawn(["docker", ...arguments_], {
        stdin: "ignore",
        stdout: "pipe",
        stderr: "pipe",
    });
    const [output, errors, code] = await Promise.all([
        new Response(child.stdout).text(),
        new Response(child.stderr).text(),
        child.exited,
    ]);
    if (code !== 0) {
        // Docker errors can repeat environment arguments; never print them.
        void errors;
        throw new Error(
            "Disposable development database operation failed; check Docker availability."
        );
    }
    return output.trim();
}

/**
 * Run an isolated development identity environment with a disposable database.
 * @returns Completion after shutdown and cleanup of this run's owned resources.
 */
export async function main(): Promise<void> {
    const live = Bun.argv.includes("--live");
    const devicePort = Bun.argv
        .find((argument) => argument.startsWith("--computer-port="))
        ?.slice("--computer-port=".length);
    if (
        devicePort !== undefined &&
        (!/^[1-9]\d{0,4}$/.test(devicePort) ||
            Number(devicePort) < 1024 ||
            Number(devicePort) > 65_535)
    )
        throw new Error("--computer-port requires a valid private preview port.");
    const postgresBin = Bun.argv
        .find((argument) => argument.startsWith("--postgres-bin="))
        ?.slice("--postgres-bin=".length);
    const dashboardPort = Number(process.env.HOMELAB_PREVIEW_PORT ?? "3100");
    const maximumPort = 65_534;
    if (
        !Number.isInteger(dashboardPort) ||
        dashboardPort < 1024 ||
        dashboardPort > maximumPort
    )
        throw new Error(
            `The preview requires a loopback port between 1024 and ${maximumPort}.`
        );
    const browserHost = Bun.argv
        .find((argument) => argument.startsWith("--browser-host="))
        ?.slice("--browser-host=".length);
    if (
        browserHost !== undefined &&
        (!browserHost || dashboardPort !== 3100 || !Bun.argv.includes("--live"))
    )
        throw new Error(
            "Browser preview uses --live, ports 3100/3101/8400 and an explicit Docker bridge gateway."
        );
    let closeBrowserBridge: (() => Promise<void>) | undefined;
    const authPort = dashboardPort + 1;
    const dashboardOrigin = `http://localhost:${dashboardPort}`;
    const authOrigin = `http://localhost:${authPort}`;
    // Disposable developer identities only. No production environment is passed to Docker
    // or used as an identity source. Ctrl+C removes this run's exact temporary container.
    const container = `homelab-identity-dev-${crypto.randomUUID()}`;
    const password = randomBytes(32).toString("base64url");
    const encryptionKey = crypto.getRandomValues(new Uint8Array(32));
    const userId = crypto.randomUUID();
    let closeDatabase: (() => Promise<void>) | undefined;
    let clearToken: (() => Promise<void>) | undefined;
    let files: Awaited<ReturnType<typeof previewFiles>> | undefined;
    let closeRust: (() => Promise<void>) | undefined;
    let closeRustAuth: (() => Promise<void>) | undefined;
    let created = false;
    let mail: ReturnType<typeof startPreviewMail> | undefined;
    let stopRequested = false;
    let serverShutdownFailed: boolean;
    let requestStop: (() => void) | undefined;
    const stopped = new Promise<void>((resolve) => {
        requestStop = resolve;
    });
    const stop = () => {
        stopRequested = true;
        requestStop?.();
    };
    process.once("SIGINT", stop);
    process.once("SIGTERM", stop);

    async function prepareDatabase(url: string): Promise<void> {
        const db = new SQL(url, { max: 2, connectionTimeout: 5 });
        try {
            let ready = false;
            for (let attempt = 0; attempt < 30 && !stopRequested; attempt += 1) {
                try {
                    await db`select 1`;
                    ready = true;
                    break;
                } catch {
                    await Bun.sleep(300);
                }
            }
            if (!ready) throw new Error("Disposable database did not become ready");
            await initializeRustDatabase("identity", url);
            await seedPreviewIdentity(db, userId, encryptionKey);
            await db`CREATE DATABASE homelab_dashboard_dev`;
        } finally {
            await db.close();
        }
    }

    try {
        await buildPreviewPrograms(["homelab-auth", "homelab-db", "homelab-backend"]);
        if (!process.env.HOMELAB_DASHBOARD_WEB_DIST) await buildWeb();
        let databaseUrl: string;
        if (postgresBin === undefined) {
            await docker(
                "run",
                "--detach",
                "--rm",
                "--name",
                container,
                "--label",
                "homelab.purpose=identity-development",
                "--publish",
                "127.0.0.1::5432",
                "--tmpfs",
                "/var/lib/postgresql:rw,size=536870912",
                "--env",
                "POSTGRES_USER=homelab_dev",
                "--env",
                `POSTGRES_PASSWORD=${password}`,
                "--env",
                "POSTGRES_DB=homelab_auth_dev",
                "postgres:18"
            );
            created = true;
            const binding = await docker("port", container, "5432/tcp");
            if (!/^127\.0\.0\.1:\d+$/.test(binding))
                throw new Error("Expected loopback-only database");
            databaseUrl = `postgres://homelab_dev:${password}@${binding}/homelab_auth_dev`;
        } else {
            const portable = await startPortablePostgres(postgresBin, password);
            closeDatabase = portable.close;
            databaseUrl = portable.url;
        }
        await prepareDatabase(databaseUrl);
        const dashboardUrl = new URL(databaseUrl);
        dashboardUrl.pathname = "/homelab_dashboard_dev";
        await initializeRustDatabase("dashboard", dashboardUrl.href);
        const db = new SQL(dashboardUrl.href);
        try {
            if (process.env.HOMELAB_PREVIEW_MCP_TOKEN_FILE) {
                clearToken = await issuePreviewToken(
                    process.env.HOMELAB_PREVIEW_MCP_TOKEN_FILE,
                    () => seedPreviewMachine(db, userId),
                    stop
                );
            }
            await seedPreviewNotifications(db);
            if (devicePort)
                await db`INSERT INTO mira_switches(owner,key,enabled) VALUES(${userId},'computer:browser',true)`;
        } finally {
            await db.close();
        }
        if (!stopRequested) {
            const clientSecret = randomBytes(32).toString("base64url");
            const { privateKey } = generateKeyPairSync("rsa", { modulusLength: 3072 });
            const environment = {
                NODE_ENV: "development",
                HOMELAB_AUTH_DEVELOPMENT: "true",
                HOMELAB_AUTH_ISSUER: authOrigin,
                HOMELAB_AUTH_DASHBOARD_ORIGIN: dashboardOrigin,
                HOMELAB_AUTH_RP_ID: "localhost",
                HOMELAB_AUTH_DATABASE_URL: databaseUrl,
                HOMELAB_AUTH_ENCRYPTION_KEY:
                    Buffer.from(encryptionKey).toString("base64"),
                HOMELAB_AUTH_COOKIE_KEY: randomBytes(32).toString("base64url"),
                HOMELAB_AUTH_PROXY_KEY: randomBytes(32).toString("base64url"),
                HOMELAB_AUTH_JWKS: JSON.stringify({
                    keys: [
                        {
                            ...privateKey.export({ format: "jwk" }),
                            kid: crypto.randomUUID(),
                            alg: "RS256",
                            use: "sig",
                        },
                    ],
                }),
                HOMELAB_AUTH_CLIENTS: JSON.stringify([
                    {
                        client_id: "dashboard",
                        client_secret: clientSecret,
                        client_name: "Development dashboard",
                        redirect_uris: [dashboardOrigin + "/auth/callback"],
                        token_endpoint_auth_method: "client_secret_post",
                    },
                ]),
                HOMELAB_AUTH_DASHBOARD_CLIENT_ID: "dashboard",
                HOMELAB_AUTH_EMAIL_FROM: "Development <noreply@example.test>",
                HOMELAB_DASHBOARD_AUTH_DEVELOPMENT: "true",
                HOMELAB_DASHBOARD_AUTH_ISSUER: authOrigin,
                HOMELAB_DASHBOARD_ORIGIN: dashboardOrigin,
                HOMELAB_DASHBOARD_OIDC_CLIENT_ID: "dashboard",
                HOMELAB_DASHBOARD_OIDC_CLIENT_SECRET: clientSecret,
                HOMELAB_DASHBOARD_SESSION_KEY: Buffer.from(
                    crypto.getRandomValues(new Uint8Array(32))
                ).toString("base64"),
            };
            const uiDir = fileURLToPath(new URL("../.cache/auth-ui", import.meta.url));
            await buildIdentityWeb(uiDir);
            const forService = (prefix: string) =>
                Object.fromEntries(
                    Object.entries(environment).filter(
                        ([name]) => name.startsWith(prefix) || name === "NODE_ENV"
                    )
                );
            mail = startPreviewMail();
            closeRustAuth = await startRustServices(
                "homelab-auth",
                {
                    ...forService("HOMELAB_AUTH_"),
                    HOMELAB_AUTH_PORT: String(authPort),
                    HOMELAB_AUTH_UI_DIR: uiDir,
                    HOMELAB_AUTH_DEVELOPMENT_MAIL_ORIGIN: mail.url.origin,
                },
                [["serve"]],
                `${authOrigin}/health/ready`
            );
            files = await previewFiles();
            closeRust = await startRustServices(
                "homelab-backend",
                {
                    ...forService("HOMELAB_DASHBOARD_"),
                    DATABASE_URL: dashboardUrl.href,
                    HOMELAB_MIRA_FILES_DIR: files.dir,
                    HOMELAB_DASHBOARD_PORT: String(dashboardPort),
                    ...(live ? { HOMELAB_PREVIEW_IMPECCABLE: "true" } : {}),
                    ...(devicePort
                        ? {
                              HOMELAB_MIRA_COMPUTER_HOST: "127.0.0.1",
                              HOMELAB_MIRA_COMPUTER_PORT: devicePort,
                          }
                        : {}),
                    ...(process.env.HOMELAB_DASHBOARD_WEB_DIST
                        ? {
                              HOMELAB_DASHBOARD_WEB_DIST:
                                  process.env.HOMELAB_DASHBOARD_WEB_DIST,
                          }
                        : {}),
                },
                [["web"], ["worker"]],
                `${dashboardOrigin}/health/live`
            );
            if (browserHost)
                closeBrowserBridge = await startDevelopmentBrowserBridge(browserHost);
            console.info(
                `Disposable identity and operations preview: ${dashboardOrigin}`
            );
            console.info("Synthetic account: developer / Development-only-password-123!");
            console.info(
                "Preview authenticator code: bun --no-env-file scripts/devIdentity.ts --code"
            );
            console.info(
                "Use synthetic data only. Ctrl+C removes the temporary database and identities."
            );
            await stopped;
        }
    } finally {
        const servers = await Promise.allSettled([
            closeBrowserBridge?.(),
            mail?.stop(true),
            closeRust?.(),
            closeRustAuth?.(),
            clearToken?.(),
        ]);
        serverShutdownFailed = servers.some((result) => result.status === "rejected");
        try {
            await files?.close();
        } finally {
            await closeDatabase?.();
            if (created) await docker("stop", "--time", "5", container);
        }
    }
    if (serverShutdownFailed)
        throw new Error("Development server shutdown failed after resource cleanup");
}

if (import.meta.main) {
    if (Bun.argv.includes("--code")) console.info(developmentTotpCode());
    else await main();
}
