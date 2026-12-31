import { backgroundMutation, mutation, query } from "./mcp";

export const miraDevices = {
    voice: {
        models: query("mira_voice_models"),
        preview: mutation("mira_voice_preview"),
        connect: mutation("mira_voice_connect"),
        live: mutation("mira_voice_live"),
        draft: mutation("mira_voice_draft"),
        progress: query("mira_voice_progress"),
        save: mutation("mira_voice_save"),
        transcript: backgroundMutation("mira_voice_transcript"),
    },
    chatgpt: {
        status: query("mira_chatgpt_status"),
        login: mutation("mira_chatgpt_login"),
        change: mutation("mira_chatgpt_change"),
        cancel: mutation("mira_chatgpt_cancel"),
    },
    computers: {
        access: {
            list: query("computers_access_list"),
            request: mutation("computers_access_request"),
            stop: mutation("computers_access_stop"),
        },
        download: query("computers_download"),
        list: query("computers_list"),
        editor: query("computers_editor"),
        syncEditor: mutation("computers_editor_sync"),
        pair: mutation("computers_pair"),
        revoke: mutation("computers_revoke"),
    },
    browser: {
        open: mutation("browser_open"),
        downloadPermission: mutation("browser_downloadPermission"),
        profiles: query("browser_profiles"),
        deleteProfile: mutation("browser_deleteProfile"),
        uploads: query("browser_uploads"),
        attach: mutation("browser_attach"),
        console: query("browser_console"),
        transfer: mutation("browser_transfer"),
        command: mutation("browser_command"),
        verification: query("browser_verification"),
        resolveVerification: mutation("browser_resolveVerification"),
        list: query("browser_list"),
        stop: mutation("browser_stop"),
    },
};
