import type { ReactNode } from "react";

import { ComposerSurface } from "./ComposerSurface";
import { StopRunButton } from "./StopRunButton";

/**
 * Stand in for the composer in a conversation that holds an assignment, which takes no
 * messages: the note sits where a message would be written, and Stop where the composer
 * keeps it while the assignment runs.
 * @returns A writing surface without a field, holding the note and, during a run, Stop.
 */
export function AssignmentComposer({
    asker,
    attention,
    stop,
}: {
    /** Who gave the assignment. */
    readonly asker: string;
    /** The attention slot, shown above the note. */
    readonly attention?: ReactNode;
    /** The assignment's run while it is queued or running. */
    readonly stop?:
        | {
              readonly stopping: boolean;
              readonly pending: boolean;
              readonly onStop: () => void;
          }
        | undefined;
}) {
    return (
        <ComposerSurface attention={attention}>
            <div className="flex min-w-0 flex-col gap-2">
                <p className="p-2 text-base leading-6 text-primary-400">
                    {`This conversation holds ${asker}'s assignment and takes no messages.`}
                </p>
                {stop && (
                    <div className="flex justify-end">
                        <StopRunButton {...stop} />
                    </div>
                )}
            </div>
        </ComposerSurface>
    );
}
