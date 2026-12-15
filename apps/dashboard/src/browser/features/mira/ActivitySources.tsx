import { ExternalLink, Globe } from "lucide-react";

type Source = { readonly title: string; readonly url: string };

/** Render actual provider source links only on request, with no remote images or previews.
 * @param props - Sources retained for the selected web action.
 * @returns A link per safe destination, labeled with its visible hostname.
 */
export function ActivitySources({ sources }: { readonly sources: readonly Source[] }) {
    return (
        <ul aria-label="Web sources" className="grid min-w-0 gap-1">
            {sources.map(({ url, title }) => {
                const target = URL.parse(url);
                if (
                    !target ||
                    !["https:", "http:"].includes(target.protocol) ||
                    target.username ||
                    target.password ||
                    target.search ||
                    target.hash
                )
                    return null;
                return (
                    <li key={url} className="min-w-0">
                        <a
                            href={target.href}
                            target="_blank"
                            rel="noopener noreferrer"
                            title={target.href}
                            className="flex min-h-11 items-center gap-2.5 rounded-lg bg-white/4 px-2.5 py-1.5 text-accent-300 hover:bg-white/7 hover:text-accent-200 focus-visible:outline-accent-300 motion-safe:transition-colors"
                        >
                            <Globe
                                size={14}
                                aria-hidden
                                className="shrink-0 text-primary-400"
                            />
                            <span className="grid min-w-0 flex-1">
                                <span className="line-clamp-2 font-medium wrap-anywhere">
                                    {title || target.host}
                                </span>
                                <span className="truncate text-[0.6875rem] text-primary-400">
                                    {title ? target.host : target.pathname}
                                </span>
                            </span>
                            <ExternalLink size={14} aria-hidden className="shrink-0" />
                        </a>
                    </li>
                );
            })}
        </ul>
    );
}
