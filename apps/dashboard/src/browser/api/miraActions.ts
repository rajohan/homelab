import { mutation, query } from "./mcp";

export const miraActions = {
    codeJobs: {
        approve: mutation("mira_code_jobs_approve"),
        cancel: mutation("mira_code_jobs_cancel"),
    },
    social: {
        approve: mutation("mira_social_approve"),
        verify: mutation("mira_social_verify"),
        cancel: mutation("mira_social_cancel"),
    },
    code: {
        history: query("mira_code_history"),
        approve: mutation("mira_code_approve"),
        cancel: mutation("mira_code_cancel"),
        inspect: mutation("mira_code_inspect"),
        source: query("mira_code_source"),
    },
    publications: {
        approve: mutation("mira_publications_approve"),
        cancel: mutation("mira_publications_cancel"),
    },
    mail: {
        unread: query("mira_mail_unread"),
        browse: query("mira_mail_browse"),
        organize: mutation("mira_mail_organize"),
        thread: query("mira_mail_thread"),
        prepare: mutation("mira_mail_prepare"),
        deliveries: query("mira_mail_drafts_list"),
        approve: mutation("mira_mail_approve"),
        cancel: mutation("mira_mail_cancel"),
    },
    proposals: {
        actions: query("mira_proposals_actions"),
        action: query("mira_proposals_action"),
        answer: mutation("mira_proposals_answer"),
        inbox: query("mira_proposals_inbox"),
        list: query("mira_proposals_list"),
        decide: mutation("mira_proposals_decide"),
    },
};
