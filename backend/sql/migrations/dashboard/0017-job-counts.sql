-- The number of runs in each state, kept by triggers, so the worker overview no longer
-- counts every run in job_runs each time a page refreshes it.
SET LOCAL lock_timeout = '15s';

CREATE TABLE job_run_counts (
    state text NOT NULL,
    count bigint NOT NULL,
    CONSTRAINT job_run_counts_pkey PRIMARY KEY (state)
);

-- Every change of a run's state already holds the job queue lock. The trigger takes it
-- as well before it changes a count, so the counts change one transaction at a time.
-- A statement that leaves every state as it was changes no count and takes no lock.
CREATE FUNCTION count_job_runs() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE changes jsonb;
BEGIN
    IF TG_OP='TRUNCATE' THEN
        PERFORM pg_advisory_xact_lock(1869440354,1);
        UPDATE job_run_counts SET count=0 WHERE count<>0;
        RETURN NULL;
    ELSIF TG_OP='INSERT' THEN
        SELECT jsonb_object_agg(state,n) INTO changes FROM (SELECT state,count(*) AS n FROM added GROUP BY state) c;
    ELSIF TG_OP='DELETE' THEN
        SELECT jsonb_object_agg(state,-n) INTO changes FROM (SELECT state,count(*) AS n FROM removed GROUP BY state) c;
    ELSE
        SELECT jsonb_object_agg(state,n) INTO changes FROM (
            SELECT state,sum(change) AS n FROM (
                SELECT state,1 AS change FROM added UNION ALL SELECT state,-1 FROM removed
            ) c GROUP BY state HAVING sum(change)<>0
        ) d;
    END IF;
    IF changes IS NOT NULL THEN
        PERFORM pg_advisory_xact_lock(1869440354,1);
        INSERT INTO job_run_counts AS counted (state,count)
            SELECT key,value::bigint FROM jsonb_each_text(changes) ORDER BY key
            ON CONFLICT (state) DO UPDATE SET count=counted.count+excluded.count;
    END IF;
    RETURN NULL;
END;
$$;

-- No run can change between the triggers' creation and the first count.
LOCK TABLE job_runs IN SHARE ROW EXCLUSIVE MODE;

CREATE TRIGGER job_run_counts_insert AFTER INSERT ON job_runs REFERENCING NEW TABLE AS added FOR EACH STATEMENT EXECUTE FUNCTION count_job_runs();
CREATE TRIGGER job_run_counts_update AFTER UPDATE ON job_runs REFERENCING OLD TABLE AS removed NEW TABLE AS added FOR EACH STATEMENT EXECUTE FUNCTION count_job_runs();
CREATE TRIGGER job_run_counts_delete AFTER DELETE ON job_runs REFERENCING OLD TABLE AS removed FOR EACH STATEMENT EXECUTE FUNCTION count_job_runs();
CREATE TRIGGER job_run_counts_truncate AFTER TRUNCATE ON job_runs FOR EACH STATEMENT EXECUTE FUNCTION count_job_runs();

INSERT INTO job_run_counts (state,count) SELECT state,count(*) FROM job_runs GROUP BY state;
