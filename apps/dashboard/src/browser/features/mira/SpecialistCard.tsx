import type { MiraAgent, MiraFlow } from "@homelab/contracts/mira";
import { Badge, BreakableName, buttonStyles, DropdownMenu } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import {
    CodeXml,
    Cpu,
    Eye,
    FilePenLine,
    GitFork,
    MessageSquarePlus,
    Pencil,
    ShieldCheck,
    Trash2,
} from "lucide-react";

import { AgentPicture } from "./AgentPicture";
import { thinkingName } from "./modelChoices";

/** Show a specialist's saved role and delegation limits without loading private instructions.
 * @param props - Directory entry, readable model name, assigned flow and explicit operator actions.
 * @returns A profile that opens the editor, starts a chat or seeds an unsaved flow.
 */
export function SpecialistCard({
    agent,
    model,
    flow,
    onAccess,
    onEdit,
    onDelete,
    onCreateFlow,
}: {
    readonly agent: MiraAgent;
    readonly model: string;
    readonly flow: MiraFlow | undefined;
    readonly onAccess: () => void;
    readonly onEdit: () => void;
    readonly onDelete: () => void;
    readonly onCreateFlow: () => void;
}) {
    return (
        <li className="group/profile @container/profile relative isolate flex min-w-0 flex-col gap-2.5 overflow-hidden rounded-xl border border-white/8 bg-surface-card p-3 transition-colors focus-within:border-accent-400/50 hover:border-white/18 motion-reduce:transition-none">
            <div className="flex min-w-0 items-start gap-1.5">
                <button
                    type="button"
                    aria-label={`Edit ${agent.name}`}
                    onClick={onEdit}
                    className="group/edit flex min-h-11 min-w-0 flex-1 cursor-pointer items-start gap-2.5 rounded-lg text-start focus-visible:outline-2 focus-visible:outline-accent-300 @max-[17rem]/profile:gap-2"
                >
                    <AgentPicture
                        agent={agent}
                        size="md"
                        className="mt-0.5 size-10 rounded-xl before:pointer-events-none before:absolute before:inset-0 before:-z-1 before:bg-inherit before:mask-[linear-gradient(110deg,black,transparent_85%)] before:opacity-10 before:transition-opacity group-hover/profile:before:opacity-16 motion-reduce:before:transition-none @max-[17rem]/profile:size-8"
                    />
                    <span className="min-w-0 flex-1 self-center">
                        <span className="flex min-w-0 flex-wrap items-start gap-x-2 gap-y-1">
                            <span className="text-sm font-semibold wrap-anywhere text-primary-50 group-hover/edit:text-link-hover">
                                <BreakableName>{agent.name}</BreakableName>
                            </span>
                            {agent.title && (
                                <Badge className="@max-[20rem]/profile:hidden">
                                    <span className="min-w-0">
                                        <BreakableName>{agent.title}</BreakableName>
                                    </span>
                                </Badge>
                            )}
                        </span>
                        <span className="mt-1 hidden text-xs leading-5 wrap-anywhere text-primary-300 @min-[21rem]/profile:block">
                            <BreakableName>{agent.role}</BreakableName>
                        </span>
                    </span>
                    <Pencil
                        size={15}
                        aria-hidden="true"
                        className="mt-3.5 shrink-0 text-primary-400 group-hover/edit:text-accent-300 @max-[21rem]/profile:hidden"
                    />
                </button>
                <div className="flex shrink-0 items-center gap-1">
                    <Link
                        to="/mira"
                        search={{ new: true, agent: agent.id }}
                        aria-label={`New chat with ${agent.name}`}
                        title={`New chat with ${agent.name}`}
                        className={buttonStyles({
                            variant: "ghost",
                            size: "sm",
                            className: "size-11 min-h-0 p-0 text-primary-200 sm:min-h-0",
                        })}
                    >
                        <MessageSquarePlus size={18} aria-hidden="true" />
                    </Link>
                    <DropdownMenu
                        label={`Actions for ${agent.name}`}
                        actions={[
                            {
                                id: "edit",
                                label: "Edit agent",
                                icon: Pencil,
                                onSelect: onEdit,
                            },
                            {
                                id: "access",
                                label: "Inspect access",
                                icon: ShieldCheck,
                                onSelect: onAccess,
                            },
                            {
                                id: "flow",
                                label: "Start a new flow",
                                icon: GitFork,
                                onSelect: onCreateFlow,
                            },
                            {
                                id: "delete",
                                label: "Delete agent",
                                icon: Trash2,
                                danger: true,
                                onSelect: onDelete,
                            },
                        ]}
                    />
                </div>
            </div>
            {agent.title && (
                <Badge className="self-start @min-[20rem]/profile:hidden">
                    <span className="min-w-0">
                        <BreakableName>{agent.title}</BreakableName>
                    </span>
                </Badge>
            )}
            <p className="text-sm leading-5 wrap-anywhere text-primary-300 @min-[21rem]/profile:hidden">
                <BreakableName>{agent.role}</BreakableName>
            </p>
            <div className="flex flex-wrap items-start gap-x-4 gap-y-1.5 border-t border-white/8 pt-2.5 text-xs leading-5 wrap-anywhere text-primary-300 [&_svg]:mt-0.5 [&_svg]:shrink-0 [&>span]:inline-flex [&>span]:min-w-0 [&>span]:items-start [&>span]:gap-1.5">
                <span>
                    <Cpu size={15} aria-hidden="true" />
                    <span>
                        <BreakableName>{model}</BreakableName>
                        {agent.effort && " · " + thinkingName(agent.effort)}
                    </span>
                </span>
                {!agent.changes && !agent.code && (
                    <span>
                        <Eye size={15} aria-hidden="true" />
                        Read only
                    </span>
                )}
                {agent.changes && (
                    <span>
                        <FilePenLine size={15} aria-hidden="true" />
                        Tasks, events and reports
                    </span>
                )}
                {agent.code && (
                    <span>
                        <CodeXml size={15} aria-hidden="true" />
                        Code edits
                    </span>
                )}
                {agent.flowId && (
                    <span className="text-accent-300">
                        <GitFork size={15} aria-hidden="true" />
                        <span>
                            <span className="sr-only">Default flow </span>
                            <BreakableName>
                                {flow?.name ?? "Flow unavailable"}
                            </BreakableName>
                        </span>
                    </span>
                )}
            </div>
        </li>
    );
}
