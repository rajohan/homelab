import { createHash } from "node:crypto";

import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";

import { type LogoutStep, LogoutView } from "./LogoutView";

const submit =
    'const button=document.getElementById("confirm-logout");' +
    "button.form.requestSubmit(button);" +
    'document.getElementById("logout-controls").hidden=true;' +
    'document.getElementById("logout-progress").hidden=false;';

const hash = (source: string) => createHash("sha256").update(source).digest("base64");

/** Render the sign-out documents and CSP hashes consumed by the identity provider.
 * @param style - Compiled sign-out stylesheet to include verbatim in each document.
 * @returns The three documents and the hashes of their exact inline content.
 */
export function buildLogoutDocuments(style: string) {
    const scope = "This ends this browser's identity session and its connected grants.";
    function render(step: LogoutStep, title: string, description: string) {
        const markup = renderToStaticMarkup(
            createElement(LogoutView, { step, title, description })
        );
        const form = step === "complete" ? "" : "<!--FORM-->";
        const script = step === "finishing" ? `<script>${submit}</script>` : "";
        return `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>${title}</title><style>${style}</style></head><body>${form}${markup}${script}</body></html>`;
    }
    return {
        confirm: render("confirm", "Sign out of Homelab?", scope),
        finishing: render("finishing", "Signing out", scope),
        complete: render("complete", "You are signed out", "You can close this tab."),
        styleHash: hash(style),
        scriptHash: hash(submit),
    };
}
