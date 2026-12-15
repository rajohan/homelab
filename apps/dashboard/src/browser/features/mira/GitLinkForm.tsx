import type { GitTarget } from "@homelab/contracts/mira";
import { Button, ErrorNotice, FormField, Input } from "@homelab/ui";
import { CircleX, Link2 } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { usePanelEscape } from "./usePanelEscape";

function pullNumber(text: string) {
    const digits =
        /^(?:#|https:\/\/github\.com\/rajohan\/homelab\/pull\/)?([1-9]\d{0,9})(?:\/files)?\/?(?:[?#].*)?$/iu.exec(
            text.trim()
        )?.[1];
    const value = Number(digits);
    return Number.isInteger(value) && value <= 2_147_483_647 ? value : undefined;
}

/** Link a number or an exact Homelab PR URL without accepting arbitrary hosts.
 * @param props - Current scope and handler for returning to the activity list.
 * @returns An inline form that saves only the number.
 */
export function GitLinkForm({
    target,
    readOnly,
    onClose,
}: {
    readonly target: GitTarget;
    readonly readOnly: boolean;
    readonly onClose: () => void;
}) {
    const [value, setValue] = useState("");
    const save = useOperation(
        (number: number, signal) =>
            api.mira.git.link.mutate({ target, number }, { signal }),
        onClose
    );
    const number = readOnly ? undefined : pullNumber(value);
    const form = usePanelEscape<HTMLFormElement>(() => {
        if (!save.isPending) onClose();
    });
    return (
        <form
            ref={form}
            className="space-y-3 rounded-xl border border-white/10 bg-surface-card p-3"
            onSubmit={(event) => {
                event.preventDefault();
                if (number && !save.isPending) save.mutate(number);
            }}
        >
            <FormField
                label="Pull request"
                error={
                    !readOnly && value.trim() && !number
                        ? "Use a number or a rajohan/homelab pull request URL."
                        : undefined
                }
            >
                <Input
                    value={value}
                    onChange={(event) => {
                        setValue(event.target.value);
                        if (save.isError) save.reset();
                    }}
                    required
                    maxLength={2048}
                    placeholder="#123 or GitHub URL"
                    readOnly={readOnly}
                    autoComplete="off"
                    disabled={save.isPending}
                />
            </FormField>
            {save.error && <ErrorNotice error={save.error} />}
            <div className="flex flex-wrap items-center justify-end gap-2">
                <Button
                    icon={CircleX}
                    variant="secondary"
                    size="sm"
                    disabled={save.isPending}
                    onClick={onClose}
                >
                    Cancel
                </Button>
                <Button
                    icon={Link2}
                    type="submit"
                    size="sm"
                    disabled={!number}
                    busy={save.isPending}
                >
                    Link PR
                </Button>
            </div>
        </form>
    );
}
