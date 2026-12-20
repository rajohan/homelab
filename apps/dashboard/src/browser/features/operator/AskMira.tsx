import { DropdownMenu, Inspector, LoadingState } from "@homelab/ui";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import {
    Bot,
    ListPlus,
    ListTodo,
    MessageCircleQuestion,
    ScanSearch,
    TextSearch,
} from "lucide-react";
import { lazy, Suspense, useState } from "react";

import { contextualRequest, prepareQuestion, type Subject } from "./operatorContext";

const TaskEditor = lazy(async () => {
    const { TaskEditor: Editor } = await import("../mira/TaskEditor");
    return { default: Editor };
});

/** Offer a contextual chat or task without contacting an agent on selection.
 * @param props - Identifiers and measured values from the current view.
 * @returns A shared menu and, on explicit request, the normal task editor. */
export function AskMira({ subject }: { readonly subject: Subject }) {
    const client = useQueryClient();
    const navigate = useNavigate();
    const [seed, setSeed] = useState<ReturnType<typeof contextualRequest>>();
    const close = () => setSeed(undefined);
    const ask = (kind: "investigate" | "explain" | "ask") =>
        void navigate(
            prepareQuestion(client, contextualRequest(subject, kind).description)
        );
    return (
        <>
            <DropdownMenu
                label={
                    subject.kind === "logs"
                        ? "Ask Mira about these logs"
                        : "Ask Mira about this " + subject.kind
                }
                icon={Bot}
                actions={[
                    {
                        id: "investigate",
                        label: "Investigate",
                        icon: ScanSearch,
                        onSelect: () => ask("investigate"),
                    },
                    {
                        id: "explain",
                        label: "Explain",
                        icon: TextSearch,
                        onSelect: () => ask("explain"),
                    },
                    {
                        id: "ask",
                        label: "Ask Mira",
                        icon: MessageCircleQuestion,
                        onSelect: () => ask("ask"),
                    },
                    {
                        id: "task",
                        label: "Create task",
                        icon: ListPlus,
                        onSelect: () =>
                            setSeed(contextualRequest(subject, "investigate")),
                    },
                ]}
            />
            {seed && (
                <Suspense
                    fallback={
                        <Inspector
                            title="New task"
                            icon={ListTodo}
                            editor
                            returnTo="source"
                            onClose={close}
                        >
                            <LoadingState label="Opening task editor…" />
                        </Inspector>
                    }
                >
                    <TaskEditor seed={seed} onClose={close} />
                </Suspense>
            )}
        </>
    );
}
