import { CircleX, ImagePlus } from "lucide-react";
import { useId, useState } from "react";

import { ActionGroup } from "../Button/ActionGroup";
import { Button } from "../Button/Button";
import { Input } from "../Input/Input";
import { Modal } from "../Modal/Modal";
import { markdownImageUrl } from "./markdownImageUrl";
import { showExternalImage } from "./useShownExternalImage";

/** Insert an image at the saved selection from a local asset or an HTTPS address.
 * @returns The shared dashboard dialog with address and alternative text fields.
 */
export function MarkdownInsertImage({
    onInsert,
    onClose,
}: {
    onInsert: (url: string, alt: string) => void;
    onClose: () => void;
}) {
    const id = useId();
    const [url, setUrl] = useState(""),
        [alt, setAlt] = useState("");
    const source = url.trim();
    const valid = Boolean(markdownImageUrl(source));
    return (
        <Modal
            title="Insert image"
            icon={ImagePlus}
            onClose={onClose}
            footer={
                <ActionGroup>
                    <Button icon={CircleX} variant="secondary" onClick={onClose}>
                        Cancel
                    </Button>
                    <Button icon={ImagePlus} type="submit" form={id} disabled={!valid}>
                        Insert image
                    </Button>
                </ActionGroup>
            }
        >
            <form
                id={id}
                className="grid gap-3"
                onSubmit={(e) => {
                    e.preventDefault();
                    e.stopPropagation();
                    if (!valid) return;
                    // The operator entered this address, so it needs no second request to show.
                    showExternalImage(source);
                    onInsert(source, alt.trim());
                }}
            >
                <label htmlFor={id + "-url"} className="grid gap-1 text-sm">
                    Image address
                    <Input
                        id={id + "-url"}
                        data-autofocus
                        value={url}
                        placeholder="https://…"
                        onChange={(e) => setUrl(e.target.value)}
                    />
                </label>
                {source && !valid && (
                    <p className="text-sm text-primary-300">
                        Enter an HTTPS image URL or a local image path.
                    </p>
                )}
                <label htmlFor={id + "-alt"} className="grid gap-1 text-sm">
                    Alternative text
                    <Input
                        id={id + "-alt"}
                        value={alt}
                        placeholder="Describe the image"
                        onChange={(e) => setAlt(e.target.value)}
                    />
                </label>
            </form>
        </Modal>
    );
}
