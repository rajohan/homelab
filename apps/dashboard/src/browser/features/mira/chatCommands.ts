import {
    Brain,
    CircleHelp,
    Cpu,
    Files,
    Network,
    SlidersHorizontal,
    Square,
    Target,
} from "lucide-react";
import { createContext } from "react";

export const chatCommands = [
    { key: "/goal", label: "Set or view the chat goal", icon: Target },
    { key: "/model", label: "Model, thinking and speed", icon: Cpu },
    { key: "/settings", label: "Chat settings", icon: SlidersHorizontal },
    { key: "/files", label: "Attach files", icon: Files },
    { key: "/memory", label: "Saved memories", icon: Brain },
    { key: "/assignments", label: "Delegated work", icon: Network },
    { key: "/stop", label: "Stop the current run", icon: Square },
    { key: "/help", label: "Chat commands", icon: CircleHelp },
] as const;

export type ChatCommand = (typeof chatCommands)[number];
export const ChatCommandsContext = createContext<
    readonly (ChatCommand & { run: (() => void) | undefined })[]
>([]);

/** Recognize whole commands in a chat draft. Paths and code remain ordinary messages.
 * @param text - Markdown as it would be sent.
 * @returns A local command, a goal objective, or no command.
 */
export function chatCommand(text: string) {
    const value = text.trimEnd();
    if (value === "/") return { key: "/help", goal: "" } as const;
    const goal = /^\/goal\s+([\s\S]+)$/u.exec(value)?.[1];
    if (goal) return { key: "/goal", goal: goal.trim() } as const;
    const command = chatCommands.find(({ key }) => key === value);
    return command && { key: command.key, goal: "" };
}

/** Build the operator message for both initial submission and a retry.
 * @param text - The current draft, including any explicit goal command.
 * @returns Only the objective for a goal, otherwise the original Markdown.
 */
export function chatMessage(text: string) {
    const command = chatCommand(text);
    if (!command) return { text };
    if (!command.goal) throw new Error("Use the composer to run this chat command.");
    return { text: command.goal, startGoal: true };
}
