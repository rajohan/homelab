import {
    createRootRoute,
    createRoute,
    createRouter,
    notFound,
    SearchParamError,
} from "@tanstack/react-router";
import * as v from "valibot";

import { incidentLocation } from "./features/alerts/incidentLocation";
import { calendarLocation } from "./features/calendar/calendarLocation";
import { jobLocation } from "./features/jobs/jobLocation";
import { logLocation } from "./features/logs/logLocation";
import { restartLocation } from "./features/maintenance/restartLocation";
import { ReportFromLocation } from "./features/mira/ReportFromLocation";
import { taskLocation } from "./features/mira/taskByNumber";
import { Shell } from "./layout/Shell";
import { Alerts } from "./pages/Alerts";
import { Backups } from "./pages/Backups";
import { Calendar } from "./pages/Calendar";
import { Files } from "./pages/Files";
import { Infrastructure } from "./pages/Infrastructure";
import { Jobs } from "./pages/Jobs";
import { Logs } from "./pages/Logs";
import { Mira } from "./pages/Mira";
import { MiraAutomations } from "./pages/MiraAutomations";
import { NotFound } from "./pages/NotFound";
import { Overview } from "./pages/Overview";
import { Reports } from "./pages/Reports";
import { RouteError } from "./pages/RouteError";
import { Settings } from "./pages/Settings";
import { Tasks } from "./pages/Tasks";
import { Terminal } from "./pages/Terminal";
import { Updates } from "./pages/Updates";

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
        component: Infrastructure,
    });
    const reports = createRoute({
        getParentRoute: () => root,
        path: "/reports",
        component: Reports,
    });
    return createRouter({
        defaultErrorComponent: RouteError,
        routeTree: root.addChildren([
            createRoute({
                getParentRoute: () => root,
                path: "/mira",
                // The page resumes the last viewed chat unless a new one is asked for, which can
                // start in a channel or with an agent.
                validateSearch: (
                    raw
                ): { new?: true; channel?: string; agent?: string } => ({
                    ...(raw.new === true ? { new: true as const } : {}),
                    ...(typeof raw.channel === "string" ? { channel: raw.channel } : {}),
                    ...(typeof raw.agent === "string" ? { agent: raw.agent } : {}),
                }),
                component: Mira,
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
                component: MiraAutomations,
            }),
            createRoute({
                getParentRoute: () => root,
                path: "/mira/$conversationId",
                // A link can open the chat's settings or reveal one of its messages.
                validateSearch: (raw): { settings?: boolean; message?: string } => ({
                    ...(raw.settings === true ? { settings: true } : {}),
                    ...(typeof raw.message === "string" ? { message: raw.message } : {}),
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
