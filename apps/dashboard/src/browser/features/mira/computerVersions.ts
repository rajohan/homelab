/**
 * Compare a paired computer with the stable Windows update feed.
 * @param installed - Last reported release, including a manually installed preview.
 * @param available - Version of the verified installer being displayed.
 * @returns Whether a newer stable installer is available for that computer.
 */
export function olderComputerVersion(
    installed: string | null,
    available: string
): boolean {
    const version =
        /^((?:0|[1-9]\d{0,3})(?:\.(?:0|[1-9]\d{0,3})){2})(-(?:alpha|beta|preview|rc)(?:\.?(?:0|[1-9]\d{0,3}))?)?$/;
    const reported = installed?.match(version);
    if (!reported?.[1] || available.includes("-") || !version.test(available))
        return false;
    const current = reported[1].split(".").map(Number);
    const latest = available.split(".").map(Number);
    for (let index = 0; index < 3; index++) {
        if (current[index] !== latest[index]) return current[index]! < latest[index]!;
    }
    return Boolean(reported[2]);
}
