import { mutation, query } from "./mcp";

export const monitoring = {
    alerts: {
        occurrence: query("ops_alerts_occurrence"),
        rules: query("ops_alerts_rules"),
        list: query("ops_alerts_list"),
    },
    security: {
        overview: query("ops_security_overview"),
        requests: query("ops_security_requests"),
        router: query("ops_security_router"),
        control: mutation("ops_security_control"),
        observe: mutation("ops_security_observe"),
    },
    backups: {
        recovery: query("ops_backups_recovery"),
        catalog: query("ops_backups_catalog"),
        request: mutation("ops_backups_request"),
        snapshots: query("ops_backups_snapshots"),
        inventory: query("ops_backups_inventory"),
    },
    infrastructure: {
        capacity: query("ops_infrastructure_capacity"),
        availability: query("ops_infrastructure_availability"),
        applicationHistory: query("ops_infrastructure_applicationHistory"),
        summary: query("ops_infrastructure_summary"),
        inventory: query("ops_infrastructure_inventory"),
        history: query("ops_infrastructure_history"),
        powerHistory: query("ops_infrastructure_powerHistory"),
    },
    logs: {
        sources: query("ops_logs_sources"),
        query: query("ops_logs_query"),
    },
    applications: {
        logs: query("ops_applications_logs"),
        inventory: query("ops_applications_inventory"),
        request: mutation("ops_applications_request"),
    },
    system: {
        weather: query("system_weather"),
    },
};
