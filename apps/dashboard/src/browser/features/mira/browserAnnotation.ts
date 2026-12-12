import { canvasAsPng } from "./browserPicture";

export const annotationColors = [
    { value: "#ef4444", label: "Red" },
    { value: "#facc15", label: "Yellow" },
    { value: "#22c55e", label: "Green" },
    { value: "#3b82f6", label: "Blue" },
] as const;
export type AnnotationColor = (typeof annotationColors)[number]["value"];

/** A place in the frozen picture, in its own pixels. */
export interface AnnotationPoint {
    readonly x: number;
    readonly y: number;
}
/** One thing the operator drew on the picture. */
export type AnnotationMark =
    | {
          readonly kind: "pen";
          readonly color: AnnotationColor;
          readonly points: readonly AnnotationPoint[];
      }
    | {
          readonly kind: "rectangle" | "arrow";
          readonly color: AnnotationColor;
          readonly from: AnnotationPoint;
          readonly to: AnnotationPoint;
      }
    | {
          readonly kind: "text";
          readonly color: AnnotationColor;
          readonly at: AnnotationPoint;
          readonly text: string;
      };

/** Draw the frozen picture and the operator's marks over the whole of a canvas.
 * @param canvas - The canvas to fill, of any size with the picture's proportions.
 * @param picture - The frozen picture of the page.
 * @param marks - What the operator drew, in the picture's pixels.
 */
export function paintAnnotation(
    canvas: HTMLCanvasElement,
    picture: ImageBitmap,
    marks: readonly AnnotationMark[]
) {
    const context = canvas.getContext("2d");
    if (!context) return;
    context.setTransform(1, 0, 0, 1, 0, 0);
    context.drawImage(picture, 0, 0, canvas.width, canvas.height);
    // The marks keep the picture's pixels, whatever size the canvas has.
    context.setTransform(
        canvas.width / picture.width,
        0,
        0,
        canvas.height / picture.height,
        0,
        0
    );
    const line = Math.max(3, Math.hypot(picture.width, picture.height) / 400);
    const letter = Math.max(16, Math.round(picture.height / 32));
    context.lineCap = "round";
    context.lineJoin = "round";
    for (const mark of marks) {
        context.strokeStyle = mark.color;
        context.fillStyle = mark.color;
        context.lineWidth = line;
        if (mark.kind === "text") {
            context.font = `600 ${letter}px system-ui, sans-serif`;
            context.textBaseline = "top";
            // A dark edge keeps the label readable on any page.
            context.lineWidth = Math.max(3, letter / 6);
            context.strokeStyle = "#0f172a";
            context.strokeText(mark.text, mark.at.x, mark.at.y);
            context.fillText(mark.text, mark.at.x, mark.at.y);
        } else if (mark.kind === "pen") {
            const [first, ...rest] = mark.points;
            if (!first) continue;
            context.beginPath();
            if (rest.length === 0) {
                // A press without a move leaves a dot.
                context.arc(first.x, first.y, line / 2, 0, 2 * Math.PI);
                context.fill();
                continue;
            }
            context.moveTo(first.x, first.y);
            for (const point of rest) context.lineTo(point.x, point.y);
            context.stroke();
        } else if (mark.kind === "rectangle") {
            context.strokeRect(
                mark.from.x,
                mark.from.y,
                mark.to.x - mark.from.x,
                mark.to.y - mark.from.y
            );
        } else {
            const angle = Math.atan2(mark.to.y - mark.from.y, mark.to.x - mark.from.x);
            const head = line * 5;
            context.beginPath();
            context.moveTo(mark.from.x, mark.from.y);
            context.lineTo(mark.to.x, mark.to.y);
            context.stroke();
            context.beginPath();
            context.moveTo(mark.to.x, mark.to.y);
            for (const side of [-0.45, 0.45])
                context.lineTo(
                    mark.to.x - head * Math.cos(angle + side),
                    mark.to.y - head * Math.sin(angle + side)
                );
            context.closePath();
            context.fill();
            context.stroke();
        }
    }
}

/** Compose the frozen picture and the marks into one PNG that fits the chat's file limit.
 * @param picture - The frozen picture of the page.
 * @param marks - What the operator drew, in the picture's pixels.
 * @param limit - The most bytes the chat takes for one file.
 * @returns The PNG, scaled down as far as the limit asks.
 */
export async function annotatedPng(
    picture: ImageBitmap,
    marks: readonly AnnotationMark[],
    limit: number
) {
    let scale = 1;
    for (let attempt = 0; attempt < 6; attempt++) {
        const canvas = document.createElement("canvas");
        canvas.width = Math.max(1, Math.round(picture.width * scale));
        canvas.height = Math.max(1, Math.round(picture.height * scale));
        paintAnnotation(canvas, picture, marks);
        const png = await canvasAsPng(canvas);
        if (png.size <= limit) return png;
        scale *= 0.7;
    }
    throw new Error("The picture is too large for the chat.");
}

/** Word the page a picture was taken of, as the start of a chat message. The page chose
 * its title, so it is shortened and its Markdown is made plain text.
 * @param page - The address and title of the page in the picture.
 * @returns Text for the composer, which the operator can edit.
 */
export function annotationNote(page: {
    readonly url: string | null;
    readonly title: string;
}) {
    const title = page.title
        .replaceAll(/\p{Cc}+/gu, " ")
        .trim()
        .slice(0, 200)
        .replaceAll(/[\\[\]<>`*_]/gu, String.raw`\$&`);
    // Between angle brackets an address is only an address.
    const parsed =
        page.url && page.url.length <= 2048 && URL.canParse(page.url)
            ? new URL(page.url)
            : null;
    const address =
        parsed && ["http:", "https:"].includes(parsed.protocol) ? `<${parsed.href}>` : "";
    return [title ? `Annotated page: ${title}` : "Annotated page", address]
        .filter(Boolean)
        .join("\n");
}
