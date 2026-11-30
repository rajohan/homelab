/** Owner-visible evidence from an observed command in a manual chat. */
export interface MiraChatCommand {
    text: string;
    target: string;
    exitCode: number | null;
    hasOutput: boolean;
    truncated: boolean;
    withheld: boolean;
}

/** Retained, bounded streams and any combined or harness log. */
export interface MiraChatCommandOutput {
    stdout: string;
    stderr: string;
    log: string;
}
