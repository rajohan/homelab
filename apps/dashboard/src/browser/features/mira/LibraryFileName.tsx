/** Keep the extension visible when the library shortens a long name.
 * @returns The original file name with a flexible stem and its suffix.
 */
export function LibraryFileName({ name }: { readonly name: string }) {
    const suffix = /(?<=.)\.[a-z0-9]{1,8}$/iu.exec(name)?.[0] ?? "";
    return (
        <bdi
            dir="ltr"
            className="flex min-w-0 items-baseline text-sm font-medium text-primary-50 group-hover:text-white"
        >
            <span className="truncate">{name.slice(0, name.length - suffix.length)}</span>
            {suffix && <span className="shrink-0">{suffix}</span>}
        </bdi>
    );
}
