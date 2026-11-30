let viewer: string | undefined;

/** Identify the initiating dashboard tab for file delivery.
 * @returns An in-memory routing ID. The server separately authenticates every operation.
 */
export function browserDownloadRecipient() {
    return (viewer ??= crypto.randomUUID());
}
