import { mutation, query } from "./mcp";

export const miraActions = {
    codeJobs: {
        list: query("mira_code_jobs_list"),
        read: query("mira_code_jobs_read"),
        input: query("mira_code_jobs_input"),
        save: mutation("mira_code_jobs_save"),
        approve: mutation("mira_code_jobs_approve"),
        cancel: mutation("mira_code_jobs_cancel"),
    },
    social: {
        list: query("mira_social_list"),
        save: mutation("mira_social_save"),
        approve: mutation("mira_social_approve"),
        verify: mutation("mira_social_verify"),
        cancel: mutation("mira_social_cancel"),
    },
    code: {
        read: query("mira_code_read"),
        list: query("mira_code_list"),
        save: mutation("mira_code_save"),
        approve: mutation("mira_code_approve"),
        cancel: mutation("mira_code_cancel"),
        inspect: mutation("mira_code_inspect"),
        source: query("mira_code_source"),
    },
    publications: {
        list: query("mira_publications_list"),
        save: mutation("mira_publications_save"),
        approve: mutation("mira_publications_approve"),
        cancel: mutation("mira_publications_cancel"),
    },
    mail: {
        list: query("mira_mail_drafts_list"),
        save: mutation("mira_mail_save"),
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
