import { GitPullRequest } from "lucide-react";

import { ChatActivityDisclosure } from "./ChatActivityDisclosure";
import { useGitHistory } from "./useGitHistory";

/** Keep the latest linked PR or local change reachable without opening a second workspace.
 * @param props - Current chat, refresh policy and pane selection.
 * @returns A local summary. It never starts an external inspection.
 */
export function GitShortcut({
    conversation,
    active,
    onOpen,
    expanded,
}: {
    readonly conversation: string;
    readonly active: boolean;
    readonly expanded: boolean;
    readonly onOpen: (button: HTMLButtonElement) => void;
}) {
    const history = useGitHistory({ kind: "chat", id: conversation }, active);
    const rows = history.data?.pages[0]?.rows ?? [];
    const recent = rows.find((row) => row.number) ?? rows[0];
    if (!recent && !history.error) return null;
    return (
        <ChatActivityDisclosure
            label="Git"
            count={recent?.number ? "#" + recent.number : undefined}
            summary={recent?.path ?? recent?.title ?? "Activity unavailable"}
            controls={"chat-workspace-" + conversation}
            open={expanded}
            icon={GitPullRequest}
            warning={!!history.error}
            onToggle={onOpen}
        />
    );
}
