import type { MiraAutomation, MiraSchedule, MiraSwitch } from "@homelab/contracts/mira";
import { describeSchedule } from "@homelab/contracts/operations";
import { formatDateTime } from "@homelab/ui";
import {
    AlarmClockCheck,
    AppWindow,
    ArchiveX,
    BookOpenCheck,
    CalendarCheck,
    CalendarClock,
    CircleAlert,
    Clock,
    CloudCheck,
    FileDiff,
    HardDrive,
    ListX,
    Mail,
    MessageCircle,
    Repeat,
    ShieldAlert,
    SquareCheck,
} from "lucide-react";

export type EventSchedule = Extract<MiraSchedule, { kind: "event" }>;
export type Rule = NonNullable<EventSchedule["conditions"]>;

type MailScope = MiraAutomation["mailScope"];
export const mailLabels: Record<MailScope, string> = {
    none: "No access",
    counts: "Counts only",
    message: "Triggering message",
    thread: "Received thread",
    inbox: "Inbox",
};

/** Limit the editor to the scopes supported by this schedule.
 * @param kind Work assigned to the lead.
 * @param schedule Current trigger, which determines whether there can be a source message.
 * @returns Available scopes and the default for a new schedule.
 */
export function scheduleMail(kind: MiraAutomation["kind"], schedule: MiraSchedule) {
    const incoming = schedule.kind === "event" && schedule.event === "agentmail";
    const options: MailScope[] = ["none"];
    let initial: MailScope = "none";
    if (kind !== "improvement") {
        options.push("counts");
        if (kind === "brief") initial = "counts";
        else {
            if (incoming) {
                options.push("message", "thread");
                initial = "message";
            }
            options.push("inbox");
        }
    }
    return { initial, options };
}

export const operationsEvents = {
    incident_opened: {
        label: "Incident opened",
        icon: CircleAlert,
        sample: "Monitoring opens an active incident.",
        destination: "/alerts#incidents",
        area: "Incidents",
        example: "Sentinel",
    },
    incident_resolved: {
        label: "Incident resolved",
        icon: AlarmClockCheck,
        sample: "Monitoring records a resolution.",
        destination: "/alerts#resolved",
        area: "Resolved incidents",
        example: "Main",
    },
    job_failed: {
        label: "Job failed",
        icon: ListX,
        sample: "A worker job fails or times out.",
        destination: "/jobs#history",
        area: "Job history",
        example: "updates.check",
    },
    application_unhealthy: {
        label: "Application unhealthy",
        icon: AppWindow,
        sample: "A fresh check reports an unhealthy application.",
        destination: "/infrastructure#applications",
        area: "Applications",
        example: "Jackett",
    },
    backup_failed: {
        label: "Backup failed",
        icon: ArchiveX,
        sample: "A monitored backup reports a failure.",
        destination: "/backups",
        area: "Backups",
        example: "Main",
    },
    security_update: {
        label: "Security update available",
        icon: ShieldAlert,
        sample: "A current inventory has available security updates.",
        destination: "/updates#software",
        area: "Software inventory",
        example: "Main",
    },
    storage_threshold: {
        label: "Storage threshold reached",
        icon: HardDrive,
        sample: "A filesystem or Proxmox storage reaches the usage threshold.",
        destination: "/infrastructure#storage",
        area: "Storage",
        example: "PVE",
    },
    configuration_drift: {
        label: "Configuration drift",
        icon: FileDiff,
        sample: "A fresh check reports differences from the release.",
        destination: "/updates#configuration",
        area: "Configuration",
        example: "NAS",
    },
};
export type Investigation = keyof typeof operationsEvents;

/** Recognize a supported event before opening a scoped editor.
 * @param event - Trigger key from the schedule or dashboard location.
 * @returns Whether this event supports read-only operational conditions. */
export function isInvestigation(event: string): event is Investigation {
    return Object.hasOwn(operationsEvents, event);
}

/** Set defaults for a new read-only investigation, independent of existing triggers.
 * @param event - The operational event selected by the operator.
 * @returns An editable condition with no resource restriction. */
export function investigation(event: Investigation): EventSchedule {
    return {
        kind: "event",
        event,
        conditions: {
            target: "",
            minimumSeverity: event.startsWith("incident_") ? "warning" : null,
            thresholdPercent: event === "storage_threshold" ? 85 : null,
            delayMinutes: event === "application_unhealthy" ? 2 : 0,
            cooldownMinutes: 15,
        },
    };
}
export const severities = [
    { value: "info", label: "Info" },
    { value: "warning", label: "Warning" },
    { value: "error", label: "Error" },
] as const;

export const automationEvents = {
    ...operationsEvents,
    agentmail: {
        label: "AgentMail message",
        icon: Mail,
        sample: "A new message arrives in the connected inbox.",
    },
    documentation_approved: {
        label: "Approved documentation",
        icon: BookOpenCheck,
        sample: "You approved a verified Knowledge edit for a draft pull request.",
    },
    cloudflare_changed: {
        label: "Cloudflare ranges changed",
        icon: CloudCheck,
        sample: "The daily Cloudflare check confirms a change to the Edge IP ranges.",
    },
    task_due: {
        label: "Task due",
        icon: Clock,
        sample: "An open task reaches its current due time.",
    },
    task_changed: {
        label: "Task created or changed",
        icon: SquareCheck,
        sample: "After five seconds, the latest operator change to an idle task is assessed.",
    },
    chat_idle: {
        label: "Conversation gone quiet",
        icon: MessageCircle,
        sample: "An idle conversation shares its history and memory, with at least three new user messages and 15 minutes of quiet.",
    },
};

function trigger(schedule: MiraSchedule) {
    if (schedule.kind === "event") return automationEvents[schedule.event];
    if (schedule.kind === "once")
        return { label: "Once · " + formatDateTime(schedule.at), icon: CalendarCheck };
    return {
        label: describeSchedule(schedule),
        icon: schedule.kind === "interval" ? Repeat : CalendarClock,
    };
}

/**
 * Describe the saved schedule separately from whether it may currently fire.
 * @param automation - Definition with the scheduler's next occurrence, if any.
 * @param controls - Current owner switches. Missing controls do not imply consent.
 * @param stale - The most recent schedule refresh failed.
 * @param flowChanged - The schedule cannot use the exact selected flow revision.
 * @returns The cadence, effective state, applicable control and next trustworthy time.
 */
export function automationSchedule(
    automation: MiraAutomation,
    controls: ReadonlyMap<string, MiraSwitch>,
    stale: boolean,
    flowChanged = false
) {
    const control = controls.get("automation:" + automation.id);
    const global = controls.get("autonomy");
    const schedule = automation.schedule;
    const event = schedule.kind === "event";
    const mail = event && schedule.event === "agentmail";
    const base = {
        ...trigger(schedule),
        control,
        time: null as string | null,
        globalPause: false,
        timeLabel: "",
    };
    if (stale) return { ...base, state: "Stale", tone: "warning" } as const;
    if (!control) return { ...base, state: "Unknown", tone: "warning" } as const;
    if (!control.enabled)
        return {
            ...base,
            state: "Paused",
            tone: "neutral",
            time: control.until,
            timeLabel: control.until ? "Resumes" : "Paused indefinitely",
        } as const;
    if (!global || (mail && !controls.has("integration:agentmail")))
        return { ...base, state: "Unknown", tone: "warning" } as const;
    if (!global.enabled)
        return {
            ...base,
            state: "On hold",
            tone: "neutral",
            globalPause: true,
            timeLabel: "Automatic work paused",
        } as const;
    if (mail && !controls.get("integration:agentmail")?.enabled)
        return {
            ...base,
            state: "On hold",
            tone: "warning",
            timeLabel: "Mail paused",
        } as const;
    if (automation.kind === "memory" && automation.settings.useMemory === false)
        return {
            ...base,
            state: "On hold",
            tone: "warning",
            timeLabel: "Memory off",
        } as const;
    if (flowChanged)
        return {
            ...base,
            state: "On hold",
            tone: "warning",
            timeLabel: "Flow changed",
        } as const;
    if (event)
        return {
            ...base,
            state: "Enabled",
            tone: "positive",
            timeLabel: "On event",
        } as const;
    if (!automation.nextRunAt)
        return { ...base, state: "Unscheduled", tone: "neutral" } as const;
    return {
        ...base,
        state: "Enabled",
        tone: "positive",
        timeLabel: "Next",
        time: automation.nextRunAt,
    } as const;
}
export type ScheduleReading = ReturnType<typeof automationSchedule>;
