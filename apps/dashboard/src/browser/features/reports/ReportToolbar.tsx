import {
    Button,
    DatePicker,
    dayKey,
    formatDateTimeParts,
    Select,
    Switch,
} from "@homelab/ui";
import {
    Archive,
    CircleAlert,
    FilterX,
    Library,
    SlidersHorizontal,
    X,
} from "lucide-react";
import { useId, useRef, useState } from "react";
import * as v from "valibot";

import { outcomeOptions, reportOutcomes } from "../mira/reportOutcomes";
import { ViewSearch } from "../operator/ViewSearch";
import {
    defaultFilters,
    type ReportFilters,
    reportKinds,
    reportSources,
} from "./reportLibrary";

const views = [
    ["library", "Library", Library],
    ["issues", "Issues", CircleAlert],
    ["archive", "Archive", Archive],
] as const;
const types = Object.entries(reportKinds).map(([value, option]) => ({
    value: value as keyof typeof reportKinds,
    label: option.label,
}));
const sources = Object.entries(reportSources).map(([value, label]) => ({
    value: value as keyof typeof reportSources,
    label,
}));
const issues = outcomeOptions.filter(({ value }) =>
    ["failed", "interrupted", "needs_attention"].includes(value)
);

const bookmark = v.strictObject({
    view: v.picklist(views.map(([key]) => key)),
    kind: v.picklist(["all", ...types.map((item) => item.value)] as const),
    source: v.picklist(["all", ...sources.map((item) => item.value)] as const),
    outcome: v.picklist(["all", ...outcomeOptions.map((item) => item.value)] as const),
    from: v.optional(v.pipe(v.string(), v.isoDate())),
    until: v.optional(v.pipe(v.string(), v.isoDate())),
});

function restoreFilters(
    fields: Record<string, string>,
    search: string
): ReportFilters | undefined {
    const result = v.safeParse(bookmark, fields);
    if (!result.success) return;
    const { from, until, ...filters } = result.output;
    if (
        filters.view === "issues" &&
        (filters.source === "manual" ||
            (filters.outcome !== "all" &&
                !issues.some((item) => item.value === filters.outcome)))
    )
        return;
    if (!from && !until) return { ...filters, search };
    if (!from || !until || until < from) return;
    const range = {
        from: new Date(from + "T12:00:00"),
        until: new Date(until + "T12:00:00"),
    };
    if (dayKey(range.from) !== from || dayKey(range.until) !== until) return;
    return { ...filters, search, range };
}

function lastWeek() {
    const until = new Date();
    const from = new Date(until);
    from.setDate(from.getDate() - 6);
    return { from, until };
}

/** Combine collection selection, search and visible criteria without keeping date controls open.
 * @param props - Current constraints and a handler for the next complete filter set.
 * @returns A compact accessible toolbar with independently removable filters.
 */
export function ReportToolbar({
    filters,
    onChange,
}: {
    readonly filters: ReportFilters;
    readonly onChange: (value: ReportFilters) => void;
}) {
    const { view, kind, source, outcome, range, search } = filters;
    const [expanded, expand] = useState(false);
    const panel = useId();
    const trigger = useRef<HTMLButtonElement>(null);
    const update = (change: Partial<ReportFilters>) =>
        onChange({ ...filters, ...change });
    const problems = view === "issues";
    const applied: [string, Partial<ReportFilters>][] = [];
    if (kind !== "all") applied.push([reportKinds[kind].label, { kind: "all" }]);
    if (source !== "all") applied.push([reportSources[source], { source: "all" }]);
    if (outcome !== "all") applied.push([reportOutcomes[outcome], { outcome: "all" }]);
    if (range)
        applied.push([
            formatDateTimeParts(range.from)[0] +
                " – " +
                formatDateTimeParts(range.until)[0],
            { range: undefined },
        ]);
    return (
        <div className="report-filter">
            <div className="grid items-center gap-3 @min-[44rem]/reports:grid-cols-[auto_minmax(0,1fr)]">
                <fieldset className="report-views" aria-label="Report collection">
                    {views.map(([key, label, Icon]) => (
                        <button
                            type="button"
                            key={key}
                            aria-pressed={view === key}
                            title={
                                key === "issues"
                                    ? "Failed, interrupted or needing attention"
                                    : undefined
                            }
                            onClick={() => {
                                if (key === view) return;
                                update({
                                    view: key,
                                    source:
                                        key === "issues" && source === "manual"
                                            ? "all"
                                            : source,
                                    outcome:
                                        key === "issues" &&
                                        !issues.some((o) => o.value === outcome)
                                            ? "all"
                                            : outcome,
                                });
                            }}
                        >
                            <Icon size={16} aria-hidden="true" />
                            {label}
                        </button>
                    ))}
                </fieldset>
                <div className="flex min-w-0 items-center justify-end gap-2">
                    <div className="min-w-0 flex-1 @min-[44rem]/reports:max-w-72">
                        <ViewSearch
                            views={{
                                section: "reports",
                                criteria: {
                                    value: {
                                        view,
                                        kind,
                                        source,
                                        outcome,
                                        ...(range && {
                                            from: dayKey(range.from),
                                            until: dayKey(range.until),
                                        }),
                                    },
                                    prepare: (fields, term) => {
                                        const next = restoreFilters(fields, term);
                                        return next ? () => onChange(next) : undefined;
                                    },
                                },
                            }}
                            label="Search reports"
                            placeholder="Search reports…"
                            value={search}
                            maxLength={160}
                            onChange={(value) => update({ search: value })}
                        />
                    </div>
                    <Button
                        ref={trigger}
                        variant="secondary"
                        size="field"
                        icon={SlidersHorizontal}
                        aria-controls={panel}
                        aria-expanded={expanded}
                        onClick={() => expand(!expanded)}
                        className="shrink-0 @max-[22rem]/reports:px-3"
                    >
                        <span className="@max-[22rem]/reports:sr-only">Filters</span>
                        {applied.length > 0 && (
                            <span className="text-accent-300 tabular-nums">
                                {applied.length}
                            </span>
                        )}
                    </Button>
                </div>
            </div>
            <div
                id={panel}
                hidden={!expanded}
                className="mt-3 space-y-3 border-t border-primary-700 pt-3"
            >
                <div className="grid gap-2 @min-[35rem]/reports:grid-cols-3">
                    <Select
                        label="Report type"
                        value={kind}
                        onChange={(value) => update({ kind: value })}
                        options={[{ value: "all", label: "All types" }, ...types]}
                    />
                    <Select
                        label="Report source"
                        value={source}
                        onChange={(value) => update({ source: value })}
                        options={[
                            { value: "all", label: "All sources" },
                            ...sources.filter((o) => !problems || o.value !== "manual"),
                        ]}
                    />
                    <Select
                        label="Execution outcome"
                        value={outcome}
                        onChange={(value) => update({ outcome: value })}
                        options={[
                            {
                                value: "all",
                                label: problems ? "All issues" : "All outcomes",
                            },
                            ...(problems ? issues : outcomeOptions),
                        ]}
                    />
                </div>
                <div className="flex flex-wrap items-center justify-between gap-3">
                    <Switch
                        className="w-auto items-center"
                        label="Filter by date"
                        checked={!!range}
                        onChange={(checked) =>
                            update({ range: checked ? lastWeek() : undefined })
                        }
                    />
                    <Button
                        variant="secondary"
                        size="sm"
                        icon={FilterX}
                        disabled={!search && applied.length === 0}
                        onClick={() => onChange({ ...defaultFilters, view })}
                    >
                        Clear filters
                    </Button>
                </div>
                {range && (
                    <div className="grid gap-2 @min-[25rem]/reports:grid-cols-2">
                        <DatePicker
                            label="From"
                            value={range.from}
                            onChange={(from) =>
                                update({
                                    range: {
                                        from,
                                        until: from > range.until ? from : range.until,
                                    },
                                })
                            }
                        />
                        <DatePicker
                            label="Until"
                            value={range.until}
                            minimumDate={range.from}
                            onChange={(until) => update({ range: { ...range, until } })}
                        />
                    </div>
                )}
            </div>
            {!expanded && applied.length > 0 && (
                <div className="mt-3 flex flex-wrap gap-2">
                    {applied.map(([label, change]) => (
                        <Button
                            key={label}
                            size="sm"
                            variant="secondary"
                            aria-label={"Remove " + label}
                            onClick={() => {
                                trigger.current?.focus({ preventScroll: true });
                                update(change);
                            }}
                        >
                            {label}
                            <X size={14} aria-hidden="true" />
                        </Button>
                    ))}
                </div>
            )}
        </div>
    );
}
