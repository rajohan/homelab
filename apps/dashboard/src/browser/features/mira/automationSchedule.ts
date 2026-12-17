import type { MiraAutomation, MiraSchedule, MiraSwitch } from "@homelab/contracts/mira";
import { describeSchedule } from "@homelab/contracts/operations";
import { formatDateTime } from "@homelab/ui";
import {
    CalendarCheck,
    CalendarClock,
    Clock,
    Mail,
    MessageCircle,
    Repeat,
    SquareCheck,
} from "lucide-react";

export const automationEvents = {
    agentmail: {
        label: "AgentMail message",
        icon: Mail,
        sample: "A new message arrives in the connected inbox.",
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
 * @returns The cadence, effective state, applicable control and next trustworthy time.
 */
export function automationSchedule(
    automation: MiraAutomation,
    controls: ReadonlyMap<string, MiraSwitch>,
    stale: boolean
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
