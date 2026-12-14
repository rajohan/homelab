import { buttonStyles } from "@homelab/ui";
import type { IdentityClient } from "@homelab/ui/identity/client";
import { ArrowRight } from "lucide-react";

import { AccountActions } from "./AccountActions";

/**
 * Offer account navigation when an authenticated user visits auth directly.
 * @returns The signed-in account menu, separate from automatic login handoffs.
 */
export function SignedInActions({
    client,
    onRefresh,
}: {
    readonly client: IdentityClient;
    readonly onRefresh: () => Promise<void>;
}) {
    return (
        <div className="space-y-4">
            <a className={buttonStyles({ fullWidth: true })} href="/dashboard">
                <ArrowRight size={16} aria-hidden="true" className="shrink-0" />
                Continue
            </a>
            <AccountActions client={client} onSignedOut={onRefresh} />
        </div>
    );
}
