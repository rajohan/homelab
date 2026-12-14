import { CircleX, Link, Unlink } from "lucide-react";
import { useId, useState } from "react";

import { ActionGroup } from "../Button/ActionGroup";
import { Button } from "../Button/Button";
import { Input } from "../Input/Input";
import { Modal } from "../Modal/Modal";

/** Change the address without changing the selected text or its formatting.
 * @returns The shared link editor for the toolbar and context menu.
 */
export function MarkdownLinkDialog({
    address,
    onApply,
    onClose,
}: {
    address: string | undefined;
    onApply: (url: string | null) => void;
    onClose: () => void;
}) {
    const id = useId();
    const [value, setValue] = useState(address ?? "");
    const url = value.trim();
    const editing = address !== undefined;
    const valid =
        /^(?:https?:\/\/|mailto:|\/(?!\/)|#)/i.test(url) &&
        !url.includes("\\") &&
        URL.canParse(url, "https://example.invalid/");
    return (
        <Modal
            title={editing ? "Edit link" : "Insert link"}
            icon={Link}
            onClose={onClose}
            footer={
                <ActionGroup>
                    {editing && (
                        <Button
                            icon={Unlink}
                            variant="secondary"
                            onClick={() => onApply(null)}
                        >
                            Remove link
                        </Button>
                    )}
                    <Button icon={CircleX} variant="secondary" onClick={onClose}>
                        Cancel
                    </Button>
                    <Button icon={Link} type="submit" form={id} disabled={!valid}>
                        {editing ? "Save" : "Insert link"}
                    </Button>
                </ActionGroup>
            }
        >
            <form
                id={id}
                onSubmit={(event) => {
                    event.preventDefault();
                    event.stopPropagation();
                    if (valid) onApply(url);
                }}
            >
                <label htmlFor={id + "-url"} className="grid gap-1 text-sm">
                    Link address
                    <Input
                        id={id + "-url"}
                        data-autofocus
                        value={value}
                        inputMode="url"
                        placeholder="https://"
                        onChange={(event) => setValue(event.target.value)}
                    />
                </label>
                {url && !valid && (
                    <p role="alert" className="mt-2 text-sm text-red-300">
                        Enter a web address, mailto link, local path or #section.
                    </p>
                )}
            </form>
        </Modal>
    );
}
