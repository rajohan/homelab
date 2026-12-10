import { buttonStyles, CopyTextButton } from "@homelab/ui";
import { ExternalLink, LoaderCircle } from "lucide-react";

/**
 * The one-time code of the operator's ChatGPT sign-in, with the page to enter it on. On a
 * phone everything in the box is centred.
 * @returns A box with the code, Copy, the sign-in page and that the dashboard waits.
 */
export function ChatgptSignInCode({
    code,
    url,
}: {
    readonly code: string;
    readonly url: string;
}) {
    return (
        <div className="space-y-2 rounded-lg border border-primary-700 bg-primary-900/70 p-2.5 @max-[30rem]/attention:text-center">
            <p className="text-xs text-primary-400">
                Open the OpenAI sign-in page and enter this code:
            </p>
            <div className="flex flex-wrap items-center gap-2 @max-[30rem]/attention:justify-center">
                <code className="font-mono text-xl font-semibold tracking-[0.2em] wrap-anywhere text-primary-50 select-all">
                    {code}
                </code>
                <CopyTextButton text={code} label="Copy one-time code" />
                <a
                    href={url}
                    target="_blank"
                    rel="noopener noreferrer"
                    className={buttonStyles({
                        size: "sm",
                        className: "ms-auto @max-[30rem]/attention:mx-auto",
                    })}
                >
                    <ExternalLink size={16} aria-hidden="true" className="shrink-0" />
                    Open sign-in page
                </a>
            </div>
            <output className="flex items-center gap-2 text-xs text-primary-400 @max-[30rem]/attention:justify-center">
                <LoaderCircle
                    size={13}
                    aria-hidden="true"
                    className="motion-safe:animate-spin"
                />
                Waiting for OpenAI
            </output>
        </div>
    );
}
