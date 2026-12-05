/** Require the selection to contain at least one item before sending a batch request.
 * @param items - Items selected by the operator or collected for lookup.
 * @returns The original non-empty selection.
 */
export function nonEmpty<Item>(items: Item[]): [Item, ...Item[]] {
    if (!hasItems(items)) throw new Error("At least one item is required.");
    return items;
}

function hasItems<Item>(items: Item[]): items is [Item, ...Item[]] {
    return items.length > 0;
}
