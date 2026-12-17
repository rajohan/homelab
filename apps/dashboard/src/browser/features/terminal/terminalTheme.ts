import type { ITheme } from "@xterm/xterm";

/** ANSI colours on the dashboard's panel surface, with the accent colour for the cursor. */
export const terminalTheme: ITheme = {
    // The panel colour (primary-900), so the terminal reads as a surface above the page.
    background: "#121213",
    foreground: "#e5e5e5",
    cursor: "#83b3fa",
    cursorAccent: "#121213",
    selectionBackground: "#34567fb3",
    selectionInactiveBackground: "#293f5999",
    black: "#202022",
    red: "#f47174",
    green: "#5fd08a",
    yellow: "#e9c46a",
    blue: "#83b3fa",
    magenta: "#c49bf2",
    cyan: "#6fd3df",
    white: "#d4d4d4",
    brightBlack: "#929292",
    brightRed: "#ff9b9d",
    brightGreen: "#8fe3ad",
    brightYellow: "#f6dc94",
    brightBlue: "#a4caff",
    brightMagenta: "#dbbcfb",
    brightCyan: "#a3e9f0",
    brightWhite: "#fafafa",
};

export const terminalFont =
    'ui-monospace, SFMono-Regular, Menlo, Consolas, "Liberation Mono", monospace';
