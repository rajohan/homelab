import { ErrorState } from "@homelab/ui";
import {
    type ErrorComponentProps,
    useRouter,
    useRouterState,
} from "@tanstack/react-router";

/**
 * Retry a failed page download without reloading the tab or losing chat drafts.
 * @returns A recoverable error inside the current layout.
 */
export function RouteError({ error, reset }: ErrorComponentProps) {
    const router = useRouter();
    const loading = useRouterState({ select: (state) => state.isLoading });
    // A render reset cannot fetch a missing route module. Let the router
    // run the page's preload again before rendering the next match.
    const retry =
        error instanceof Error && error.name === "ChunkLoadError"
            ? () => void router.invalidate()
            : reset;
    return <ErrorState busy={loading} onRetry={retry} />;
}
