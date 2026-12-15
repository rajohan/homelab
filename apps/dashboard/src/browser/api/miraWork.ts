import { mutation, query } from "./mcp";

export const miraWork = {
    calendar: {
        get: query("calendar_get"),
        list: query("calendar_list"),
        create: mutation("calendar_create"),
        update: mutation("calendar_update"),
        delete: mutation("calendar_delete"),
    },
    tasks: {
        references: query("tasks_references"),
        prepareDependency: mutation("mira_source_prepare"),
        sourceRefresh: query("mira_source_offer"),
        acceptSourceRefresh: mutation("mira_source_accept"),
        read: query("tasks_read"),
        execution: query("mira_task_work_history"),
        run: mutation("mira_task_work_start"),
        list: query("tasks_list"),
        create: mutation("tasks_create"),
        update: mutation("tasks_update"),
        delete: mutation("tasks_delete"),
        progress: query("tasks_progress"),
        addProgress: mutation("tasks_addProgress"),
        changeProgress: mutation("tasks_changeProgress"),
    },
    reports: {
        list: query("mira_reports_list"),
        read: query("mira_reports_read"),
        create: mutation("mira_reports_create"),
        change: mutation("mira_reports_change"),
    },
    flows: {
        list: query("mira_flows_list"),
        save: mutation("mira_flows_save"),
        delete: mutation("mira_flows_delete"),
    },
    agents: {
        list: query("mira_agents_list"),
        read: query("mira_agents_read"),
        assignments: query("mira_agents_assignments"),
        save: mutation("mira_agents_save"),
        delete: mutation("mira_agents_delete"),
    },
    memory: {
        list: query("mira_memory_list"),
        create: mutation("mira_memory_create"),
        update: mutation("mira_memory_update"),
        delete: mutation("mira_memory_delete"),
        restore: mutation("mira_memory_restore"),
    },
    improvements: {
        resolve: mutation("mira_improvements_resolve"),
        grant: query("mira_improvements_grant"),
        allow: mutation("mira_improvements_allow"),
    },
    automations: {
        presets: mutation("mira_automations_presets"),
        run: mutation("mira_automations_run"),
        delete: mutation("mira_automations_delete"),
        list: query("mira_automations_list"),
        create: mutation("mira_automations_create"),
        update: mutation("mira_automations_update"),
    },
    skills: {
        list: query("mira_skills_list"),
        read: query("mira_skills_read"),
    },
    integrations: query("mira_integrations"),
    controls: {
        list: query("mira_controls_list"),
        setEnabled: mutation("mira_controls_set"),
    },
};
