import {
    Menu,
    MenuButton,
    MenuHeading,
    MenuItem,
    MenuItems,
    MenuSection,
    MenuSeparator,
} from "@headlessui/react";
import { EllipsisVertical, type LucideIcon, Minus, Plus } from "lucide-react";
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
import { MenuDismissal } from "./MenuDismissal";

/** One end of a value the menu steps in place. `onSelect` is absent at that end. */
type DropdownMenuStep = {
    readonly label: string;
    readonly onSelect: (() => void) | null;
};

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

/** A value stepped down and up in place, such as a zoom level. The menu stays open while
 * it changes. */
export type DropdownMenuStepper = {
    readonly id: string;
    readonly label: string;
    readonly section?: string;
    readonly icon?: LucideIcon;
    readonly value: string;
    readonly decrease: DropdownMenuStep;
    readonly increase: DropdownMenuStep;
};

type Entry = DropdownMenuAction | DropdownMenuStepper;

/**
 * Group actions that follow each other under the same section heading.
 * @param actions - The menu's actions in order.
 * @returns The runs of actions, each with its heading, if any.
 */
function sections(actions: readonly Entry[]) {
    const groups: { section: string | undefined; actions: Entry[] }[] = [];
    for (const action of actions) {
        const last = groups.at(-1);
        if (last && last.section === action.section) last.actions.push(action);
        else groups.push({ section: action.section, actions: [action] });
    }
    return groups;
}

/**
 * Draw one end of a stepped value as a menu item that leaves the menu open.
 * @param id - The item's key in its row.
 * @param end - What the step is called and does; it does nothing at that end.
 * @param Icon - The step's sign.
 * @returns A menu item for stepping the value once.
 */
function step(id: string, end: DropdownMenuStep, Icon: LucideIcon) {
    return (
        <MenuItem
            as="button"
            type="button"
            key={id}
            aria-label={end.label}
            title={end.label}
            disabled={!end.onSelect}
            // A click that is not carried out as the default leaves the menu open.
            onClick={(event) => {
                event.preventDefault();
                end.onSelect?.();
            }}
            className={buttonStyles({
                variant: "ghost",
                size: "sm",
                className:
                    "size-8 shrink-0 rounded-md p-0 data-focus:bg-primary-700 data-focus:text-primary-50",
            })}
        >
            <Icon size={16} aria-hidden="true" />
        </MenuItem>
    );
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
    readonly actions: readonly Entry[];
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
    const item = (action: Entry) => {
        if ("value" in action)
            return (
                <fieldset
                    key={action.id}
                    aria-label={action.label}
                    className="flex min-w-0 items-center gap-2 py-0.5 pr-1 pl-3 text-sm font-medium text-primary-300"
                >
                    {action.icon && (
                        <action.icon size={16} className="shrink-0" aria-hidden="true" />
                    )}
                    <span className="mr-auto pr-2">{action.label}</span>
                    {step(`${action.id}:decrease`, action.decrease, Minus)}
                    <span
                        aria-live="polite"
                        className="min-w-10 text-center text-primary-100 tabular-nums"
                    >
                        {action.value}
                    </span>
                    {step(`${action.id}:increase`, action.increase, Plus)}
                </fieldset>
            );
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
                key={action.id}
                as={action.renderLink ? Fragment : "button"}
                {...(action.renderLink
                    ? {}
                    : {
                          type: "button" as const,
                          onClick: action.onSelect,
                      })}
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
                        // Restore focus after expiry. Headless UI would also cancel Tab.
                        aria-disabled={disabled || undefined}
                        onKeyDownCapture={(event) => {
                            if (disabled && event.key === "Tab") event.stopPropagation();
                        }}
                        aria-label={label}
                        title={label}
                        tabIndex={point || disabled ? -1 : undefined}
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
                                          disabled && "opacity-50",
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
                        <MenuDismissal
                            close={close}
                            disabled={disabled}
                            closeOnWindowBlur={closeOnWindowBlur}
                            trigger={trigger}
                        />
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
