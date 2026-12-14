import { LayoutDashboard, LayoutGrid, LayoutList } from "lucide-react";

export type FileLibraryView = "grid" | "masonry" | "list";

const views = [
    { value: "grid", label: "Grid", icon: LayoutGrid },
    { value: "masonry", label: "Masonry", icon: LayoutDashboard },
    { value: "list", label: "List", icon: LayoutList },
] as const;

/**
 * Switch the library between an even grid, columns that keep pictures' proportions and
 * a compact list.
 * @returns Three labelled icon buttons, the current one pressed.
 */
export function FileLibraryViewSwitch({
    value,
    onChange,
}: {
    readonly value: FileLibraryView;
    readonly onChange: (view: FileLibraryView) => void;
}) {
    return (
        <fieldset
            aria-label="Layout"
            className="inline-flex items-center gap-0.5 rounded-lg border border-primary-700 bg-surface-panel p-0.5"
        >
            {views.map(({ value: view, label, icon: Icon }) => (
                <button
                    key={view}
                    type="button"
                    aria-pressed={view === value}
                    aria-label={label}
                    title={label}
                    onClick={() => onChange(view)}
                    className={`grid size-11 cursor-pointer place-items-center rounded-md transition-colors outline-none focus-visible:ring-2 focus-visible:ring-accent-300 motion-reduce:transition-none pointer-fine:size-8 ${view === value ? "bg-accent-900 text-accent-100 ring-1 ring-accent-400/40 ring-inset" : "text-primary-400 hover:bg-primary-700 hover:text-primary-50"}`}
                >
                    <Icon size={16} aria-hidden="true" />
                </button>
            ))}
        </fieldset>
    );
}
