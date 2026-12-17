import { cn } from "../../lib/classNames";

export const actionGroupContainer = "@container/actions w-full min-w-0";

/**
 * Style related actions identically in React views and standalone Identity documents.
 * @param stretch - Whether controls share the available width in a horizontal row.
 * @param stacked - Keep one full-width control per row at every width.
 * @param align - Horizontal alignment when there is room for a row.
 * @returns Responsive Tailwind classes for the inner action row.
 */
export function actionGroupStyles(
    stretch = true,
    stacked = false,
    align: "start" | "end" = "end"
): string {
    return cn(
        "flex items-stretch gap-2",
        // Size compact rows by their labels. Leave room for icons and long
        // confirmation text before switching to equal widths.
        !stacked && stretch ? "flex-wrap" : "flex-col",
        align === "start" ? "justify-start" : "justify-end",
        !stacked &&
            !stretch &&
            "@min-[20rem]/actions:flex-row @min-[20rem]/actions:flex-wrap",
        // Three or more actions in a narrow row take a row each. Select the first of them and every control after it:
        // the same rule as `:has()` made Chrome restyle the whole page on every DOM change, on every page.
        !stacked && [
            "@max-[29rem]/actions:[&>:nth-child(1_of_button,a,span):nth-last-child(n+3_of_button,a,span)]:basis-full",
            "@max-[29rem]/actions:[&>:nth-child(1_of_button,a,span):nth-last-child(n+3_of_button,a,span)~*]:basis-full",
        ],
        // Keep four actions in balanced pairs until their labels fit on one line.
        !stacked &&
            stretch && [
                "@min-[29rem]/actions:@max-[40rem]/actions:[&>:first-child:nth-last-child(4)]:basis-2/5",
                "@min-[29rem]/actions:@max-[40rem]/actions:[&>:first-child:nth-last-child(4)~*]:basis-2/5",
            ],
        "[&>:is(button,a)]:min-h-form-control [&>:is(button,a)]:max-w-full [&>:is(button,a)]:min-w-0 [&>:is(button,a)]:px-3 [&>:is(button,a)]:py-2 [&>:is(button,a)]:text-sm [&>:is(button,a)]:leading-5 [&>:is(button,a)]:wrap-anywhere [&>:is(button,a)]:whitespace-normal",
        !stacked &&
            (stretch
                ? "@max-[34rem]/actions:[&>:is(button,a)]:flex-[1_1_max-content] @min-[34rem]/actions:[&>:is(button,a)]:flex-[1_1_8.5rem]"
                : "@min-[20rem]/actions:[&>:is(button,a)]:min-w-34")
    );
}
