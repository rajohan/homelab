import { fileURLToPath } from "node:url";

import { buildIdentityWeb } from "./buildIdentityWeb";
import { buildWeb } from "./buildWeb";
import { startProcess } from "./development/process";
import { buildPreviewPrograms, previewProgram } from "./development/rustPreview";

/**
 * Start the requested development applications and forward shutdown signals.
 * @returns Completion after the child processes stop.
 */
export async function main(): Promise<void> {
    const requested = process.argv.slice(2);
    const apps = requested.length === 0 ? ["auth", "dashboard"] : requested;

    if (apps.some((app) => !["auth", "dashboard", "mira", "worker"].includes(app))) {
        throw new Error("Usage: npm run dev:services -- [auth|dashboard|mira|worker]");
    }

    const identityUi = fileURLToPath(new URL("../.cache/auth-ui", import.meta.url));
    await buildPreviewPrograms([
        ...(apps.includes("auth") ? (["homelab-auth"] as const) : []),
        ...(apps.some((app) => app !== "auth") ? (["homelab-backend"] as const) : []),
    ]);
    if (apps.includes("auth")) await buildIdentityWeb(identityUi);
    if (apps.includes("dashboard")) await buildWeb();
    const commands: Record<string, string> = { auth: "serve", dashboard: "web" };
    const children = apps.map((app) =>
        startProcess(
            previewProgram(app === "auth" ? "homelab-auth" : "homelab-backend"),
            [commands[app] ?? app],
            {
                env: {
                    ...process.env,
                    NODE_ENV: "development",
                    ...(app === "auth" ? { HOMELAB_AUTH_UI_DIR: identityUi } : {}),
                },
                stdio: "inherit",
            }
        )
    );

    function stop() {
        for (const child of children) {
            child.child.kill("SIGTERM");
        }
    }

    process.once("SIGINT", stop);
    process.once("SIGTERM", stop);

    const result = await Promise.race(children.map((child) => child.exited));
    stop();
    await Promise.all(children.map((child) => child.exited));
    process.exitCode = result;
}

if (import.meta.main) await main();
