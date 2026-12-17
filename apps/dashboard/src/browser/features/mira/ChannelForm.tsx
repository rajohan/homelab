import type { MiraChannel } from "@homelab/contracts/mira";
import {
    Button,
    FormField,
    Input,
    Inspector,
    MultiSelect,
    Notice,
    QueryStatus,
    Select,
    Textarea,
} from "@homelab/ui";
import { UserMinus, Users } from "lucide-react";
import { useRef, useState } from "react";

import { api } from "../../api/client";
import { EditorActions } from "../operations/EditorActions";
import { useOperation } from "../operations/useOperation";
import { MIRA } from "./agentAppearance";
import { AgentLabel } from "./AgentLabel";
import { AgentPicture } from "./AgentPicture";
import { useAgents } from "./useAgents";

/**
 * The fields of a channel: its name, what it is for, its agents and who leads it.
 * @returns A version-checked form using shared form controls.
 */
export function ChannelForm({
    channel,
    onClose,
}: {
    readonly channel?: MiraChannel | undefined;
    readonly onClose: () => void;
}) {
    const agents = useAgents();
    const channelNameField = useRef<HTMLInputElement>(null);
    const memberList = useRef<HTMLButtonElement>(null);
    const [name, setName] = useState(channel?.name ?? "");
    const [purpose, setPurpose] = useState(channel?.purpose ?? "");
    const [members, setMembers] = useState<string[]>(channel?.members ?? []);
    const [leader, setLeader] = useState(channel?.leader ?? "");
    const channelName = name.trim().replace(/^#/u, "").trim();
    const available = agents.data ?? [];
    const present = members.filter((id) => available.some((agent) => agent.id === id));
    const lead = present.includes(leader) ? leader : "";
    const missing = agents.isSuccess && present.length !== members.length;
    const canSave =
        !!channelName && !missing && (agents.isSuccess || members.length === 0);
    const save = useOperation((_: void, signal) =>
        api.mira.channels.save.mutate(
            {
                ...(channel ? { id: channel.id, version: channel.version } : {}),
                name: channelName,
                purpose,
                members,
                leader: lead || null,
            },
            { signal }
        )
    );
    return (
        <Inspector
            editor
            returnTo="chat history"
            title={channel ? "Edit channel" : "New channel"}
            onClose={onClose}
            dismissible={!save.isPending}
        >
            <form
                className="space-y-4"
                onSubmit={(event) => {
                    event.preventDefault();
                    if (!canSave || save.isPending) return;
                    void save
                        .mutateAsync(undefined)
                        .then(onClose)
                        .catch(() => {});
                }}
            >
                <FormField label="Name">
                    <Input
                        ref={channelNameField}
                        value={name}
                        disabled={save.isPending}
                        onChange={(event) => setName(event.target.value)}
                        required
                        maxLength={40}
                    />
                </FormField>
                <FormField label="Purpose">
                    <Textarea
                        value={purpose}
                        disabled={save.isPending}
                        onChange={(event) => setPurpose(event.target.value)}
                        rows={3}
                        maxLength={2000}
                    />
                </FormField>
                <QueryStatus query={agents} label="Loading agents…" />
                {agents.isSuccess && available.length === 0 && (
                    <p className="text-sm text-primary-400">
                        Mira answers alone. Add specialists in Settings.
                    </p>
                )}
                {(available.length > 0 || missing) && (
                    <MultiSelect
                        label="Members"
                        icon={Users}
                        placeholder="Choose specialists"
                        bulk
                        triggerRef={memberList}
                        options={available.map((agent) => ({
                            value: agent.id,
                            label: agent.name,
                            icon: (
                                <AgentPicture
                                    agent={agent}
                                    size="xs"
                                    className="mt-0.5"
                                />
                            ),
                            detail: agent.role,
                        }))}
                        value={members}
                        disabled={
                            save.isPending || !agents.isSuccess || available.length === 0
                        }
                        onChange={(next) => {
                            setMembers(next);
                            if (!next.includes(leader)) setLeader("");
                        }}
                    />
                )}
                <FormField label="Leader">
                    <Select
                        label="Channel leader"
                        value={lead}
                        disabled={save.isPending || missing || !agents.isSuccess}
                        options={[
                            {
                                value: "",
                                label: <AgentLabel agent="mira">{MIRA.name}</AgentLabel>,
                            },
                            ...available
                                .filter((agent) => members.includes(agent.id))
                                .map((agent) => ({
                                    value: agent.id,
                                    label: (
                                        <AgentLabel agent={agent}>
                                            {agent.name}
                                        </AgentLabel>
                                    ),
                                })),
                        ]}
                        onChange={setLeader}
                    />
                </FormField>
                {missing && (
                    <Notice tone="warning">
                        <p>A selected agent is no longer available.</p>
                        <Button
                            className="mt-2 whitespace-normal"
                            icon={UserMinus}
                            size="sm"
                            variant="secondary"
                            disabled={save.isPending}
                            onClick={() => {
                                setMembers(present);
                                setLeader(lead);
                                (memberList.current?.disabled
                                    ? channelNameField
                                    : memberList
                                ).current?.focus();
                            }}
                        >
                            Remove from draft
                        </Button>
                    </Notice>
                )}
                <EditorActions
                    label="Save channel"
                    onClose={onClose}
                    pending={save.isPending}
                    disabled={!canSave}
                    error={save.error}
                />
            </form>
        </Inspector>
    );
}
