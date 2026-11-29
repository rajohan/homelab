import type { LucideIcon } from "lucide-react";

import { IconButton } from "../Button/IconButton";

/** Render additional editing commands directly when the toolbar has room.
 * @returns Labelled buttons sharing their actions with the compact menu.
 */
export function MarkdownToolbarActions({
    actions,
    disabled,
}: {
    actions: readonly {
        id: string;
        label: string;
        icon: LucideIcon;
        disabled?: boolean;
        pressed?: boolean;
        onSelect: () => void;
    }[];
    disabled: boolean;
}) {
    return (
        <>
            {actions.map((action) => (
                <IconButton
                    key={action.id}
                    label={action.label}
                    icon={action.icon}
                    size="sm"
                    aria-pressed={action.pressed}
                    disabled={disabled || action.disabled}
                    className="markdown-expanded-control markdown-format-control"
                    onMouseDown={(event) => event.preventDefault()}
                    onClick={action.onSelect}
                />
            ))}
        </>
    );
}
