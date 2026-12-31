import { MessageCircleQuestion, ShieldCheck } from "lucide-react";
import { useEffect, useRef } from "react";

import { ProposalReview } from "../ProposalReview";
import { QuestionReview } from "../QuestionReview";
import type { CallCardState } from "./callReply";

/** Offer the ordinary chat actions alongside a spoken question in either call surface.
 * @returns The complete local review for the one request discussed on the call.
 */
export function CallCard({ card }: { readonly card: CallCardState }) {
    const { proposal, visible, manual } = card;
    const region = useRef<HTMLDivElement>(null);
    const question = proposal.tool === "mira_request_user_input";
    const decision = proposal.decision;
    const label =
        decision?.kind === "queue_backup" || decision?.kind === "organize_mail"
            ? decision.action
            : (proposal.agent ?? "Mira") +
              (question ? " needs your input" : " needs approval");
    const Icon = question ? MessageCircleQuestion : ShieldCheck;
    useEffect(() => {
        const element = region.current;
        if (!element || question) return;
        // Commands and addresses stay local. Never ask for a blind decision
        // while the call is minimized or the user is looking at another tab.
        let shown = false;
        const update = () => visible(shown && document.visibilityState === "visible");
        const observer = new IntersectionObserver(
            ([entry]) => {
                shown = !!entry?.isIntersecting && entry.intersectionRatio >= 0.99;
                update();
            },
            { threshold: 0.99 }
        );
        observer.observe(element.querySelector("[data-call-review]") ?? element);
        document.addEventListener("visibilitychange", update);
        return () => {
            observer.disconnect();
            document.removeEventListener("visibilitychange", update);
            visible(false);
        };
    }, [visible, question]);
    return (
        <div
            ref={region}
            className="mira-call-card"
            onClickCapture={(event) => {
                if (
                    event.target instanceof Element &&
                    event.target.closest("button,input,textarea") &&
                    !manual()
                )
                    event.stopPropagation();
            }}
            onInputCapture={() => manual()}
        >
            <h3 className="mb-2 flex items-center gap-2 text-sm font-semibold text-primary-100">
                <Icon
                    size={16}
                    className={question ? "text-accent-300" : "text-amber-300"}
                    aria-hidden="true"
                />
                {label}
            </h3>
            {question ? (
                <QuestionReview
                    key={card.answers.size}
                    proposal={proposal}
                    spoken={card}
                />
            ) : (
                <ProposalReview inCall proposal={proposal} onClose={manual} />
            )}
        </div>
    );
}
