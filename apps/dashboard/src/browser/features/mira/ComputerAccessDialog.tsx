import type { MiraRun } from "@homelab/contracts/mira";
import type {
    MiraComputerAccessRequest,
    MiraComputerAccessSummary,
} from "@homelab/contracts/miraComputers";
import {
    Badge,
    Button,
    ChoiceBar,
    ErrorNotice,
    FormField,
    LoadingState,
    Modal,
    Notice,
    readFailed,
    RetryNotice,
    Select,
    Switch,
    Timestamp,
} from "@homelab/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { AppWindow, Eye, Monitor, MonitorStop, MousePointer2, X } from "lucide-react";
import { useEffect, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { hasDesktopBridge, requestDesktop } from "./desktopClient";
import { modelEntry } from "./modelChoices";
import { accessStatusTone } from "./statusTone";
import { useChatModels } from "./useChatModels";
import { computerScopeLabel, type ComputerSharing } from "./useComputerAccess";
import { computerName, useComputers } from "./useComputers";

/**
 * Let the operator choose a connected PC and scope for this exact live manual run.
 * @returns A viewport-bounded shared form, effective status and an immediate stop control.
 */
export function ComputerAccessDialog({
    run,
    sharing,
    onClose,
}: {
    readonly run: MiraRun | null;
    readonly sharing: ComputerSharing;
    readonly onClose: () => void;
}) {
    const [choice, setChoice] = useState<string | null>(null);
    const [mode, setMode] = useState<"view" | "control">("view");
    const [scope, setScope] = useState<"window" | "displays">("window");
    const [keepOpen, setKeepOpen] = useState(true);
    const desktop = hasDesktopBridge();
    const cache = useQueryClient();
    const local = useQuery({
        queryKey: ["mira", "desktop"],
        queryFn: ({ signal }) => requestDesktop({ action: "state" }, signal),
        enabled: desktop,
        retry: false,
    });
    const { query: computers, fresh: currentList } = useComputers(5000);
    const {
        query: accessQuery,
        queryKey,
        access,
        fresh,
        stoppable,
        status,
        stop,
    } = sharing;
    // Only the open PC picker needs a clock for the paired devices' expiry.
    const [now, setNow] = useState(Date.now);
    useEffect(() => {
        const timer = setInterval(() => setNow(Date.now()), 1000);
        return () => clearInterval(timer);
    }, []);
    const request = useOperation((input: MiraComputerAccessRequest, signal) =>
        api.mira.computers.access.request.mutate(input, { signal })
    );
    const running =
        run?.state === "running" &&
        run.manual &&
        !run.cancelRequested &&
        !run.automationId &&
        !run.taskId;
    const choosing = running && !stoppable;
    const catalog = useChatModels(choosing);
    const modelId =
        run?.model ??
        catalog.data?.defaultModel ??
        catalog.data?.models.find((model) => model.isDefault)?.model;
    const supportsImages = Boolean(
        catalog.data?.fresh &&
        modelEntry(catalog.data.models, modelId)?.inputModalities.includes("image")
    );
    const failed = [computers, accessQuery, ...(choosing ? [catalog] : [])].find(
        (query) => readFailed(query)
    );
    const separateAccessError =
        computers.error &&
        accessQuery.error &&
        computers.error.message !== accessQuery.error.message;
    const inventory = computers.data ?? [];
    const pc = inventory.find((item) => item.id === access?.computerId);
    const pcName = pc && computerName(pc, inventory);
    const scopeLabel = computerScopeLabel(access?.scope);
    const connected = inventory.filter(
        (pc) => pc.state === "paired" && pc.connected && Date.parse(pc.expiresAt) > now
    );
    const eligible = connected.filter((pc) => pc.sharingCompatible);
    const onlyComputer = connected.length === 1 ? eligible[0] : undefined;
    const preferred = desktop
        ? eligible.find((pc) => pc.id === local.data?.computerId)
        : onlyComputer;
    // Keep the displayed target fixed if another PC connects while the dialog is open.
    if (currentList && choice === null && preferred)
        setChoice(`${preferred.id}:${preferred.version}`);
    const selected = eligible.find((pc) => `${pc.id}:${pc.version}` === choice);
    const ready =
        choosing &&
        !request.isPending &&
        supportsImages &&
        fresh &&
        currentList &&
        Boolean(selected);
    function share(clickedAt: number) {
        if (
            !ready ||
            !selected ||
            !run ||
            clickedAt - computers.dataUpdatedAt >= 10_000 ||
            Date.parse(selected.expiresAt) <= clickedAt
        )
            return;
        request.mutate(
            {
                computerId: selected.id,
                computerVersion: selected.version,
                runId: run.id,
                mode,
                scope,
                keepOpen,
            },
            {
                onSuccess: (accepted) => {
                    cache.setQueryData<MiraComputerAccessSummary[]>(
                        queryKey,
                        (prior = []) =>
                            prior.some((item) => item.id === accepted.id)
                                ? prior
                                : [accepted, ...prior]
                    );
                },
            }
        );
    }
    const showForm = choosing && currentList && supportsImages && eligible.length > 0;
    const pending = status === "Awaiting local approval";
    const badge = status === "Status unavailable" ? "Unknown" : status;
    return (
        <Modal
            title="Computer access"
            icon={Monitor}
            onClose={onClose}
            dismissible={!request.isPending && !stop.isPending}
            footer={
                stoppable ? (
                    <Button
                        variant="stop"
                        icon={stoppable.state === "pending" ? X : MonitorStop}
                        className="[&>svg]:fill-none"
                        fullWidth
                        busy={stop.isPending}
                        busyLabel="Stopping access…"
                        onClick={() => stop.mutate(stoppable.id)}
                    >
                        {stoppable.state === "pending" ? "Cancel request" : "Stop access"}
                    </Button>
                ) : (
                    showForm && (
                        <Button
                            fullWidth
                            busy={request.isPending}
                            disabled={!ready}
                            onClick={(event) =>
                                share(performance.timeOrigin + event.timeStamp)
                            }
                        >
                            Request access
                        </Button>
                    )
                )
            }
        >
            <div className="space-y-4">
                {stoppable ? (
                    <div aria-live="polite" className="space-y-3">
                        <div className="rounded-xl border border-primary-700 bg-surface-card p-3">
                            <div className="flex items-start gap-2">
                                <h3 className="min-w-0 text-base leading-snug font-semibold wrap-anywhere text-primary-50">
                                    {pcName ?? "Selected computer"}
                                </h3>
                                <Badge
                                    className="shrink-0 self-start"
                                    tone={accessStatusTone(status)}
                                >
                                    {pending ? "Pending" : badge}
                                </Badge>
                            </div>
                            <div className="mt-1.5 flex flex-wrap items-center gap-x-2 gap-y-1 text-sm text-primary-300">
                                <span>{scopeLabel}</span>
                                {pending && (
                                    <span>
                                        {stoppable.mode === "view"
                                            ? "· View only"
                                            : "· Control"}
                                    </span>
                                )}
                                {stoppable.keepOpen ? (
                                    <span>· This chat</span>
                                ) : (
                                    <span className="flex flex-wrap items-center gap-x-1">
                                        Ends by <Timestamp value={stoppable.expiresAt} />
                                    </span>
                                )}
                            </div>
                        </div>
                        {pending && (
                            <p className="text-sm text-primary-300">
                                {stoppable.scope
                                    ? "Review the request in the Windows app within one minute."
                                    : "Choose a window and approve on your PC within one minute."}
                            </p>
                        )}
                    </div>
                ) : (
                    !running && (
                        <Notice tone="neutral">
                            Ask Mira to help with your PC in this chat.
                        </Notice>
                    )
                )}
                {access && !stoppable && (
                    <div className="flex flex-wrap items-center gap-2 text-sm text-primary-400">
                        <span className="min-w-0 wrap-anywhere">
                            {pcName ?? "Last session"} · {scopeLabel}
                        </span>
                        <Badge
                            className="shrink-0 self-start"
                            tone={accessStatusTone(status)}
                        >
                            {status}
                        </Badge>
                    </div>
                )}
                {separateAccessError && (
                    <ErrorNotice error={accessQuery.error} source="Access status" />
                )}
                {failed ? (
                    <RetryNotice
                        query={failed}
                        source={separateAccessError ? "Computers" : undefined}
                        onRetry={() => {
                            void computers.refetch({ cancelRefetch: false });
                            if (run) void accessQuery.refetch({ cancelRefetch: false });
                            if (choosing) void catalog.refetch({ cancelRefetch: false });
                        }}
                    />
                ) : (
                    (computers.isPending ||
                        (run && accessQuery.isPending) ||
                        (choosing && catalog.isPending)) && (
                        <LoadingState label="Loading computer access…" />
                    )
                )}
                {choosing && catalog.isSuccess && !supportsImages && (
                    <Notice tone="warning">
                        Choose a model with image support in Chat settings.
                    </Notice>
                )}
                {choosing && computers.isSuccess && !currentList && (
                    <Notice tone="warning">Computer status is out of date.</Notice>
                )}
                {choosing && currentList && eligible.length === 0 && (
                    <Notice tone="neutral">
                        {connected.some((item) => item.platform === "win32")
                            ? "Update the Windows app to match the dashboard version."
                            : "Pair a PC in Settings and open the Windows app."}
                    </Notice>
                )}
                {showForm && (
                    <fieldset
                        className="@container/computer min-w-0 space-y-4"
                        disabled={request.isPending}
                    >
                        {connected.length === 1 && selected ? (
                            <div className="flex items-start gap-2">
                                <h3 className="min-w-0 text-base leading-snug font-semibold wrap-anywhere text-primary-50">
                                    {computerName(selected, inventory)}
                                </h3>
                                <Badge className="shrink-0 self-start" tone="positive">
                                    Connected
                                </Badge>
                            </div>
                        ) : (
                            <FormField label="Computer">
                                <Select
                                    label="Computer"
                                    value={
                                        selected
                                            ? `${selected.id}:${selected.version}`
                                            : ""
                                    }
                                    disabled={request.isPending}
                                    options={[
                                        { value: "", label: "Choose a computer" },
                                        ...eligible.map((pc) => ({
                                            value: `${pc.id}:${pc.version}`,
                                            label: computerName(pc, inventory),
                                        })),
                                    ]}
                                    onChange={setChoice}
                                />
                            </FormField>
                        )}
                        <div className="space-y-2 @max-[19rem]/computer:[&_svg]:hidden">
                            <ChoiceBar
                                label="Share"
                                size="field"
                                fullWidth
                                value={scope}
                                options={[
                                    {
                                        value: "window",
                                        label: "One window",
                                        icon: AppWindow,
                                    },
                                    {
                                        value: "displays",
                                        label: "All displays",
                                        icon: Monitor,
                                    },
                                ]}
                                onChange={setScope}
                            />
                            <ChoiceBar
                                label="Permission"
                                size="field"
                                fullWidth
                                value={mode}
                                options={[
                                    { value: "view", label: "View only", icon: Eye },
                                    {
                                        value: "control",
                                        label: "Control",
                                        icon: MousePointer2,
                                    },
                                ]}
                                onChange={setMode}
                            />
                        </div>
                        <Switch
                            label="Keep sharing between replies"
                            checked={keepOpen}
                            onChange={setKeepOpen}
                            description={
                                keepOpen
                                    ? undefined
                                    : "This reply only, up to five minutes."
                            }
                        />
                        <p className="text-sm leading-5 text-primary-300">
                            {scope === "window"
                                ? "Choose the window on your PC."
                                : "All apps and notifications will be visible."}{" "}
                            {mode === "view"
                                ? "Mira can point and highlight."
                                : "Control allows clicks and typing."}
                        </p>
                    </fieldset>
                )}
                {request.error && <ErrorNotice error={request.error} />}
                {stop.error && stop.variables === access?.id && (
                    <ErrorNotice error={stop.error} />
                )}
            </div>
        </Modal>
    );
}
