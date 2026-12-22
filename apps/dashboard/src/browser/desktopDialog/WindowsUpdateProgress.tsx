import { LoaderCircle } from "lucide-react";

/** Show a measured Windows transfer or the current unmeasured operation.
 * @param props - The desktop's stage label and optional integer percentage.
 * @returns A labelled meter, or a busy indicator when there is no measurement.
 */
export function WindowsUpdateProgress({
    label,
    percent,
}: {
    readonly label: string;
    readonly percent: number | null | undefined;
}) {
    return (
        <div className="space-y-2 text-sm leading-6 text-primary-200">
            <div className="flex items-start justify-between gap-3">
                <output className="min-w-0 wrap-anywhere">{label}</output>
                {typeof percent === "number" ? (
                    <span
                        aria-hidden
                        className="shrink-0 font-medium text-accent-300 tabular-nums"
                    >
                        {percent}%
                    </span>
                ) : (
                    <LoaderCircle
                        aria-hidden
                        className="mt-1 size-4 shrink-0 text-accent-300 motion-safe:animate-spin"
                    />
                )}
            </div>
            {typeof percent === "number" && (
                <progress
                    className="block h-1.5 w-full appearance-none overflow-hidden rounded-full bg-primary-700 accent-accent-400 [&::-moz-progress-bar]:bg-accent-400 [&::-webkit-progress-bar]:bg-primary-700 [&::-webkit-progress-value]:bg-accent-400 motion-safe:[&::-webkit-progress-value]:transition-[width]"
                    aria-label={label}
                    value={percent}
                    max={100}
                />
            )}
        </div>
    );
}
