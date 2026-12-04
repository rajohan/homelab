import { fileURLToPath } from "node:url";

/** Build the identity application's public assets with its standalone frontend entry point.
 * @param outdir - Destination directory owned by the enclosing build or preview.
 * @returns Completion after the identity UI builder exits successfully.
 */
export async function buildIdentityWeb(outdir: string) {
    const builder = fileURLToPath(
        new URL("../apps/auth/buildFrontend.ts", import.meta.url)
    );
    const child = Bun.spawn([process.execPath, "--no-env-file", builder, outdir], {
        stdin: "ignore",
        stdout: "inherit",
        stderr: "inherit",
    });
    if ((await child.exited) !== 0) throw new Error("Identity frontend build failed.");
}
