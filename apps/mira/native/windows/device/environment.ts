import { computerChildEnvironment } from "./process";

/**
 * Read the interactive host environment for a supervised native computer child.
 * @returns Only explicit OS and display variables; no model or provider credentials.
 */
export function computerEnvironment(): Record<string, string> {
    return computerChildEnvironment(process.env);
}
