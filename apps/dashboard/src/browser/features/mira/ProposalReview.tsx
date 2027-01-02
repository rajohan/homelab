import type { MiraProposal } from "@homelab/contracts/mira";
import {
    ActionGroup,
    Button,
    DetailFacts,
    ErrorNotice,
    Modal,
    Notice,
    Timestamp,
} from "@homelab/ui";
import { Check, CircleX } from "lucide-react";
import { lazy, useEffect, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import type { CallCardState } from "./call/callReply";

// Only dashboard proposals need the schedule and deployment field formatters.
// Suspend the entire review until the operator can see the decision's target.
const DashboardActionDetails = lazy(async () => {
    const module = await import("./DashboardActionDetails");
    return { default: module.DashboardActionDetails };
});

const labels: Record<string, string> = {
    inboxId: "Mailbox",
    from: "From",
    subject: "Subject",
    timestamp: "Date",
    messageId: "Message ID",
    target: "Target",
    host: "Host",
    isolated: "Isolated analysis",
    inputFrom: "Read on host",
    port: "Port",
    user: "User",
    unit: "Service unit",
    impact: "Impact",
    revision: "Plan revision",
    label: "Name",
    command: "Exact command",
    tool: "Action",
    arguments: "Details",
    reason: "Purpose",
    timeoutSeconds: "Command timeout (seconds)",
    binding: "Connection fingerprint",
};

// Preserve JSON escapes and reveal nonprinting characters that could
// otherwise obscure the actual command or keyboard input.
function reviewCommand(value: unknown, structured: boolean): string {
    let text = JSON.stringify(value, null, 2) ?? "";
    if (structured && typeof value === "string") {
        try {
            text = JSON.stringify(JSON.parse(value), null, 2);
        } catch {
            // Keep the exact quoted value if the payload is not structured.
        }
    }
    return text.replaceAll(
        /[\u007F-\u009F\u061C\u200B-\u200F\u2028-\u202E\u2066-\u2069\uFEFF]/g,
        (char) => `\\u${(char.codePointAt(0) ?? 0).toString(16).padStart(4, "0")}`
    );
}

function displayValue(value: unknown): string {
    if (value === null || value === "") return "None";
    if (typeof value === "string") return value;
    if (Array.isArray(value))
        return value.length > 0
            ? value.map((entry) => displayValue(entry)).join(", ")
            : "None";
    return JSON.stringify(value) ?? "None";
}

/**
 * Show every immutable proposed field before an explicit human decision.
 * @returns An approval review whose retry keeps the same receipt and argument hash.
 */
export function ProposalReview({
    proposal,
    onClose,
    spoken,
}: {
    readonly proposal: MiraProposal;
    readonly onClose: () => void;
    readonly spoken?: CallCardState | undefined;
}) {
    const [region, setRegion] = useState<HTMLElement | null>(null);
    const visible = spoken?.visible;
    useEffect(() => {
        if (!region || !visible) return;
        // The voice prompt refers to local details. A hidden or clipped command
        // cannot be approved by voice even when the caller heard the question.
        let shown = false;
        const update = () => visible(shown && document.visibilityState === "visible");
        const observer = new IntersectionObserver(
            ([entry]) => {
                shown = !!entry?.isIntersecting && entry.intersectionRatio >= 0.99;
                update();
            },
            { threshold: 0.99 }
        );
        observer.observe(region.querySelector("[data-call-review]") ?? region);
        document.addEventListener("visibilitychange", update);
        return () => {
            observer.disconnect();
            document.removeEventListener("visibilitychange", update);
            visible(false);
        };
    }, [region, visible]);
    const decision = proposal.decision;
    const decide = useOperation((approve: boolean) =>
        api.mira.proposals.decide.mutate({
            id: proposal.id,
            inputHash: proposal.inputHash,
            approve,
        })
    );
    const submit = async (approve: boolean) => {
        if (spoken && !spoken.manual()) return;
        await decide.mutateAsync(approve);
        onClose();
    };
    const mail = decision?.kind === "organize_mail" ? decision : null;
    const backup = decision?.kind === "queue_backup" ? decision : null;
    const ssh = decision?.kind === "run_ssh";
    const action = decision?.kind === "run_action";
    const dashboard = action && proposal.tool === "mira_dashboard_request";
    const once = action || ssh;
    const github = ssh && proposal.tool === "mira_github_cli";
    const terminal = ssh && proposal.tool === "mira_homelab_terminal";
    const canApprove = once || decision?.kind === "queue_restart" || mail || backup;
    let description = "Ask for a new request in Chat.";
    if (dashboard && proposal.message) description = proposal.message;
    else if (action)
        description = "Allow this action once? This request expires after two minutes.";
    else if (github)
        description =
            "Allow this GitHub CLI request once as mira-2026? Check the target, arguments and any standard input. This request expires after two minutes.";
    else if (ssh && proposal.input.isolated === true)
        description =
            "Allow this isolated analysis once? Only the listed host diagnostic, if any, supplies live input. This request expires after two minutes.";
    else if (terminal)
        description =
            "Allow this terminal action once? Check the host, original command and any input, including escaped keys. This request expires after two minutes.";
    else if (ssh)
        description =
            "Automatic review could not approve this SSH command. Allow it once during the current run? The request expires after two minutes.";
    else if (backup) description = backup.action;
    else if (mail) description = mail.action;
    else if (canApprove)
        description =
            "Queue this service restart and follow its result in Worker activity.";
    else if (decision?.kind === "unavailable") description = decision.reason;
    const fields = Object.entries(proposal.input).filter(
        ([key]) =>
            key !== "permissionEpoch" &&
            !(
                once &&
                [
                    "binding",
                    "conversationVersion",
                    "receipt",
                    "expires",
                    "githubVersion",
                    "oneUse",
                    "requestHash",
                    ...(ssh ? ["tool"] : []),
                ].includes(key)
            ) &&
            !(mail && ["controlVersion", "action"].includes(key))
    );
    return (
        <Modal title="Review proposed change" onClose={onClose}>
            <section ref={setRegion} aria-label="Review proposed change">
                <div className="space-y-4">
                    <p className="text-sm text-primary-300">{description}</p>
                    {!backup && !dashboard && proposal.message && (
                        <p className="text-sm text-primary-400">{proposal.message}</p>
                    )}
                    {dashboard && (
                        <DashboardActionDetails
                            input={proposal.input}
                            format={(value) => reviewCommand(value, false)}
                        />
                    )}
                    {backup ? (
                        <>
                            <DetailFacts
                                layout="row"
                                items={[
                                    { label: "Datastore", value: backup.datastore },
                                    { label: "Group", value: backup.group },
                                    {
                                        label: backup.basis ? "Latest copy" : "Snapshot",
                                        value: <Timestamp value={backup.createdAt} />,
                                    },
                                ]}
                            />
                            {backup.removesProtection ? (
                                <Notice tone="warning">{backup.impact}</Notice>
                            ) : (
                                <p className="text-sm text-primary-300">
                                    {backup.impact}
                                </p>
                            )}
                        </>
                    ) : (
                        !dashboard &&
                        fields.length > 0 && (
                            <dl className="divide-y divide-primary-700 rounded-lg border border-primary-700 bg-surface-card">
                                {fields.map(([key, value]) => (
                                    <div key={key} className="space-y-1 p-3">
                                        <dt className="text-xs font-medium text-primary-400">
                                            {labels[key] ?? key}
                                        </dt>
                                        <dd
                                            data-call-review={
                                                (action && key === "arguments") ||
                                                (ssh && key === "command") ||
                                                (mail && key === "subject") ||
                                                undefined
                                            }
                                            className="text-sm wrap-anywhere whitespace-pre-wrap text-primary-100"
                                        >
                                            <bdi>
                                                {(action && key === "arguments") ||
                                                (ssh && key === "command")
                                                    ? reviewCommand(
                                                          value,
                                                          github || terminal
                                                      )
                                                    : displayValue(value)}
                                            </bdi>
                                        </dd>
                                    </div>
                                ))}
                            </dl>
                        )
                    )}
                    {decide.error && <ErrorNotice error={decide.error} />}
                    <ActionGroup>
                        <Button
                            icon={CircleX}
                            variant={backup?.removesProtection ? "secondary" : "danger"}
                            busy={decide.isPending && decide.variables === false}
                            disabled={decide.isPending}
                            onClick={() => void submit(false).catch(() => {})}
                        >
                            Reject
                        </Button>
                        {canApprove && (
                            <Button
                                icon={Check}
                                variant={backup?.removesProtection ? "danger" : "primary"}
                                busy={decide.isPending && decide.variables === true}
                                disabled={decide.isPending}
                                onClick={() => void submit(true).catch(() => {})}
                            >
                                {backup?.action ??
                                    mail?.action ??
                                    (once ? "Allow once" : "Queue restart")}
                            </Button>
                        )}
                    </ActionGroup>
                </div>
            </section>
        </Modal>
    );
}
