import type { ToolContracts } from "@homelab/contracts/generated/tools";
import type { TableSort } from "@homelab/contracts/tableSort";
import { formatDateTimeParts } from "@homelab/ui";

function localDay(value: string | Date) {
    return formatDateTimeParts(
        typeof value === "string" ? value + "T12:00:00" : value
    )[0];
}

/** Display the local calendar days in either a saved view or an active date filter.
 * @param from - First day as a local Date or a stored ISO calendar day.
 * @param until - Last day in the same range, inclusive.
 * @returns Two day-first dates with a break opportunity between them.
 */
export function dateRangeLabel(from: string | Date, until: string | Date) {
    return localDay(from) + " –\u00A0" + localDay(until);
}

type Contract = ToolContracts["ops_workspace_views"];
export type SavedView = Contract["unpagedOutput"]["views"][number];
export type ViewSettings = Omit<SavedView, "name">;
type Fields = SavedView["filters"];
type Apply = () => void;
type Choice = { value: string; prepare: (value: string) => Apply | undefined };
type SortOptions = readonly { value: string }[];
type Order = {
    sort: TableSort | null;
    options: SortOptions | ((fields: Fields) => SortOptions);
    onChange: (sort: TableSort) => void;
    onReset?: () => void;
};
export type ViewOptions = {
    section: Contract["input"]["section"];
    order?: Order;
    /** Commit a saved query immediately when typing is normally debounced. */
    applySearch?: (value: string) => void;
    choices?: Record<string, Choice>;
    /** A list with dependent fields, such as a report date range, commits them together. */
    criteria?: {
        value: Fields;
        prepare: (fields: Fields, search: string) => Apply | undefined;
    };
};

export type ListControls = ViewOptions & {
    search?: string;
    onSearch?: (search: string) => void;
    maxLength?: number | undefined;
};

/** Bind a list filter to the choices available on this page.
 * @param selected - Active value, including an optional unfiltered state.
 * @param options - The values this control currently accepts.
 * @param select - Apply one verified choice after all fields have been checked.
 * @returns A portable value and a resolver that rejects removed choices.
 */
export function choice<T extends string | undefined>(
    selected: T,
    options: readonly T[],
    select: (value: T) => void
): Choice {
    return {
        value: selected ?? "",
        prepare(raw) {
            for (const option of options)
                if ((option ?? "") === raw) return () => select(option);
            return;
        },
    };
}

/** Copy only the visible search, filter values and ordering.
 * @param controls - Live controls for the current directory.
 * @returns JSON data without callbacks, selections, pagination or records.
 */
export function currentView({
    search = "",
    choices,
    criteria,
    order,
}: ListControls): ViewSettings {
    return {
        search,
        filters:
            criteria?.value ??
            Object.fromEntries(
                Object.entries(choices ?? {}).map(([key, c]) => [key, c.value])
            ),
        sort: order?.sort ?? null,
    };
}

/** Resolve the entire bookmark before changing any control. Never silently broaden a filter.
 * @param options - The controls visible now, including the allowed sort fields.
 * @param view - The operator's saved settings.
 * @returns A batched action, or undefined if the combination is no longer supported.
 */
export function prepareView(
    options: ListControls,
    view: ViewSettings
): Apply | undefined {
    const { order, choices = {}, criteria, onSearch, maxLength = 256 } = options;
    const actions: Apply[] = [];
    const { filters, search, sort } = view;
    if (search.length > maxLength || (!onSearch && search)) return;
    if (criteria) {
        const apply = criteria.prepare(filters, search);
        if (!apply) return;
        actions.push(apply);
    } else {
        if (Object.keys(filters).length !== Object.keys(choices).length) return;
        for (const [key, binding] of Object.entries(choices)) {
            const value = filters[key];
            if (typeof value !== "string") return;
            const apply = binding.prepare(value);
            if (!apply) return;
            actions.push(apply);
        }
        if (onSearch) {
            const setText = options.applySearch ?? onSearch;
            actions.push(() => setText(search));
        }
    }
    if (sort) {
        if (!order) return;
        const available =
            typeof order.options === "function" ? order.options(filters) : order.options;
        if (!available.some((o) => o.value === sort.id)) return;
        actions.push(() => order.onChange(sort));
    } else if (order) {
        if (!order.onReset) return;
        actions.push(order.onReset);
    }
    return () => {
        for (const apply of actions) apply();
    };
}

/** Check the actual fields regardless of the database's JSON key order.
 * @param a - Current list criteria.
 * @param b - A named set of criteria.
 * @returns Whether applying this view would leave all list controls unchanged.
 */
export function sameView(a: ViewSettings, b: ViewSettings) {
    return (
        a.search === b.search &&
        a.sort?.direction === b.sort?.direction &&
        a.sort?.id === b.sort?.id &&
        Object.keys(a.filters).length === Object.keys(b.filters).length &&
        Object.entries(a.filters).every(([key, v]) => b.filters[key] === v)
    );
}

function caption(value: string, key?: string) {
    if (key === "days") {
        if (value === "visit") return "Since last visit";
        return value === "1" ? "Last 24 hours" : "Last " + value + " days";
    }
    if (key === "value") return value;
    if (value === "failures24h") return "Failures in 24h";
    if (value.startsWith("agent:")) return "Specialist";
    if (value === "vm") return "VM";
    if (value === "mira") return "Mira";
    return value
        .replaceAll("_", " ")
        .replaceAll(/([a-z])([A-Z])/gu, "$1 $2")
        .replace(/^[a-z]/u, (letter) => letter.toUpperCase());
}

/** Summarize an operator's selection without including any matching records.
 * @param view - The proposed or stored view.
 * @returns Compact, plain text suitable for the bookmark picker.
 */
export function viewLabel(view: ViewSettings) {
    const { from, until, ...terms } = view.filters;
    const values = Object.entries(terms)
        .filter(([, value]) => value && value !== "all")
        .map(([key, value]) => caption(value, key));
    const parts = [
        view.search && "“" + view.search + "”",
        ...values,
        from && until && dateRangeLabel(from, until),
        view.sort &&
            caption(view.sort.id) + (view.sort.direction === "ascending" ? " ↑" : " ↓"),
    ].filter(Boolean);
    return parts.join(" · ") || "All results";
}
