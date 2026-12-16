import { Badge, BreakableName, formatDateTimeParts, OpenArrow } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import { CalendarDays, MessageCircleQuestion } from "lucide-react";

import { reportOutcomes } from "../mira/reportOutcomes";
import { miraStatusTone } from "../mira/statusTone";
import { reportKind, type ReportPreview, reportSources } from "./reportLibrary";

const weekday = new Intl.DateTimeFormat("en-GB", { weekday: "long" });

/** Separate the saved document from a live question in its originating conversation.
 * @param props - The excerpt, optional day boundary, current selection and inbox state.
 * @returns One keyboard link per action, with time and outcome independent of the title length.
 */
export function ReportRow({
    report,
    day,
    today,
    selected,
    pending,
}: {
    readonly report: ReportPreview;
    readonly day: string | undefined;
    readonly today: boolean;
    readonly selected: boolean;
    readonly pending: boolean;
}) {
    const { label, icon: Icon } = reportKind(report.kind);
    const [date, time] = formatDateTimeParts(report.createdAt);
    const instant = new Date(report.createdAt);
    const valid = Number.isFinite(instant.getTime());
    return (
        <>
            {day && (
                <h2 className="report-day">
                    <CalendarDays size={15} aria-hidden="true" />
                    {valid && (today ? "Today" : weekday.format(instant))}
                    <span>{day}</span>
                </h2>
            )}
            <Link
                id={`report-${report.id}`}
                to="/reports/$reportId"
                resetScroll={false}
                params={{ reportId: report.id }}
                aria-current={selected ? "true" : undefined}
                className="report-item"
            >
                <Icon size={19} aria-hidden="true" />
                <span className="report-name font-medium">
                    <BreakableName>{report.title}</BreakableName>
                </span>
                {report.outcome && (
                    <span className="report-outcome">
                        <Badge tone={miraStatusTone(report.outcome)}>
                            {reportOutcomes[report.outcome]}
                        </Badge>
                    </span>
                )}
                <OpenArrow />
                {report.preview && (
                    <span className="report-excerpt line-clamp-2">{report.preview}</span>
                )}
                <span className="report-caption">
                    <time
                        dateTime={valid ? instant.toISOString() : undefined}
                        title={date + " · " + time}
                    >
                        <span className="sr-only">{date} </span>
                        {time}
                    </time>
                    <span>{label}</span>
                    <span>{reportSources[report.source]}</span>
                </span>
            </Link>
            {pending && report.conversationId && (
                <div className="report-request">
                    <Link
                        to="/mira/$conversationId"
                        params={{ conversationId: report.conversationId }}
                    >
                        <MessageCircleQuestion size={16} aria-hidden="true" />
                        Review request in linked chat
                        <OpenArrow />
                    </Link>
                </div>
            )}
        </>
    );
}
