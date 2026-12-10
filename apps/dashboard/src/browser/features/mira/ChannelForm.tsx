import type { MiraChannel } from "@homelab/contracts/mira";
import {
    ActionGroup,
    Button,
    Checkbox,
    ErrorNotice,
    FormField,
    Input,
    Modal,
    Select,
    Textarea,
} from "@homelab/ui";
import { Ban, Save } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { MIRA } from "./agentAppearance";
import { AgentPicture } from "./AgentPicture";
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
    const [name, setName] = useState(channel?.name ?? "");
    const [purpose, setPurpose] = useState(channel?.purpose ?? "");
    const [members, setMembers] = useState<string[]>(channel?.members ?? []);
    const [leader, setLeader] = useState(channel?.leader ?? "");
    const lead = members.includes(leader) ? leader : "";
    const save = useOperation(() =>
        api.mira.channels.save.mutate({
            ...(channel ? { id: channel.id, version: channel.version } : {}),
            name: name.trim().replace(/^#/u, ""),
            purpose,
            members,
            leader: lead || null,
        })
    );
    const available = agents.data ?? [];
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
                    void save
                        .mutateAsync(undefined)
                        .then(onClose)
                        .catch(() => {});
                }}
            >
                <FormField label="Name" description="Shown as #name, such as #research.">
                    <Input
                        value={name}
                        onChange={(event) => setName(event.target.value)}
                        required
                        maxLength={40}
                    />
                </FormField>
                <FormField
                    label="Purpose"
                    description="What the channel is for. The agents in its threads are told."
                >
                    <Textarea
                        value={purpose}
                        onChange={(event) => setPurpose(event.target.value)}
                        rows={3}
                        maxLength={2000}
                    />
                </FormField>
                <fieldset className="space-y-2">
                    <legend className="text-sm font-medium text-primary-100">
                        Members
                    </legend>
                    <p className="text-sm text-primary-300">
                        Up to {MEMBERS} agents. @all in a thread names every member and
                        the leader.
                    </p>
                    {available.length === 0 && (
                        <p className="text-sm text-primary-400">
                            No agents yet. Add them in Agents; until then Mira answers
                            alone.
                        </p>
                    )}
                    {available.map((agent) => {
                        const checked = members.includes(agent.id);
                        return (
                            <div
                                key={agent.id}
                                className="flex items-center gap-3 text-sm"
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
                                <span className="min-w-0">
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
                <FormField
                    label="Leader"
                    description="Answers a message in a thread that names no one."
                >
                    <Select
                        label="Channel leader"
                        value={lead}
                        disabled={save.isPending}
                        options={[
                            {
                                value: "",
                                label: (
                                    <>
                                        <AgentPicture
                                            agent="mira"
                                            size="xs"
                                            className="mr-1.5 align-middle"
                                        />
                                        {MIRA.name}
                                    </>
                                ),
                            },
                            ...available
                                .filter((agent) => members.includes(agent.id))
                                .map((agent) => ({
                                    value: agent.id,
                                    label: (
                                        <>
                                            <AgentPicture
                                                agent={agent}
                                                size="xs"
                                                className="mr-1.5 align-middle"
                                            />
                                            {agent.name}
                                        </>
                                    ),
                                })),
                        ]}
                        onChange={setLeader}
                    />
                </FormField>
                {save.error && <ErrorNotice error={save.error} />}
                <ActionGroup>
                    <Button
                        icon={Ban}
                        variant="secondary"
                        disabled={save.isPending}
                        onClick={onClose}
                    >
                        Cancel
                    </Button>
                    <Button
                        icon={Save}
                        type="submit"
                        busy={save.isPending}
                        disabled={!name.trim().replace(/^#/u, "")}
                    >
                        Save channel
                    </Button>
                </ActionGroup>
            </form>
        </Modal>
    );
}
