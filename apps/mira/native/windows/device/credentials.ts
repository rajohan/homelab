import { createHash } from "node:crypto";

const tokenSchema =
    /^mira_(pair|device)_([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})\.([A-Za-z0-9_-]{43})$/;

/**
 * Parse a purpose-specific credential without exposing its material in errors.
 * @param token - Opaque bearer material received outside URLs and cookies.
 * @param purpose - The only credential kind accepted by the selected endpoint.
 * @returns A bounded selector and hash, or null before any database lookup.
 */
export function readComputerCredential(token: string, purpose: "pair" | "device") {
    const match = tokenSchema.exec(token);
    if (!match || match[1] !== purpose) return null;
    return { id: match[2]!, digest: createHash("sha256").update(token).digest("hex") };
}
