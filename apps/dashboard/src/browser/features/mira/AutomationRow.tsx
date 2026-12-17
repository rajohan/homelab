import type { MiraAgent, MiraAutomation } from "@homelab/contracts/mira";
import { Badge } from "@homelab/ui";
import { UserRound } from "lucide-react";
import type { ReactNode } from "react";

import { InventoryRow } from "../operations/InventoryRow";
import { AgentPicture } from "./AgentPicture";
import type { ScheduleReading } from "./automationSchedule";
import { ScheduleWhen } from "./ScheduleWhen";

/** Keep the schedule, assignee, next time and actions aligned as the detail column opens.
 * @returns One inspectable automation with a separate keyboard action menu.
 */
export function AutomationRow({
    automation,
    reading,
    agent,
    assignment,
    onSelect,
    selected,
    menu,
    feedback,
}: {
    readonly automation: MiraAutomation;
    readonly reading: ScheduleReading;
    readonly agent: MiraAgent | undefined;
    readonly assignment: string;
    readonly onSelect: () => void;
    readonly selected: boolean;
    readonly menu: ReactNode;
    readonly feedback?: ReactNode;
}) {
    const { icon: Icon, label, state, tone, control, time, timeLabel } = reading;
    const reason = control && !control.enabled && control.version > 1 && control.reason;
    return (
        <>
            <InventoryRow
                id={"automation-" + automation.id}
                title={automation.title}
                selected={selected}
                onSelect={onSelect}
                icon={
                    agent || !automation.settings.agent ? (
                        <AgentPicture agent={agent ?? "mira"} />
                    ) : (
                        <UserRound size={18} />
                    )
                }
                status={<Badge tone={tone}>{state}</Badge>}
                description={
                    <span className="flex items-start gap-1.5">
                        <Icon
                            size={14}
                            className="mt-0.5 shrink-0 text-primary-400"
                            aria-hidden="true"
                        />
                        <span>
                            {label}
                            {reason && (
                                <span className="text-primary-400"> · {reason}</span>
                            )}
                        </span>
                    </span>
                }
                timeLabel={
                    !reading.globalPause &&
                    (time && control?.enabled ? <ScheduleWhen at={time} /> : timeLabel)
                }
                time={time}
                accessory={menu}
            >
                <span>{assignment}</span>
            </InventoryRow>
            {feedback && (
                <div className="space-y-2 px-4 pb-3 empty:hidden sm:px-5">{feedback}</div>
            )}
        </>
    );
}
