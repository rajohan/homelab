import { buttonStyles, PageHeader } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import { ArrowLeft, FileQuestionMark } from "lucide-react";

/**
 * Offer navigation back to the overview when no dashboard route matches.
 * @returns The component's rendered content for its current state.
 */
export function NotFound() {
    return (
        <>
            <PageHeader icon={FileQuestionMark} title="Page not found" />
            <Link to="/" className={buttonStyles({ variant: "secondary" })}>
                <ArrowLeft size={16} aria-hidden="true" />
                Return to overview
            </Link>
        </>
    );
}
