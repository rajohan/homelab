import { writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { bundleWebPage } from "./webBundle";

/** Build public dashboard files for the native Rust web server.
 * @returns Completion after every browser asset and the install manifest are ready.
 */
export async function buildWeb() {
    const application = fileURLToPath(new URL("../apps/dashboard", import.meta.url));
    const output = path.join(application, "dist/web");
    await bundleWebPage(application, output, true);
    await writeFile(path.join(output, ".homelab-browser-build"), "homelab-dashboard\n");
}
if (import.meta.main) await buildWeb();
