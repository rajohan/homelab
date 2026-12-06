import { Button } from "@homelab/ui";
import type { IdentityClient } from "@homelab/ui/identity/client";
import { ArrowRight } from "lucide-react";

import { AuthLayout } from "../layout/AuthLayout";
import { AccountActions } from "./AccountActions";

/**
 * Send an account without a security method to the dashboard, whose Settings register
 * the first one. Such an account can use nothing else until then.
 * @returns The explanation with the way to the dashboard and to another account.
 */
export function SecuritySetupNotice({
    client,
    onSignedOut,
}: {
    readonly client: IdentityClient;
    readonly onSignedOut: () => Promise<void>;
}) {
    return (
        <AuthLayout
            title="Set up two-step verification"
            description="Your account needs a security method before you can continue. You add it in the dashboard's settings."
            footer={null}
        >
            <div className="space-y-4">
                <Button
                    icon={ArrowRight}
                    fullWidth
                    onClick={() => globalThis.location.assign("/account")}
                >
                    Continue to settings
                </Button>
                <AccountActions client={client} onSignedOut={onSignedOut} />
            </div>
        </AuthLayout>
    );
}
