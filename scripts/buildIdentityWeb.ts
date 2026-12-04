import { execFile } from "node:child_process";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

/** Build the identity application's assets in its independent build process.
 * @param outdir - Destination directory owned by the enclosing build or preview.
 */
export async function buildIdentityWeb(outdir: string) {
    const builder = fileURLToPath(
        new URL("../apps/auth/buildFrontend.ts", import.meta.url)
    );
    await promisify(execFile)(process.execPath, ["--import", "tsx", builder, outdir]);
}
