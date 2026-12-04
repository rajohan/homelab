import { createCipheriv, randomBytes } from "node:crypto";

import type { SQL } from "bun";
import { TOTP } from "otpauth";

// Synthetic account for a newly created disposable database.
const secret = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";

/** Generate the public preview account's TOTP.
 * @returns The current six-digit code.
 */
export function developmentTotpCode(): string {
    return new TOTP({ secret }).generate();
}

/** Insert a synthetic user and authenticator in the launcher's private, empty database.
 * @param db - Connection to the newly initialized loopback database.
 * @param user - UUID shared with the dashboard's sample records.
 * @param key - Encryption key generated for this preview only.
 */
export async function seedPreviewIdentity(db: SQL, user: string, key: Uint8Array) {
    const factor = crypto.randomUUID();
    const nonce = randomBytes(12);
    const cipher = createCipheriv("aes-256-gcm", key, nonce);
    cipher.setAAD(Buffer.from("factor:" + factor));
    const bytes = Buffer.concat([
        cipher.update(JSON.stringify({ secret })),
        cipher.final(),
    ]);
    const envelope = [
        "v1",
        nonce.toString("base64url"),
        cipher.getAuthTag().toString("base64url"),
        bytes.toString("base64url"),
    ].join(".");
    const password = await Bun.password.hash("Development-only-password-123!", {
        algorithm: "argon2id",
        memoryCost: 65_536,
        timeCost: 3,
    });
    await db.begin(async (tx) => {
        await tx`INSERT INTO auth_users(id, username, email, password_hash, groups, created_at)
            VALUES (${user}, 'developer', 'developer@example.test', ${password}, '["admins"]'::jsonb, now())`;
        await tx`INSERT INTO auth_factors(id, user_id, kind, label, encrypted_data, created_at)
            VALUES (${factor}, ${user}, 'totp', 'Disposable preview authenticator', ${envelope}, now())`;
    });
}

/** Seed the sample inbox in the disposable dashboard database.
 * @param db - Newly initialized loopback dashboard database.
 */
export async function seedPreviewNotifications(db: SQL) {
    const examples = [
        ["success", "Application restart completed"],
        ["warning", "Application host unavailable"],
        ["info", "Scheduled maintenance finished"],
        ["error", "Application health check failed"],
    ] as const;
    await db.begin(async (tx) => {
        for (const [index, [severity, title]] of examples.entries()) {
            await tx`INSERT INTO dashboard_notifications(id,source,source_key,title,message,severity,destination)
                VALUES (${Bun.randomUUIDv7()},'preview',${String(index)},${title},
                    'This is a synthetic preview notification.',${severity},'applications')`;
        }
    });
}

/** Create a scoped fixture credential for an external client testing tasks and calendar.
 * @param db - Newly initialized loopback dashboard database.
 * @param owner - Synthetic dashboard user whose sample records are accessible.
 * @returns A one-time bearer supplied only through the private preview file.
 */
export async function seedPreviewMachine(db: SQL, owner: string): Promise<string> {
    const id = Bun.randomUUIDv7();
    const prefix = Bun.randomUUIDv7();
    const token = `hlb_${prefix}.${randomBytes(32).toString("base64url")}`;
    const digest = new Bun.CryptoHasher("sha256").update(token).digest("hex");
    await db.begin(async (tx) => {
        await tx`INSERT INTO automation_accounts(id,label,capabilities)
            VALUES (${id},'Codex MCP demo','["tasks:read","tasks:write","calendar:read","calendar:write"]'::jsonb)`;
        await tx`INSERT INTO automation_personal_owners(account_id,owner) VALUES (${id},${owner})`;
        await tx`INSERT INTO automation_credentials(id,account_id,prefix,digest,expires_at)
            VALUES (${Bun.randomUUIDv7()},${id},${prefix},${digest},now()+interval '7 days')`;
    });
    return token;
}

/** Print synthetic preview mail locally so the ordinary identity links can be exercised.
 * @returns A loopback-only sink with an ephemeral port, owned by this launch.
 */
export function startPreviewMail() {
    return Bun.serve({
        hostname: "127.0.0.1",
        port: 0,
        maxRequestBodySize: 16_384,
        async fetch(request) {
            if (
                request.method !== "POST" ||
                request.headers.has("origin") ||
                request.headers.get("content-type") !== "application/json" ||
                new URL(request.url).pathname !== "/"
            )
                return new Response(null, { status: 404 });
            const message: unknown = await request.json().catch(() => null);
            if (
                !message ||
                typeof message !== "object" ||
                !("text" in message) ||
                typeof message.text !== "string"
            )
                return new Response(null, { status: 400 });
            console.info("DEVELOPMENT MAIL (not sent):", JSON.stringify(message.text));
            return new Response(null, { status: 204 });
        },
    });
}
