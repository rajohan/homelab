import { mutation, query } from "./mcp";

export const updates = {
    releases: {
        deployment: {
            policy: mutation("ops_releases_deployment_policy"),
            pause: mutation("ops_releases_deployment_pause"),
            overview: query("ops_releases_deployment_overview"),
            stopMira: mutation("ops_releases_deployment_stopMira"),
            request: mutation("ops_releases_deployment_request"),
            cancel: mutation("ops_releases_deployment_cancel"),
        },
        dependencies: query("ops_releases_dependencies"),
        overview: query("ops_releases_overview"),
    },
    updates: {
        check: mutation("ops_updates_check"),
        configuration: query("ops_updates_configuration"),
        configurationRequest: mutation("ops_updates_configurationRequest"),
        prepare: mutation("ops_updates_prepare"),
        plan: query("ops_updates_plan"),
        batchPlan: query("ops_updates_batchPlan"),
        batchRequest: mutation("ops_updates_batchRequest"),
        policies: query("ops_updates_policies"),
        policyGroup: mutation("ops_updates_policyGroup"),
        policy: mutation("ops_updates_policy"),
        request: mutation("ops_updates_request"),
        inventory: query("ops_updates_inventory"),
        list: query("ops_updates_list"),
    },
};
