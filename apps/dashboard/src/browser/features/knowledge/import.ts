import * as v from "valibot";

import { categories, type Entry, type Summary } from "./library";

const cite = v.strictObject({
    label: v.pipe(v.string(), v.nonEmpty(), v.maxLength(200)),
    url: v.nullish(v.pipe(v.string(), v.maxLength(1000)), null),
    date: v.nullish(v.pipe(v.string(), v.isoDate()), null),
    claim: v.nullish(v.pipe(v.string(), v.nonEmpty(), v.maxLength(600)), null),
});
const item = v.strictObject({
    key: v.pipe(v.string(), v.regex(/^[a-zA-Z0-9._-]{1,100}$/u)),
    title: v.pipe(v.string(), v.nonEmpty(), v.maxLength(160)),
    area: v.pipe(v.string(), v.nonEmpty(), v.maxLength(64)),
    kind: v.picklist(categories),
    content: v.pipe(v.string(), v.nonEmpty(), v.maxLength(32_000)),
    private: v.boolean(),
    sources: v.pipe(v.tupleWithRest([cite], cite), v.maxLength(32)),
    related: v.pipe(v.array(v.pipe(v.string(), v.maxLength(100))), v.maxLength(64)),
});

/** Check the whole manifest before allowing the first save. Do not accept raw message logs.
 * @param data - Untrusted, local JSON.
 * @param entries - Visible source keys, including installed documentation.
 * @returns Reviewed summaries in import order.
 */
export function readSummaries(data: unknown, entries: Entry[]): Summary[] {
    const result = v.safeParse(
        v.pipe(v.array(item), v.nonEmpty(), v.maxLength(200)),
        data,
        { abortEarly: true }
    );
    if (!result.success) {
        const i = result.issues[0].path?.[0]?.key;
        throw new Error(
            typeof i === "number"
                ? "Invalid summary at position " +
                      (i + 1) +
                      ". Check its fields and sources."
                : "Choose a Knowledge file containing 1–200 sourced summaries."
        );
    }
    const used = new Set<string>();
    const keys = new Map(
        entries.filter((page) => page.origin).map((page) => [page.origin, page.private])
    );
    for (const page of result.output) {
        if (used.has(page.key))
            throw new Error("Duplicate summary key for " + page.title);
        const linked = new Set(page.related);
        if (linked.size !== page.related.length)
            throw new Error("Duplicate links on " + page.title);
        for (const link of linked) {
            const key = link.startsWith("docs/") ? link : "summary/" + link;
            if (
                key === "summary/" + page.key ||
                !keys.has(key) ||
                (!page.private && keys.get(key))
            )
                throw new Error(
                    "Check link " +
                        link +
                        " on " +
                        page.title +
                        ". Put shared sources before pages that link to them."
                );
        }
        used.add(page.key);
        keys.set("summary/" + page.key, page.private);
    }
    return result.output;
}
