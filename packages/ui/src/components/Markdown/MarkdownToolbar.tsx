import { $createCodeNode } from "@lexical/code-core";
import { INSERT_HORIZONTAL_RULE_COMMAND } from "@lexical/extension";
import { $createLinkNode, TOGGLE_LINK_COMMAND } from "@lexical/link";
import {
    $isListNode,
    INSERT_CHECK_LIST_COMMAND,
    INSERT_ORDERED_LIST_COMMAND,
    INSERT_UNORDERED_LIST_COMMAND,
    type ListType,
    REMOVE_LIST_COMMAND,
} from "@lexical/list";
import { useLexicalComposerContext } from "@lexical/react/LexicalComposerContext";
import {
    $createHeadingNode,
    $createQuoteNode,
    $isHeadingNode,
    type HeadingTagType,
} from "@lexical/rich-text";
import { $setBlocksType } from "@lexical/selection";
import { INSERT_TABLE_COMMAND } from "@lexical/table";
import {
    $createParagraphNode,
    $createTextNode,
    $getNodeByKey,
    $getRoot,
    $getSelection,
    $isRangeSelection,
    $isTextNode,
    $selectAll,
    $setSelection,
    CAN_REDO_COMMAND,
    CAN_UNDO_COMMAND,
    COMMAND_PRIORITY_LOW,
    FORMAT_TEXT_COMMAND,
    mergeRegister,
    PASTE_COMMAND,
    type RangeSelection,
    REDO_COMMAND,
    type TextFormatType,
    UNDO_COMMAND,
} from "lexical";
import {
    Bold,
    ClipboardPaste,
    Code,
    CodeXml,
    Copy,
    Eraser,
    EyeOff,
    Highlighter,
    ImagePlus,
    Italic,
    Link as LinkIcon,
    Link2,
    List,
    ListOrdered,
    ListTodo,
    Quote,
    Redo2,
    Scissors,
    SeparatorHorizontal,
    Strikethrough,
    Subscript,
    Superscript,
    Table2,
    TextSelect,
    Underline,
    Undo2,
    Unlink,
} from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";

import { Button } from "../Button/Button";
import { IconButton } from "../Button/IconButton";
import { DropdownMenu } from "../DropdownMenu/DropdownMenu";
import { Input } from "../Input/Input";
import { Popover } from "../Popover/Popover";
import { Select } from "../Select/Select";
import { copiedMarkdown } from "./markdownClipboard";
import { MarkdownContextMenu } from "./MarkdownContextMenu";
import { $makeMarkdownImage } from "./MarkdownImageNode";
import { MarkdownInsertImage } from "./MarkdownInsertImage";
import { MarkdownToolbarActions } from "./MarkdownToolbarActions";

const headings = ["h1", "h2", "h3", "h4", "h5", "h6"] as const;
const blockOptions = [
    { value: "paragraph", label: "Text" },
    ...headings.map((tag, i) => ({ value: tag, label: "Heading " + (i + 1) })),
];
const marks = [
    { id: "bold", label: "Bold", icon: Bold },
    { id: "italic", label: "Italic", icon: Italic },
    { id: "underline", label: "Underline", icon: Underline },
    { id: "code", label: "Inline code", icon: Code },
] as const;
const lists = [
    {
        id: "bullet",
        label: "Bullet list",
        icon: List,
        command: INSERT_UNORDERED_LIST_COMMAND,
    },
    {
        id: "number",
        label: "Numbered list",
        icon: ListOrdered,
        command: INSERT_ORDERED_LIST_COMMAND,
    },
    {
        id: "check",
        label: "Checklist",
        icon: ListTodo,
        command: INSERT_CHECK_LIST_COMMAND,
    },
] as const;
const initial = {
    block: "paragraph",
    bold: false,
    italic: false,
    underline: false,
    highlight: false,
    code: false,
    list: "" as ListType | "",
};

// Text style is always present. All other controls, including those the container
// hides, are reached with arrows. Leave the editor and popover tab order alone.
function setToolbarEntry(toolbar: HTMLDivElement | null, active?: HTMLButtonElement) {
    if (!toolbar) return;
    const buttons = toolbar.querySelectorAll("button");
    const entry = active ?? buttons[0];
    for (const button of buttons) button.tabIndex = button === entry ? 0 : -1;
}

/** Format the current selection in a non-chat Markdown field.
 * @returns Shared block, inline and insertion controls with a compact overflow menu.
 */
export function MarkdownToolbar({
    label,
    disabled,
    chat,
}: {
    readonly chat: boolean;
    readonly label: string;
    readonly disabled: boolean;
}) {
    const [editor] = useLexicalComposerContext();
    const linkId = useId();
    const [clipboardHint, setClipboardHint] = useState("");
    const [insertingImage, setInsertingImage] = useState(false);
    const saved = useRef<RangeSelection | null>(null);
    const [active, setActive] = useState(initial);
    const [undo, setUndo] = useState(false),
        [redo, setRedo] = useState(false);
    const [url, setUrl] = useState("");
    useEffect(
        () =>
            mergeRegister(
                editor.registerUpdateListener(({ editorState }) =>
                    editorState.read(() => {
                        const s = $getSelection();
                        if (!$isRangeSelection(s)) return;
                        saved.current = s.clone();
                        const anchor = s.anchor.getNode();
                        const parents = [anchor, ...anchor.getParents()];
                        const h = parents.find((node) => $isHeadingNode(node)),
                            l = parents.find((node) => $isListNode(node));
                        const next: typeof initial = {
                            block: h?.getTag() ?? "paragraph",
                            list: l?.getListType() ?? "",
                            bold: s.hasFormat("bold"),
                            italic: s.hasFormat("italic"),
                            underline: s.hasFormat("underline"),
                            highlight: s.hasFormat("highlight"),
                            code: s.hasFormat("code"),
                        };
                        setActive((prev) =>
                            prev.block === next.block &&
                            prev.list === next.list &&
                            prev.bold === next.bold &&
                            prev.italic === next.italic &&
                            prev.underline === next.underline &&
                            prev.highlight === next.highlight &&
                            prev.code === next.code
                                ? prev
                                : next
                        );
                    })
                ),
                editor.registerCommand(
                    CAN_UNDO_COMMAND,
                    (yes) => {
                        setUndo(yes);
                        return false;
                    },
                    COMMAND_PRIORITY_LOW
                ),
                editor.registerCommand(
                    CAN_REDO_COMMAND,
                    (yes) => {
                        setRedo(yes);
                        return false;
                    },
                    COMMAND_PRIORITY_LOW
                )
            ),
        [editor]
    );
    function apply(action: (s: RangeSelection) => void) {
        if (disabled || !editor.isEditable()) return;
        editor.update(
            () => {
                let s = $getSelection();
                if (!$isRangeSelection(s)) {
                    const last = saved.current;
                    if (
                        last &&
                        $getNodeByKey(last.anchor.key) &&
                        $getNodeByKey(last.focus.key)
                    ) {
                        s = last.clone();
                        $setSelection(s);
                    } else s = $getRoot().selectEnd();
                }
                if ($isRangeSelection(s)) action(s);
            },
            { discrete: true }
        );
        editor.focus();
    }
    const format = (mark: TextFormatType) =>
        apply(() => editor.dispatchCommand(FORMAT_TEXT_COMMAND, mark));
    const listActions = lists.map((item) => ({
        ...item,
        onSelect: () =>
            apply(() =>
                editor.dispatchCommand(
                    active.list === item.id ? REMOVE_LIST_COMMAND : item.command,
                    undefined
                )
            ),
    }));
    const more = [
        {
            id: "insert-image",
            label: "Insert image",
            icon: ImagePlus,
            onSelect: () => setInsertingImage(true),
        },
        {
            id: "rule",
            label: "Horizontal rule",
            icon: SeparatorHorizontal,
            onSelect: () =>
                apply(() =>
                    editor.dispatchCommand(INSERT_HORIZONTAL_RULE_COMMAND, undefined)
                ),
        },
        {
            id: "sub",
            label: "Subscript",
            icon: Subscript,
            onSelect: () => format("subscript"),
        },
        {
            id: "sup",
            label: "Superscript",
            icon: Superscript,
            onSelect: () => format("superscript"),
        },
        {
            id: "highlight",
            label: "Highlight",
            icon: Highlighter,
            pressed: active.highlight,
            onSelect: () => format("highlight"),
        },
        {
            id: "quote",
            label: "Blockquote",
            icon: Quote,
            onSelect: () => apply((s) => $setBlocksType(s, () => $createQuoteNode())),
        },
        {
            id: "block-code",
            label: "Code block",
            icon: CodeXml,
            onSelect: () => apply((s) => $setBlocksType(s, () => $createCodeNode())),
        },
        {
            id: "table",
            label: "Insert table",
            icon: Table2,
            onSelect: () =>
                apply(() =>
                    editor.dispatchCommand(INSERT_TABLE_COMMAND, {
                        rows: "2",
                        columns: "2",
                        includeHeaders: { rows: true, columns: false },
                    })
                ),
        },
        {
            id: "strike",
            label: "Strikethrough",
            icon: Strikethrough,
            onSelect: () => format("strikethrough"),
        },
        {
            id: "clear",
            label: "Clear text formatting",
            icon: Eraser,
            onSelect: () =>
                apply((s) => {
                    if (!s.isCollapsed())
                        for (const node of s.extract())
                            if ($isTextNode(node)) node.setFormat(0).setStyle("");
                    s.setFormat(0);
                }),
        },
        {
            id: "undo",
            label: "Undo",
            icon: Undo2,
            disabled: !undo,
            onSelect: () => apply(() => editor.dispatchCommand(UNDO_COMMAND, undefined)),
        },
        {
            id: "redo",
            label: "Redo",
            icon: Redo2,
            disabled: !redo,
            onSelect: () => apply(() => editor.dispatchCommand(REDO_COMMAND, undefined)),
        },
    ];
    function clipboardAction(command: "copy" | "cut") {
        apply(() => {});
        if (!document.execCommand(command))
            setClipboardHint(
                command === "copy"
                    ? "Use the keyboard shortcut to copy the selection."
                    : "Use the keyboard shortcut to cut the selection."
            );
    }
    async function pasteClipboard() {
        try {
            // Reading every flavour finds the HTML that names a copy from a Markdown field
            // on this page; where the browser offers only text, that is pasted as before.
            const flavours = { "text/html": "", "text/plain": "" };
            try {
                for (const item of await navigator.clipboard.read())
                    for (const type of ["text/html", "text/plain"] as const)
                        if (item.types.includes(type)) {
                            const blob = await item.getType(type);
                            flavours[type] = await blob.text();
                        }
            } catch {
                // Not offered or not allowed here: the text below is asked for instead.
            }
            const value =
                flavours["text/plain"] || (await navigator.clipboard.readText());
            const copied = copiedMarkdown(flavours["text/html"], value) !== null;
            if (!value && !copied) return;
            const data = new DataTransfer();
            data.setData("text/plain", value);
            if (copied) data.setData("text/html", flavours["text/html"]);
            apply((s) => {
                if (
                    !editor.dispatchCommand(
                        PASTE_COMMAND,
                        new ClipboardEvent("paste", { clipboardData: data })
                    )
                )
                    s.insertRawText(value);
            });
        } catch {
            editor.focus();
            setClipboardHint(
                "Use the paste shortcut, or hold Shift and right-click to choose Paste from the browser menu."
            );
        }
    }
    const contextActions = [
        {
            id: "cut",
            label: "Cut",
            icon: Scissors,
            onSelect: () => clipboardAction("cut"),
        },
        {
            id: "copy",
            label: "Copy",
            icon: Copy,
            onSelect: () => clipboardAction("copy"),
        },
        {
            id: "paste",
            label: "Paste",
            icon: ClipboardPaste,
            onSelect: () => void pasteClipboard(),
        },
        {
            id: "all",
            label: "Select all",
            icon: TextSelect,
            onSelect: () => apply(() => $selectAll()),
        },
        ...marks.map((m) => ({ ...m, onSelect: () => format(m.id) })),
        ...more,
    ];
    const cleanUrl = url.trim();
    const validUrl =
        /^(?:https?:\/\/|mailto:|\/|#)/i.test(cleanUrl) && !cleanUrl.startsWith("//");
    function insertLink(close: () => void) {
        if (!validUrl) return;
        close();
        apply((s) => {
            if (s.isCollapsed())
                s.insertNodes([
                    $createLinkNode(cleanUrl).append($createTextNode(cleanUrl)),
                ]);
            else editor.dispatchCommand(TOGGLE_LINK_COMMAND, cleanUrl);
        });
        setUrl("");
    }
    return (
        <>
            {!disabled && <MarkdownContextMenu actions={contextActions} />}
            {clipboardHint && (
                <output className="flex items-center gap-2 px-2 text-xs text-primary-300">
                    {clipboardHint}
                    <Button
                        icon={EyeOff}
                        variant="ghost"
                        size="sm"
                        onClick={() => setClipboardHint("")}
                    >
                        Dismiss
                    </Button>
                </output>
            )}
            {insertingImage && (
                <MarkdownInsertImage
                    onClose={() => setInsertingImage(false)}
                    onInsert={(url, alt) => {
                        setInsertingImage(false);
                        apply((s) => s.insertNodes([$makeMarkdownImage(url, alt)]));
                    }}
                />
            )}
            {!chat && (
                <div
                    role="toolbar"
                    tabIndex={-1}
                    ref={setToolbarEntry}
                    onFocusCapture={(event) => {
                        if (
                            event.target instanceof HTMLButtonElement &&
                            event.currentTarget.contains(event.target)
                        )
                            setToolbarEntry(event.currentTarget, event.target);
                    }}
                    onBlurCapture={(event) => {
                        if (!event.currentTarget.contains(event.relatedTarget))
                            setToolbarEntry(event.currentTarget);
                    }}
                    onKeyDown={(event) => {
                        if (
                            !["ArrowLeft", "ArrowRight", "Home", "End"].includes(
                                event.key
                            ) ||
                            !(event.target instanceof HTMLButtonElement) ||
                            !event.currentTarget.contains(event.target)
                        )
                            return;
                        const buttons = [
                            ...event.currentTarget.querySelectorAll<HTMLButtonElement>(
                                "button:not(:disabled)"
                            ),
                        ].filter((b) => b.getClientRects().length > 0);
                        const index = buttons.indexOf(event.target);
                        if (index === -1) return;
                        event.preventDefault();
                        let next = event.key === "Home" ? 0 : buttons.length - 1;
                        if (event.key === "ArrowLeft" || event.key === "ArrowRight")
                            next =
                                (index +
                                    (event.key === "ArrowRight" ? 1 : -1) +
                                    buttons.length) %
                                buttons.length;
                        buttons[next]?.focus();
                    }}
                    aria-label={label + " formatting"}
                    className="markdown-toolbar grid min-w-0 grid-flow-col items-center gap-0.5 rounded-t-lg border-b border-primary-700 bg-surface-heading p-1 ps-3"
                >
                    <Select
                        compact
                        className="w-full gap-1 px-1.5"
                        label="Text style"
                        disclosure
                        value={active.block}
                        options={blockOptions}
                        disabled={disabled}
                        onChange={(value) =>
                            apply((s) =>
                                $setBlocksType(s, () =>
                                    value === "paragraph"
                                        ? $createParagraphNode()
                                        : $createHeadingNode(value as HeadingTagType)
                                )
                            )
                        }
                    />
                    {marks.map((m) => (
                        <IconButton
                            key={m.id}
                            label={m.label}
                            icon={m.icon}
                            size="sm"
                            disabled={disabled}
                            aria-pressed={active[m.id]}
                            className={
                                m.id === "code"
                                    ? "markdown-extra-control"
                                    : "markdown-format-control"
                            }
                            onMouseDown={(e) => e.preventDefault()}
                            onClick={() => format(m.id)}
                        />
                    ))}
                    <Popover
                        label="Insert link"
                        focus
                        trigger={<LinkIcon size={16} />}
                        triggerClassName="markdown-format-control"
                        disabled={disabled}
                        anchor="bottom start"
                        panelClassName="w-[min(19rem,calc(100vw-1rem))] overflow-y-auto! overscroll-contain p-3 sm:p-3"
                    >
                        {({ close }) => (
                            <div className="grid grid-cols-1 gap-2">
                                <label
                                    htmlFor={linkId}
                                    className="grid gap-1 text-sm text-primary-200"
                                >
                                    Link address
                                    <Input
                                        id={linkId}
                                        type="url"
                                        value={url}
                                        placeholder="https://"
                                        onChange={(e) => setUrl(e.target.value)}
                                        onKeyDown={(e) => {
                                            if (e.key === "Enter") {
                                                e.preventDefault();
                                                insertLink(close);
                                            }
                                        }}
                                    />
                                </label>
                                <div className="flex flex-wrap justify-end gap-2">
                                    <Button
                                        icon={Unlink}
                                        aria-label="Remove link"
                                        variant="secondary"
                                        size="sm"
                                        onClick={() => {
                                            close();
                                            apply(() =>
                                                editor.dispatchCommand(
                                                    TOGGLE_LINK_COMMAND,
                                                    null
                                                )
                                            );
                                            setUrl("");
                                        }}
                                    >
                                        Remove
                                    </Button>
                                    <Button
                                        icon={Link2}
                                        aria-label="Apply link"
                                        size="sm"
                                        disabled={!validUrl}
                                        onClick={() => insertLink(close)}
                                    >
                                        Apply
                                    </Button>
                                </div>
                            </div>
                        )}
                    </Popover>
                    {listActions.map((a) => (
                        <IconButton
                            key={a.id}
                            icon={a.icon}
                            label={a.label}
                            size="sm"
                            disabled={disabled}
                            aria-pressed={active.list === a.id}
                            className="markdown-extra-control"
                            onMouseDown={(e) => e.preventDefault()}
                            onClick={a.onSelect}
                        />
                    ))}
                    <MarkdownToolbarActions actions={more} disabled={disabled} />
                    <span className="markdown-wide-menu">
                        <DropdownMenu
                            label="More formatting"
                            disabled={disabled}
                            actions={more}
                        />
                    </span>
                    <span className="markdown-narrow-menu">
                        <DropdownMenu
                            label="More formatting"
                            disabled={disabled}
                            actions={[
                                {
                                    id: "inline-code",
                                    label: "Inline code",
                                    icon: Code,
                                    onSelect: () => format("code"),
                                },
                                ...listActions,
                                ...more,
                            ]}
                        />
                    </span>
                </div>
            )}
        </>
    );
}
