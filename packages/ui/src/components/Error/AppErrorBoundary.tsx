import { Component, type ReactNode } from "react";

import { ErrorState } from "./ErrorState";

/** Contain render failures without exposing internal exception details. */
export class AppErrorBoundary extends Component<{ readonly children: ReactNode }> {
    override state = { failed: false };

    /** Switch to the retry surface if a descendant fails to render.
     * @returns The fallback state for this render.
     */
    static getDerivedStateFromError() {
        return { failed: true };
    }

    /** Render the application or allow the operator to remount it.
     * @returns The application subtree or a full-page recovery control.
     */
    override render() {
        if (!this.state.failed) return this.props.children;
        return (
            <main className="flex min-h-dvh items-center justify-center p-4">
                <ErrorState onRetry={() => this.setState({ failed: false })} />
            </main>
        );
    }
}
