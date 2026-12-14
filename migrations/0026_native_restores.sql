-- Native restores never reuse a Bacula job identity or grant write privileges.
-- Each run owns a fresh, deterministic directory under the restore mount.
CREATE TABLE native_restores (
    id uuid PRIMARY KEY,
    recovery_point_id uuid NOT NULL REFERENCES recovery_points(id) ON DELETE RESTRICT,
    drive_id uuid NOT NULL REFERENCES drives(id) ON DELETE RESTRICT,
    archive_set_sha256 text NOT NULL REFERENCES native_archive_set_seals(archive_set_sha256),
    requested_by text NOT NULL CHECK (octet_length(requested_by) BETWEEN 1 AND 256),
    requested_paths text[] NOT NULL CHECK (cardinality(requested_paths) <= 256),
    selection_hash text NOT NULL CHECK (selection_hash ~ '^[0-9a-f]{64}$'),
    logical_bytes bigint NOT NULL CHECK (logical_bytes >= 0),
    media_labels text[] NOT NULL CHECK (cardinality(media_labels) > 0),
    destination_subpath text GENERATED ALWAYS AS ('native-' || id::text || '/files') STORED,
    state text NOT NULL DEFAULT 'queued' CHECK (state IN (
        'queued', 'waiting_for_media', 'capturing', 'restoring', 'verifying',
        'completed', 'cancelled', 'failed', 'interrupted'
    )),
    detail text NOT NULL DEFAULT 'Waiting for the restore worker',
    captured_volumes integer NOT NULL DEFAULT 0
        CHECK (captured_volumes BETWEEN 0 AND cardinality(media_labels)),
    current_volume_bytes bigint NOT NULL DEFAULT 0 CHECK (current_volume_bytes >= 0),
    cancel_requested boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX native_restores_active_drive ON native_restores(drive_id)
    WHERE state IN ('queued', 'waiting_for_media', 'capturing', 'restoring', 'verifying');
CREATE INDEX native_restores_recent ON native_restores(created_at DESC);
