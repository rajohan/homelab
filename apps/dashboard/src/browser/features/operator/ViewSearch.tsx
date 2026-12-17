import { SearchInput } from "@homelab/ui";
import type { ComponentProps } from "react";

import type { ViewOptions } from "./savedViews";
import { ViewButton } from "./ViewButton";

/** Keep saved filters beside the search and its existing clear action at every width.
 * @param props - The same search field with a list-specific bookmark binding.
 * @returns A controlled search box and a private view picker.
 */
export function ViewSearch({
    views,
    ...props
}: Omit<ComponentProps<typeof SearchInput>, "endAction"> & {
    readonly views: ViewOptions;
}) {
    return (
        <SearchInput
            {...props}
            endAction={
                <ViewButton
                    {...views}
                    search={props.value}
                    onSearch={props.onChange}
                    maxLength={props.maxLength}
                />
            }
        />
    );
}
