import { FileCode2, FileImage, FileText } from "lucide-react";

const sheets = [
    {
        Icon: FileImage,
        type: "IMG",
        color: "text-violet-300",
        position:
            "-translate-x-10 translate-y-1 -rotate-15 group-[:is(:hover,[data-dragging])]/drop:-translate-x-11 group-[:is(:hover,[data-dragging])]/drop:-rotate-21",
    },
    {
        Icon: FileCode2,
        type: "TXT",
        color: "text-emerald-300",
        position:
            "translate-x-10 translate-y-1 rotate-15 group-[:is(:hover,[data-dragging])]/drop:translate-x-11 group-[:is(:hover,[data-dragging])]/drop:rotate-21",
    },
    {
        Icon: FileText,
        type: "PDF",
        color: "text-red-300",
        position:
            "-translate-y-1 group-[:is(:hover,[data-dragging])]/drop:-translate-y-2",
    },
];

/** Decorative example formats for a drop target. The text beside it describes the actual limits.
 * @returns Three small documents with motion on hover and file drag.
 */
export function FileFan() {
    return (
        <span
            aria-hidden="true"
            className="relative grid h-20 w-36 shrink-0 place-items-center"
        >
            <span className="absolute inset-4 rounded-full bg-accent-400/15 blur-xl" />
            {sheets.map(({ Icon, type, color, position }) => (
                <span
                    key={type}
                    className={
                        "absolute grid h-14 w-11 place-content-center justify-items-center gap-1 rounded-lg border border-white/16 bg-linear-to-b from-primary-700 to-primary-800 shadow-md shadow-black/35 motion-safe:transition-transform motion-safe:duration-300 " +
                        position
                    }
                >
                    <Icon size={18} className={color} />
                    <span className={"text-[0.625rem] font-bold tracking-wide " + color}>
                        {type}
                    </span>
                </span>
            ))}
        </span>
    );
}
