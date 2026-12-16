use super::metrics;
use std::sync::LazyLock;

const RAW: &[&str] = &[
    r#"{__name__=~"pve_guest_info|pve_node_info|pve_storage_info|pve_up|pve_cpu_usage_ratio|pve_cpu_usage_limit|pve_memory_size_bytes|pve_memory_usage_bytes|pve_disk_size_bytes|pve_disk_usage_bytes|pve_uptime_seconds"}"#,
    r#"{__name__=~"node_memory_MemTotal_bytes|node_memory_MemAvailable_bytes|node_memory_SwapTotal_bytes|node_memory_SwapFree_bytes|node_boot_time_seconds|node_load1|node_load5|node_load15|node_uname_info|node_filesystem_size_bytes|node_filesystem_free_bytes|node_filesystem_avail_bytes|node_filesystem_readonly|node_filesystem_device_error|node_network_up|node_network_speed_bytes|node_network_receive_bytes_total|node_disk_read_bytes_total|homeassistant_sensor_data_size_gib|homeassistant_entity_available"}"#,
    r#"{__name__=~"homelab_app_expected|homelab_app_present|homelab_app_running|homelab_app_ready|homelab_app_restart_count|homelab_app_start_timestamp_seconds|homelab_app_healthcheck_present|homelab_app_collector_success|homelab_app_last_run_timestamp_seconds|up|probe_success|probe_duration_seconds|probe_http_status_code|probe_ssl_earliest_cert_expiry|smartctl_device_smart_status|smartctl_device_temperature|smartctl_device_percentage_used"}"#,
    r#"node_systemd_unit_state{state="active"}"#,
    r#"{__name__=~"homelab_ups_.+|homelab_host_health_last_run_timestamp_seconds|homelab_host_health_collector_success"}"#,
    r#"{__name__=~"homelab_container_metrics_success|homelab_container_last_sample_timestamp_seconds|homelab_container_memory_working_set_bytes|homelab_container_memory_limit_bytes|homelab_container_pids|homelab_container_network_shared"}"#,
    r#"{__name__=~"homelab_native_app_info|homelab_native_metrics_success|homelab_native_last_sample_timestamp_seconds|homelab_native_memory_working_set_bytes|homelab_native_memory_limit_bytes|homelab_native_pids"}"#,
];

const DERIVED: &[(&str, &str)] = &[
    (
        "cpu",
        r#"100 * (1 - avg by (host) (irate(node_cpu_seconds_total{mode="idle"}[1m])))"#,
    ),
    (
        "cores",
        r#"count by (host) (node_cpu_seconds_total{mode="idle"})"#,
    ),
    ("receive", r#"irate(node_network_receive_bytes_total[1m])"#),
    (
        "transmit",
        r#"irate(node_network_transmit_bytes_total[1m])"#,
    ),
    (
        "errors",
        r#"irate(node_network_receive_errs_total[1m]) + irate(node_network_transmit_errs_total[1m])"#,
    ),
    (
        "drops",
        r#"irate(node_network_receive_drop_total[1m]) + irate(node_network_transmit_drop_total[1m])"#,
    ),
    ("read", r#"irate(node_disk_read_bytes_total[1m])"#),
    ("write", r#"irate(node_disk_written_bytes_total[1m])"#),
    (
        "operations",
        r#"irate(node_disk_reads_completed_total[1m]) + irate(node_disk_writes_completed_total[1m])"#,
    ),
    (
        "busy",
        r#"100 * irate(node_disk_io_time_seconds_total[1m])"#,
    ),
];

// Raw vectors keep their metric names. Derived vectors need a stable lookup key.
pub(super) static QUERIES: LazyLock<Vec<(Option<String>, String)>> =
    LazyLock::new(|| {
        let mut queries: Vec<_> =
            RAW.iter().map(|&query| (None, query.to_owned())).collect();
        for (resource, native) in [("container", false), ("native", true)] {
            let names = ["Cpu", "Receive", "Transmit", "Read", "Write"];
            for (name, query) in
                names.into_iter().zip(metrics::app_rates("", native, false))
            {
                queries.push((Some(format!("{resource}{name}")), query));
            }
        }
        queries.extend(
            DERIVED
                .iter()
                .map(|&(name, query)| (Some(name.to_owned()), query.to_owned())),
        );
        queries
    });
