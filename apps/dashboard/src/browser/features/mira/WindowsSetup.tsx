import type { MiraComputerSummary } from "@homelab/contracts/miraComputers";
import { Button, ErrorNotice, Notice, SectionHeader } from "@homelab/ui";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
    HardDrive,
    KeyRound,
    LaptopMinimal,
    Plug,
    RefreshCw,
    ShieldCheck,
    UnlockKeyhole,
} from "lucide-react";

import { hasDesktopBridge, requestDesktop } from "./desktopClient";
import type { SshOffer } from "./sshAccess";
import { stateKey, useDesktopState } from "./useDesktopState";
import { WindowsSetupRow } from "./WindowsSetupRow";

/** Offer independent, locally confirmed Windows actions. Only SSH requires pairing.
 * @param props - The current user's computers and whether their status is fresh.
 * @returns Setup controls and their native result in supported Windows clients.
 */
export function WindowsSetup({
    computers,
    fresh,
    onReview,
}: {
    computers: readonly MiraComputerSummary[];
    fresh: boolean;
    onReview: (offer: SshOffer) => void;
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
    const check = current?.setupCheck;
    const pc =
        fresh &&
        computers.find(
            (c) => c.id === current?.computerId && c.connected && c.sharingCompatible
        );
    const connected = pc && current?.canStop ? pc.id : null;
    // Opening Computers or changing the pairing requests one check. Ordinary
    // desktop polling reads the cached result and never starts an SSH session.
    const inspection = useQuery({
        queryKey: ["mira", "inspectSetup", connected],
        queryFn: async ({ signal }) => {
            const reply = await requestDesktop({ action: "inspectSetup" }, signal);
            if (!signal.aborted) client.setQueryData(stateKey, reply);
            return true;
        },
        enabled:
            hasDesktopBridge() &&
            Boolean(check && current?.setup?.available && desktop.isSuccess),
        refetchOnWindowFocus: false,
        refetchOnReconnect: false,
        retry: false,
        gcTime: 0,
    });
    if (!hasDesktopBridge() || !current?.setup) return null;
    const setup = current.setup;
    const checking = Boolean(check?.checking || inspection.isFetching);
    const busy = !setup.available || action.isPending || !desktop.isSuccess;
    const report = desktop.isSuccess ? check?.report : null;
    const ready =
        connected && report?.computer === connected && report.ssh === "configured";
    const verified = report?.accessible.length ?? 0;
    const locked = report?.ssh === "locked";
    const error = action.error ?? inspection.error;
    const pending = checking ? "Checking" : "Not checked";
    const total = report?.checkedHosts?.length ?? 12;
    const checkCount =
        total > 0 ? `${verified} of ${total} verified` : "No hosts verified";
    const sshStatus = ready ? checkCount : pending;
    const proposal =
        ready && verified < 12 && connected && report?.fingerprint && report.offer
            ? {
                  computer: connected,
                  fingerprint: report.fingerprint,
                  offer: report.offer,
              }
            : null;
    const canAdd = ready && verified < 12 && report?.checkedHosts !== undefined;
    const setupLabel = canAdd ? "Add hosts" : "Set up SSH";
    const detail = canAdd ? sshStatus : undefined;
    let sshAction;
    if (proposal) {
        sshAction = {
            icon: ShieldCheck,
            label: "Review",
            disabled: busy || checking,
            run: () => onReview(proposal),
        };
    } else if (connected && (!check || report?.ssh === "missing" || locked || canAdd)) {
        sshAction = {
            icon: locked ? UnlockKeyhole : KeyRound,
            label: locked ? "Unlock key" : setupLabel,
            disabled: busy || checking,
            run: () => action.mutate({ action: "setUpSsh", computer: connected }),
        };
    }
    const resultTone = setup.failed ? "danger" : "positive";
    return (
        <section className="@container/pc-setup space-y-3 rounded-lg border border-primary-700 bg-surface-card p-4">
            <SectionHeader
                title="Windows setup"
                icon={LaptopMinimal}
                compactActions
                actions={
                    check && (
                        <Button
                            size="sm"
                            className="w-32 @max-[18rem]/pc-setup:w-full"
                            variant="secondary"
                            aria-label={
                                checking
                                    ? "Checking Windows setup"
                                    : "Check Windows setup"
                            }
                            aria-busy={checking}
                            disabled={busy || checking || !check.canRefresh}
                            onClick={() => {
                                action.reset();
                                void inspection.refetch();
                            }}
                        >
                            <RefreshCw
                                size={16}
                                aria-hidden="true"
                                className={
                                    checking ? "motion-safe:animate-spin" : undefined
                                }
                            />
                            Check
                        </Button>
                    )
                }
            />
            <div className="divide-y divide-primary-700 border-t border-primary-700">
                <WindowsSetupRow
                    icon={KeyRound}
                    title="SSH"
                    problem={connected ? report?.sshError : null}
                    status={connected ? sshStatus : "Disconnected"}
                    detail={proposal ? "Approval needed" : detail}
                    tone={ready ? (verified === 12 ? "positive" : "warning") : "neutral"}
                    action={sshAction}
                />
                <WindowsSetupRow
                    icon={HardDrive}
                    title="NAS drive"
                    problem={report?.driveError}
                    status={report?.mapped ? "N: connected" : pending}
                    tone={report?.mapped ? "positive" : "neutral"}
                    action={
                        !check || report?.mapped === false
                            ? {
                                  icon: Plug,
                                  label: "Connect N:",
                                  disabled: busy || checking,
                                  run: () => action.mutate({ action: "connectNas" }),
                              }
                            : undefined
                    }
                />
            </div>
            {error && <ErrorNotice error={error} />}
            {!error &&
                desktop.isSuccess &&
                setup.message &&
                (setup.running || setup.failed || !check) && (
                    <Notice tone={setup.running ? "neutral" : resultTone}>
                        {setup.message}
                    </Notice>
                )}
        </section>
    );
}
