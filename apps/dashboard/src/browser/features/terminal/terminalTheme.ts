import type { ITheme } from "@xterm/xterm";

/** ANSI colours on the dashboard's panel surface, with the accent colour for the cursor. */
export const terminalTheme: ITheme = {
    // The panel colour (primary-900), so the terminal reads as a surface above the page.
    background: "#141921",
    foreground: "#dbe2ec",
    cursor: "#83b3fa",
    cursorAccent: "#141921",
    selectionBackground: "#34567fb3",
    selectionInactiveBackground: "#293f5999",
    black: "#202731",
    red: "#f47174",
    green: "#5fd08a",
    yellow: "#e9c46a",
    blue: "#83b3fa",
    magenta: "#c49bf2",
    cyan: "#6fd3df",
    white: "#c7ced9",
    brightBlack: "#6b7686",
    brightRed: "#ff9b9d",
    brightGreen: "#8fe3ad",
    brightYellow: "#f6dc94",
    brightBlue: "#a2c8ff",
    brightMagenta: "#dbbcfb",
    brightCyan: "#a3e9f0",
    brightWhite: "#f5f7fa",
};

export const terminalFont =
    'ui-monospace, SFMono-Regular, Menlo, Consolas, "Liberation Mono", monospace';
