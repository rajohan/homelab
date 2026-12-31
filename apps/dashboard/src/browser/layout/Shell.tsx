import {
    IconButton,
    InspectorScope,
    InspectorTarget,
    MarkdownComponentsContext,
    type PopoverControl,
    trackVisualViewport,
    usesNativeTouchScroll,
} from "@homelab/ui";
import { Link, Outlet, useLocation } from "@tanstack/react-router";
import { Menu, PanelLeftClose, PanelLeftOpen } from "lucide-react";
import { useRef, useState } from "react";

import { JobActivity } from "../features/jobs/JobActivity";
import { JobActivityContext } from "../features/jobs/JobActivityContext";
import { MiraCompanion } from "../features/mira/call/MiraCompanion";
import { MarkdownDashboardLink } from "../features/mira/MarkdownDashboardLink";
import { MarkdownTaskScope } from "../features/mira/MarkdownTaskScope";
import { useUnreadTitle } from "../features/mira/useUnreadTitle";
import { NotificationCenter } from "../features/notifications/NotificationCenter";
import { QuickFind } from "../features/operator/QuickFind";
import { DetailScope } from "./DetailScope";
import { navigationSection } from "./navigation";
import { NavigationDrawer } from "./NavigationDrawer";
import { Sidebar } from "./Sidebar";
import { SkipToContent } from "./SkipToContent";

/**
 * Render responsive dashboard navigation and the active child route.
 * @returns The component's rendered content for its current state.
 */
export function Shell() {
    const location = useLocation();
    const [inspectors, setInspectors] = useState<HTMLDivElement | null>(null);
    useUnreadTitle();
    const chatWorkspace =
        location.pathname === "/mira" || location.pathname.startsWith("/mira/");
    const fillPage = location.pathname === "/tasks" || location.pathname === "/terminal";
    // The log list is the one scrolling region of its page.
    const logWorkspace = location.pathname === "/logs";
    const viewportWorkspace = chatWorkspace || logWorkspace;
    const nativeChat = chatWorkspace && usesNativeTouchScroll();
    const chatMode = nativeChat ? "native" : "visual";
    const [navigationPath, setNavigationPath] = useState<string>();
    const closeNavigation = () => setNavigationPath(undefined);
    const [compactNavigation, setCompactNavigation] = useState(() => {
        try {
            return localStorage.getItem("homelab.navigation.compact") === "true";
        } catch {
            return false;
        }
    });
    const toggleNavigation = () => {
        const next = !compactNavigation;
        setCompactNavigation(next);
        try {
            localStorage.setItem("homelab.navigation.compact", String(next));
        } catch {
            /* Navigation still works when browser storage is unavailable. */
        }
    };
    const activityControl = useRef<PopoverControl>(null);
    const revealActivity = () => {
        // Let the initiating confirmation close before moving focus to another panel.
        requestAnimationFrame(() => activityControl.current?.open());
    };
    const section = navigationSection(location.pathname);
    return (
        <JobActivityContext value={revealActivity}>
            <InspectorTarget value={inspectors}>
                <MarkdownComponentsContext
                    value={{ a: MarkdownDashboardLink, div: MarkdownTaskScope }}
                >
                    <InspectorScope
                        value={(children) => <DetailScope>{children}</DetailScope>}
                    >
                        <DetailScope>
                            <MiraCompanion
                                ref={nativeChat ? undefined : trackVisualViewport}
                                data-chat-workspace={chatWorkspace ? chatMode : undefined}
                                className={`${viewportWorkspace ? "viewport-workspace h-dvh overflow-hidden" : "document-page min-h-dvh"} flex w-screen bg-primary-950 text-primary-50`}
                            >
                                <SkipToContent />
                                <aside
                                    className={`fixed inset-y-0 left-0 hidden flex-col border-r border-primary-700 bg-primary-950 lg:flex ${compactNavigation ? "w-18" : "w-52"}`}
                                >
                                    <Sidebar compact={compactNavigation} />
                                </aside>
                                {navigationPath === location.pathname && (
                                    <NavigationDrawer
                                        label="Homelab navigation"
                                        onClose={closeNavigation}
                                    >
                                        <Sidebar
                                            onClose={closeNavigation}
                                            onNavigate={closeNavigation}
                                        />
                                    </NavigationDrawer>
                                )}
                                <div
                                    aria-hidden="true"
                                    className="shell-edge lg:hidden"
                                />
                                <div
                                    data-popup-bounds=""
                                    className={`flex min-w-0 flex-1 flex-col ${compactNavigation ? "lg:pl-18" : "lg:pl-52"} ${viewportWorkspace ? "h-full min-h-0" : "min-h-dvh"}`}
                                >
                                    <header className="h-shell-header sticky top-0 z-30 flex shrink-0 items-center justify-between gap-3 border-b border-primary-700 bg-primary-950/95 px-1 backdrop-blur-lg max-[22.5rem]:gap-1 sm:px-2 xl:px-3">
                                        <div className="flex min-w-0 items-center gap-3 max-[22.5rem]:gap-1">
                                            <IconButton
                                                icon={Menu}
                                                label="Open navigation menu"
                                                className="lg:hidden"
                                                onClick={() =>
                                                    setNavigationPath(location.pathname)
                                                }
                                            />
                                            <IconButton
                                                icon={
                                                    compactNavigation
                                                        ? PanelLeftOpen
                                                        : PanelLeftClose
                                                }
                                                label={
                                                    compactNavigation
                                                        ? "Expand navigation"
                                                        : "Collapse navigation"
                                                }
                                                className="hidden lg:inline-flex"
                                                aria-expanded={!compactNavigation}
                                                onClick={toggleNavigation}
                                            />
                                            <nav
                                                aria-label="Breadcrumb"
                                                className="min-w-0 text-sm font-medium"
                                            >
                                                <ol className="flex min-w-0 items-center gap-3">
                                                    <li className="hidden sm:block">
                                                        <Link
                                                            to="/"
                                                            className="rounded text-primary-400 hover:text-primary-50 focus-visible:outline-2 focus-visible:outline-accent-300"
                                                        >
                                                            Homelab
                                                        </Link>
                                                    </li>
                                                    <li
                                                        aria-hidden="true"
                                                        className="hidden text-primary-600 sm:block"
                                                    >
                                                        /
                                                    </li>
                                                    <li className="min-w-0">
                                                        {section ? (
                                                            <Link
                                                                to={section[0]}
                                                                className="block truncate rounded text-primary-100 hover:text-white focus-visible:outline-2 focus-visible:outline-accent-300"
                                                                aria-current="page"
                                                            >
                                                                {section[1]}
                                                            </Link>
                                                        ) : (
                                                            <span aria-current="page">
                                                                Page not found
                                                            </span>
                                                        )}
                                                    </li>
                                                </ol>
                                            </nav>
                                        </div>
                                        <div className="flex shrink-0 items-center gap-1">
                                            <QuickFind />
                                            <JobActivity controlRef={activityControl} />
                                            <NotificationCenter />
                                        </div>
                                    </header>
                                    <main
                                        id="main-content"
                                        tabIndex={-1}
                                        className={`flex min-h-0 min-w-0 flex-1 ${chatWorkspace ? "sm:[--chat-inset:0.75rem] xl:[--chat-inset:1.25rem]" : ""}`}
                                    >
                                        <div
                                            className={`workspace-primary mx-auto w-full min-w-0 flex-1 ${viewportWorkspace || fillPage ? "flex flex-col" : ""} ${chatWorkspace ? "min-h-0 overflow-hidden sm:p-(--chat-inset)" : "max-w-400 p-3.5 sm:p-5 xl:p-6"} ${logWorkspace ? "min-h-0 overflow-y-auto" : ""}`}
                                        >
                                            <Outlet />
                                        </div>
                                        <div
                                            className="inspection-area"
                                            ref={setInspectors}
                                        />
                                    </main>
                                    {!chatWorkspace && (
                                        <footer className="mx-auto w-full max-w-400 shrink-0 px-4 pt-2 pb-5 text-center text-xs text-primary-500 sm:px-5">
                                            Homelab Dashboard · Rajohan
                                        </footer>
                                    )}
                                </div>
                                <div aria-hidden="true" className="shell-edge" />
                            </MiraCompanion>
                        </DetailScope>
                    </InspectorScope>
                </MarkdownComponentsContext>
            </InspectorTarget>
        </JobActivityContext>
    );
}
