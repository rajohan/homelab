import { cn } from "../../lib/classNames";

export type ButtonVariant =
    | "primary"
    | "secondary"
    | "floating"
    | "ghost"
    | "stop"
    | "danger";
export type ButtonSize = "sm" | "md" | "lg" | "field";

/** Shared hover colours for ghost buttons and button-like surfaces. */
export const ghostButtonHover =
    "actionable:hover:bg-white/8 actionable:hover:text-primary-50";

const variants: Record<ButtonVariant, string> = {
    primary:
        "bg-accent-600 text-white shadow-xs ring-1 ring-inset ring-white/12 actionable:hover:bg-accent-hover actionable:active:bg-accent-700",
    secondary:
        "bg-white/8 text-primary-100 ring-1 ring-inset ring-white/10 actionable:hover:bg-white/13 actionable:active:bg-white/18",
    // Floats above text, streamed images or other controls. Stay opaque on hover and press.
    floating:
        "bg-primary-700 text-primary-50 shadow-lg shadow-black/40 ring-1 ring-inset ring-white/15 actionable:hover:bg-primary-600 actionable:active:bg-primary-800",
    ghost: `bg-transparent text-primary-300 ${ghostButtonHover} actionable:active:bg-primary-600`,
    stop: "bg-red-500/10 text-red-300 ring-1 ring-inset ring-red-400/20 actionable:hover:bg-red-500/20 actionable:active:bg-red-500/30 [&>svg]:fill-current",
    danger: "bg-red-700 text-white ring-1 ring-inset ring-white/12 actionable:hover:bg-red-600 actionable:active:bg-red-800",
};
const sizes: Record<ButtonSize, string> = {
    sm: "min-h-11 px-3 py-2 text-sm sm:min-h-9",
    md: "min-h-11 px-4 py-2.5 text-sm sm:min-h-10",
    field: "min-h-form-control px-4 py-2 text-sm leading-6",
    lg: "min-h-12 px-5 py-3 text-base",
};

/**
 * Compose shared button variants and merge caller-provided Tailwind classes.
 * @returns The merged classes for the requested button appearance.
 */
export function buttonStyles({
    variant = "primary",
    size = "md",
    fullWidth = false,
    className,
}: {
    readonly variant?: ButtonVariant;
    readonly size?: ButtonSize;
    readonly fullWidth?: boolean;
    readonly className?: string | undefined;
} = {}): string {
    return cn(
        "inline-flex cursor-pointer items-center justify-center gap-2 rounded-lg font-medium whitespace-nowrap transition-[color,background-color,box-shadow] duration-150 outline-none focus-visible:ring-2 focus-visible:ring-accent-300 focus-visible:ring-offset-2 focus-visible:ring-offset-primary-900 disabled:cursor-not-allowed disabled:opacity-50 aria-disabled:cursor-not-allowed motion-reduce:transition-none",
        variants[variant],
        sizes[size],
        fullWidth && "w-full",
        className
    );
}
