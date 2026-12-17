import type { MiraAgent } from "@homelab/contracts/mira";
import { Badge, buttonStyles, IconButton } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import {
    CodeXml,
    Cpu,
    Eye,
    FilePenLine,
    MessageSquarePlus,
    Pencil,
    Trash2,
} from "lucide-react";

import { AgentPicture } from "./AgentPicture";
import { thinkingName } from "./modelChoices";

/** Show a specialist's purpose, model choice and limits on delegated work.
 * @param props - Public profile, model label and operator-owned management actions.
 * @returns A profile with an unsent chat shortcut and explicit edit and delete triggers.
 */
export function SpecialistCard({
    agent,
    model,
    onEdit,
    onDelete,
}: {
    readonly agent: MiraAgent;
    readonly model: string;
    readonly onEdit: () => void;
    readonly onDelete: () => void;
}) {
    return (
        <li className="@container/profile relative isolate flex min-w-0 flex-col gap-2 overflow-hidden rounded-2xl border border-primary-700/80 bg-surface-card p-4 hover:border-primary-600 motion-safe:transition-colors">
            <header className="flex items-start gap-3">
                <AgentPicture
                    agent={agent}
                    size="lg"
                    className="size-10 before:pointer-events-none before:absolute before:inset-0 before:-z-1 before:bg-inherit before:mask-[linear-gradient(115deg,black,transparent_80%)] before:opacity-10"
                />
                <div className="flex min-w-0 flex-wrap items-center gap-1.5 self-center">
                    <h3 className="font-semibold wrap-anywhere text-primary-50">
                        {agent.name}
                    </h3>
                    {agent.title && <Badge>{agent.title}</Badge>}
                </div>
            </header>
            <p className="flex-1 text-sm leading-relaxed wrap-anywhere text-primary-200">
                {agent.role}
            </p>
            <div className="flex flex-wrap gap-x-3 gap-y-1 text-xs leading-5 wrap-anywhere text-primary-300 [&_svg]:mt-0.5 [&_svg]:shrink-0">
                <p className="flex min-w-0 items-start gap-2">
                    <Cpu size={15} aria-hidden="true" />
                    <span>
                        {model}
                        {agent.effort && " · " + thinkingName(agent.effort)}
                    </span>
                </p>
                <div className="flex flex-wrap gap-x-3 gap-y-1">
                    <span className="sr-only">Delegated access</span>
                    {!agent.changes && !agent.code && (
                        <span className="inline-flex gap-2">
                            <Eye size={15} aria-hidden="true" />
                            Read only
                        </span>
                    )}
                    {agent.changes && (
                        <span
                            className="inline-flex gap-2"
                            title="Create or update tasks and events, and create reports"
                        >
                            <FilePenLine size={15} aria-hidden="true" />
                            Tasks, events and reports
                        </span>
                    )}
                    {agent.code && (
                        <span
                            className="inline-flex gap-2"
                            title="Edit files in the delegating run’s open workspace"
                        >
                            <CodeXml size={15} aria-hidden="true" />
                            Code edits
                        </span>
                    )}
                </div>
            </div>
            <div className="flex flex-wrap items-center gap-1">
                <IconButton
                    label={`Delete ${agent.name}`}
                    icon={Trash2}
                    variant="danger"
                    className="me-auto"
                    onClick={onDelete}
                />
                <IconButton label={`Edit ${agent.name}`} icon={Pencil} onClick={onEdit} />
                <Link
                    to="/mira"
                    search={{ new: true, agent: agent.id }}
                    aria-label={`New chat with ${agent.name}`}
                    title={`New chat with ${agent.name}`}
                    className={buttonStyles({
                        variant: "secondary",
                        size: "sm",
                        className:
                            "min-h-11 @max-[13rem]/profile:size-11 @max-[13rem]/profile:p-0",
                    })}
                >
                    <MessageSquarePlus size={16} aria-hidden="true" />
                    <span className="@max-[13rem]/profile:sr-only">Chat</span>
                </Link>
            </div>
        </li>
    );
}
