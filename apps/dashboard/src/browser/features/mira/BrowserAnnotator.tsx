import { httpOperations } from "@homelab/contracts/generated/http";
import { Button, ErrorNotice, IconButton, Input } from "@homelab/ui";
import { useMutation } from "@tanstack/react-query";
import {
    MessageSquarePlus,
    MoveUpRight,
    PenLine,
    Square,
    Trash2,
    Type,
    Undo2,
    X,
} from "lucide-react";
import { type PointerEvent, useEffect, useRef, useState } from "react";

import {
    annotatedPng,
    type AnnotationColor,
    annotationColors,
    type AnnotationMark,
    annotationNote,
    type AnnotationPoint,
    paintAnnotation,
} from "./browserAnnotation";

const tools = [
    { kind: "pen", label: "Pen", icon: PenLine },
    { kind: "rectangle", label: "Rectangle", icon: Square },
    { kind: "arrow", label: "Arrow", icon: MoveUpRight },
    { kind: "text", label: "Text label", icon: Type },
] as const;
type Tool = (typeof tools)[number]["kind"];
const within = (value: number, size: number) => Math.min(Math.max(value, 0), size);
// A label takes the keyboard when it is placed.
const focus = (field: HTMLInputElement | null) => field?.focus({ preventScroll: true });
/** No drawing holds more marks, and no stroke more points. */
const most = { marks: 200, points: 4000 };

/** Let the operator draw on a frozen picture of the page and hand the result to the chat.
 * @returns An overlay over the page area with drawing tools, which takes all input meant for the page.
 */
export function BrowserAnnotator({
    picture,
    page,
    addToChat,
    onClose,
}: {
    /** The page as it was shown when the operator chose to annotate. */
    readonly picture: ImageBitmap;
    /** The address and title of that page. */
    readonly page: { readonly url: string | null; readonly title: string };
    /** Hands the picture and its words to the composer. False when it takes no file now. */
    readonly addToChat: (file: File, note: string) => boolean;
    readonly onClose: () => void;
}) {
    const panel = useRef<HTMLElement>(null);
    const canvas = useRef<HTMLCanvasElement>(null);
    const [tool, setTool] = useState<Tool>("pen");
    const [color, setColor] = useState<AnnotationColor>(annotationColors[0].value);
    const [marks, setMarks] = useState<readonly AnnotationMark[]>([]);
    // The mark under the pointer, until the pointer lets go.
    const [drawing, setDrawing] = useState<Exclude<
        AnnotationMark,
        { kind: "text" }
    > | null>(null);
    // The label being typed, until it is entered.
    const [label, setLabel] = useState<{
        readonly at: AnnotationPoint;
        readonly text: string;
    } | null>(null);
    const typed: AnnotationMark | null = label?.text.trim()
        ? { kind: "text", color, at: label.at, text: label.text.trim() }
        : null;
    const full = marks.length >= most.marks;
    const keep = (mark: AnnotationMark | null) => {
        if (mark && !full) setMarks([...marks, mark]);
    };
    const enterLabel = () => {
        keep(typed);
        setLabel(null);
    };
    // Whether the drawing is still open: making the picture can outlast a Cancel.
    const open = useRef(true);
    useEffect(() => {
        open.current = true;
        return () => {
            open.current = false;
        };
    }, []);
    const add = useMutation({
        mutationFn: async () => {
            const png = await annotatedPng(
                picture,
                typed && !full ? [...marks, typed] : marks,
                httpOperations.attachmentUpload.maxBytes
            );
            if (!open.current) return;
            const name = `annotated-page-${new Date().toISOString().slice(0, 19).replaceAll(":", "-")}.png`;
            if (
                !addToChat(
                    new File([png], name, { type: "image/png" }),
                    annotationNote(page)
                )
            )
                throw new Error(
                    "The chat takes no file right now. Wait for its uploads, or remove a file, and try again."
                );
        },
        onSuccess: onClose,
    });
    const closing = useRef({ label, onClose });
    useEffect(() => {
        closing.current = { label, onClose };
    });
    useEffect(() => {
        const element = panel.current;
        if (!element) return;
        element.querySelector<HTMLElement>("button")?.focus({ preventScroll: true });
        const key = (event: KeyboardEvent) => {
            if (event.key !== "Escape") return;
            event.stopPropagation();
            event.preventDefault();
            // Escape first leaves a label that is being typed, then the drawing.
            if (closing.current.label) setLabel(null);
            else closing.current.onClose();
        };
        element.addEventListener("keydown", key);
        return () => element.removeEventListener("keydown", key);
    }, []);
    useEffect(() => {
        if (canvas.current)
            paintAnnotation(
                canvas.current,
                picture,
                drawing ? [...marks, drawing] : marks
            );
    }, [picture, marks, drawing]);
    const place = (event: PointerEvent<HTMLCanvasElement>): AnnotationPoint => {
        const box = event.currentTarget.getBoundingClientRect();
        return {
            x: within(
                ((event.clientX - box.left) * picture.width) / box.width,
                picture.width
            ),
            y: within(
                ((event.clientY - box.top) * picture.height) / box.height,
                picture.height
            ),
        };
    };
    const press = (event: PointerEvent<HTMLCanvasElement>) => {
        if (event.button !== 0 || add.isPending) return;
        event.preventDefault();
        const at = place(event);
        if (tool === "text") {
            keep(typed);
            setLabel({ at, text: "" });
            return;
        }
        enterLabel();
        if (full) return;
        event.currentTarget.setPointerCapture(event.pointerId);
        setDrawing(
            tool === "pen"
                ? { kind: "pen", color, points: [at] }
                : { kind: tool, color, from: at, to: at }
        );
    };
    const move = (event: PointerEvent<HTMLCanvasElement>) => {
        if (!drawing) return;
        const at = place(event);
        if (drawing.kind !== "pen") setDrawing({ ...drawing, to: at });
        else if (drawing.points.length < most.points)
            setDrawing({ ...drawing, points: [...drawing.points, at] });
    };
    const lift = () => {
        // A rectangle or an arrow without a size is a slip of the hand.
        const sized =
            drawing &&
            (drawing.kind === "pen" ||
                Math.hypot(drawing.to.x - drawing.from.x, drawing.to.y - drawing.from.y) >
                    3);
        if (sized) keep(drawing);
        setDrawing(null);
    };
    return (
        <section
            ref={panel}
            aria-label="Annotate the page"
            data-browser-overlay=""
            // A press on the picture leaves the keyboard here, where Escape is heard.
            tabIndex={-1}
            className="absolute inset-0 z-20 flex min-h-0 flex-col bg-primary-950 outline-none"
        >
            <div
                role="toolbar"
                aria-label="Drawing tools"
                className="flex shrink-0 flex-wrap items-center gap-1 border-b border-primary-700 bg-surface-panel px-2 py-1"
            >
                {tools.map(({ kind, label: name, icon }) => (
                    <IconButton
                        key={kind}
                        size="sm"
                        icon={icon}
                        label={name}
                        aria-pressed={tool === kind}
                        variant={tool === kind ? "secondary" : "ghost"}
                        className="size-9 min-h-9"
                        onClick={(event) => {
                            enterLabel();
                            setTool(kind);
                            // Chosen with the keyboard, a label starts in the middle of
                            // the picture, where no pointer has to place it.
                            if (kind === "text" && event.detail === 0)
                                setLabel({
                                    at: { x: picture.width / 4, y: picture.height / 2 },
                                    text: "",
                                });
                        }}
                    />
                ))}
                <span aria-hidden="true" className="mx-1 h-5 w-px bg-primary-700" />
                {annotationColors.map(({ value, label: name }) => (
                    <Button
                        key={value}
                        size="sm"
                        variant={color === value ? "secondary" : "ghost"}
                        aria-label={name}
                        aria-pressed={color === value}
                        title={name}
                        className="size-9 min-h-9 p-0"
                        onClick={() => setColor(value)}
                    >
                        <span
                            aria-hidden="true"
                            className="size-4 rounded-full border border-primary-950"
                            style={{ backgroundColor: value }}
                        />
                    </Button>
                ))}
                <span aria-hidden="true" className="mx-1 h-5 w-px bg-primary-700" />
                <IconButton
                    size="sm"
                    icon={Undo2}
                    label="Undo"
                    className="size-9 min-h-9"
                    disabled={marks.length === 0 && !label}
                    onClick={() => {
                        if (label) setLabel(null);
                        else setMarks(marks.slice(0, -1));
                    }}
                />
                <IconButton
                    size="sm"
                    icon={Trash2}
                    variant="danger"
                    label="Clear drawing"
                    className="size-9 min-h-9"
                    disabled={marks.length === 0 && !label}
                    onClick={() => {
                        setLabel(null);
                        setMarks([]);
                    }}
                />
                <div className="ml-auto flex items-center gap-1">
                    <Button icon={X} size="sm" variant="secondary" onClick={onClose}>
                        Cancel
                    </Button>
                    <Button
                        icon={MessageSquarePlus}
                        size="sm"
                        busy={add.isPending}
                        onClick={() => add.mutate()}
                    >
                        Add to chat
                    </Button>
                </div>
            </div>
            {add.error && <ErrorNotice error={add.error} />}
            {full && (
                <output className="px-3 py-1 text-xs text-primary-200">
                    The drawing is full. Undo a mark to add another.
                </output>
            )}
            <div className="@container-size relative min-h-0 flex-1 overflow-hidden">
                <div
                    className="relative mx-auto"
                    style={{
                        width: `min(100cqw, ${(100 * picture.width) / picture.height}cqh)`,
                        aspectRatio: `${picture.width} / ${picture.height}`,
                    }}
                >
                    <canvas
                        ref={canvas}
                        aria-label="The page with your drawing"
                        width={picture.width}
                        height={picture.height}
                        className={`block size-full touch-none ${tool === "text" ? "cursor-text" : "cursor-crosshair"}`}
                        onPointerDown={press}
                        onPointerMove={move}
                        onPointerUp={lift}
                        onPointerCancel={lift}
                    />
                    {label && (
                        <Input
                            key={`${label.at.x}:${label.at.y}`}
                            ref={focus}
                            aria-label="Label text"
                            maxLength={120}
                            value={label.text}
                            className="absolute h-8 w-56 max-w-full -translate-y-1 text-sm"
                            style={{
                                left: `min(${(100 * label.at.x) / picture.width}%, calc(100% - 14rem))`,
                                top: `min(${(100 * label.at.y) / picture.height}%, calc(100% - 2rem))`,
                                // The letters take the colour they are drawn in.
                                color,
                            }}
                            onChange={(event) =>
                                setLabel({ at: label.at, text: event.target.value })
                            }
                            onKeyDown={(event) => {
                                if (event.key === "Enter") {
                                    event.preventDefault();
                                    enterLabel();
                                }
                            }}
                        />
                    )}
                </div>
            </div>
        </section>
    );
}
