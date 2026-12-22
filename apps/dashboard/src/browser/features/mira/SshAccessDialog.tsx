import type { MiraComputerSummary } from "@homelab/contracts/miraComputers";
import {
    ActionGroup,
    Button,
    EmptyState,
    ErrorNotice,
    Modal,
    Notice,
    QueryStatus,
    Select,
} from "@homelab/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
    ArrowLeft,
    Check,
    ChevronRight,
    KeyRound,
    LaptopMinimal,
    ShieldCheck,
    ShieldOff,
    X,
} from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";

import { requiresStepUp } from "../../api/client";
import { useIdentityClient } from "../../identity/IdentityClientContext";
import { useOperation } from "../operations/useOperation";
import { requestDesktop } from "./desktopClient";
import {
    type ManagedKey,
    sameKey,
    sshAccess,
    sshHostName,
    type SshOffer,
    type SshRequest,
    verification,
} from "./sshAccess";
import { SshAccessResult, type SshOutcome } from "./SshAccessResult";
import { SshHostPicker } from "./SshHostPicker";
import { computerName } from "./useComputers";
import { stateKey, useDesktopState } from "./useDesktopState";

type Change = Exclude<SshRequest, { action: "inspect" }>;
type Verify = ManagedKey & { action: "verify" };

function device(key: ManagedKey, computers: readonly MiraComputerSummary[]) {
    const pc = computers.find((c) => c.id === key.computer);
    return pc ? computerName(pc, computers) : "Previous PC · " + key.computer.slice(-8);
}

/** Review a key from the local paired app, or revoke a managed key even after losing its PC.
 * @param props - Paired computer inventory, optional native request and dismissal callback.
 * @returns The host selector, explicit confirmation and per-host results in a single dialog.
 */
export function SshAccessDialog({
    computers,
    fresh,
    offer,
    onClose,
}: {
    computers: readonly MiraComputerSummary[];
    fresh: boolean;
    offer: SshOffer | null;
    onClose: () => void;
}) {
    const identity = useIdentityClient();
    const cache = useQueryClient();
    const desktop = useDesktopState();
    const current = desktop.isSuccess ? desktop.data.setupCheck?.report : null;
    const query = useQuery({
        queryKey: ["mira", "ssh-access", offer?.offer],
        queryFn: ({ signal }) =>
            identity.verifiedOperation(
                (session) =>
                    sshAccess({ action: "inspect" }, AbortSignal.any([signal, session])),
                requiresStepUp,
                signal
            ),
        retry: false,
        refetchOnWindowFocus: false,
        refetchOnReconnect: false,
        gcTime: 0,
    });
    const [picked, setPicked] = useState<ManagedKey>();
    const [selected, setSelected] = useState<string[]>([]);
    const [review, setReview] = useState<Change>();
    const inventory = query.data ?? [];
    const back = useRef<HTMLButtonElement>(null);
    const pending = useOperation(
        async (change: Change | Verify, signal): Promise<SshOutcome> => {
            // A previous grant can have completed after the PC disconnected. The
            // fresh inventory is enough to resume local verification without a write.
            const results =
                change.action === "verify"
                    ? inventory.filter((h) => h.keys.some((k) => sameKey(k, change)))
                    : await sshAccess(change, signal);
            const check = verification(current, change, results);
            const outcome: SshOutcome = {
                action: change.action,
                results,
                local: "other",
            };
            if (check) {
                try {
                    await cache.cancelQueries({ queryKey: stateKey, exact: true });
                    const reply = await requestDesktop(check);
                    cache.setQueryData(stateKey, reply);
                    outcome.local = reply.setupCheck?.checking
                        ? "requested"
                        : "unavailable";
                } catch {
                    outcome.local = "unavailable";
                }
            }
            return outcome;
        }
    );
    const busy = pending.isPending;
    const done = pending.data;
    useLayoutEffect(() => {
        if (!review && !done) return;
        back.current?.focus({ preventScroll: true });
        back.current
            ?.closest('[data-ui="dialog-panel"]')
            ?.querySelector('[data-ui="overlay-body"]')
            ?.scrollTo(0, 0);
    }, [review, done, pending.error]);
    const keys: ManagedKey[] = [];
    for (const host of inventory)
        for (const key of host.keys) {
            if (!keys.some((k) => sameKey(k, key))) keys.push(key);
        }
    const key = offer ?? picked ?? keys[0];
    const stale = Boolean(
        offer &&
        (!fresh ||
            !computers.some(
                (pc) => pc.id === offer.computer && pc.connected && pc.sharingCompatible
            ) ||
            current?.computer !== offer.computer ||
            current.fingerprint !== offer.fingerprint ||
            current.offer !== offer.offer)
    );
    const hosts = inventory.filter(
        (host) =>
            host.status === "ready" &&
            (offer || (key && host.keys.some((k) => sameKey(k, key))))
    );
    const unavailable = inventory.filter((h) => h.status !== "ready");
    const eligible = hosts
        .filter(
            (host) =>
                !offer ||
                (!host.keys.some((k) => sameKey(k, offer)) &&
                    !current?.accessible.includes(host.alias))
        )
        .map((h) => h.alias);
    const canVerify =
        key &&
        current?.computer === key.computer &&
        current.fingerprint === key.fingerprint &&
        current.checkedHosts &&
        hosts.some(
            (host) =>
                host.keys.some((k) => sameKey(k, key)) &&
                !current.accessible.includes(host.alias)
        );
    const changed =
        stale ||
        !query.isSuccess ||
        selected.length === 0 ||
        selected.some((alias) => !eligible.includes(alias));
    const labels = review?.hosts.map(sshHostName).join(", ");
    const containsRoot = review?.hosts.includes("ha");
    const dismiss =
        review && !done
            ? { icon: ArrowLeft, label: "Back" }
            : { icon: done ? Check : X, label: done ? "Done" : "Close" };
    return (
        <Modal
            title={offer ? "Grant SSH access" : "SSH access"}
            icon={KeyRound}
            onClose={onClose}
            dismissible={!busy}
            footer={
                <ActionGroup>
                    <Button
                        ref={back}
                        variant="secondary"
                        icon={dismiss.icon}
                        disabled={busy}
                        onClick={
                            review && !done
                                ? () => {
                                      setReview(undefined);
                                      pending.reset();
                                  }
                                : onClose
                        }
                    >
                        {dismiss.label}
                    </Button>
                    {key && !done && review && (
                        <Button
                            variant={offer ? "primary" : "danger"}
                            icon={offer ? ShieldCheck : ShieldOff}
                            disabled={changed || pending.isError}
                            busy={busy}
                            busyLabel="Checking hosts…"
                            onClick={() => pending.mutate(review)}
                        >
                            {offer ? "Grant access" : "Revoke access"}
                        </Button>
                    )}
                    {key && !done && !review && eligible.length > 0 && (
                        <Button
                            icon={ChevronRight}
                            disabled={changed || busy}
                            onClick={() =>
                                setReview(
                                    offer
                                        ? { action: "grant", ...offer, hosts: selected }
                                        : {
                                              action: "revoke",
                                              computer: key.computer,
                                              fingerprint: key.fingerprint,
                                              hosts: selected,
                                          }
                                )
                            }
                        >
                            {offer ? "Review" : "Review removal"}
                        </Button>
                    )}
                </ActionGroup>
            }
        >
            <div className="@container/ssh space-y-4 text-sm">
                <QueryStatus query={query} label="Checking SSH keys…" source="SSH keys" />
                {query.isSuccess && !done && unavailable.length > 0 && (
                    <Notice tone="warning">
                        Could not check{" "}
                        {unavailable.map((h) => sshHostName(h.alias)).join(", ")}. Access
                        there is unknown.
                    </Notice>
                )}
                {query.isSuccess && !key && (
                    <EmptyState
                        icon={KeyRound}
                        message={
                            unavailable.length > 0
                                ? "No managed keys on the hosts checked."
                                : "No SSH keys managed by Homelab. Existing keys set up separately stay on the hosts."
                        }
                    />
                )}
                {key && query.isSuccess && (
                    <>
                        <div className="space-y-2 rounded-lg border border-primary-700 bg-surface-card p-3">
                            {!offer && !review && keys.length > 1 ? (
                                <Select
                                    label="Computer and SSH key"
                                    icon={LaptopMinimal}
                                    value={key.fingerprint + key.computer}
                                    options={keys.map((k) => ({
                                        value: k.fingerprint + k.computer,
                                        label:
                                            device(k, computers) +
                                            " · " +
                                            k.fingerprint.slice(-8),
                                    }))}
                                    disabled={busy}
                                    onChange={(v) => {
                                        setPicked(
                                            keys.find(
                                                (k) => k.fingerprint + k.computer === v
                                            )
                                        );
                                        setSelected([]);
                                    }}
                                />
                            ) : (
                                <h3 className="flex items-start gap-2 font-semibold wrap-anywhere">
                                    <LaptopMinimal
                                        className="mt-0.5 shrink-0 text-primary-400"
                                        size={17}
                                        aria-hidden="true"
                                    />
                                    {device(key, computers)}
                                </h3>
                            )}
                            <code className="block text-xs leading-5 break-all text-primary-300">
                                {key.fingerprint}
                            </code>
                            {canVerify && !review && !done && (
                                <Button
                                    size="sm"
                                    variant="secondary"
                                    icon={ShieldCheck}
                                    busy={busy}
                                    busyLabel="Checking…"
                                    onClick={() =>
                                        pending.mutate({
                                            action: "verify",
                                            computer: key.computer,
                                            fingerprint: key.fingerprint,
                                        })
                                    }
                                >
                                    Verify sign-in
                                </Button>
                            )}
                        </div>
                        {done ? (
                            <SshAccessResult
                                outcome={done}
                                target={key}
                                current={current}
                                checking={Boolean(
                                    desktop.isSuccess && desktop.data.setupCheck?.checking
                                )}
                            />
                        ) : (
                            <>
                                {stale && (
                                    <Notice tone="warning">
                                        This PC or its request changed. Close the dialog
                                        and check Windows setup.
                                    </Notice>
                                )}
                                {review ? (
                                    <div className="space-y-3">
                                        <h3 className="font-semibold">
                                            {offer
                                                ? "Allow new SSH logins?"
                                                : "Block new SSH logins with this key?"}
                                        </h3>
                                        <p className="leading-6 text-primary-200">
                                            {labels}
                                        </p>
                                        <Notice tone="warning">
                                            {offer
                                                ? (containsRoot
                                                      ? "This includes root access to the Home Assistant SSH app."
                                                      : "The key will allow operator shell access.") +
                                                  " Access continues until revoked separately from pairing."
                                                : "Existing sessions and keys outside Homelab are unaffected."}
                                        </Notice>
                                    </div>
                                ) : (
                                    <SshHostPicker
                                        hosts={hosts}
                                        verified={current?.accessible ?? []}
                                        eligible={eligible}
                                        selected={selected}
                                        onChange={setSelected}
                                    />
                                )}
                                {pending.error && <ErrorNotice error={pending.error} />}
                            </>
                        )}
                    </>
                )}
            </div>
        </Modal>
    );
}
