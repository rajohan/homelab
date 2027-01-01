import type { ToolContracts } from "@homelab/contracts/generated/tools";
import type {
    MiraBrowserAccessSummary,
    MiraBrowserConsole,
    MiraBrowserFileRequest,
} from "@homelab/contracts/miraBrowser";
import { Button, ErrorNotice, IconButton, LoadingState } from "@homelab/ui";
import { IdentityError } from "@homelab/ui/identity/client";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Globe, MousePointer2, PanelRightClose } from "lucide-react";
import {
    type KeyboardEvent,
    type RefObject,
    useEffect,
    useEffectEvent,
    useRef,
    useState,
} from "react";

import { api, dashboardErrorStatus } from "../../api/client";
import { BrowserNavigation } from "../../browserControls/BrowserNavigation";
import { useOperation } from "../operations/useOperation";
import { BrowserAnnotator } from "./BrowserAnnotator";
import { useBrowserConsole } from "./browserConsole";
import { BrowserConsolePanel } from "./BrowserConsolePanel";
import { BrowserDeviceDownload } from "./BrowserDeviceDownload";
import { BrowserDownloadAccess } from "./BrowserDownloadAccess";
import { browserDownloadRecipient } from "./browserDownloadRecipient";
import { BrowserFileDialog } from "./BrowserFileDialog";
import { BrowserHostLabel } from "./BrowserHostLabel";
import { BrowserLiveView } from "./BrowserLiveView";
import { BrowserMenu } from "./BrowserMenu";
import { BrowserVerificationDialog } from "./BrowserVerificationDialog";
import {
    BrowserViewportControls,
    type ResizeWindowsViewport,
} from "./BrowserViewportControls";
import { DesktopBrowserConsoleFeed } from "./DesktopBrowserConsoleFeed";
import { DesktopBrowserLiveView } from "./DesktopBrowserLiveView";
import { onNativeBrowserEvent } from "./desktopClient";
import { useBrowserCommand } from "./useBrowserCommand";
import type { BrowserViewControls } from "./useBrowserViewControls";

/** Open the shared live browser, with exclusive takeover and explicit return to Mira.
 * @returns The browser's live tabs, navigation and display inside the authenticated chat.
 */
export function BrowserWorkspace({
    access,
    switchToPc,
    onClose,
    fitOnResize,
    focusOnOpen = true,
    takeBrowserLink,
    addToChat,
}: {
    readonly takeBrowserLink?: (() => string | null) | undefined;
    readonly access: MiraBrowserAccessSummary;
    readonly switchToPc: (
        offer: NonNullable<MiraBrowserConsole["switchToPc"]>
    ) => Promise<void>;
    readonly onClose: () => void;
    readonly focusOnOpen?: boolean;
    /** Hands a picture and its words to this chat's composer, where the chat has one. */
    readonly addToChat: ((file: File, note: string) => boolean) | null;
    readonly fitOnResize: RefObject<((finished: boolean) => void) | null>;
}) {
    const queries = useQueryClient();
    const pane = useRef<HTMLElement>(null);
    const address = useRef<HTMLInputElement>(null);
    const openingFrom = useRef<string | undefined>(undefined);
    const [viewControls, setViewControls] = useState<BrowserViewControls | null>(null);
    const [direct, setDirect] = useState(false);
    const [responsive, setResponsive] = useState(false);
    const [consoleOpen, setConsoleOpen] = useState(false);
    const pageConsole = useBrowserConsole();
    const resizeWindows = useRef<ResizeWindowsViewport | null>(null);
    const [lastNavigation, setLastNavigation] = useState(Number.NEGATIVE_INFINITY);
    const [fileChoice, setFileChoice] = useState<{
        kind: "upload" | "download";
        epoch: string;
    } | null>(null);
    const [lastClick, setLastClick] = useState<{
        epoch: string;
        request: MiraBrowserFileRequest;
    } | null>(null);
    const [closedRequest, setClosedRequest] = useState<string | null>(null);
    const [downloadAccess, setDownloadAccess] = useState<{
        epoch: string;
        origin: string | null;
    } | null>(null);
    const requestedFullscreen = useRef(false);
    const [fullscreen, setFullscreen] = useState(false);
    useEffect(() => {
        const changed = () => {
            const current =
                requestedFullscreen.current &&
                document.fullscreenElement === document.documentElement;
            requestedFullscreen.current = current;
            setFullscreen(current);
        };
        document.addEventListener("fullscreenchange", changed);
        return () => {
            document.removeEventListener("fullscreenchange", changed);
            if (
                requestedFullscreen.current &&
                document.fullscreenElement === document.documentElement
            )
                void document.exitFullscreen().catch(() => {});
        };
    }, []);
    const heading = useRef<HTMLHeadingElement>(null);
    const shouldFocus = useRef(focusOnOpen);
    useEffect(() => {
        if (!shouldFocus.current) return;
        const trigger = document.activeElement;
        heading.current?.focus({ preventScroll: true });
        return () => {
            if (trigger instanceof HTMLElement && trigger.isConnected)
                trigger.focus({ preventScroll: true });
        };
    }, []);
    const [now, setNow] = useState(Date.now);
    useEffect(() => {
        const timer = setInterval(() => setNow(Date.now()), 1000);
        return () => clearInterval(timer);
    }, []);
    useEffect(
        () => () => {
            queries.removeQueries({
                queryKey: ["operations", "mira", "browser-console", access.id],
            });
        },
        [access.id, queries]
    );
    const query = useQuery({
        queryKey: ["operations", "mira", "browser-console", access.id],
        queryFn: ({ signal }) =>
            api.mira.browser.console.query({ id: access.id }, { signal }),
        refetchInterval: () => (performance.now() - lastNavigation < 1000 ? 150 : 1000),
        refetchIntervalInBackground: true,
        retry: false,
        gcTime: 0,
    });
    const controlVerification = useRef<AbortController | null>(null);
    const observedEpoch = query.data?.epoch;
    useEffect(() => {
        const lifetime = new AbortController();
        controlVerification.current = lifetime;
        return () => {
            lifetime.abort();
            controlVerification.current = null;
        };
    }, [observedEpoch]);
    const transfer = useOperation(
        async (input: { epoch: string; controller: "mira" | "human" }, signal) => {
            try {
                await api.mira.browser.transfer.mutate(
                    { id: access.id, ...input },
                    { signal }
                );
            } finally {
                // A lost response can still mean that the server transferred control.
                await query.refetch();
            }
        },
        undefined,
        () => controlVerification.current?.signal
    );
    const command = useBrowserCommand();
    const stop = useOperation(
        async (id: string, signal) => {
            try {
                await api.mira.browser.stop.mutate({ id }, { signal });
            } catch (error) {
                await query.refetch();
                throw error;
            }
        },
        onClose,
        () => controlVerification.current?.signal
    );
    const state = query.data;
    const menuButton = useRef<HTMLButtonElement>(null);
    // The picture is frozen with the page it shows, before the drawing covers the view.
    const freeze = useMutation({
        mutationFn: async () => {
            const shown = state?.tabs?.items.find(
                (tab) => tab.id === state.tabs?.selectedId
            );
            if (!viewControls) throw new Error("The browser shows no picture.");
            return {
                picture: await viewControls.picture(),
                page: { url: shown?.url ?? null, title: shown?.title ?? "" },
            };
        },
    });
    const annotation = addToChat ? freeze.data : undefined;
    const closeAnnotation = () => {
        annotation?.picture.close();
        freeze.reset();
        menuButton.current?.focus({ preventScroll: true });
    };
    const actionError = [transfer.error, command.error, stop.error, freeze.error].find(
        (error) =>
            error && !(error instanceof IdentityError && error.code === "CANCELLED")
    );
    const fresh = !query.error && !query.isPending && now - query.dataUpdatedAt < 5000;
    const status = dashboardErrorStatus(query.error);
    // Console metadata and the display have independent authorization and lifetimes.
    const displayAvailable =
        !!state &&
        (!query.error ||
            (now - query.dataUpdatedAt < 15_000 &&
                (status === 502 ||
                    status === 503 ||
                    status === 504 ||
                    (!status && query.error.cause instanceof TypeError))));
    const busy =
        !fresh ||
        state?.busy ||
        transfer.isPending ||
        command.isPending ||
        stop.isPending;
    const human = state?.controller === "human";
    const control =
        displayAvailable &&
        human &&
        access.mode === "control" &&
        !transfer.isPending &&
        !stop.isPending;
    // The operator uses the browser while Mira works, on the server and on the PC.
    const interactive =
        control ||
        (displayAvailable &&
            !human &&
            Boolean(fresh) &&
            access.mode === "control" &&
            !transfer.isPending &&
            !stop.isPending);
    // Mira's own work does not hold back the operator's tabs and address bar.
    const blocked = human
        ? Boolean(busy)
        : !fresh || transfer.isPending || command.isPending || stop.isPending;
    const preview = fresh ? state?.preview : null;
    const send = (operation: ToolContracts["browser_command"]["input"]["operation"]) => {
        // Tabs, file transfers and the reading of the page that lists its file controls
        // run beside Mira's work.
        const beside =
            interactive &&
            !human &&
            (operation.method === "tabs" ||
                operation.method === "observe" ||
                operation.method === "upload" ||
                operation.method === "download");
        if (!state || (!beside && (!human || busy))) return;
        const commandId = crypto.randomUUID();
        const accepted = command.mutate({
            id: access.id,
            epoch: state.epoch,
            commandId,
            operation,
        });
        if (accepted && operation.method === "tabs") {
            setLastNavigation(performance.now());
            viewControls?.refreshPreview?.();
        }
        return accepted ? commandId : undefined;
    };
    const tabs = state?.tabs;
    // Use the same verified tab command as the address bar, once the browser is ready.
    const followLink = useEffectEvent(() => {
        const url = takeBrowserLink?.();
        if (url) send({ method: "tabs", input: { action: "open", url } });
    });
    const canOpen = Boolean(tabs && interactive && !blocked && !access.verification);
    useEffect(() => {
        if (!canOpen || !takeBrowserLink) return;
        // Let the tab strip mount first. Switching away cancels the pending click.
        const frame = requestAnimationFrame(followLink);
        return () => cancelAnimationFrame(frame);
    }, [canOpen, takeBrowserLink]);

    const currentAddress = tabs?.items.find((tab) => tab.id === tabs.selectedId)?.url;
    const currentSite =
        currentAddress &&
        URL.canParse(currentAddress) &&
        new URL(currentAddress).protocol === "https:"
            ? new URL(currentAddress).origin
            : null;
    // A file control or download link pressed in the page asks for a file, also while
    // Mira works.
    const reported = interactive ? state?.fileRequest : null;
    const incoming =
        reported &&
        (!reported.recipient || reported.recipient === browserDownloadRecipient())
            ? reported
            : null;
    if (
        incoming &&
        state &&
        (incoming.id !== lastClick?.request.id || state.epoch !== lastClick.epoch)
    ) {
        setLastClick({ epoch: state.epoch, request: incoming });
    }
    // Keep a submitted transfer's receipt open after the host consumes its target.
    const fileRequest =
        interactive &&
        lastClick &&
        lastClick.epoch === state?.epoch &&
        lastClick.request.id !== closedRequest
            ? lastClick.request
            : null;
    const fileKind =
        fileRequest?.kind ??
        (fileChoice?.epoch === state?.epoch ? fileChoice?.kind : undefined);
    const downloadToChat =
        fileRequest?.destination === "chat" ||
        (fileChoice?.epoch === state?.epoch && fileChoice?.kind === "download");
    const openFiles = (kind: "upload" | "download") => {
        if (!interactive || !state || blocked) return;
        if (fileRequest) setClosedRequest(fileRequest.id);
        setFileChoice({ epoch: state.epoch, kind });
        send({ method: "observe" });
    };
    const toggleFullscreen = () => {
        if (fullscreen) {
            void document.exitFullscreen().catch(() => {});
        } else {
            requestedFullscreen.current = true;
            void document.documentElement.requestFullscreen().catch(() => {
                requestedFullscreen.current = false;
            });
        }
    };
    const windows = state?.placement === "windows";
    useEffect(() => {
        if (!windows || !interactive) return;
        return onNativeBrowserEvent("focusAddress", () => {
            address.current?.focus({ preventScroll: true });
            address.current?.select();
        });
    }, [interactive, windows]);
    // Developer tools need a window, which only the browser on the PC has.
    const devtools =
        windows && interactive && !blocked && tabs
            ? (viewControls?.devtools ?? null)
            : null;
    const navigateWithKeys = (event: KeyboardEvent<HTMLElement>) => {
        // While the operator draws, no key is a command for the page.
        if (
            !tabs ||
            annotation ||
            event.defaultPrevented ||
            event.nativeEvent.isComposing
        )
            return;
        const key = event.key.toLowerCase();
        const modifier = event.ctrlKey || event.metaKey;
        if (
            (modifier && !event.altKey && key === "l") ||
            (!modifier && event.altKey && key === "d")
        ) {
            event.preventDefault();
            event.stopPropagation();
            address.current?.focus();
            address.current?.select();
            return;
        }
        if (!interactive || blocked) return;
        const tabId = tabs.selectedId;
        const tabAction = (
            input: Extract<
                ToolContracts["browser_command"]["input"]["operation"],
                { method: "tabs" }
            >["input"]
        ) => {
            event.preventDefault();
            event.stopPropagation();
            send({ method: "tabs", input });
        };
        if (
            modifier &&
            !event.altKey &&
            !event.shiftKey &&
            key === "t" &&
            tabs.items.length < 8
        ) {
            openingFrom.current = tabId;
            tabAction({ action: "open" });
        } else if (
            modifier &&
            !event.altKey &&
            !event.shiftKey &&
            key === "w" &&
            tabs.items.length > 1
        ) {
            tabAction({ action: "close", tabId });
        } else if (
            (modifier && !event.altKey && event.shiftKey && key === "r") ||
            (!event.altKey && modifier !== event.shiftKey && key === "f5")
        ) {
            // Ctrl+Shift+R, Ctrl+F5 and Shift+F5 load the page anew from the network.
            tabAction({ action: "refresh", tabId });
        } else if (
            (modifier && !event.altKey && key === "r") ||
            (!modifier && !event.altKey && !event.shiftKey && key === "f5")
        ) {
            tabAction({ action: "reload", tabId });
        } else if (
            !modifier &&
            !event.altKey &&
            !event.shiftKey &&
            key === "f12" &&
            devtools
        ) {
            event.preventDefault();
            event.stopPropagation();
            devtools();
        } else if (
            !modifier &&
            !event.altKey &&
            !event.shiftKey &&
            key === "f12" &&
            !windows
        ) {
            // The server browser has no window for developer tools: F12 shows its console.
            event.preventDefault();
            event.stopPropagation();
            setConsoleOpen((value) => !value);
        } else if (!modifier && event.altKey && key === "arrowleft" && tabs.canGoBack) {
            tabAction({ action: "back", tabId });
        } else if (
            !modifier &&
            event.altKey &&
            key === "arrowright" &&
            tabs.canGoForward
        ) {
            tabAction({ action: "forward", tabId });
        }
    };
    const sharedLabel = interactive
        ? "Mira is working. You can use the browser too."
        : "Mira has control";
    const ownerLabel = human ? "Mira is paused." : sharedLabel;
    const controllerLabel = fresh ? ownerLabel : "Checking connection";
    const hostLabel = state?.placement && (
        <BrowserHostLabel
            windows={windows}
            direct={windows && interactive && direct}
            offer={control && !busy ? state.switchToPc : undefined}
            onSwitch={switchToPc}
        />
    );
    const windowControls = (
        <>
            {access.state !== "held" && (
                <Button
                    icon={MousePointer2}
                    size="sm"
                    variant={human ? "secondary" : "primary"}
                    className="min-h-9 px-2.5 py-1 text-xs pointer-coarse:min-h-10"
                    title={controllerLabel}
                    disabled={Boolean(busy)}
                    busy={transfer.isPending}
                    onClick={() =>
                        state &&
                        transfer.mutate({
                            epoch: state.epoch,
                            controller: human ? "mira" : "human",
                        })
                    }
                >
                    {human ? "Resume Mira" : "Pause Mira"}
                </Button>
            )}
            <IconButton
                size="sm"
                icon={PanelRightClose}
                label="Close browser view and return to chat"
                className="size-9 min-h-9 pointer-coarse:size-10"
                onClick={onClose}
            />
        </>
    );
    const menu = (
        <BrowserMenu
            triggerRef={menuButton}
            view={viewControls}
            busy={Boolean(busy)}
            openOnPc={
                windows && interactive
                    ? { open: blocked ? null : (viewControls?.openOnPc ?? null) }
                    : null
            }
            annotate={
                interactive && addToChat
                    ? {
                          active: Boolean(annotation),
                          toggle:
                              viewControls && !freeze.isPending
                                  ? () => {
                                        if (annotation) closeAnnotation();
                                        else freeze.mutate();
                                    }
                                  : null,
                      }
                    : null
            }
            page={
                interactive && !blocked && tabs
                    ? (action) =>
                          send({
                              method: "tabs",
                              input: { action, tabId: tabs.selectedId },
                          })
                    : null
            }
            fullscreen={fullscreen}
            toggleFullscreen={document.fullscreenEnabled ? toggleFullscreen : null}
            files={interactive && !blocked ? openFiles : null}
            manageDownloads={
                state &&
                access.state !== "held" &&
                access.mode === "control" &&
                (currentSite || state.downloadOrigin)
                    ? () => setDownloadAccess({ epoch: state.epoch, origin: currentSite })
                    : null
            }
            windows={windows}
            responsive={
                tabs?.viewport && interactive
                    ? () => setResponsive((value) => !value)
                    : null
            }
            devtools={devtools}
            console={{
                open: consoleOpen,
                toggle: () => setConsoleOpen((value) => !value),
            }}
            stop={() => stop.mutate(access.id)}
        />
    );
    return (
        <aside
            ref={pane}
            aria-label="Browser workspace"
            onKeyDownCapture={navigateWithKeys}
            className={`flex min-h-0 min-w-0 flex-col bg-surface-panel ${fullscreen ? "fixed inset-0 z-40" : "flex-1"}`}
        >
            <h2 ref={heading} tabIndex={-1} className="sr-only">
                Browser
            </h2>
            <span className="sr-only">{controllerLabel}</span>
            {state && tabs ? (
                <BrowserNavigation
                    key={`navigation:${state.epoch}`}
                    tabs={tabs}
                    field={address}
                    onTabShown={(id) => {
                        if (openingFrom.current && openingFrom.current !== id) {
                            openingFrom.current = undefined;
                            requestAnimationFrame(() =>
                                address.current?.focus({ preventScroll: true })
                            );
                        }
                    }}
                    control={interactive}
                    busy={blocked}
                    pendingAction={command.pendingAction}
                    closingTab={command.closingTab}
                    onCommand={(input) => {
                        openingFrom.current =
                            input.action === "open" ? tabs.selectedId : undefined;
                        send({ method: "tabs", input });
                    }}
                    windowControls={windowControls}
                    hostLabel={hostLabel}
                    menu={menu}
                />
            ) : (
                <header className="flex min-h-12 shrink-0 items-center gap-1.5 border-b border-primary-700 bg-surface-heading px-2">
                    <Globe
                        size={16}
                        aria-hidden="true"
                        className="shrink-0 text-accent-300"
                    />
                    <span className="mr-auto text-sm font-medium">Browser</span>
                    {hostLabel}
                    {windowControls}
                    {menu}
                </header>
            )}
            {tabs?.viewport && state && (
                <BrowserViewportControls
                    key={`viewport:${state.epoch}`}
                    active={responsive}
                    control={interactive}
                    disabled={blocked}
                    current={tabs.viewport}
                    tabId={tabs.selectedId}
                    accessId={access.id}
                    windows={windows}
                    direct={direct}
                    pane={pane}
                    resizeWindows={resizeWindows}
                    fitOnResize={fitOnResize}
                    resizeServer={(viewport) =>
                        send({
                            method: "tabs",
                            input: {
                                action: "viewport",
                                tabId: tabs.selectedId,
                                viewport,
                            },
                        })
                    }
                    close={() => setResponsive(false)}
                />
            )}
            {query.error && !displayAvailable && <ErrorNotice error={query.error} />}
            {state &&
                interactive &&
                fileRequest?.kind === "download" &&
                !downloadToChat && (
                    <BrowserDeviceDownload
                        key={fileRequest.id}
                        accessId={access.id}
                        epoch={state.epoch}
                        request={fileRequest}
                        automatic={fileRequest.recipient === browserDownloadRecipient()}
                        onClose={() => setClosedRequest(fileRequest.id)}
                    />
                )}
            {actionError && <ErrorNotice error={actionError} />}
            {state && displayAvailable && (windows || state.placement === "server") ? (
                <div className="relative flex min-h-0 min-w-0 flex-1 flex-col">
                    {/* Under the drawing the view takes no input, so none reaches the page. */}
                    <div
                        inert={Boolean(annotation)}
                        className="flex min-h-0 min-w-0 flex-1 flex-col"
                    >
                        {windows ? (
                            <DesktopBrowserLiveView
                                key={access.id + state.epoch}
                                accessId={access.id}
                                epoch={state.epoch}
                                control={interactive}
                                onControlsChange={setViewControls}
                                onPresentationChange={setDirect}
                                resizeViewport={resizeWindows}
                                tabs={blocked ? null : (tabs ?? null)}
                                navigate={(input) => send({ method: "tabs", input })}
                            />
                        ) : (
                            <BrowserLiveView
                                key={access.id}
                                accessId={access.id}
                                epoch={state.epoch}
                                interactive={interactive}
                                tabs={blocked ? null : (tabs ?? null)}
                                navigate={(input) => send({ method: "tabs", input })}
                                onControlsChange={setViewControls}
                                onConsole={pageConsole.change}
                            />
                        )}
                    </div>
                    {annotation && addToChat && (
                        <BrowserAnnotator
                            picture={annotation.picture}
                            page={annotation.page}
                            addToChat={addToChat}
                            onClose={closeAnnotation}
                        />
                    )}
                </div>
            ) : (
                !query.error && <LoadingState label="Connecting to browser…" />
            )}
            {consoleOpen && state && displayAvailable && (
                <>
                    {windows && (
                        <DesktopBrowserConsoleFeed
                            key={access.id + state.epoch}
                            accessId={access.id}
                            epoch={state.epoch}
                            onLines={pageConsole.change}
                        />
                    )}
                    <BrowserConsolePanel
                        lines={pageConsole.lines}
                        onClear={() => pageConsole.change("clear")}
                        onClose={() => setConsoleOpen(false)}
                    />
                </>
            )}
            {state &&
                interactive &&
                fileKind &&
                (fileKind !== "download" || downloadToChat) && (
                    <BrowserFileDialog
                        key={fileRequest?.id ?? state.epoch + fileKind}
                        accessId={access.id}
                        epoch={state.epoch}
                        kind={fileKind}
                        request={fileRequest ?? null}
                        preview={preview ?? null}
                        now={now}
                        refreshing={command.pendingAction === "observe"}
                        disabled={Boolean(blocked)}
                        onCommand={send}
                        onClose={() => {
                            if (fileRequest) setClosedRequest(fileRequest.id);
                            setFileChoice(null);
                        }}
                    />
                )}
            {state?.verification && (
                <BrowserVerificationDialog
                    key={state.verification}
                    id={state.verification}
                />
            )}
            {state && downloadAccess?.epoch === state.epoch && (
                <BrowserDownloadAccess
                    id={access.id}
                    epoch={state.epoch}
                    origin={downloadAccess.origin}
                    allowed={state.downloadOrigin ?? null}
                    onClose={() => setDownloadAccess(null)}
                />
            )}
        </aside>
    );
}
