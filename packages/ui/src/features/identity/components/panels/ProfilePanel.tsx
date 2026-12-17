import { Mail, MailCheck, MailQuestion } from "lucide-react";

import { Badge, Button, SuccessNotice } from "../../../../index";
import type { AccountPanelProps } from "../../types";

/** Keep the full recovery address, its verification state and any change confirmation together.
 * @returns The email row inside the signed-in account card.
 */
export function ProfilePanel({ data, onAction, notice }: AccountPanelProps) {
    const verified = data.user.emailVerified;
    return (
        <section
            id="account-profile"
            aria-label="Account email"
            className="mt-4 space-y-3 border-t border-primary-700 pt-4"
        >
            <div className="flex flex-col gap-3 @min-[30rem]/profile:flex-row @min-[30rem]/profile:items-center">
                <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                        <h3 className="inline-flex items-center gap-2 text-sm font-semibold">
                            <Mail
                                size={17}
                                aria-hidden="true"
                                className="text-accent-300"
                            />{" "}
                            Account email
                        </h3>
                        <Badge tone={verified ? "positive" : "warning"}>
                            {verified ? "Verified" : "Unverified"}
                        </Badge>
                    </div>
                    <p className="mt-1 text-sm wrap-anywhere text-primary-100">
                        {data.user.email}
                    </p>
                    <p className="mt-1 text-xs text-primary-400">
                        Used for account security and password recovery.
                    </p>
                </div>
                <Button
                    variant={verified ? "secondary" : "primary"}
                    size="sm"
                    icon={verified ? MailCheck : MailQuestion}
                    onClick={() => onAction("email")}
                >
                    {verified ? "Change email" : "Verify email"}
                </Button>
            </div>
            {notice && <SuccessNotice>{notice}</SuccessNotice>}
        </section>
    );
}
