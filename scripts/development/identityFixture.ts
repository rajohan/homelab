import {
    argon2Sync,
    createCipheriv,
    createHash,
    randomBytes,
    randomUUID,
} from "node:crypto";
import { once } from "node:events";
import { createServer } from "node:http";

import { TOTP } from "otpauth";
import type postgres from "postgres";

const encode = (bytes: Buffer) => bytes.toString("base64").replace(/=+$/u, "");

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
export async function seedPreviewIdentity(
    db: postgres.Sql,
    user: string,
    key: Uint8Array
) {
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
    const salt = randomBytes(16);
    const tag = argon2Sync("argon2id", {
        message: "Development-only-password-123!",
        nonce: salt,
        memory: 65_536,
        passes: 3,
        parallelism: 1,
        tagLength: 32,
    });
    const password = `$argon2id$v=19$m=65536,t=3,p=1$${encode(salt)}$${encode(tag)}`;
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
export async function seedPreviewNotifications(db: postgres.Sql) {
    const examples = [
        ["success", "Application restart completed"],
        ["warning", "Application host unavailable"],
        ["info", "Scheduled maintenance finished"],
        ["error", "Application health check failed"],
    ] as const;
    await db.begin(async (tx) => {
        for (const [index, [severity, title]] of examples.entries()) {
            await tx`INSERT INTO dashboard_notifications(id,source,source_key,title,message,severity,destination)
                VALUES (${randomUUID()},'preview',${String(index)},${title},
                    'This is a synthetic preview notification.',${severity},'applications')`;
        }
    });
}

/** Create a scoped fixture credential for an external client testing tasks and calendar.
 * @param db - Newly initialized loopback dashboard database.
 * @param owner - Synthetic dashboard user whose sample records are accessible.
 * @returns A one-time bearer supplied only through the private preview file.
 */
export async function seedPreviewMachine(
    db: postgres.Sql,
    owner: string
): Promise<string> {
    const id = randomUUID();
    const prefix = randomUUID();
    const token = `hlb_${prefix}.${randomBytes(32).toString("base64url")}`;
    const digest = createHash("sha256").update(token).digest("hex");
    await db.begin(async (tx) => {
        await tx`INSERT INTO automation_accounts(id,label,capabilities)
            VALUES (${id},'Codex MCP demo','["tasks:read","tasks:write","calendar:read","calendar:write"]'::jsonb)`;
        await tx`INSERT INTO automation_personal_owners(account_id,owner) VALUES (${id},${owner})`;
        await tx`INSERT INTO automation_credentials(id,account_id,prefix,digest,expires_at)
            VALUES (${randomUUID()},${id},${prefix},${digest},now()+interval '7 days')`;
    });
    return token;
}

/** Print synthetic preview mail locally so the ordinary identity links can be exercised.
 * @returns A loopback-only sink with an ephemeral port, owned by this launch.
 */
export async function startPreviewMail() {
    const server = createServer((request, response) => {
        if (
            request.method !== "POST" ||
            request.headers.origin !== undefined ||
            request.headers["content-type"] !== "application/json" ||
            request.url !== "/"
        ) {
            response.writeHead(404).end();
            return;
        }
        const chunks: Buffer[] = [];
        let size = 0;
        request.on("data", (chunk: Buffer) => {
            size += chunk.length;
            if (size <= 16_384) chunks.push(chunk);
            else if (!response.writableEnded) response.writeHead(413).end();
        });
        request.on("end", () => {
            if (response.writableEnded) return;
            try {
                const message: unknown = JSON.parse(
                    Buffer.concat(chunks).toString("utf8")
                );
                if (
                    !message ||
                    typeof message !== "object" ||
                    !("text" in message) ||
                    typeof message.text !== "string"
                ) {
                    response.writeHead(400).end();
                    return;
                }
                console.info(
                    "DEVELOPMENT MAIL (not sent):",
                    JSON.stringify(message.text)
                );
                response.writeHead(204).end();
            } catch {
                response.writeHead(400).end();
            }
        });
        request.on("error", () => response.destroy());
    });
    server.listen(0, "127.0.0.1");
    await once(server, "listening");
    const address = server.address();
    if (!address || typeof address === "string")
        throw new Error("Missing mail sink port.");
    return {
        origin: `http://127.0.0.1:${address.port}`,
        close() {
            const closed = new Promise<void>((resolve, reject) =>
                server.close((error) => (error ? reject(error) : resolve()))
            );
            server.closeAllConnections();
            return closed;
        },
    };
}
