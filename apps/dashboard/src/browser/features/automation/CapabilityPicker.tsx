import { type Capability, capabilityDetails } from "@homelab/contracts/permissions";
import { Badge, Button, EmptyState, Fieldset, SearchInput, Switch } from "@homelab/ui";
import { ChevronRight, ListChecks, ListX, SearchX, ShieldCheck } from "lucide-react";
import { useRef, useState } from "react";

/** Select server-enforced permissions without implicitly granting dependencies.
 * @param props - Available permissions, the full selection and a setter for explicit changes.
 * @returns Searchable groups whose bulk actions never change a hidden permission.
 */
export function CapabilityPicker({
    available,
    value,
    onChange,
}: {
    readonly available: readonly Capability[];
    readonly value: readonly Capability[];
    readonly onChange: (value: Capability[]) => void;
}) {
    const selection = useRef<HTMLButtonElement>(null);
    const [search, setSearch] = useState("");
    const [onlySelected, setOnlySelected] = useState(false);
    const filter = search.trim().toLowerCase();
    const filtered = !!filter || onlySelected;
    const matches = available.filter((code) => {
        if (onlySelected && !value.includes(code)) return false;
        const { group, label, description } = capabilityDetails[code];
        return (
            !filter ||
            [group, label, description, code].some((text) =>
                text.toLowerCase().includes(filter)
            )
        );
    });
    const groups = Map.groupBy(matches, (code) => capabilityDetails[code].group);
    const selected = matches.filter((code) => value.includes(code)).length;
    const selectLabel = filter ? "Select matches" : "Select all";
    const clearLabel = filter ? "Clear matches" : "Clear selection";
    return (
        <Fieldset legend="Permissions">
            <SearchInput
                label="Search permissions"
                placeholder="Search permissions"
                value={search}
                onChange={setSearch}
                onKeyDown={(event) => {
                    if (event.key === "Enter") event.preventDefault();
                    if (
                        event.key === "Escape" &&
                        search &&
                        !event.nativeEvent.isComposing
                    ) {
                        event.preventDefault();
                        setSearch("");
                    }
                }}
            />
            <div className="@container/permissions flex items-center gap-2">
                <Button
                    ref={selection}
                    className="min-h-11 flex-1 px-2 @max-[17rem]/permissions:[&_svg]:hidden"
                    size="sm"
                    variant={onlySelected ? "primary" : "secondary"}
                    icon={ShieldCheck}
                    aria-pressed={onlySelected}
                    onClick={() => setOnlySelected(!onlySelected)}
                >
                    Selected only
                </Button>
                <Button
                    icon={ListChecks}
                    className="min-h-11 px-2 @max-[29rem]/permissions:size-11 @min-[29rem]/permissions:flex-1"
                    title={selectLabel}
                    size="sm"
                    variant="secondary"
                    disabled={onlySelected || selected === matches.length}
                    onClick={() => onChange([...new Set([...value, ...matches])])}
                >
                    <span className="@max-[29rem]/permissions:sr-only">
                        {selectLabel}
                    </span>
                </Button>
                <Button
                    icon={ListX}
                    className="min-h-11 px-2 @max-[29rem]/permissions:size-11 @min-[29rem]/permissions:flex-1"
                    title={clearLabel}
                    size="sm"
                    variant="secondary"
                    disabled={selected === 0}
                    onClick={() =>
                        onChange(value.filter((code) => !matches.includes(code)))
                    }
                >
                    <span className="@max-[29rem]/permissions:sr-only">{clearLabel}</span>
                </Button>
            </div>
            {matches.length === 0 ? (
                <EmptyState
                    icon={SearchX}
                    message={
                        onlySelected && value.length === 0
                            ? "No permissions selected."
                            : "No matching permissions."
                    }
                />
            ) : (
                <div className="divide-y divide-white/10 overflow-clip rounded-xl border border-primary-700 bg-surface-card">
                    {[...groups]
                        .toSorted(([a], [b]) => a.localeCompare(b))
                        .map(([group, items]) => {
                            const count = items.filter((code) =>
                                value.includes(code)
                            ).length;
                            return (
                                <details
                                    key={group + String(filtered)}
                                    open={filtered}
                                    className="group/grant min-w-0"
                                >
                                    <summary className="flex min-h-12 cursor-pointer list-none items-center gap-2 px-3 py-2 text-sm font-medium transition-colors hover:bg-white/5 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 motion-reduce:transition-none [&::-webkit-details-marker]:hidden">
                                        <span className="min-w-0 flex-1 wrap-anywhere">
                                            {group}
                                        </span>
                                        <Badge tone={count ? "info" : "neutral"}>
                                            {count} / {items.length}
                                        </Badge>
                                        <ChevronRight
                                            aria-hidden="true"
                                            size={16}
                                            className="text-primary-400 group-open/grant:rotate-90 motion-safe:transition-transform"
                                        />
                                    </summary>
                                    <div className="divide-y divide-white/8 bg-black/20 px-3">
                                        {items.map((code) => (
                                            <Switch
                                                key={code}
                                                className="py-3"
                                                label={capabilityDetails[code].label}
                                                description={
                                                    capabilityDetails[code].description
                                                }
                                                checked={value.includes(code)}
                                                onChange={(checked) => {
                                                    if (onlySelected && !checked)
                                                        selection.current?.focus();
                                                    onChange(
                                                        checked
                                                            ? [...value, code]
                                                            : value.filter(
                                                                  (entry) =>
                                                                      entry !== code
                                                              )
                                                    );
                                                }}
                                            />
                                        ))}
                                    </div>
                                </details>
                            );
                        })}
                </div>
            )}
        </Fieldset>
    );
}
