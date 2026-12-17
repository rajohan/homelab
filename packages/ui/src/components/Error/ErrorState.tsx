import { Notice } from "../Alert/Notice";
import { RetryNotice } from "../Alert/RetryNotice";
import { Card } from "../Card/Card";

/**
 * Present a recoverable error state with a retry action.
 * @returns The component's rendered content for its current state.
 */
export function ErrorState({
    onRetry,
    busy = false,
    title = "This view couldn't load",
}: {
    readonly onRetry: () => void;
    readonly busy?: boolean;
    readonly title?: string;
}) {
    return (
        <Card className="mx-auto w-full max-w-lg space-y-3">
            <h1 className="text-xl font-semibold">{title}</h1>
            <RetryNotice busy={busy} onRetry={onRetry}>
                <Notice tone="danger">
                    Try again or reload the page if the problem continues.
                </Notice>
            </RetryNotice>
        </Card>
    );
}
