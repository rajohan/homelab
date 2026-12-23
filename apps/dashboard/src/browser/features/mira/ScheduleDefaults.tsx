import { Button, ConfirmDialog } from "@homelab/ui";
import { CalendarPlus, GitPullRequest, Mail, Newspaper } from "lucide-react";
import { useState } from "react";

const examples = [
    {
        icon: Newspaper,
        name: "Daily briefing",
        detail: "Monitor → Planner → Writer · Mira delivers both reports",
    },
    {
        icon: GitPullRequest,
        name: "Code improvement",
        detail: "Planner → Coder → Reviewer → QA",
    },
    { icon: Mail, name: "Correspondent", detail: "A specialist for incoming email" },
];

/** Offer the one-time starter upgrade on an existing installation.
 * @param props - The authorized action that adds missing defaults.
 * @returns A toolbar action and its confirmation with local error feedback.
 */
export function ScheduleDefaults({ onAdd }: { readonly onAdd: () => Promise<void> }) {
    const [open, setOpen] = useState(false);
    return (
        <>
            <Button
                size="sm"
                variant="secondary"
                icon={CalendarPlus}
                title="Add missing defaults"
                aria-label="Add missing defaults"
                className="@min-[22rem]/inventory-tools:@max-[36rem]/inventory-tools:size-11 @min-[22rem]/inventory-tools:@max-[36rem]/inventory-tools:px-0"
                onClick={() => setOpen(true)}
            >
                <span className="@min-[22rem]/inventory-tools:@max-[36rem]/inventory-tools:hidden">
                    Add defaults
                </span>
            </Button>
            {open && (
                <ConfirmDialog
                    title="Add missing defaults?"
                    description="New schedules start paused. Existing schedules, specialists and flows stay unchanged."
                    confirmLabel="Add defaults"
                    variant="primary"
                    onClose={() => setOpen(false)}
                    onConfirm={async () => {
                        await onAdd();
                        setOpen(false);
                    }}
                >
                    <ul className="divide-y divide-primary-700 rounded-xl border border-primary-700 bg-surface-empty">
                        {examples.map(({ icon: Icon, name, detail }) => (
                            <li key={name} className="flex items-start gap-3 p-3">
                                <Icon
                                    aria-hidden="true"
                                    size={17}
                                    className="mt-0.5 shrink-0 text-primary-400"
                                />
                                <div className="min-w-0 text-sm">
                                    <p className="font-medium text-primary-100">{name}</p>
                                    <p className="mt-1 text-primary-400">{detail}</p>
                                </div>
                            </li>
                        ))}
                    </ul>
                </ConfirmDialog>
            )}
        </>
    );
}
