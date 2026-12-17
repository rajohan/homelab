/** Show line counts and a proportional strip without inferring unreported changes.
 * @param props - Actual inserted and removed lines.
 * @returns Visible counts with text and a decorative two-color bar.
 */
export function DiffTotals({
    added,
    removed,
}: {
    readonly added: number;
    readonly removed: number;
}) {
    const total = added + removed;
    return (
        <span className="inline-flex min-w-0 items-center gap-1.5 font-mono text-xs tabular-nums">
            <span className="text-emerald-300">+{added}</span>
            <span className="text-red-300">−{removed}</span>
            {total > 0 && (
                <span
                    aria-hidden="true"
                    className="hidden h-1.5 w-12 shrink-0 overflow-hidden rounded-full bg-red-400/80 @min-[23rem]/diff:flex"
                >
                    <span
                        className="block bg-emerald-400 motion-safe:transition-[width]"
                        style={{ width: (100 * added) / total + "%" }}
                    />
                </span>
            )}
        </span>
    );
}
