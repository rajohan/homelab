import type { OperationPrincipal } from "../automation/authentication";
import type {
    BrowserNavigationProof,
    DesktopBrowserNavigation,
} from "../mira/desktopBrowserNavigation";
import type { OperationsRuntime } from "./runtime";

export interface OperationsContext {
    readonly operations?: OperationsRuntime | undefined;
    readonly principal?: OperationPrincipal | undefined;
    readonly verifyHuman?: (() => Promise<OperationPrincipal>) | undefined;
    readonly browserNavigation?:
        | {
              windows: DesktopBrowserNavigation;
              proof: () => Promise<BrowserNavigationProof>;
          }
        | undefined;
}
