import type { LucideIcon } from "lucide-react";

const tones = {
    warning: "bg-amber-500/15 text-amber-300",
    danger: "bg-red-500/15 text-red-300",
    info: "bg-accent-500/15 text-accent-300",
} as const;

/**
 * Picture an attention item that no agent asks for, such as a sign-in or a failure.
 * @returns A small tile with the icon in the item's tone.
 */
export function AttentionIcon({
    icon: Icon,
    tone,
}: {
    readonly icon: LucideIcon;
    readonly tone: keyof typeof tones;
}) {
    return (
        <span
            aria-hidden="true"
            className={`inline-grid size-5 shrink-0 place-items-center rounded-md ${tones[tone]}`}
        >
            <Icon size={13} strokeWidth={2.25} />
        </span>
    );
}
