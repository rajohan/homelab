// Fixed renderer-side transfer protocol shared by the Linux and Windows browser hosts.
// The page cannot call into this isolated world or forge a trusted activation. Only the
// top document of the operator's current tab is armed, for one short renewable interval.
export const sampleBrowserFileGesture = `function(epoch, uploads, downloads, responseUrl, responseName, responseAt, chooser, chooserAt, armOnly) {
    let listener = globalThis.miraFileListener;
    if (!listener) {
        listener = globalThis.miraFileListener = {epoch:null, until:0, target:null};
        window.addEventListener("click", event => {
            if (!event.isTrusted || !listener.epoch || event.button !== 0 ||
                performance.now() >= listener.until) return;
            const path = event.composedPath();
            const delivery = listener.delivery;
            listener.delivery = null;
            const recipient = delivery && performance.now() < delivery.until && path.includes(delivery.element) &&
                (delivery.x === null ? event.detail === 0 :
                    Math.abs(event.clientX - delivery.x) <= 1 && Math.abs(event.clientY - delivery.y) <= 1)
                ? delivery.recipient : null;
            listener.activation = Date.now();
            listener.trigger = path.find(item => item instanceof HTMLElement && item.checkVisibility());
            listener.target = null;
            const label = path.find(x => x instanceof HTMLLabelElement);
            const input = path.find(x => x instanceof HTMLInputElement) || label?.control;
            let element, kind, href = null, name = null, ready = true;
            if (listener.uploads && input instanceof HTMLInputElement && input.type === "file" &&
                !input.disabled && input.isConnected && (input.checkVisibility() || label?.checkVisibility()) &&
                (!input.form || new URL(input.form.action).origin === location.origin)) {
                element = input; kind = "upload";
            } else if (listener.downloads || performance.now() < listener.chatPickerUntil) {
                const anchor = path.find(x => x instanceof HTMLAnchorElement && x.hasAttribute("href"));
                if (!anchor || !anchor.checkVisibility()) return;
                const url = new URL(anchor.href);
                if (!["https:", "http:"].includes(url.protocol) || url.origin !== location.origin ||
                    url.username || url.password) return;
                element = anchor; kind = "download"; href = url.href;
                ready = anchor.hasAttribute("download") || performance.now() < listener.chatPickerUntil; name = anchor.download || null;
            } else return;
            if (ready) event.preventDefault();
            const destination = kind === "download" && performance.now() < listener.chatPickerUntil ? "chat" : null;
            if (destination) listener.chatPickerUntil = 0;
            listener.target = {element, kind, href, name, ready, destination, recipient:kind === "download" ? recipient : null, at:Date.now(),
                label: (element.getAttribute("aria-label") || label?.innerText || element.innerText ||
                    (kind === "upload" ? "Choose file" : "Download file")).trim().slice(0,256)};
        }, true);
    }
    if (listener.epoch !== epoch || performance.now() >= listener.until) {
        listener.target = null; listener.activation = null; listener.trigger = null; listener.delivery = null; listener.chatPickerUntil = 0;
    }
    listener.epoch = epoch; listener.uploads = uploads; listener.downloads = downloads;
    listener.until = epoch ? performance.now() + 1800 : 0;
    if (armOnly) return null;
    if (epoch && uploads && listener.activation && chooserAt >= listener.activation &&
        chooserAt - listener.activation < 650 && Date.now() - chooserAt < 1800 &&
        chooser instanceof HTMLInputElement && chooser.isConnected && chooser.type === "file" &&
        !chooser.disabled && (!chooser.form || new URL(chooser.form.action).origin === location.origin)) {
        const trigger = listener.trigger;
        listener.activation = null; listener.target = null; listener.trigger = null;
        return {element:chooser,kind:"upload",href:null,name:null,native:true,
            label:(chooser.getAttribute("aria-label") || trigger?.getAttribute("aria-label") ||
                trigger?.innerText || "Choose file").trim().slice(0,256)};
    }
    const target = listener.target;
    if (!target || !target.element.isConnected || Date.now() - target.at > 6000) return null;
    if (!target.ready && (!responseUrl || target.href !== responseUrl || responseAt < target.at)) return null;
    if (target.kind === "download" && target.element.href !== target.href) return null;
    listener.target = null;
    return {element: target.element, native:false, kind:target.kind, href:target.href, recipient:target.recipient, destination:target.destination, name:target.name ||
        (target.href === responseUrl ? responseName : null), label:target.label};
}`;

export const checkBrowserFileInput = `function(origin, clicked) {
                return location.origin === origin && this instanceof HTMLInputElement &&
                    this.type === "file" && this.isConnected && (this.checkVisibility() ||
                        clicked === "chooser" || (clicked === "label" && [...this.labels].some(label => label.checkVisibility()))) &&
                    !this.disabled && (!this.form || new URL(this.form.action).origin === origin);
            }`;

export const fetchBrowserFileLink = `async function(origin, limit, originalHref, documentOnly) {
                if (location.origin !== origin || !(this instanceof HTMLAnchorElement) ||
                    !this.isConnected || !this.checkVisibility()) return null;
                const url = new URL(this.href);
                if (documentOnly) {
                    if (url.protocol!=="https:" || !this.checkVisibility({opacityProperty:true, visibilityProperty:true}) ||
                        ![...this.getClientRects()].some(rect => {
                            const left=Math.max(rect.left,0), top=Math.max(rect.top,0);
                            const right=Math.min(rect.right,innerWidth), bottom=Math.min(rect.bottom,innerHeight);
                            return right>left && bottom>top &&
                                this.contains(document.elementFromPoint((left+right)/2,(top+bottom)/2));
                        })) return null;
                }
                if (originalHref !== null && originalHref !== url.href) return null;
                if (url.origin !== origin || !["http:", "https:"].includes(url.protocol) ||
                    url.username || url.password) return null;
                const response = await fetch(url.href, {
                    credentials: "include", redirect: "error", signal: AbortSignal.timeout(10000)
                });
                if (documentOnly) {
                    const type=(response.headers.get("content-type")||"").split(";")[0].trim().toLowerCase();
                    const document=["application/pdf","text/plain","text/markdown","text/csv","image/png","image/jpeg","image/webp"].includes(type);
                    const attached=type==="application/octet-stream"&&/^attachment(?:;|$)/i.test(response.headers.get("content-disposition")||"");
                    if ((!document&&!attached) || new URL(response.url).origin!==origin) {await response.body?.cancel();return null;}
                }
                if (!response.ok || !response.body || Number(response.headers.get("content-length")) > limit) {
                    await response.body?.cancel();
                    return null;
                }
                const reader = response.body.getReader();
                const chunks = [];
                let size = 0;
                try {
                    for (;;) {
                        const {value, done} = await reader.read();
                        if (done) break;
                        size += value.length;
                        if (size > limit) { await reader.cancel(); return null; }
                        for (let start = 0; start < value.length; start += 16384)
                            chunks.push(String.fromCharCode(...value.subarray(start, start + 16384)));
                    }
                    return size ? btoa(chunks.join("")) : null;
                } finally { reader.releaseLock(); }
            }`;
