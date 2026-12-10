import { useEffect } from "react";

import { unreadCount } from "./unreadCount";
import { useUnreadTotals } from "./useUnreadTotals";

/** The page's own title, which the unread count goes in front of. */
const title = document.title;

/**
 * Put the number of unread messages in front of the browser tab's title, such as
 * `(3) Homelab`, while there are any.
 */
export function useUnreadTitle() {
    const total = useUnreadTotals().data?.total ?? 0;
    useEffect(() => {
        document.title = total > 0 ? `(${unreadCount(total)}) ${title}` : title;
        return () => {
            document.title = title;
        };
    }, [total]);
}
