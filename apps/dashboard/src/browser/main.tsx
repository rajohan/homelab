import { QueryClient } from "@tanstack/react-query";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { DashboardApp } from "./DashboardApp";
import { createDashboardRouter } from "./router";

import "../styles.css";

const root = document.querySelector("#root");
if (!root) throw new Error("The application root was not found.");

const queryClient = new QueryClient();
// Drafts have no observer while their chat is closed, so the default five minute collection
// would discard unsent text.
queryClient.setQueryDefaults(["mira-draft"], { gcTime: Infinity });

export const applicationRoot = createRoot(root);
applicationRoot.render(
    <StrictMode>
        <DashboardApp router={createDashboardRouter()} queryClient={queryClient} />
    </StrictMode>
);
