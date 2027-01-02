import { mutation, query } from "./mcp";

export const operations = {
    workspace: {
        views: query("ops_workspace_views"),
        saveViews: mutation("ops_workspace_saveViews"),
        search: query("ops_workspace_search"),
        changes: query("ops_workspace_changes"),
        incident: query("ops_workspace_incident"),
        recurring: query("ops_alerts_recurring"),
    },
    maintenance: {
        impact: query("ops_infrastructure_impact"),
        controllerStatus: query("ops_maintenance_controllerStatus"),
        batchStatus: query("ops_maintenance_batchStatus"),
        plans: query("ops_maintenance_plans"),
        restartAll: mutation("ops_maintenance_restartAll"),
        request: mutation("ops_maintenance_request"),
    },
    jobs: {
        activity: query("ops_jobs_activity"),
        list: query("ops_jobs_list"),
        detail: query("ops_jobs_detail"),
        run: mutation("ops_jobs_run"),
        cancel: mutation("ops_jobs_cancel"),
    },
    schedules: {
        list: query("ops_schedules_list"),
        preview: query("ops_schedules_preview"),
        update: mutation("ops_schedules_update"),
        setEnabled: mutation("ops_schedules_setEnabled"),
    },
    worker: {
        overview: query("ops_worker_overview"),
        setPaused: mutation("ops_worker_setPaused"),
    },
    automation: {
        list: query("automation_list"),
        create: mutation("automation_create"),
        rotate: mutation("automation_rotate"),
        permissions: mutation("automation_permissions"),
        revoke: mutation("automation_revoke"),
        disable: mutation("automation_disable"),
    },
    notifications: {
        phone: query("ops_notifications_phone"),
        setPhone: mutation("ops_notifications_setPhone"),
        restartBatch: query("ops_notifications_restartBatch"),
        list: query("ops_notifications_list"),
        acknowledge: mutation("ops_notifications_acknowledge"),
        acknowledgeBatch: mutation("ops_notifications_acknowledgeBatch"),
    },
};
