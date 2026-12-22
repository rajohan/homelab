import { LoadingState } from "@homelab/ui";
import {
    createRootRoute,
    createRoute,
    createRouter,
    lazyRouteComponent,
    notFound,
    SearchParamError,
} from "@tanstack/react-router";
import * as v from "valibot";

import { incidentLocation } from "./features/alerts/incidentLocation";
import { calendarLocation } from "./features/calendar/calendarLocation";
import { jobLocation } from "./features/jobs/jobLocation";
import { knowledgeLocation } from "./features/knowledge/location";
import { logLocation } from "./features/logs/logLocation";
import { restartLocation } from "./features/maintenance/restartLocation";
import { taskLocation } from "./features/mira/taskByNumber";
import {
    automationLocation,
    backupLocation,
    infrastructureLocation,
} from "./features/operations/inventoryLocation";
import { Shell } from "./layout/Shell";
import { NotFound } from "./pages/NotFound";
import { Overview } from "./pages/Overview";
import { RouteError } from "./pages/RouteError";

// Keep Overview in the shell. The two chat routes share one loaded component.
const ReportFromLocation = lazyRouteComponent(
    () => import("./features/mira/ReportFromLocation"),
    "ReportFromLocation"
);
const Alerts = lazyRouteComponent(() => import("./pages/Alerts"), "Alerts");
const Backups = lazyRouteComponent(() => import("./pages/Backups"), "Backups");
const Calendar = lazyRouteComponent(() => import("./pages/Calendar"), "Calendar");
const Files = lazyRouteComponent(() => import("./pages/Files"), "Files");
const Infrastructure = lazyRouteComponent(
    () => import("./pages/Infrastructure"),
    "Infrastructure"
);
const Jobs = lazyRouteComponent(() => import("./pages/Jobs"), "Jobs");
const Knowledge = lazyRouteComponent(() => import("./pages/Knowledge"), "Knowledge");
const Logs = lazyRouteComponent(() => import("./pages/Logs"), "Logs");
const Mail = lazyRouteComponent(() => import("./pages/Mail"), "Mail");
const Mira = lazyRouteComponent(() => import("./pages/Mira"), "Mira");
const MiraAutomations = lazyRouteComponent(
    () => import("./pages/MiraAutomations"),
    "MiraAutomations"
);
const Reports = lazyRouteComponent(() => import("./pages/Reports"), "Reports");
const Settings = lazyRouteComponent(() => import("./pages/Settings"), "Settings");
const Tasks = lazyRouteComponent(() => import("./pages/Tasks"), "Tasks");
const Terminal = lazyRouteComponent(() => import("./pages/Terminal"), "Terminal");
const Updates = lazyRouteComponent(() => import("./pages/Updates"), "Updates");

// Retrying an invalid URL repeats the same validation error. Keep the page
// unmounted until the operator chooses to open it without those parameters.
function linkedView<T extends v.GenericSchema<unknown, Record<string, unknown>>>(
    schema: T
) {
    return {
        validateSearch: (raw: Record<string, unknown>) => v.parse(schema, raw),
        onError(error: unknown) {
            if (error instanceof SearchParamError && v.isValiError(error.cause))
                notFound({ throw: true });
        },
        notFoundComponent: NotFound,
    };
}

/**
 * Build the dashboard route tree with shared layout and error handling.
 * @returns A configured dashboard router.
 */
export function createDashboardRouter() {
    const root = createRootRoute({
        component: Shell,
        notFoundComponent: NotFound,
    });
    const overview = createRoute({
        getParentRoute: () => root,
        path: "/",
        component: Overview,
    });
    const infrastructure = createRoute({
        getParentRoute: () => root,
        path: "/infrastructure",
        ...linkedView(infrastructureLocation),
        component: Infrastructure,
    });
    const reports = createRoute({
        getParentRoute: () => root,
        path: "/reports",
        component: Reports,
    });
    return createRouter({
        defaultErrorComponent: RouteError,
        defaultPendingComponent: LoadingState,
        defaultPendingMs: 200,
        defaultPendingMinMs: 0,
        routeTree: root.addChildren([
            createRoute({
                getParentRoute: () => root,
                path: "/mira",
                // The page resumes the last viewed chat unless a new one is asked for, which can
                // start in a channel or with an agent.
                validateSearch: (
                    raw
                ): {
                    new?: true;
                    channel?: string;
                    agent?: string;
                    context?: string;
                } => ({
                    ...(raw.new === true ? { new: true as const } : {}),
                    ...(raw.new === true &&
                    typeof raw.context === "string" &&
                    v.is(v.pipe(v.string(), v.uuid()), raw.context)
                        ? { context: raw.context }
                        : {}),
                    ...(typeof raw.channel === "string" ? { channel: raw.channel } : {}),
                    ...(typeof raw.agent === "string" ? { agent: raw.agent } : {}),
                }),
                component: Mira,
            }),
            createRoute({
                getParentRoute: () => root,
                path: "/mail",
                component: Mail,
            }),
            createRoute({
                getParentRoute: () => root,
                path: "/calendar",
                ...linkedView(calendarLocation),
                component: Calendar,
            }),
            createRoute({
                getParentRoute: () => root,
                path: "/tasks",
                ...linkedView(taskLocation),
                component: Tasks,
            }),
            createRoute({
                getParentRoute: () => root,
                path: "/files",
                component: Files,
            }),
            createRoute({
                getParentRoute: () => root,
                path: "/knowledge",
                ...linkedView(knowledgeLocation),
                component: Knowledge,
            }),
            reports.addChildren([
                createRoute({
                    getParentRoute: () => reports,
                    path: "$reportId",
                    component: ReportFromLocation,
                }),
            ]),
            createRoute({
                getParentRoute: () => root,
                path: "/mira-automations",
                ...linkedView(automationLocation),
                component: MiraAutomations,
            }),
            createRoute({
                getParentRoute: () => root,
                path: "/mira/$conversationId",
                // A link can reveal a message or pending request without performing any action.
                validateSearch: (
                    raw
                ): { settings?: boolean; message?: string; request?: string } => ({
                    ...(raw.settings === true ? { settings: true } : {}),
                    ...(typeof raw.message === "string" ? { message: raw.message } : {}),
                    ...(typeof raw.request === "string" &&
                    /^(?:proposal|action:[a-z]+):[0-9a-f-]{36}$/.test(raw.request)
                        ? { request: raw.request }
                        : {}),
                }),
                component: Mira,
            }),
            createRoute({
                getParentRoute: () => root,
                path: "/alerts",
                ...linkedView(incidentLocation),
                component: Alerts,
            }),
            createRoute({
                getParentRoute: () => root,
                path: "/backups",
                ...linkedView(backupLocation),
                component: Backups,
            }),
            createRoute({
                getParentRoute: () => root,
                path: "/terminal",
                component: Terminal,
            }),
            createRoute({
                getParentRoute: () => root,
                path: "/updates",
                ...linkedView(restartLocation),
                component: Updates,
            }),
            overview,
            infrastructure,
            createRoute({
                getParentRoute: () => root,
                path: "/jobs",
                ...linkedView(jobLocation),
                component: Jobs,
            }),
            createRoute({
                getParentRoute: () => root,
                path: "/logs",
                ...linkedView(logLocation),
                component: Logs,
            }),
            createRoute({
                getParentRoute: () => root,
                path: "/settings",
                component: Settings,
            }),
        ]),
    });
}

declare module "@tanstack/react-router" {
    interface Register {
        router: ReturnType<typeof createDashboardRouter>;
    }
}
