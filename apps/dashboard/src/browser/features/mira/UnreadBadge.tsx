import { unreadCount } from "./unreadCount";

/**
 * How many messages are unread, as a small accent pill: beside a row, or on the corner
 * of a picture or icon. The name of what it marks says the count, so the pill is hidden
 * from assistive technology.
 * @returns The count, `99+` above 99, or nothing when all is read.
 */
export function UnreadBadge({
    count,
    corner,
}: {
    readonly count: number;
    /** Sit on the top right corner of the relatively positioned element the pill is in,
     * parted from it by a ring in the colour of what that sits on. */
    readonly corner?: { readonly ring: string };
}) {
    if (count <= 0) return null;
    return (
        <span
            aria-hidden="true"
            className={`inline-flex shrink-0 items-center justify-center rounded-full bg-accent-500 leading-none font-semibold text-white tabular-nums ${corner ? `absolute -top-1.5 -right-2 h-3.5 min-w-3.5 px-0.75 text-[0.5625rem] ring-2 ${corner.ring}` : "h-4.5 min-w-4.5 px-1.25 text-[0.625rem]"}`}
        >
            {unreadCount(count)}
        </span>
    );
}
