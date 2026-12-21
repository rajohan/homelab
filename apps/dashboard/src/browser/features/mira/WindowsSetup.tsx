import type { MiraComputerSummary } from "@homelab/contracts/miraComputers";
import { ActionGroup, Button, ErrorNotice, Notice, SectionHeader } from "@homelab/ui";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { HardDrive, KeyRound, LaptopMinimal } from "lucide-react";

import { hasDesktopBridge, requestDesktop } from "./desktopClient";
import { stateKey, useDesktopState } from "./useDesktopState";

/** Offer independent, locally confirmed Windows actions. Only SSH requires pairing.
 * @param props - The current user's computers and whether their status is fresh.
 * @returns Setup controls and their native result in supported Windows clients.
 */
export function WindowsSetup({
    computers,
    fresh,
}: {
    computers: readonly MiraComputerSummary[];
    fresh: boolean;
}) {
    const client = useQueryClient();
    const desktop = useDesktopState();
    const action = useMutation({
        mutationFn: (
            input: { action: "setUpSsh"; computer: string } | { action: "connectNas" }
        ) => requestDesktop(input),
        onMutate: () => client.cancelQueries({ queryKey: stateKey, exact: true }),
        onSuccess: (state) => client.setQueryData(stateKey, state),
    });
    const current = desktop.data;
    if (!hasDesktopBridge() || !current?.setup) return null;
    const setup = current.setup;
    const pc =
        fresh &&
        computers.find(
            (c) => c.id === current.computerId && c.connected && c.sharingCompatible
        );
    const busy = !setup.available || action.isPending || !desktop.isSuccess;
    const resultTone = setup.failed ? "danger" : "positive";
    return (
        <section className="space-y-3 rounded-lg border border-primary-700 bg-surface-card p-4">
            <SectionHeader
                title="Windows setup"
                icon={LaptopMinimal}
                compactActions
                actions={
                    <ActionGroup>
                        <Button
                            size="sm"
                            variant="secondary"
                            icon={KeyRound}
                            disabled={busy || !pc || !current.canStop}
                            onClick={() =>
                                pc &&
                                action.mutate({ action: "setUpSsh", computer: pc.id })
                            }
                        >
                            Set up SSH
                        </Button>
                        <Button
                            size="sm"
                            variant="secondary"
                            icon={HardDrive}
                            disabled={busy}
                            onClick={() => action.mutate({ action: "connectNas" })}
                        >
                            Connect N:
                        </Button>
                    </ActionGroup>
                }
            />
            {action.error && <ErrorNotice error={action.error} />}
            {!action.error && desktop.isSuccess && setup.message && (
                <Notice tone={setup.running ? "neutral" : resultTone}>
                    {setup.message}
                </Notice>
            )}
            {!pc && !busy && !action.error && !setup.message && (
                <p className="text-sm text-primary-400">Connect this PC to set up SSH.</p>
            )}
        </section>
    );
}
