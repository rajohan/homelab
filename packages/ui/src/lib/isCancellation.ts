/** Recognise an explicitly cancelled request across API clients.
 * @param error - Failure returned by an action or query.
 * @returns Whether to show neutral feedback instead of an alert.
 */
export function isCancellation(error: unknown): boolean {
    return error instanceof Error && "code" in error && error.code === "CANCELLED";
}
