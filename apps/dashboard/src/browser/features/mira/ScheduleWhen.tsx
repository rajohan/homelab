import { useClock } from "@homelab/ui";

/** Count down to the server's occurrence without estimating any later runs.
 * @param props - Time supplied by the scheduler. Its absolute timestamp stays beside the label.
 * @returns A quiet live cue for the next day, with stable text for assistive technology.
 */
export function ScheduleWhen({ at }: { readonly at: string }) {
    const now = useClock("second").getTime();
    const seconds = Math.ceil((Date.parse(at) - now) / 1000);
    if (!Number.isFinite(seconds) || seconds > 86_400) return <>Next</>;
    if (seconds <= 0) return <>Due</>;
    const minutes = Math.ceil(seconds / 60);
    let remaining = seconds < 60 ? seconds + "s" : minutes + " min";
    if (minutes >= 60)
        remaining =
            Math.floor(minutes / 60) +
            "h" +
            (minutes % 60 ? " " + (minutes % 60) + "m" : "");
    return (
        <span className="inline-flex items-center gap-1.5 tabular-nums">
            <span className="sr-only">Next</span>
            <span className="inline-flex items-center gap-1.5" aria-hidden="true">
                {seconds < 60 && (
                    <svg
                        viewBox="0 0 16 16"
                        width="13"
                        height="13"
                        fill="none"
                        className="-rotate-90 text-accent-300"
                    >
                        <circle
                            cx="8"
                            cy="8"
                            r="6.5"
                            stroke="currentColor"
                            strokeOpacity=".22"
                            strokeWidth="2"
                        />
                        <circle
                            cx="8"
                            cy="8"
                            r="6.5"
                            stroke="currentColor"
                            strokeWidth="2"
                            pathLength="60"
                            strokeDasharray={`${seconds} 60`}
                            className="motion-safe:transition-[stroke-dasharray] motion-safe:duration-500"
                        />
                    </svg>
                )}
                In {remaining}
            </span>
        </span>
    );
}
