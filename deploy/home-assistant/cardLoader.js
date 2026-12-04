/* oxlint-disable jsdoc-js/check-tag-names -- Lovelace loads this JavaScript directly. JSDoc types keep parsed JSON untrusted without a TypeScript build. */
// Keep one Lovelace resource URL while each dashboard reload picks up its active release.
const moduleUrl = new globalThis.URL(import.meta.url);
const card = moduleUrl.searchParams.get("card");
if (!card || !/^[a-z][a-z0-9-]*$/.test(card)) throw new Error("Invalid dashboard card");
const manifest = await globalThis.fetch(new globalThis.URL("manifest.json", moduleUrl), {
    cache: "no-store",
});
if (!manifest.ok) throw new Error("Cannot load dashboard card manifest");
const name = new RegExp(`^${card}-\\d+\\.\\d+\\.\\d+\\.js$`);
const records = /** @type {unknown} */ (await manifest.json());
if (!Array.isArray(records)) throw new TypeError("Invalid dashboard card manifest");
const files = [];
for (const entry of /** @type {unknown[]} */ (records)) {
    if (
        entry &&
        typeof entry === "object" &&
        "name" in entry &&
        typeof entry.name === "string" &&
        name.test(entry.name)
    )
        files.push(entry.name);
}
if (files.length !== 1) throw new Error(`Missing or ambiguous dashboard card: ${card}`);
await import(new globalThis.URL(files[0], moduleUrl).href);
