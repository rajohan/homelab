import type { MiraChannel } from "@homelab/contracts/mira";
import {
    Button,
    Checkbox,
    ErrorNotice,
    FormField,
    Input,
    LoadingState,
    Modal,
    Notice,
    Select,
    Textarea,
} from "@homelab/ui";
import { UserMinus } from "lucide-react";
import { useRef, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { MIRA } from "./agentAppearance";
import { AgentLabel } from "./AgentLabel";
import { AgentPicture } from "./AgentPicture";
import { EditorActions } from "./EditorActions";
import { useAgents } from "./useAgents";

/** One fewer than a message can address, so `@all` reaches every member and the leader. */
const MEMBERS = 7;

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
    const memberList = useRef<HTMLFieldSetElement>(null);
    const [name, setName] = useState(channel?.name ?? "");
    const [purpose, setPurpose] = useState(channel?.purpose ?? "");
    const [members, setMembers] = useState<string[]>(channel?.members ?? []);
    const [leader, setLeader] = useState(channel?.leader ?? "");
    const lead = members.includes(leader) ? leader : "";
    const channelName = name.trim().replace(/^#/u, "").trim();
    const available = agents.data ?? [];
    const present = members.filter((id) => available.some((agent) => agent.id === id));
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
        <Modal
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
                <fieldset
                    ref={memberList}
                    tabIndex={-1}
                    className="min-w-0 space-y-2 rounded-lg focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent-300"
                >
                    <legend className="text-sm font-medium text-primary-100">
                        Members
                    </legend>
                    {agents.isPending && <LoadingState label="Loading agents…" />}
                    {agents.error && <ErrorNotice error={agents.error} />}
                    {agents.isSuccess && available.length === 0 && (
                        <p className="text-sm text-primary-400">
                            Mira answers alone. Add specialists in Settings.
                        </p>
                    )}
                    {available.map((agent) => {
                        const checked = members.includes(agent.id);
                        return (
                            <div
                                key={agent.id}
                                className="flex items-start gap-3 text-sm"
                            >
                                <Checkbox
                                    checked={checked}
                                    disabled={
                                        save.isPending ||
                                        (!checked && members.length >= MEMBERS)
                                    }
                                    label={`Member: ${agent.name}`}
                                    onChange={(next) =>
                                        setMembers((current) =>
                                            next
                                                ? [...current, agent.id]
                                                : current.filter((id) => id !== agent.id)
                                        )
                                    }
                                />
                                <AgentPicture agent={agent} />
                                <span className="min-w-0 wrap-anywhere">
                                    <span className="font-medium text-primary-100">
                                        {agent.name}
                                    </span>
                                    <span className="text-primary-300">
                                        {" · "}
                                        {agent.role}
                                    </span>
                                </span>
                            </div>
                        );
                    })}
                </fieldset>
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
                                memberList.current?.focus();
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
        </Modal>
    );
}
