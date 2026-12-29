import { EllipsisVertical, type LucideIcon, Minus, Plus } from "lucide-react";
import {
    cloneElement,
    Fragment,
    type ReactElement,
    type ReactNode,
    type RefObject,
    useLayoutEffect,
    useRef,
} from "react";

import { cn } from "../../lib/classNames";
import { buttonStyles } from "../Button/buttonStyles";
import { usePopup } from "../Popover/usePopup";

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
        <button
            role="menuitem"
            tabIndex={-1}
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
                    "size-8 shrink-0 rounded-md p-0 focus-visible:bg-white/10 focus-visible:text-primary-50",
            })}
        >
            <Icon size={16} aria-hidden="true" />
        </button>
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
    readonly point?: {
        x: number;
        y: number;
        pointer?: boolean;
        restoreFocus: () => void;
    };
    readonly closeOnWindowBlur?: boolean;
}) {
    const ownTrigger = useRef<HTMLButtonElement>(null);
    const trigger = triggerRef ?? ownTrigger;
    const popup = usePopup(
        trigger,
        point || align === "start" ? "bottom start" : "bottom end",
        "menu",
        closeOnWindowBlur,
        point?.pointer
    );
    const { close } = popup;
    useLayoutEffect(() => {
        if (disabled && popup.open) close();
    }, [close, disabled, popup.open]);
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
        const style = buttonStyles({
            variant: "ghost",
            size: "sm",
            className: cn(
                "flex w-full justify-start rounded-md text-left font-medium whitespace-normal focus-visible:bg-white/10 focus-visible:text-primary-50",
                action.danger &&
                    "text-red-300 focus-visible:bg-red-950/50 focus-visible:text-red-100"
            ),
        });
        if (action.renderLink) {
            const link = action.renderLink(content) as ReactElement<
                React.ComponentProps<"a">
            >;
            return cloneElement(link, {
                key: action.id,
                role: "menuitem",
                tabIndex: -1,
                "aria-disabled": action.disabled,
                className: cn(style, link.props.className),
                onClick: (e) => {
                    if (action.disabled) {
                        e.preventDefault();
                        return;
                    }
                    close();
                    link.props.onClick?.(e);
                },
            });
        }
        return (
            <button
                key={action.id}
                role="menuitem"
                type="button"
                tabIndex={-1}
                disabled={action.disabled}
                className={style}
                onClick={() => {
                    close();
                    action.onSelect();
                }}
            >
                {content}
            </button>
        );
    };
    return (
        <div className={point ? "absolute size-0" : "relative inline-flex"}>
            <button
                {...popup.button}
                aria-haspopup="menu"
                onClick={(event) => {
                    if (disabled) event.preventDefault();
                }}
                type="button"

                aria-disabled={disabled || undefined}
                onKeyDownCapture={(event) => {
                    if (disabled && event.key === "Tab") event.stopPropagation();
                }}
                aria-label={label}
                title={label}
                tabIndex={point || disabled ? -1 : undefined}
                onFocus={() => {
                    if (point && !popup.panel.ref.current?.matches(":popover-open"))
                        point.restoreFocus();
                }}
                style={point ? { left: point.x, top: point.y } : undefined}
                className={
                    point
                        ? "pointer-events-none fixed size-px opacity-0"
                        : buttonStyles({
                              variant: triggerText ? "secondary" : "ghost",
                              size: triggerText ? "field" : "sm",
                              className: cn(
                                  triggerText ? "px-3" : "size-11 shrink-0 p-0",
                                  disabled && "opacity-50",
                                  triggerClassName
                              ),
                          })
                }
            >
                {!point && (
                    <TriggerIcon aria-hidden="true" size={triggerText ? 16 : 20} />
                )}
                {triggerText && <span>{triggerText}</span>}
            </button>
            <div
                {...popup.panel}
                role="menu"
                aria-label={label}
                className="z-60 w-max max-w-[min(22rem,var(--popup-width))] min-w-28 overflow-y-auto overscroll-contain rounded-lg border border-primary-600 bg-surface-field p-1 shadow-xl shadow-black/35 outline-none"
            >
                {popup.open &&
                    sections(actions).map((group, index) =>
                        group.section === undefined ? (
                            <Fragment key={group.actions[0]?.id}>
                                {group.actions.map((action) => item(action))}
                            </Fragment>
                        ) : (
                            <div key={group.actions[0]?.id}>
                                {index > 0 && <hr className="my-1 h-px bg-white/12" />}
                                <div className="px-3 pt-1.5 pb-1 text-xs font-semibold text-primary-400">
                                    {group.section}
                                </div>
                                {group.actions.map((action) => item(action))}
                            </div>
                        )
                    )}
            </div>
        </div>
    );
}
