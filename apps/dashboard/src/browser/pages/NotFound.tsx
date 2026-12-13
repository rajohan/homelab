import { buttonStyles, PageHeader } from "@homelab/ui";
import { Link, useLocation } from "@tanstack/react-router";
import { ArrowLeft, FileQuestionMark } from "lucide-react";

import { navigationSection } from "../layout/navigation";

/**
 * Offer a clean section link for invalid filters and the overview for unknown routes.
 * @returns The component's rendered content for its current state.
 */
export function NotFound() {
    const { pathname } = useLocation();
    const section = navigationSection(pathname);
    const known = section?.[0] === pathname;
    return (
        <>
            <PageHeader
                icon={FileQuestionMark}
                title={known ? "Invalid link" : "Page not found"}
            />
            <Link
                to={known ? section[0] : "/"}
                replace={known}
                className={buttonStyles({
                    variant: "secondary",
                    className: "self-start",
                })}
            >
                <ArrowLeft size={16} aria-hidden="true" />
                {known ? `Open ${section[1]}` : "Return to overview"}
            </Link>
        </>
    );
}
