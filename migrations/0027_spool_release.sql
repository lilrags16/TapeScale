-- Temporary packs from a failed write are retained until the operator
-- explicitly releases them. Never conflate this with dismissing a job.
CREATE TABLE native_spool_releases (
    run_id uuid PRIMARY KEY REFERENCES single_tape_data_runs(id),
    requested_at timestamptz NOT NULL DEFAULT now(),
    requested_by text NOT NULL,
    state text NOT NULL DEFAULT 'queued' CHECK (state IN ('queued','released','blocked')),
    detail text,
    finished_at timestamptz,
    CHECK ((state = 'queued') = (finished_at IS NULL))
);

CREATE VIEW retained_native_spools AS
    SELECT b.id AS request_id, d.id AS run_id, d.result->>'spool_retained' AS directory,
           coalesce(r.state, 'retained') AS state, r.detail,
           (SELECT coalesce(sum(encoded_bytes),0)::bigint FROM single_tape_data_run_segments s
             WHERE s.single_tape_data_run_id = d.id AND s.spool_state = 'present') AS staged_bytes
    FROM backup_requests b
    JOIN single_tape_data_runs d ON d.id = b.assigned_data_run_id AND d.job_run_id = b.job_run_id
    JOIN job_runs j ON j.id = d.job_run_id
    LEFT JOIN native_spool_releases r ON r.run_id = d.id
    WHERE d.workflow_kind = 'backup' AND d.format_version = 'tapescale-native-v2'
      AND d.state IN ('failed', 'cancelled', 'blocked', 'interrupted')
      AND j.state IN ('failed', 'cancelled', 'blocked', 'interrupted')
      AND d.finished_at IS NOT NULL AND j.finished_at IS NOT NULL
      AND jsonb_typeof(d.result->'spool_retained') = 'string';
