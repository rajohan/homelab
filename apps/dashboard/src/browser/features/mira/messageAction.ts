/**
 * Classes for an icon button in a message bubble's first line: a small icon that changes
 * colour on hover instead of a full-size button, so the line stays as tall as its text. An
 * invisible margin around it keeps a 44 px target for a finger.
 */
export const MESSAGE_ACTION =
    "relative size-7 min-h-0 rounded-md hover:bg-transparent hover:text-primary-50 active:bg-transparent active:text-primary-50 sm:min-h-0 after:absolute after:-inset-2 [&_svg]:size-4.5";
