import { Link } from "@tanstack/react-router";
import { ArrowUpLeft, GitBranch } from "lucide-react";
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
    parent,
    attention,
    stop,
}: {
    /** Who gave the assignment. */
    readonly asker: string;
    /** The conversation that delegated this assignment, if the operator can still open it. */
    readonly parent: string | null;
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
            <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 px-1">
                <div className="flex min-w-0 flex-[1_1_10rem] items-start gap-2 py-1">
                    <GitBranch
                        size={16}
                        className="mt-0.5 shrink-0 text-primary-400"
                        aria-hidden="true"
                    />
                    <div className="min-w-0">
                        <p className="text-sm font-medium wrap-anywhere text-primary-100">
                            {parent ? `Assigned by ${asker}` : "Parent chat unavailable"}
                        </p>
                        <p className="text-xs text-primary-400">Read-only conversation</p>
                    </div>
                </div>
                <div className="ml-auto flex max-w-full flex-wrap items-center justify-end gap-2">
                    {parent && (
                        <Link
                            to="/mira/$conversationId"
                            params={{ conversationId: parent }}
                            className="inline-flex min-h-11 items-center gap-1 rounded-lg px-1.5 text-sm font-medium text-accent-300 hover:text-link-hover focus-visible:outline-2 focus-visible:outline-accent-300"
                        >
                            <ArrowUpLeft size={15} aria-hidden="true" />
                            Parent chat
                        </Link>
                    )}
                    {stop && <StopRunButton {...stop} />}
                </div>
            </div>
        </ComposerSurface>
    );
}
