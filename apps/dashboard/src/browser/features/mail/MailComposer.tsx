import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { ActionGroup, Button, ErrorNotice, Input, Modal, Textarea } from "@homelab/ui";
import { MailCheck, PenLine, Reply } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { MailReview } from "../mira/MailReview";
import { useOperation } from "../operations/useOperation";
import type { Letter } from "./MailThread";

type Request = ToolContracts["mira_mail_prepare"]["input"];
function addresses(text: string) {
    return text
        .split(/[,;\n]/)
        .map((s) => s.trim())
        .filter(Boolean);
}
function recipient(raw: string) {
    return /<([^<>]+)>$/.exec(raw.trim())?.[1] ?? raw;
}

/** Collect plain text for review. A reply always binds to the actual provider message.
 * @returns An editor, then the same immutable review used for agent deliveries.
 */
export function MailComposer({
    inboxId,
    reply,
    onClose,
}: {
    readonly inboxId: string;
    readonly reply?: Letter;
    readonly onClose: () => void;
}) {
    const [id] = useState(() => crypto.randomUUID());
    const [to, setTo] = useState(() => {
        if (!reply) return "";
        return (reply.replyTo.length > 0 ? reply.replyTo : [reply.from])
            .map((value) => recipient(value))
            .join(", ");
    });
    const [cc, setCc] = useState("");
    const [bcc, setBcc] = useState("");
    const [subject, setSubject] = useState(reply?.subject || "");
    const [text, setText] = useState("");
    const [copies, setCopies] = useState(false);
    const prepare = useOperation((input: Request, signal) =>
        api.mira.mail.prepare.mutate(input, { signal })
    );
    if (prepare.isSuccess) return <MailReview draft={prepare.data} onClose={onClose} />;
    return (
        <Modal
            title={reply ? "Reply" : "New message"}
            description={inboxId}
            icon={reply ? Reply : PenLine}
            onClose={onClose}
            dismissible={!prepare.isPending}
        >
            <form
                className="space-y-4 text-sm"
                onSubmit={(e) => {
                    e.preventDefault();
                    if (!prepare.isPending)
                        prepare.mutate({
                            id,
                            inboxId,
                            replyMessageId: reply?.messageId ?? null,
                            content: {
                                to: addresses(to),
                                cc: addresses(cc),
                                bcc: addresses(bcc),
                                subject,
                                text,
                            },
                        });
                }}
            >
                <fieldset className="min-w-0 space-y-3" disabled={prepare.isPending}>
                    <div className="flex items-end gap-2">
                        <label
                            htmlFor={id + "-To"}
                            className="grid min-w-0 flex-1 gap-1.5"
                        >
                            To
                            <Input
                                id={id + "-To"}
                                required
                                data-autofocus={reply ? undefined : true}
                                value={to}
                                onChange={(e) => setTo(e.target.value)}
                                inputMode="email"
                                placeholder="Email addresses"
                            />
                        </label>
                        {!copies && (
                            <Button variant="secondary" onClick={() => setCopies(true)}>
                                Cc / Bcc
                            </Button>
                        )}
                    </div>
                    {copies && (
                        <>
                            <label htmlFor={id + "-Cc"} className="grid gap-1.5">
                                Cc
                                <Input
                                    id={id + "-Cc"}
                                    value={cc}
                                    onChange={(e) => setCc(e.target.value)}
                                    inputMode="email"
                                />
                            </label>
                            <label htmlFor={id + "-Bcc"} className="grid gap-1.5">
                                Bcc
                                <Input
                                    id={id + "-Bcc"}
                                    value={bcc}
                                    onChange={(e) => setBcc(e.target.value)}
                                    inputMode="email"
                                />
                            </label>
                        </>
                    )}
                    <label htmlFor={id + "-Subject"} className="grid gap-1.5">
                        Subject
                        <Input
                            id={id + "-Subject"}
                            required={!reply}
                            readOnly={!!reply}
                            value={subject}
                            maxLength={200}
                            onChange={(e) => setSubject(e.target.value)}
                        />
                    </label>
                    <label htmlFor={id + "-Message"} className="grid gap-1.5">
                        Message
                        <Textarea
                            id={id + "-Message"}
                            required
                            data-autofocus={reply ? true : undefined}
                            maxLength={48_000}
                            rows={7}
                            value={text}
                            onChange={(e) => setText(e.target.value)}
                        />
                    </label>
                </fieldset>
                {prepare.error && <ErrorNotice error={prepare.error} />}
                <ActionGroup>
                    <Button
                        variant="secondary"
                        disabled={prepare.isPending}
                        onClick={onClose}
                    >
                        Cancel
                    </Button>
                    <Button
                        type="submit"
                        icon={MailCheck}
                        busy={prepare.isPending}
                        disabled={
                            !to.trim() || (!reply && !subject.trim()) || !text.trim()
                        }
                    >
                        Review
                    </Button>
                </ActionGroup>
            </form>
        </Modal>
    );
}
