import { LoadingState, trackVisualViewport, useMediaQuery } from "@homelab/ui";
import { useLocation, useRouter } from "@tanstack/react-router";
import {
    type ComponentPropsWithRef,
    lazy,
    Suspense,
    useEffect,
    useEffectEvent,
    useRef,
    useState,
} from "react";

import { CallContext, type CallRequest } from "./callContext";
import { MiraOrb } from "./MiraOrb";

const CornerChat = lazy(async () => {
    const module = await import("./CornerChat");
    return { default: module.CornerChat };
});

/** Own media in the authenticated shell so changing pages or expanding chat never redials.
 * @returns The workspace with one optional corner conversation.
 */
export function MiraCompanion({ children, ...shell }: ComponentPropsWithRef<"div">) {
    const router = useRouter();
    const path = useLocation({ select: (location) => location.pathname });
    const [request, setRequest] = useState<CallRequest>();
    const call = request?.call;
    const [openedOn, setOpenedOn] = useState<string>();
    const button = useRef<HTMLButtonElement>(null);
    const windowRef = useRef<HTMLElement>(null);
    const inChat = path === "/mira" || path.startsWith("/mira/");
    const showCorner = !inChat || !!(call && path !== "/mira/" + call.id);
    const open = showCorner && openedOn === path;
    const fullscreen = useMediaQuery("(width < 32rem), (height < 32rem)");

    function minimize() {
        setOpenedOn(undefined);
        button.current?.focus({ preventScroll: true });
    }
    useEffect(() => {
        if (!request) return;
        const { call } = request;
        const unsubscribe = call.subscribe(() => {
            const state = call.snapshot();
            if (state.phase === "ended" && !state.noteFailed && !state.error)
                setRequest((current) => (current === request ? undefined : current));
        });
        void call.start(request.save, request.history);
        const leave = () => {
            call.dispose();
            setRequest(undefined);
        };
        window.addEventListener("pagehide", leave);
        return () => {
            window.removeEventListener("pagehide", leave);
            unsubscribe();
            call.dispose();
        };
    }, [request]);
    useEffect(
        () =>
            router.subscribe("onBeforeNavigate", ({ toLocation }) => {
                if (toLocation.pathname === path) return;
                setOpenedOn(undefined);
            }),
        [router, path]
    );
    const escape = useEffectEvent((event: KeyboardEvent) => {
        if (
            event.key === "Escape" &&
            !event.defaultPrevented &&
            windowRef.current?.contains(event.target as Node)
        )
            minimize();
    });
    useEffect(() => {
        if (!open) return;
        const element = windowRef.current;
        element?.focus({ preventScroll: true });
        const release = trackVisualViewport(element);
        const keydown = (event: KeyboardEvent) => escape(event);
        globalThis.addEventListener("keydown", keydown);
        return () => {
            globalThis.removeEventListener("keydown", keydown);
            release?.();
        };
    }, [open]);
    return (
        <CallContext
            value={{
                call,
                open: (next) => setRequest((current) => current ?? next),
                dismiss: () => setRequest(undefined),
            }}
        >
            <div {...shell} inert={open && fullscreen}>
                {children}
            </div>
            {showCorner && (
                <div className="mira-corner" data-open={open || undefined}>
                    {open && (
                        <section
                            ref={windowRef}
                            id="mira-shortcut"
                            role={fullscreen ? "dialog" : "region"}
                            aria-modal={fullscreen || undefined}
                            aria-label="Mira quick chat"
                            tabIndex={-1}
                            className="mira-shortcut @container/chat-workspace"
                        >
                            <Suspense fallback={<LoadingState label="Opening Mira…" />}>
                                <CornerChat minimize={minimize} />
                            </Suspense>
                        </section>
                    )}
                    <MiraOrb
                        call={call}
                        open={open}
                        button={button}
                        onToggle={() => (open ? minimize() : setOpenedOn(path))}
                    />
                </div>
            )}
        </CallContext>
    );
}
