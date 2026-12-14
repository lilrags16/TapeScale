//! Attended, read-only native v2 restores. The database selects the original
//! drive and ordered cartridges. No browser input names a device or destination.

use std::{
    fs,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};

use anyhow::{ensure, Context, Result};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::json;
use sqlx::{FromRow, PgPool};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::{
    config::Config,
    data_path::{ManifestSelectionRequest, ResolvedManifestSelection},
    device::{discover_sas_drives, SasDiscoveryConfig, SasProbeResult},
    error::AppError,
    native_tape::rolling_archive_volume_identity,
    recovery::{self, CaptureControl, RestoreControl},
    store,
};

#[derive(FromRow, Serialize)]
pub(crate) struct Restore {
    id: Uuid,
    recovery_point_id: Uuid,
    drive_id: Uuid,
    archive_set_sha256: String,
    requested_by: String,
    requested_paths: Vec<String>,
    selection_hash: String,
    logical_bytes: i64,
    media_labels: Vec<String>,
    destination_subpath: String,
    state: String,
    detail: String,
    captured_volumes: i32,
    current_volume_bytes: i64,
    cancel_requested: bool,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(FromRow)]
struct Volume {
    ordinal: i32,
    cartridge_id: Uuid,
    label: String,
    header_sha256: String,
    index_sha256: String,
    media_identity: String,
    encoded_bytes: i64,
}

#[derive(FromRow)]
struct Archive {
    archive_id: Uuid,
    drive_id: Uuid,
    archive_set_sha256: String,
    manifest_digest: String,
    volume_count: i32,
    total_encoded_bytes: i64,
    media_ids: Vec<Uuid>,
}

struct Plan {
    archive: Archive,
    volumes: Vec<Volume>,
}

impl Plan {
    fn labels(&self) -> Vec<String> {
        self.volumes.iter().map(|v| v.label.clone()).collect()
    }

    fn validate(&self) -> Result<()> {
        let archive = &self.archive;
        ensure!(
            !self.volumes.is_empty()
                && self.volumes.len() == usize::try_from(archive.volume_count)?
                && self.volumes.len() == archive.media_ids.len(),
            "The complete ordered tape set is unavailable"
        );
        let mut total = 0_i64;
        for (i, volume) in self.volumes.iter().enumerate() {
            ensure!(
                volume.ordinal == i32::try_from(i + 1)?
                    && volume.cartridge_id == archive.media_ids[i]
                    && volume.media_identity
                        == rolling_archive_volume_identity(
                            archive.archive_id,
                            u32::try_from(i + 1)?
                        )
                    && volume.encoded_bytes > 0,
                "A cartridge no longer matches the verified archive"
            );
            total = total
                .checked_add(volume.encoded_bytes)
                .context("Invalid archive size")?;
        }
        ensure!(
            total == archive.total_encoded_bytes,
            "The tape set size has changed"
        );
        Ok(())
    }
}

/// Bind the immutable seal, readback evidence, source manifest and live
/// cartridge catalogue again on each handoff, including after a worker restart.
async fn plan(pool: &PgPool, point: Uuid) -> Result<Plan, AppError> {
    let archive = sqlx::query_as::<_, Archive>(
        "SELECT p.archive_id, r.drive_id, s.archive_set_sha256, p.manifest_digest,
                s.volume_count, s.total_encoded_bytes, v.media_ids
         FROM recovery_points p
         JOIN single_tape_data_runs r ON r.job_run_id = p.run_id AND r.archive_id = p.archive_id
         JOIN native_archive_set_seals s ON s.single_tape_data_run_id = r.id
            AND s.archive_id = p.archive_id AND s.archive_set_sha256 = r.native_archive_seal_sha256
            AND s.source_manifest_sha256 = p.coverage->>'source_manifest_artifact_sha256'
         JOIN verification_records v ON v.recovery_point_id = p.id
            AND v.kind = 'full_readback' AND v.outcome = 'passed' AND v.finished_at IS NOT NULL
            AND v.drive_id = r.drive_id AND v.evidence->>'archive_set_sha256' = s.archive_set_sha256
         WHERE p.id = $1 AND p.status = 'verified' AND p.level = 'full' AND p.representation = 'file'
            AND p.format_version = 'tapescale-native-v2' AND p.archive_codec = 'dar'
            AND p.key_lineage_id IS NULL AND p.manifest_digest IS NOT NULL
            AND (p.indefinite OR p.expires_at > now())
            AND r.workflow_kind = 'backup' AND r.native_layout_version = 2 AND r.state = 'passed'
            AND NOT EXISTS (SELECT FROM recovery_dependencies WHERE recovery_point_id = p.id)
         ORDER BY v.finished_at DESC LIMIT 1",
    ).bind(point).fetch_optional(pool).await?
      .ok_or_else(|| AppError::Blocked("Select a retained Native v2 full backup with a verified tape set.".into()))?;

    let volumes = sqlx::query_as::<_, Volume>(
        "SELECT v.volume_order AS ordinal, v.cartridge_id, c.internal_label AS label,
                v.header_sha256, v.index_sha256, c.on_tape_identity AS media_identity, v.encoded_bytes
         FROM volume_records v JOIN cartridges c ON c.id = v.cartridge_id
         WHERE v.recovery_point_id = $1 AND v.finalized
            AND v.header_sha256 IS NOT NULL AND v.index_sha256 IS NOT NULL
            AND v.encoded_bytes > 0 AND c.on_tape_identity IS NOT NULL
            AND c.identity_status = 'reconciled' AND c.health_status = 'written_verified'
         ORDER BY v.volume_order",
    ).bind(point).fetch_all(pool).await?;
    let plan = Plan { archive, volumes };
    plan.validate()
        .map_err(|e| AppError::Blocked(e.to_string()))?;
    Ok(plan)
}

pub(crate) fn selection(paths: Vec<String>) -> ManifestSelectionRequest {
    if paths.is_empty() {
        ManifestSelectionRequest::default()
    } else {
        ManifestSelectionRequest::SelectedPaths { paths }
    }
}

pub(crate) async fn queue(
    pool: &PgPool,
    point: Uuid,
    scope: &ResolvedManifestSelection,
    actor: &str,
) -> Result<Restore, AppError> {
    let plan = plan(pool, point).await?;
    if scope.manifest_digest != plan.archive.manifest_digest {
        return Err(AppError::Blocked(
            "The retained source manifest has changed.".into(),
        ));
    }
    let logical_bytes = i64::try_from(scope.summary.logical_bytes)
        .map_err(|_| AppError::Invalid("The restore size is out of range.".into()))?;
    sqlx::query_as::<_, Restore>(
        "INSERT INTO native_restores
           (id, recovery_point_id, drive_id, archive_set_sha256, requested_by,
            requested_paths, selection_hash, logical_bytes, media_labels)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)
         ON CONFLICT DO NOTHING RETURNING *",
    )
    .bind(Uuid::now_v7())
    .bind(point)
    .bind(plan.archive.drive_id)
    .bind(&plan.archive.archive_set_sha256)
    .bind(actor)
    .bind(&scope.requested_paths)
    .bind(&scope.selection_hash)
    .bind(logical_bytes)
    .bind(plan.labels())
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::Conflict("A restore is already active for this drive.".into()))
}

pub(crate) async fn list(pool: &PgPool) -> Result<Vec<Restore>, sqlx::Error> {
    sqlx::query_as(
        "SELECT * FROM native_restores ORDER BY
        state IN ('queued','waiting_for_media','capturing','restoring','verifying') DESC,
        created_at DESC LIMIT 100",
    )
    .fetch_all(pool)
    .await
}

pub(crate) async fn get(pool: &PgPool, id: Uuid) -> Result<Restore, AppError> {
    sqlx::query_as("SELECT * FROM native_restores WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or(AppError::NotFound)
}

pub(crate) async fn cancel(pool: &PgPool, id: Uuid) -> Result<Restore, AppError> {
    sqlx::query(
        "UPDATE native_restores SET cancel_requested = true, updated_at = now(),
            state = CASE WHEN state IN ('queued','waiting_for_media') THEN 'cancelled' ELSE state END,
            detail = CASE WHEN state IN ('queued','waiting_for_media') THEN 'Restore cancelled'
                          ELSE 'Cancellation requested. Waiting for active I/O to stop.' END
         WHERE id = $1 AND state IN ('queued','waiting_for_media','capturing','restoring','verifying')"
    ).bind(id).execute(pool).await?;
    get(pool, id).await
}

struct Workspace {
    capture: PathBuf,
    files: PathBuf,
}

fn require_directory(path: &Path) -> Result<()> {
    ensure!(
        path.is_absolute() && path.is_dir() && path.canonicalize()? == path,
        "The restore mount and workspace must be real directories without symbolic links"
    );
    Ok(())
}

impl Workspace {
    fn prepare(root: &Path, id: Uuid, create: bool, required_bytes: u64) -> Result<Self> {
        require_directory(root)?;
        ensure!(root != Path::new("/"), "Use an isolated restore mount");
        let status = rustix::fs::statvfs(root)?;
        let available = status.f_bavail.saturating_mul(status.f_frsize);
        ensure!(available >= required_bytes,
            "Restore requires {:.1} GiB for the remaining archive, output and reserve. Only {:.1} GiB is available on the restore mount.",
            required_bytes as f64 / 1073741824., available as f64 / 1073741824.);
        let subdir = root.join(format!("native-{id}"));
        let capture = subdir.join("capture");
        let files = subdir.join("files");
        for dir in [&subdir, &capture, &files] {
            if create {
                fs::DirBuilder::new()
                    .mode(0o700)
                    .create(dir)
                    .context("Cannot create a new private directory on the restore mount")?;
            }
            require_directory(dir)?;
        }
        ensure!(
            fs::read_dir(&files)?.next().is_none(),
            "The restore destination must remain empty"
        );
        Ok(Self { capture, files })
    }
}

fn required_bytes(volumes: &[Volume], output: i64) -> Result<u64> {
    let data = volumes
        .iter()
        .try_fold(u64::try_from(output)?, |sum, volume| {
            sum.checked_add(u64::try_from(volume.encoded_bytes)?)
                .context("Restore size overflow")
        })?;
    // Capture also writes per-pack catalogues and a retained source manifest.
    data.checked_add((data / 100).max(1024 * 1024 * 1024))
        .context("Restore reserve overflow")
}

fn matches_loaded_tape(
    drive: &store::DriveRecord,
    volume: &Volume,
    config: &SasDiscoveryConfig,
) -> bool {
    let health = &drive.health;
    drive.reconciled
        && drive.observed_path == drive.expected_path
        && drive
            .observed_path
            .as_ref()
            .is_some_and(|path| config.devices.contains(&PathBuf::from(path)))
        && drive
            .last_observed_at
            .is_some_and(|at| Utc::now() - at < chrono::TimeDelta::minutes(2))
        && [
            "present",
            "accessible",
            "ready",
            "identity_verified",
            "medium_loaded",
            "at_bot",
            "loaded_tape_identity_verified",
        ]
        .iter()
        .all(|key| health[*key] == true)
        && health["loaded_cartridge_id"] == json!(volume.cartridge_id)
        && health["loaded_tape_volume_name"] == volume.media_identity
        && health["loaded_tape_identity_status"] == "known"
        && health["identity_conflict"] == false
        && health["motion_position_uncertain"] != true
        && health["position_lost"] != true
        && health["immediate_mode"] == false
        && health["in_flight"] == 0
}

async fn fresh_drive(config: &SasDiscoveryConfig, expected: &store::DriveRecord) -> bool {
    discover_sas_drives(config).await.iter().any(|probe| {
        matches!(
            probe, SasProbeResult::Observed(observed)
                if observed.stable_id == expected.stable_id
                    && Some(&observed.observed_path) == expected.expected_path.as_ref()
                    && observed.identity_verified && !observed.identity_conflict
                    && observed.ready == Some(true) && observed.medium_loaded == Some(true)
                    && observed.accessible && observed.at_bot == Some(true)
                    && observed.position_lost != Some(true)
                    && observed.immediate_mode == Some(false) && observed.in_flight == Some(0)
        )
    })
}

/// Owner IDs are unique restore UUIDs. Lease IDs fence this specific volume:
/// an old completion can never renew or release a later volume's lease.
async fn claim_volume(
    pool: &PgPool,
    run: &Restore,
    drive: &store::DriveRecord,
    volume: &Volume,
) -> Result<Option<[Uuid; 2]>> {
    let mut tx = pool.begin().await?;
    let claimed = sqlx::query(
        "UPDATE native_restores SET state='capturing', detail=$2, updated_at=now()
         WHERE id=$1 AND state='waiting_for_media' AND captured_volumes=$3 AND NOT cancel_requested"
    ).bind(run.id).bind(format!("Reading tape {}",volume.label)).bind(run.captured_volumes)
        .execute(&mut *tx).await?;
    if claimed.rows_affected() != 1 {
        return Ok(None);
    }
    let locked: Option<Uuid> = sqlx::query_scalar(
        "SELECT d.id FROM drives d JOIN cartridges c ON c.id=$2
         WHERE d.id=$1 AND d.reconciled AND d.expected_path=d.observed_path
           AND d.stable_id=$3 AND d.last_observed_at=$4
           AND c.reserved_by IS NULL AND c.on_tape_identity=$5
           AND c.health_status='written_verified' AND c.identity_status='reconciled'
           AND NOT EXISTS (SELECT FROM drive_operations WHERE drive_id=d.id AND state IN ('queued','running'))
           AND NOT EXISTS (SELECT FROM qualification_runs WHERE drive_id=d.id AND state IN ('queued','running'))
           AND NOT EXISTS (SELECT FROM single_tape_data_runs WHERE drive_id=d.id AND state IN ('queued','running'))
           AND NOT EXISTS (SELECT FROM restore_rehearsals WHERE drive_id=d.id AND state IN ('queued','running'))
         FOR UPDATE OF d,c"
    ).bind(drive.id).bind(volume.cartridge_id).bind(&drive.stable_id)
        .bind(drive.last_observed_at).bind(&volume.media_identity).fetch_optional(&mut *tx).await?;
    if locked.is_none() {
        return Ok(None);
    }
    let leases = [Uuid::now_v7(), Uuid::now_v7()];
    for (index, (kind, resource)) in [("drive", drive.id), ("media", volume.cartridge_id)]
        .into_iter()
        .enumerate()
    {
        sqlx::query("UPDATE resource_leases SET released_at=now()
            WHERE resource_kind=$1 AND resource_id=$2 AND released_at IS NULL AND expires_at <= now()")
            .bind(kind).bind(resource.to_string()).execute(&mut *tx).await?;
        let acquired = sqlx::query(
            "INSERT INTO resource_leases (id, resource_kind, resource_id, owner_id, fencing_token, expires_at)
             VALUES ($1, $2, $3, $4, nextval('resource_fencing_token_seq'), now()+interval '30 minutes')
             ON CONFLICT DO NOTHING"
        ).bind(leases[index]).bind(kind).bind(resource.to_string()).bind(run.id)
            .execute(&mut *tx).await?;
        if acquired.rows_affected() != 1 {
            return Ok(None);
        }
    }
    tx.commit().await?;
    Ok(Some(leases))
}

async fn heartbeat(pool: &PgPool, id: Uuid, leases: &[Uuid; 2], bytes: u64) -> Result<bool> {
    let mut tx = pool.begin().await?;
    let renewed = sqlx::query(
        "UPDATE resource_leases SET expires_at=now()+interval '30 minutes'
         WHERE owner_id=$1 AND id=ANY($2) AND expires_at>now() AND released_at IS NULL",
    )
    .bind(id)
    .bind(&leases[..])
    .execute(&mut *tx)
    .await?;
    ensure!(
        renewed.rows_affected() == 2,
        "The restore no longer owns the drive and tape"
    );
    let cancelled: bool = sqlx::query_scalar(
        "UPDATE native_restores SET current_volume_bytes=$2, updated_at=now()
         WHERE id=$1 AND state='capturing' RETURNING cancel_requested",
    )
    .bind(id)
    .bind(i64::try_from(bytes)?)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(cancelled)
}

async fn capture(
    pool: &PgPool,
    config: &SasDiscoveryConfig,
    workspace: &Workspace,
    run: &Restore,
    volume: &Volume,
    drive: &store::DriveRecord,
    shutdown: &CancellationToken,
) -> Result<bool> {
    let device = PathBuf::from(
        drive
            .expected_path
            .as_deref()
            .context("Missing drive path")?,
    );
    let Some(leases) = claim_volume(pool, run, drive, volume).await? else {
        return Ok(false);
    };
    ensure!(
        fresh_drive(config, drive).await,
        "Drive status changed before capture"
    );
    let control = Arc::new(CaptureControl {
        header_sha256: volume.header_sha256.clone(),
        index_sha256: volume.index_sha256.clone(),
        bytes: AtomicU64::new(0),
        cancellation: shutdown.child_token(),
    });
    let mt = config.mt_path.clone();
    let directory = workspace.capture.clone();
    let capture_control = control.clone();
    ensure!(
        !control.cancellation.is_cancelled() && !heartbeat(pool, run.id, &leases, 0).await?,
        "Capture stopped before motion"
    );
    let mut io = tokio::task::spawn_blocking(move || {
        recovery::capture_volume(&device, &directory, &mt, Some(&capture_control))
    });
    // Never drop a blocking operation or issue competing motion after a
    // heartbeat failure. Ask it to stop, wait for its rewind, then re-observe.
    let mut pulse_error = None;
    let outcome = loop {
        tokio::select! {
            outcome = &mut io => break outcome,
            () = tokio::time::sleep(Duration::from_secs(3)) => {
                let bytes = control.bytes.load(Ordering::Relaxed);
                match heartbeat(pool, run.id, &leases, bytes).await {
                    Ok(false) => (),
                    Ok(true) => control.cancellation.cancel(),
                    Err(error) => {
                        control.cancellation.cancel();
                        pulse_error = Some(error);
                    }
                }
            }
        }
    };
    if !fresh_drive(config, drive).await {
        sqlx::query(
            "UPDATE drives SET reconciled=false, last_observed_at=NULL,
                health=health || jsonb_build_object('motion_position_uncertain',true)
             WHERE id=$1 AND stable_id=$2",
        )
        .bind(drive.id)
        .bind(&drive.stable_id)
        .execute(pool)
        .await?;
        anyhow::bail!("The drive did not confirm a settled rewind after capture. Reconcile the drive before continuing.");
    }
    if let Some(error) = pulse_error {
        return Err(error);
    }
    outcome.context("Tape reader did not exit normally")??;
    ensure!(!control.cancellation.is_cancelled(), "Restore stopped");
    Ok(true)
}

async fn extract(
    pool: &PgPool,
    config: &Config,
    workspace: Workspace,
    run: &Restore,
    shutdown: &CancellationToken,
) -> Result<()> {
    let (progress, status) =
        tokio::sync::watch::channel(("restoring", "Validating captured archive".to_string()));
    let cancellation = shutdown.child_token();
    let control = RestoreControl {
        archive_set_sha256: run.archive_set_sha256.clone(),
        selection_hash: run.selection_hash.clone(),
        selection: selection(run.requested_paths.clone()),
        cancellation: cancellation.clone(),
        progress,
    };
    let dar = config.dar_path.clone();
    let threads = config.native_compression_threads;
    let mut io = tokio::task::spawn_blocking(move || {
        recovery::restore_selected(
            &workspace.capture,
            &workspace.files,
            &dar,
            threads,
            &control,
        )
    });
    loop {
        tokio::select! {
            outcome = &mut io => {
                outcome.context("Restore reader did not exit normally")??;
                ensure!(!cancellation.is_cancelled(), "Restore stopped");
                return Ok(());
            }
            () = tokio::time::sleep(Duration::from_secs(2)) => {
                let (phase, detail) = status.borrow().clone();
                let pulse = sqlx::query_scalar::<_,bool>(
                    "UPDATE native_restores SET state=$2,
                         detail=CASE WHEN cancel_requested THEN detail ELSE $3 END, updated_at=now()
                     WHERE id=$1 AND state IN ('restoring','verifying') RETURNING cancel_requested"
                ).bind(run.id).bind(phase).bind(detail).fetch_one(pool).await;
                if !matches!(pulse, Ok(false)) {
                    cancellation.cancel();
                    let _ = io.await;
                    pulse?;
                    anyhow::bail!("Restore stopped");
                }
            }
        }
    }
}

async fn advance(pool: &PgPool, run: &Restore, next: Option<&Volume>) -> Result<()> {
    let mut tx = pool.begin().await?;
    let released = sqlx::query(
        "UPDATE resource_leases SET released_at=now()
         WHERE owner_id=$1 AND released_at IS NULL AND expires_at>now()",
    )
    .bind(run.id)
    .execute(&mut *tx)
    .await?;
    ensure!(
        released.rows_affected() == 2,
        "The lease expired before the read completed"
    );
    let (state, detail) = match next {
        Some(volume) => (
            "waiting_for_media",
            format!(
                "Unload the previous tape and load {} into the original drive.",
                volume.label
            ),
        ),
        None => ("restoring", "Validating captured archive".into()),
    };
    let advanced = sqlx::query(
        "UPDATE native_restores SET captured_volumes=captured_volumes+1, current_volume_bytes=0,
             state=$2, detail=$3, updated_at=now()
         WHERE id=$1 AND state='capturing' AND NOT cancel_requested AND captured_volumes=$4",
    )
    .bind(run.id)
    .bind(state)
    .bind(detail)
    .bind(run.captured_volumes)
    .execute(&mut *tx)
    .await?;
    ensure!(
        advanced.rows_affected() == 1,
        "Capture cancelled before completion"
    );
    tx.commit().await?;
    Ok(())
}

async fn complete(pool: &PgPool, run: &Restore, archive: &Archive) -> Result<()> {
    let mut tx = pool.begin().await?;
    let completed = sqlx::query(
        "UPDATE native_restores SET state='completed', updated_at=now(),
            detail='Restored files match the verified source manifest.'
         WHERE id=$1 AND state IN ('restoring','verifying') AND NOT cancel_requested
         AND captured_volumes=cardinality(media_labels)",
    )
    .bind(run.id)
    .execute(&mut *tx)
    .await?;
    ensure!(
        completed.rows_affected() == 1,
        "Restore cancelled before verification completed"
    );
    // A successful partial restore must never be mistaken for a full restore test.
    if run.requested_paths.is_empty() {
        sqlx::query(
            "INSERT INTO verification_records
                (recovery_point_id, kind, scope, outcome, drive_id, media_ids,
                evidence, correlation_id, started_at, finished_at)
             VALUES ($1,'restore_test',$2,'passed',$3,$4,$5,$6,$7,now())",
        )
        .bind(run.recovery_point_id)
        .bind(json!({"scope":"complete_point","manifest_digest":archive.manifest_digest}))
        .bind(run.drive_id)
        .bind(&archive.media_ids)
        .bind(
            json!({"native_restore_id":run.id,"archive_set_sha256":archive.archive_set_sha256,
                "selection_hash":run.selection_hash, "manifest_match":true}),
        )
        .bind(run.id)
        .bind(run.created_at)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn step(
    pool: &PgPool,
    sas: &SasDiscoveryConfig,
    config: &Config,
    run: &Restore,
    shutdown: &CancellationToken,
) -> Result<()> {
    ensure!(
        !config.demo_mode
            && config.lab_file_roundtrip_enabled
            && config.lab_tape_motion_enabled
            && sas.is_enabled(),
        "Enable native backups and tape motion on a worker with a mapped drive."
    );
    let plan = plan(pool, run.recovery_point_id).await?;
    ensure!(
        plan.archive.drive_id == run.drive_id
            && plan.archive.archive_set_sha256 == run.archive_set_sha256
            && run.media_labels == plan.labels(),
        "The recovery point changed after restore was queued"
    );
    let index = usize::try_from(run.captured_volumes)?;
    let volume = plan.volumes.get(index).context("Missing restore volume")?;
    let space = required_bytes(&plan.volumes[index..], run.logical_bytes)?;
    if run.state == "queued" {
        Workspace::prepare(&config.restore_root, run.id, true, space)?;
        sqlx::query(
            "UPDATE native_restores SET state='waiting_for_media', detail=$2, updated_at=now()
            WHERE id=$1 AND state='queued' AND NOT cancel_requested",
        )
        .bind(run.id)
        .bind(format!(
            "Load {} into the original drive. Reading starts automatically.",
            volume.label
        ))
        .execute(pool)
        .await?;
        return Ok(());
    }
    let drive = store::list_drives(pool)
        .await?
        .into_iter()
        .find(|d| d.id == run.drive_id)
        .context("The original drive is no longer registered")?;
    let probe_fresh = drive.health["loaded_tape_identity_observed_at"]
        .as_str()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .is_some_and(|at| at >= run.updated_at);
    if !probe_fresh || !matches_loaded_tape(&drive, volume, sas) || shutdown.is_cancelled() {
        return Ok(());
    }
    let workspace = Workspace::prepare(&config.restore_root, run.id, false, space)?;
    if capture(pool, sas, &workspace, run, volume, &drive, shutdown).await? {
        let next = plan.volumes.get(index + 1);
        advance(pool, run, next).await?;
        if next.is_none() {
            let capture = workspace.capture.clone();
            extract(pool, config, workspace, run, shutdown).await?;
            complete(pool, run, &plan.archive).await?;
            // Remove only this run's private capture, after the verified
            // output and its durable completion record both exist.
            if let Err(error) = fs::remove_dir_all(&capture) {
                tracing::warn!(restore_id=%run.id,%error,"Could not remove verified restore capture");
                sqlx::query("UPDATE native_restores SET detail=detail || ' Temporary capture remains on the restore mount.' WHERE id=$1")
                    .bind(run.id).execute(pool).await?;
            }
        }
    }
    Ok(())
}

/// Called only after acquiring the singleton worker lock. A process restart
/// cannot prove completion of an in-flight tape read or extraction.
pub async fn recover_abandoned(pool: &PgPool) -> Result<()> {
    sqlx::query(
        "WITH interrupted AS (
          UPDATE native_restores SET state='interrupted', updated_at=now(),
            detail='The worker stopped. Incomplete output is unverified. Start a new restore.'
          WHERE state IN ('capturing','restoring','verifying') RETURNING id,drive_id
         )
         UPDATE drives SET reconciled=false, last_observed_at=NULL,
            health=health || jsonb_build_object('motion_position_uncertain',true)
         WHERE id IN (SELECT drive_id FROM interrupted i JOIN resource_leases l
              ON l.owner_id=i.id AND l.resource_kind='drive' AND l.released_at IS NULL)",
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Consume at most one volume. Return to ordinary discovery and allow manual
/// unload between volumes so even single-drive systems can see the next tape.
pub async fn process(
    pool: &PgPool,
    sas: &SasDiscoveryConfig,
    config: &Config,
    shutdown: &CancellationToken,
) -> Result<()> {
    if shutdown.is_cancelled() {
        return Ok(());
    }
    let Some(run) = sqlx::query_as::<_, Restore>(
        "SELECT * FROM native_restores WHERE state IN ('queued','waiting_for_media')
         ORDER BY created_at LIMIT 1",
    )
    .fetch_optional(pool)
    .await?
    else {
        return Ok(());
    };
    if let Err(error) = step(pool, sas, config, &run, shutdown).await {
        tracing::warn!(restore_id=%run.id,%error,"Native restore stopped");
        let mut tx = pool.begin().await?;
        sqlx::query("UPDATE resource_leases SET released_at=now() WHERE owner_id=$1 AND released_at IS NULL")
            .bind(run.id).execute(&mut *tx).await?;
        let detail = format!("{error:#}").chars().take(1024).collect::<String>();
        sqlx::query(
            "UPDATE native_restores SET updated_at=now(),
                state=CASE WHEN cancel_requested THEN 'cancelled' WHEN $2 THEN 'interrupted' ELSE 'failed' END,
                detail=CASE WHEN cancel_requested THEN 'Restore cancelled. Any partial output is unverified.' ELSE $3 END
             WHERE id=$1 AND state IN ('queued','waiting_for_media','capturing','restoring','verifying')"
        ).bind(run.id).bind(shutdown.is_cancelled()).bind(detail).execute(&mut *tx).await?;
        tx.commit().await?;
    }
    Ok(())
}
