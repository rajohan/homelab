/** Allow line breaks between IPv6 groups without inserting characters into the address.
 * @param props - A client address, optionally followed by its region.
 * @returns Text that copies as one unbroken address.
 */
export function ClientText({ text }: { readonly text: string }) {
    return text
        .split(/(?<=:)(?=[a-f0-9])/iu)
        .flatMap((part, index) => (index ? [<wbr key={index} />, part] : [part]));
}
