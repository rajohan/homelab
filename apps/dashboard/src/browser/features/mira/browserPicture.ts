/** The widest and tallest picture that is redrawn here. */
const side = 8192;

/** Encode what a canvas shows as a PNG.
 * @param canvas - The canvas to read.
 * @returns The PNG, or a rejection when the canvas cannot be encoded.
 */
export function canvasAsPng(canvas: HTMLCanvasElement) {
    return new Promise<Blob>((resolve, reject) => {
        canvas.toBlob((blob) => {
            if (blob) resolve(blob);
            else reject(new Error("The picture could not be encoded."));
        }, "image/png");
    });
}

/** Redraw an image read from a page as a PNG. The page chose its bytes, so they are only
 * decoded as a picture and never kept in their own format.
 * @param data - The image's bytes in base64, as the browser host read them.
 * @returns The PNG, or a rejection when the bytes are no picture this browser can draw.
 */
export async function pagePictureAsPng(data: string) {
    const bytes = Uint8Array.from(atob(data), (character) => character.codePointAt(0)!);
    const bitmap = await createImageBitmap(new Blob([bytes]));
    try {
        if (bitmap.width > side || bitmap.height > side)
            throw new Error("The image is too large.");
        const canvas = document.createElement("canvas");
        canvas.width = bitmap.width;
        canvas.height = bitmap.height;
        const context = canvas.getContext("2d");
        if (!context) throw new Error("Canvas is unavailable.");
        context.drawImage(bitmap, 0, 0);
        return await canvasAsPng(canvas);
    } finally {
        bitmap.close();
    }
}
