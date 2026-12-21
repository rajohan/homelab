import type { Element } from "hast";
import type { CSSProperties } from "react";

// Decode a small set of literal colors into our own representation. Unparsed CSS
// (including functions, URLs, variables, escapes and named system colors) is inert.
function color(value: string | undefined) {
    if (!value) return null;
    if (value === "white") return "#ffffff";
    if (value === "black") return "#000000";
    if (/^#[\da-f]{6}$/.test(value)) return value;
    if (/^#[\da-f]{3}$/.test(value)) return value.replaceAll(/[\da-f]/g, "$&$&");
    const rgb = /^rgb\(\s*(\d{1,3})\s*,\s*(\d{1,3})\s*,\s*(\d{1,3})\s*\)$/.exec(value);
    if (rgb && rgb.slice(1).every((part) => Number(part) <= 255))
        return (
            "#" +
            rgb
                .slice(1)
                .map((part) => Number(part).toString(16).padStart(2, "0"))
                .join("")
        );
    return null;
}

function luminance(hex: string) {
    function channel(index: number) {
        const n = Number.parseInt(hex.slice(index, index + 2), 16) / 255;
        return n <= 0.04045 ? n / 12.92 : ((n + 0.055) / 1.055) ** 2.4;
    }
    return 0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5);
}

function readable(ink: string, background: string) {
    const a = luminance(ink);
    const b = luminance(background);
    if ((Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05) >= 4.5) return ink;
    return b > 0.179 ? "#000000" : "#ffffff";
}

function pixels(value: string | undefined) {
    if (value === "0") return 0;
    if (value && /^\d{1,3}(?:\.\d{1,2})?px$/.test(value))
        return Number(value.slice(0, -2));
    return null;
}

/** Recreate bounded text and spacing hints, never an arbitrary CSS declaration.
 * @param node - A sanitized element. Its attributes are still untrusted.
 * @param paper - Known inherited background, if the message painted one.
 * @returns React properties built solely from literal values, and the child background.
 */
export function messageStyle(node: Element, paper?: string) {
    const { properties, tagName } = node;
    const declarations = new Map<string, string>();
    if (typeof properties.style === "string" && properties.style.length <= 4096) {
        for (const part of properties.style.toLowerCase().split(";")) {
            const colon = part.indexOf(":");
            if (colon < 1) continue;
            declarations.set(part.slice(0, colon).trim(), part.slice(colon + 1).trim());
        }
    }
    const style: CSSProperties = {};
    const background =
        color(declarations.get("background-color")) ??
        color(declarations.get("background")) ??
        color(String(properties.bgColor ?? "").toLowerCase());
    const ink =
        color(declarations.get("color")) ??
        color(String(properties.color ?? "").toLowerCase());
    const surface = background ?? paper;
    if (background) style.backgroundColor = background;
    if (ink || background || (surface && tagName === "a")) {
        const underlying = surface ?? "#171717";
        const link = luminance(underlying) > 0.4 ? "#164da5" : "#9ec5ff";
        style.color = readable(ink ?? (tagName === "a" ? link : "#171717"), underlying);
    }
    const align = declarations.get("text-align") ?? properties.align;
    if (align === "center" || align === "left" || align === "right")
        style.textAlign = align;
    const weight = declarations.get("font-weight");
    if (weight && /^(?:[4-9]00|bold|normal)$/.test(weight))
        style.fontWeight =
            weight === "bold" || weight === "normal" ? weight : Number(weight);
    if (declarations.get("font-style") === "italic") style.fontStyle = "italic";
    const size = pixels(declarations.get("font-size"));
    // Ignore spacer sizes on nested layout tables so real text inherits the reader size.
    if (size && size >= 12) {
        style.fontSize = Math.min(size, 36);
        style.lineHeight = 1.5;
    }
    const radius = pixels(declarations.get("border-radius"));
    if (radius) style.borderRadius = Math.min(radius, 32);
    const padding = declarations.get("padding")?.split(/\s+/);
    if (padding && padding.length <= 4 && padding.every((v) => pixels(v) !== null)) {
        style.padding = padding
            .map((v) => "min(" + Math.min(pixels(v) ?? 0, 24) + "px, 6%)")
            .join(" ");
    }
    if (tagName === "a" && (background || style.padding)) {
        style.display = "inline-block";
        style.maxWidth = "100%";
    }
    return { style, surface };
}
