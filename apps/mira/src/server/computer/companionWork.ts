import { RuntimeCleanupError } from "../runtime/rpcProcess";
import type { ComputerCompanion } from "./companion";
import { runDesktopBrowserDevice } from "./companionBrowser";
import { runComputerCommandLoop } from "./companionCommands";
import type { ComputerConsentHost } from "./companionConsent";
import { runComputerConsentLoop } from "./companionLifecycle";
import type { runComputerPresence } from "./companionPresence";

/**
 * Compose local consent and one-time commands inside each presence-owned connection generation.
 * @param options - Fixed private client, vault credential and trusted local host factory.
 * @returns Connection work that joins all native cleanup before presence may reconnect.
 */
export function computerConnectionWork(options: {
    companion: ComputerCompanion;
    credential: string;
    createHost: () => ComputerConsentHost;
    browserDirectory?: string;
}): NonNullable<Parameters<typeof runComputerPresence>[0]["connectionWork"]> {
    const { companion, credential, createHost } = options;
    return async ({ connectionId, signal }) => {
        const lifetime = new AbortController();
        const active = AbortSignal.any([signal, lifetime.signal]);
        const work = runComputerConsentLoop({
            companion,
            credential,
            createHost,
            connectionId,
            signal: active,
            runSession: (controller, stopped) =>
                runComputerCommandLoop({
                    companion,
                    credential,
                    controller,
                    signal: stopped,
                }),
        });
        if (!options.browserDirectory) return work;
        const browser = runDesktopBrowserDevice(
            companion,
            credential,
            connectionId,
            options.browserDirectory,
            active
        );
        // The optional browser may be absent on an older installation. Its normal
        // completion must not interrupt the existing computer connection.
        const finished = Promise.race([work, browser.then(() => work)]);
        await finished.catch(() => null);
        lifetime.abort();
        const results = await Promise.allSettled([work, browser]);
        const cleanup = results.find(
            (result) =>
                result.status === "rejected" &&
                result.reason instanceof RuntimeCleanupError
        );
        if (cleanup?.status === "rejected") throw cleanup.reason;
        await finished;
    };
}
