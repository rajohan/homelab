import type {
    miraBrowserAccessListSchema,
    miraBrowserAccessStopSchema,
    MiraBrowserAccessSummary,
    miraBrowserAttachSchema,
    MiraBrowserConsole,
    miraBrowserConsoleSchema,
    miraBrowserDownloadPermissionSchema,
    miraBrowserHumanCommandSchema,
    MiraBrowserProfile,
    miraBrowserProfileDeleteSchema,
    miraBrowserTransferSchema,
} from "@homelab/contracts/miraBrowser";
import type { ChatgptLogin } from "@homelab/contracts/miraChatgpt";
import type {
    miraComputerAccessListSchema,
    miraComputerAccessRequestSchema,
    miraComputerAccessStopSchema,
    MiraComputerAccessSummary,
    miraComputerPairSchema,
    MiraComputerSummary,
} from "@homelab/contracts/miraComputers";
import type { MiraVoiceName } from "@homelab/contracts/miraVoice";
import type { versionedIdSchema } from "@homelab/contracts/operations";
import type { InferInput } from "valibot";

import { mutation, query } from "./mcp";
import type { RecordId } from "./types";

export const miraDevices = {
    voice: {
        models: query<
            void,
            {
                configured: boolean;
                models: string[];
            }
        >("mira_voice_models"),
        preview: mutation<
            {
                model: string;
                voice: MiraVoiceName;
                sdp: string;
            },
            { sdp: string }
        >("mira_voice_preview"),
        connect: mutation<
            {
                model: string;
                voice: MiraVoiceName;
                sdp: string;
                conversationId: string;
            },
            { sdp: string }
        >("mira_voice_connect"),
    },
    chatgpt: {
        status: query<
            void,
            | {
                  state: "connected" | "disconnected" | "error" | "expired";
                  checkedAt: string;
                  message: string;
                  online: boolean;
                  login: ChatgptLogin | null;
                  canManage: boolean;
              }
            | {
                  state: "error";
                  checkedAt: null;
                  message: string;
                  online: boolean;
                  login: ChatgptLogin | null;
                  canManage: boolean;
              }
        >("mira_chatgpt_status"),
        login: mutation<void, { requestId: string }>("mira_chatgpt_login"),
        cancel: mutation<RecordId, void>("mira_chatgpt_cancel"),
    },
    computers: {
        access: {
            list: query<
                InferInput<typeof miraComputerAccessListSchema>,
                MiraComputerAccessSummary[]
            >("computers_access_list"),
            request: mutation<
                InferInput<typeof miraComputerAccessRequestSchema>,
                MiraComputerAccessSummary
            >("computers_access_request"),
            stop: mutation<InferInput<typeof miraComputerAccessStopSchema>, void>(
                "computers_access_stop"
            ),
        },
        download: query<
            void,
            {
                download: {
                    version: string;
                    revision: string;
                    size: number;
                    sha256: string;
                    url: string;
                } | null;
                expiresAt: string | null;
            }
        >("computers_download"),
        list: query<void, MiraComputerSummary[]>("computers_list"),
        pair: mutation<
            InferInput<typeof miraComputerPairSchema>,
            {
                id: string;
                token: string;
                version: number;
                expiresAt: string;
            }
        >("computers_pair"),
        revoke: mutation<InferInput<typeof versionedIdSchema>, void>("computers_revoke"),
    },
    browser: {
        open: mutation<
            {
                conversationId: string;
                initialSettings?: {
                    model: string | null;
                    effort: string | null;
                    serviceTier: string | null;
                    useMemory?: boolean | undefined;
                    useHistory?: boolean | undefined;
                    executionTarget?: "daytona" | "main" | undefined;
                };
                resumeFrom?: string;
            },
            MiraBrowserAccessSummary
        >("browser_open"),
        downloadPermission: mutation<
            InferInput<typeof miraBrowserDownloadPermissionSchema>,
            void
        >("browser_downloadPermission"),
        profiles: query<void, MiraBrowserProfile[]>("browser_profiles"),
        deleteProfile: mutation<InferInput<typeof miraBrowserProfileDeleteSchema>, void>(
            "browser_deleteProfile"
        ),
        uploads: query<
            InferInput<typeof miraBrowserConsoleSchema>,
            {
                id: string;
                name: string;
                size: number;
                sha256: string;
            }[]
        >("browser_uploads"),
        attach: mutation<
            InferInput<typeof miraBrowserAttachSchema>,
            {
                id: string;
                name: string;
                size: number;
                sha256: string;
            }
        >("browser_attach"),
        console: query<InferInput<typeof miraBrowserConsoleSchema>, MiraBrowserConsole>(
            "browser_console"
        ),
        transfer: mutation<InferInput<typeof miraBrowserTransferSchema>, void>(
            "browser_transfer"
        ),
        command: mutation<
            InferInput<typeof miraBrowserHumanCommandSchema>,
            | {
                  status: "accepted";
              }
            | {
                  status: "verify";
                  challengeId: string;
              }
            | {
                  status: "unavailable";
              }
        >("browser_command"),
        verification: query<
            {
                id: string;
                wait?: boolean | undefined;
            },
            {
                action:
                    | "back"
                    | "close"
                    | "devtools"
                    | "foreground"
                    | "forward"
                    | "navigate"
                    | "open"
                    | "reload"
                    | "select"
                    | "viewport";
                destination: string | null;
                fresh: boolean;
            } | null
        >("browser_verification"),
        resolveVerification: mutation<
            {
                id: string;
                approve: boolean;
            },
            boolean
        >("browser_resolveVerification"),
        list: query<
            InferInput<typeof miraBrowserAccessListSchema>,
            {
                id: string;
                runId: string | null;
                mode: "view" | "control";
                state:
                    | "pending"
                    | "active"
                    | "held"
                    | "stopping"
                    | "closed"
                    | "unavailable";
                expiresAt: string | null;
                origins: string[];
                initialUrl: string | null;
                verification: string | null;
            }[]
        >("browser_list"),
        stop: mutation<InferInput<typeof miraBrowserAccessStopSchema>, void>(
            "browser_stop"
        ),
    },
};
