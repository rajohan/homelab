import { FormField, IconButton, Input, Textarea } from "@homelab/ui";
import { Trash2 } from "lucide-react";

import type { Source } from "./library";

/** Edit one supporting reference with an optional date, address and specific claim.
 * @param props - Position and change handlers for one citation in the current draft.
 * @returns A compact, labelled source form with no automatic fetching.
 */
export function KnowledgeSource({
    source,
    position,
    change,
    remove,
}: {
    readonly source: Source;
    readonly position: number;
    readonly change: (source: Source) => void;
    readonly remove: () => void;
}) {
    return (
        <fieldset className="min-w-0 space-y-3 rounded-xl border border-primary-700 bg-surface-card p-3">
            <div className="flex items-center justify-between gap-3">
                <span className="text-sm font-medium text-primary-200">
                    Source {position}
                </span>
                <IconButton
                    label={"Remove source " + position}
                    icon={Trash2}
                    variant="danger"
                    onClick={remove}
                />
            </div>
            <FormField label="Reference">
                <Input
                    required
                    maxLength={200}
                    value={source.label}
                    onChange={(event) => change({ ...source, label: event.target.value })}
                    placeholder="Report, conversation or document"
                />
            </FormField>
            <div className="grid gap-3 @min-[29rem]/record-editor:grid-cols-[minmax(0,1fr)_10rem]">
                <FormField label="Link">
                    <Input
                        maxLength={1000}
                        value={source.url ?? ""}
                        onChange={(event) =>
                            change({ ...source, url: event.target.value || null })
                        }
                        placeholder="https:// or /dashboard-path"
                    />
                </FormField>
                <FormField label="Source date">
                    <Input
                        type="date"
                        value={source.date ?? ""}
                        onChange={(event) =>
                            change({ ...source, date: event.target.value || null })
                        }
                    />
                </FormField>
            </div>
            <FormField label="What this supports">
                <Textarea
                    maxLength={600}
                    rows={2}
                    value={source.claim ?? ""}
                    onChange={(event) =>
                        change({ ...source, claim: event.target.value || null })
                    }
                />
            </FormField>
        </fieldset>
    );
}
