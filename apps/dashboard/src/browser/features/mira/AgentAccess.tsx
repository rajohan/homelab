import type { MiraAgent } from "@homelab/contracts/mira";
import { ChoiceBar, DetailSection, IconButton, Inspector, Select } from "@homelab/ui";
import { GitFork, ShieldCheck, X } from "lucide-react";
import { useState } from "react";

import { AgentLabel } from "./AgentLabel";
import { PermissionSummary } from "./PermissionSummary";

/** Try a direct conversation or an assignment chain without changing any specialist or running a tool.
 * @param props - Current public directory, optional first helper and return action.
 * @returns An operator-only preview that uses saved profiles and live grants.
 */
export function AgentAccess({
    agents,
    first,
    onClose,
}: {
    readonly agents: readonly MiraAgent[];
    readonly first?: string | undefined;
    readonly onClose: () => void;
}) {
    const [path, setPath] = useState<string[]>(first ? [first] : []);
    const [mode, setMode] = useState<"chat" | "investigation">("chat");
    const options = agents.map((agent) => ({
        value: agent.id,
        label: <AgentLabel agent={agent}>{agent.name}</AgentLabel>,
    }));
    const slots = path.length < Math.min(agents.length, 3) ? [...path, ""] : path;
    return (
        <Inspector
            icon={ShieldCheck}
            title="Agent access"
            compactTitle="Access"
            returnTo="agents"
            onClose={onClose}
        >
            <div className="space-y-4">
                <DetailSection title="Preview" icon={GitFork}>
                    <ChoiceBar<"chat" | "investigation">
                        value={mode}
                        onChange={setMode}
                        size="field"
                        label="Access context"
                        fullWidth
                        options={[
                            { value: "chat", label: "Chat" },
                            { value: "investigation", label: "Investigation" },
                        ]}
                    />
                    <div className="flex items-center gap-2 text-sm font-medium">
                        <AgentLabel agent="mira">Mira</AgentLabel>
                        <span className="text-xs font-normal text-primary-400">Lead</span>
                    </div>
                    {slots.map((value, index) => {
                        const available = options.filter(
                            (o) => o.value === value || !path.includes(o.value)
                        );
                        return (
                            <div
                                key={value || "add"}
                                className={
                                    path.length > 0 && !value
                                        ? "flex min-w-0 items-center gap-2 pe-13"
                                        : "flex min-w-0 items-center gap-2"
                                }
                            >
                                <span className="grid size-5 shrink-0 place-items-center rounded-full bg-primary-800 text-xs text-primary-300 tabular-nums">
                                    {index + 1}
                                </span>
                                <div className="min-w-0 flex-1">
                                    <Select
                                        label={`Assignment ${index + 1}`}
                                        options={
                                            value
                                                ? available
                                                : [
                                                      {
                                                          value: "",
                                                          label: "Add specialist",
                                                      },
                                                      ...available,
                                                  ]
                                        }
                                        value={value}
                                        onChange={(next) => {
                                            if (next)
                                                setPath([
                                                    ...path.slice(0, index),
                                                    next,
                                                    ...path.slice(index + 1),
                                                ]);
                                        }}
                                    />
                                </div>
                                {value && (
                                    <IconButton
                                        variant="ghost"
                                        icon={X}
                                        label={`Remove assignment ${index + 1}`}
                                        onClick={() =>
                                            setPath(path.filter((id) => id !== value))
                                        }
                                    />
                                )}
                            </div>
                        );
                    })}
                    <p className="text-xs leading-relaxed text-primary-400">
                        {mode === "chat"
                            ? "A specialist leading your chat has the same access as Mira. Nested assignments can only narrow it."
                            : "Operational investigations cannot change services, edit code or delegate new work. Only the selected flow runs."}
                    </p>
                </DetailSection>
                <PermissionSummary
                    selection={{ path, investigation: mode === "investigation" }}
                />
            </div>
        </Inspector>
    );
}
