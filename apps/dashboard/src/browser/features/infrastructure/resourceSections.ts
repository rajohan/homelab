/** Keep the shared measurement sections in display order for both resource menus.
 * @param prefix - The current inspector's unique anchor prefix.
 * @returns The common section names and their jump targets.
 */
export function resourceSections(prefix: string) {
    return {
        usage: { label: "Resource usage", value: prefix + "-usage", visible: true },
        history: { label: "Resource history", value: prefix + "-history", visible: true },
        availability: {
            label: "Availability",
            value: prefix + "-availability",
            visible: true,
        },
        impact: { label: "Dependencies", value: prefix + "-impact", visible: true },
    };
}
