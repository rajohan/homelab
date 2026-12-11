-- The schedules of two jobs that no release runs any more: the restart status check,
-- retired with the move to Rust, and the inspection of the OpenClaw application, retired
-- with OpenClaw. The worker passes over a schedule whose job it does not know, so they
-- only remained in the table.
SET LOCAL lock_timeout = '15s';

DELETE FROM job_schedules
WHERE action IN ('updates.restart-status', 'maintenance.inspect.main-native-openclaw');
