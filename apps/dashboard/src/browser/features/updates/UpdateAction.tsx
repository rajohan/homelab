import type { UpdateRow } from "@homelab/contracts/updates";
import { Button } from "@homelab/ui";
import { ArrowUpCircle } from "lucide-react";
import { useState } from "react";

import { UpdateDialog } from "./UpdateDialog";

/**
 * Confirm one exact observed update and reveal its accepted job in shared worker activity.
 * @param props - Software observation and server-owned admission state.
 * @returns A manual update action that always asks for confirmation before installation.
 */
export function UpdateAction({
    item,
    source,
    disabled,
}: {
    readonly source: string;
    readonly item: UpdateRow;
    readonly disabled: boolean;
}) {
    const [open, setOpen] = useState(false);
    const { control } = item;
    if (!control) return null;
    return (
        <>
            <Button
                variant="secondary"
                size="sm"
                aria-label={`Update ${item.name}`}
                disabled={disabled || !control.allowed}
                title={control.reason ?? undefined}
                onClick={() => setOpen(true)}
            >
                <ArrowUpCircle className="size-4" aria-hidden="true" /> Update
            </Button>
            {open && (
                <UpdateDialog
                    source={source}
                    item={item}
                    target={control.target}
                    onClose={() => setOpen(false)}
                />
            )}
        </>
    );
}
