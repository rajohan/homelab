import {
    Menu,
    MenuButton,
    MenuHeading,
    MenuItem,
    MenuItems,
    MenuSection,
    MenuSeparator,
} from "@headlessui/react";
import { EllipsisVertical, type LucideIcon } from "lucide-react";
import {
    Fragment,
    type ReactElement,
    type ReactNode,
    type RefObject,
    useLayoutEffect,
    useRef,
} from "react";

import { cn } from "../../lib/classNames";
import { buttonStyles } from "../Button/buttonStyles";
import { DismissMenuOnWindowBlur } from "./DismissMenuOnWindowBlur";

export type DropdownMenuAction = {
    readonly id: string;
    readonly label: string;
    /** A heading that groups this action with the ones beside it under the same one. */
    readonly section?: string;
    readonly icon?: LucideIcon;
    /** A picture shown in place of the icon, such as a person's or an agent's. */
    readonly picture?: ReactNode;
    readonly disabled?: boolean;
    readonly danger?: boolean;
} & (
    | { readonly onSelect: () => void; readonly renderLink?: never }
    | {
          readonly renderLink: (content: ReactNode) => ReactElement;
          readonly onSelect?: never;
      }
);

/**
 * Group actions that follow each other under the same section heading.
 * @param actions - The menu's actions in order.
 * @returns The runs of actions, each with its heading, if any.
 */
function sections(actions: readonly DropdownMenuAction[]) {
    const groups: { section: string | undefined; actions: DropdownMenuAction[] }[] = [];
    for (const action of actions) {
        const last = groups.at(-1);
        if (last && last.section === action.section) last.actions.push(action);
        else groups.push({ section: action.section, actions: [action] });
    }
    return groups;
}

/**
 * Present related actions in an anchored, keyboard-accessible menu.
 * @returns A labelled trigger and compact action list that stays inside the viewport.
 */
export function DropdownMenu({
    label,
    actions,
    disabled = false,
    triggerText,
    triggerRef,
    icon: TriggerIcon = EllipsisVertical,
    triggerClassName,
    align = "end",
    point,
    closeOnWindowBlur = false,
}: {
    readonly label: string;
    readonly actions: readonly DropdownMenuAction[];
    readonly triggerRef?: RefObject<HTMLButtonElement | null>;
    readonly triggerText?: string | undefined;
    /** The trigger's icon, for menus that create something rather than act on it. */
    readonly icon?: LucideIcon;
    readonly triggerClassName?: string | undefined;
    /** Which edge of the trigger the menu lines up with. */
    readonly align?: "start" | "end";
    readonly disabled?: boolean;
    readonly point?: { x: number; y: number; restoreFocus: () => void };
    readonly closeOnWindowBlur?: boolean;
}) {
    const ownTrigger = useRef<HTMLButtonElement>(null);
    const trigger = triggerRef ?? ownTrigger;
    useLayoutEffect(() => {
        if (point && trigger.current?.getAttribute("aria-expanded") !== "true")
            trigger.current?.click();
    }, [point, trigger]);
    const item = (action: DropdownMenuAction) => {
        const Icon = action.icon;
        const content = (
            <>
                {action.picture ??
                    (Icon && <Icon size={16} className="shrink-0" aria-hidden="true" />)}
                {action.label}
            </>
        );
        return (
            <MenuItem
                as={action.renderLink ? Fragment : "button"}
                {...(action.renderLink
                    ? {}
                    : {
                          type: "button" as const,
                          onClick: action.onSelect,
                      })}
                key={action.id}
                disabled={action.disabled ?? false}
                className={buttonStyles({
                    variant: "ghost",
                    size: "sm",
                    className: cn(
                        "flex w-full justify-start rounded-md text-left font-medium whitespace-normal data-focus:bg-primary-700 data-focus:text-primary-50",
                        action.danger &&
                            "text-red-300 data-focus:bg-red-950/50 data-focus:text-red-100"
                    ),
                })}
            >
                {action.renderLink ? action.renderLink(content) : content}
            </MenuItem>
        );
    };
    return (
        // A menu opened at a point is anchored to an invisible fixed trigger, so it takes
        // no room where it is rendered.
        <Menu as="div" className={point ? "absolute size-0" : "relative inline-flex"}>
            {({ close }) => (
                <>
                    <MenuButton
                        ref={trigger}
                        type="button"
                        disabled={disabled}
                        aria-label={label}
                        title={label}
                        tabIndex={point ? -1 : undefined}
                        onFocus={() => {
                            if (
                                point &&
                                trigger.current?.getAttribute("aria-expanded") === "false"
                            )
                                point.restoreFocus();
                        }}
                        style={point ? { left: point.x, top: point.y } : undefined}
                        className={
                            point
                                ? "pointer-events-none fixed size-px opacity-0"
                                : buttonStyles({
                                      variant: "ghost",
                                      size: "sm",
                                      className: cn(
                                          triggerText
                                              ? "border border-primary-700"
                                              : "size-11 shrink-0 p-0",
                                          triggerClassName
                                      ),
                                  })
                        }
                    >
                        {!point && (
                            <TriggerIcon
                                aria-hidden="true"
                                size={triggerText ? 16 : 20}
                            />
                        )}
                        {triggerText}
                    </MenuButton>
                    <MenuItems
                        modal={false}
                        anchor={{
                            to: point ? "bottom start" : `bottom ${align}`,
                            gap: 4,
                            padding: 8,
                        }}
                        className="z-60 max-h-80 w-max max-w-[min(22rem,calc(100vw-1rem))] min-w-28 overflow-y-auto overscroll-contain rounded-lg border border-primary-600 bg-primary-900 p-1 shadow-xl shadow-black/35 outline-none"
                    >
                        {closeOnWindowBlur && <DismissMenuOnWindowBlur close={close} />}
                        {sections(actions).map((group, index) =>
                            group.section === undefined ? (
                                <Fragment key={group.actions[0]?.id}>
                                    {group.actions.map((action) => item(action))}
                                </Fragment>
                            ) : (
                                <MenuSection key={group.actions[0]?.id}>
                                    {index > 0 && (
                                        <MenuSeparator className="my-1 h-px bg-primary-700" />
                                    )}
                                    <MenuHeading className="px-3 pt-1.5 pb-1 text-xs font-semibold text-primary-400">
                                        {group.section}
                                    </MenuHeading>
                                    {group.actions.map((action) => item(action))}
                                </MenuSection>
                            )
                        )}
                    </MenuItems>
                </>
            )}
        </Menu>
    );
}
