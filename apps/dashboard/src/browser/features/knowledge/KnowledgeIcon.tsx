import type { LucideIcon, LucideProps } from "lucide-react";

/** Display a decorative library icon without replacing the neighboring text.
 * @param props - The category icon and its size and appearance.
 * @returns An icon hidden from assistive technology.
 */
export function KnowledgeIcon({
    icon: Icon,
    ...props
}: LucideProps & { readonly icon: LucideIcon }) {
    return <Icon aria-hidden="true" {...props} />;
}
