use std::{collections::BTreeSet, path::Path, time::Duration};

use anyhow::Result;
use chrono::{DateTime, Utc};
use clap::Parser;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tapescale::{
    bacula_catalog::{validate_backup_job_on_volumes, validate_restore_job, validate_verify_job},
    bacula_runtime::{validate_packaged_catalog_schema, BaculaRuntime},
    config::Config,
    data_run,
    device::{
        discover_sas_drives, execute_sas_motion, SasDiscoveryConfig, SasMotionError,
        SasMotionOperation, SasProbeResult,
    },
    engine::{
        bacula::{BaculaJobId, BaculaPoolName, VolumeLabel},
        simulator::SimulatorEngine,
        QualificationStatus, TapeEngine,
    },
    native_tape::{NativeTapeConfig, NativeTapeIdentityOutcome, NativeTapeOutcomeKind},
    restore_rehearsal, store,
    tool_runner::ToolError,
};
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;
use uuid::Uuid;

#[derive(Debug, Parser)]
#[command(
    name = "tapescale-worker",
    version,
    about = "TapeScale durable orchestration worker"
)]
struct Arguments {
    /// Perform one reconciliation pass and exit.
    #[arg(
        long,
        conflicts_with_all = [
            "validate_bacula_schema",
            "prepare_bacula_catalog",
            "validate_bacula_roundtrip_catalog"
        ]
    )]
    once: bool,

    /// Validate the digest and SQL payload of the packaged Bacula schema, then exit.
    #[arg(
        long,
        conflicts_with_all = ["prepare_bacula_catalog", "validate_bacula_roundtrip_catalog"]
    )]
    validate_bacula_schema: bool,

    /// Initialize and validate the Bacula catalog in DATABASE_URL, then exit.
    #[arg(long, conflicts_with = "validate_bacula_roundtrip_catalog")]
    prepare_bacula_catalog: bool,

    /// Validate one completed Bacula backup/verify/restore catalog tuple, then exit.
    #[arg(
        long,
        requires_all = [
            "catalog_backup_job_id",
            "catalog_verify_job_id",
            "catalog_restore_job_id",
            "catalog_run_id",
            "catalog_volume"
        ]
    )]
    validate_bacula_roundtrip_catalog: bool,

    /// Bacula JobId of the completed Full backup.
    #[arg(long, requires = "validate_bacula_roundtrip_catalog")]
    catalog_backup_job_id: Option<u64>,

    /// Bacula JobId of the completed Level=Data verification.
    #[arg(long, requires = "validate_bacula_roundtrip_catalog")]
    catalog_verify_job_id: Option<u64>,

    /// Bacula JobId of the completed restore.
    #[arg(long, requires = "validate_bacula_roundtrip_catalog")]
    catalog_restore_job_id: Option<u64>,

    /// TapeScale recovery-exercise UUID used to derive the Bacula pool.
    #[arg(long, requires = "validate_bacula_roundtrip_catalog")]
    catalog_run_id: Option<Uuid>,

    /// Exact Bacula volume label used by the backup. Repeat in archive order
    /// for a spanning backup.
    #[arg(long, requires = "validate_bacula_roundtrip_catalog")]
    catalog_volume: Vec<String>,
}

#[tokio::main]
async fn main() -> Result<()> {
    init_tracing();
    let arguments = Arguments::parse();
    if arguments.validate_bacula_schema {
        validate_packaged_catalog_schema()?;
        info!("packaged Bacula catalog schema passed digest and SQL validation");
        return Ok(());
    }
    let config = Config::from_env()?;
    let pool = match &config.database_url {
        Some(url) => Some(store::connect(url, config.database_connect_timeout).await?),
        None if config.demo_mode => None,
        None => anyhow::bail!("DATABASE_URL is required outside simulation mode"),
    };
    if arguments.prepare_bacula_catalog {
        let database_url = config
            .database_url
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("DATABASE_URL is required for catalog preparation"))?;
        let database = pool
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("PostgreSQL is required for catalog preparation"))?;
        let version =
            BaculaRuntime::prepare_catalog(database, database_url, &CancellationToken::new())
                .await?;
        info!(catalog_schema_version = version, "Bacula catalog is ready");
        return Ok(());
    }
    if arguments.validate_bacula_roundtrip_catalog {
        let database = pool.as_ref().ok_or_else(|| {
            anyhow::anyhow!("PostgreSQL is required for catalog evidence validation")
        })?;
        let backup_job_id = BaculaJobId::new(
            arguments
                .catalog_backup_job_id
                .ok_or_else(|| anyhow::anyhow!("--catalog-backup-job-id is required"))?,
        )?;
        let verify_job_id = BaculaJobId::new(
            arguments
                .catalog_verify_job_id
                .ok_or_else(|| anyhow::anyhow!("--catalog-verify-job-id is required"))?,
        )?;
        let restore_job_id = BaculaJobId::new(
            arguments
                .catalog_restore_job_id
                .ok_or_else(|| anyhow::anyhow!("--catalog-restore-job-id is required"))?,
        )?;
        let run_id = arguments
            .catalog_run_id
            .ok_or_else(|| anyhow::anyhow!("--catalog-run-id is required"))?;
        let volumes = arguments
            .catalog_volume
            .into_iter()
            .map(VolumeLabel::parse)
            .collect::<Result<Vec<_>, _>>()?;
        if volumes.is_empty() {
            anyhow::bail!("at least one --catalog-volume is required");
        }
        let bacula_pool = BaculaPoolName::for_run(run_id);

        let backup =
            validate_backup_job_on_volumes(database, backup_job_id, &volumes, &bacula_pool).await?;
        let verify = validate_verify_job(database, verify_job_id, backup_job_id).await?;
        let restore = validate_restore_job(database, restore_job_id, backup_job_id).await?;
        info!(
            backup_job_id = backup.job.job_id.get(),
            verify_job_id = verify.job.job_id.get(),
            restore_job_id = restore.job.job_id.get(),
            first_volume = %backup.volume.volume_name,
            volume_count = backup.volumes.len(),
            pool = %backup.volume.pool_name,
            "completed Bacula roundtrip catalog evidence passed"
        );
        return Ok(());
    }
    let sas_config = SasDiscoveryConfig::from_env()?;
    let mut worker_singleton_lock = match pool.as_ref() {
        Some(pool) => Some(store::acquire_worker_singleton(pool).await?),
        None => None,
    };
    if let Some(pool) = pool.as_ref() {
        tapescale::native_restore::recover_abandoned(pool).await?;
    }
    if sas_config.is_enabled() {
        info!(
            configured_devices = sas_config.devices.len(),
            "SAS tape discovery enabled"
        );
    }
    if config.lab_tape_motion_enabled {
        warn!("manual tape motion is enabled; only rewind and unload are allowlisted");
    }
    if config.lab_tape_qualification_enabled {
        warn!(
            mt = %sas_config.mt_path.display(),
            "destructive TapeScale native qualification is enabled for attended scratch-media tests"
        );
    }
    if config.lab_file_roundtrip_enabled {
        warn!(
            source_root = %config.source_root.display(),
            restore_root = %config.restore_root.display(),
            dar = %config.dar_path.display(),
            spool_directory = %config.native_spool_dir.display(),
            spool_reserve_bytes = config.native_spool_reserve_bytes,
            slice_bytes = config.native_slice_bytes,
            compression_threads = config.native_compression_threads,
            timeout_seconds = config.data_run_timeout.as_secs(),
            transfer_stall_timeout_seconds = config.transfer_stall_timeout.as_secs(),
            "attended TapeScale Native staged Full backup, ordered multi-tape writes, and immediate physical readback are enabled; they are not production-qualified"
        );
    }
    let native_tape_config = NativeTapeConfig {
        enabled: config.lab_tape_qualification_enabled,
        mt_program: sas_config.mt_path.clone(),
        allowed_devices: sas_config.devices.clone(),
        timeout: config.qualification_timeout,
    };
    let engine = SimulatorEngine::new();
    let engine_identity = engine.identity().await?;
    if engine_identity.qualification != QualificationStatus::PhysicallyQualified {
        warn!(
            qualification = ?engine_identity.qualification,
            "the legacy generic job engine remains an unqualified simulator; attended Full backups use the separately gated TapeScale Native archive path"
        );
    }
    let worker_id = Uuid::now_v7();
    let shutdown = CancellationToken::new();
    let shutdown_listener = shutdown.clone();
    tokio::spawn(async move {
        shutdown_signal().await;
        shutdown_listener.cancel();
    });

    loop {
        if shutdown.is_cancelled() {
            break;
        }
        reconcile_once(
            pool.as_ref(),
            &sas_config,
            &config,
            &native_tape_config,
            worker_id,
            &shutdown,
        )
        .await?;
        if arguments.once {
            break;
        }
        tokio::select! {
            () = tokio::time::sleep(config.worker_poll_interval) => {},
            () = shutdown.cancelled() => {
                info!("worker drain requested; no new operation will be claimed");
                break;
            }
        }
    }
    if let Some(connection) = worker_singleton_lock.as_mut() {
        store::release_worker_singleton(connection).await?;
    }
    Ok(())
}

async fn reconcile_once(
    pool: Option<&sqlx::PgPool>,
    sas_config: &SasDiscoveryConfig,
    config: &Config,
    native_tape_config: &NativeTapeConfig,
    worker_id: Uuid,
    cancellation: &CancellationToken,
) -> Result<()> {
    reconcile_sas_devices(pool, sas_config, native_tape_config, cancellation).await?;

    if let Some(pool) = pool {
        // All physical operations run serially on the singleton worker.
        tapescale::native_restore::process(pool, sas_config, config, cancellation).await?;
        restore_rehearsal::process_restore_rehearsal_runs(
            pool,
            sas_config,
            config,
            worker_id,
            cancellation,
        )
        .await?;
        data_run::process_single_tape_data_runs(pool, sas_config, config, worker_id, cancellation)
            .await?;
        process_qualification_runs(
            pool,
            sas_config,
            native_tape_config,
            worker_id,
            cancellation,
        )
        .await?;
        process_drive_operations(
            pool,
            sas_config,
            config.lab_tape_motion_enabled,
            worker_id,
            cancellation,
        )
        .await?;
        let queue_counts = sqlx::query_as::<_, (i64, i64, i64, i64, i64)>(
            "SELECT
                (SELECT count(*) FROM job_runs
                 WHERE state IN ('queued', 'blocked', 'interrupted')
                   AND finished_at IS NULL),
                (SELECT count(*) FROM qualification_runs WHERE state = 'queued'),
                (SELECT count(*) FROM qualification_runs WHERE state = 'running'),
                (SELECT count(*) FROM drive_operations WHERE state = 'queued'),
                (SELECT count(*) FROM drive_operations WHERE state = 'running')",
        )
        .fetch_one(pool)
        .await?;
        info!(
            backup_job_runs = queue_counts.0,
            qualification_queued_runs = queue_counts.1,
            qualification_running_runs = queue_counts.2,
            motion_queued_operations = queue_counts.3,
            motion_running_operations = queue_counts.4,
            "durable work queues reconciled"
        );
    } else {
        info!("simulation reconciliation complete; no durable queue configured");
    }
    Ok(())
}

async fn reconcile_sas_devices(
    pool: Option<&sqlx::PgPool>,
    config: &SasDiscoveryConfig,
    native_tape_config: &NativeTapeConfig,
    cancellation: &CancellationToken,
) -> Result<()> {
    if !config.is_enabled() {
        return Ok(());
    }
    let blocked_paths = match pool {
        Some(pool) => {
            let mut paths = store::running_drive_operation_paths(pool)
                .await?
                .into_iter()
                .collect::<BTreeSet<_>>();
            paths.extend(store::running_restore_rehearsal_paths(pool).await?);
            paths
        }
        None => BTreeSet::new(),
    };
    let mut discovery_config = config.clone();
    discovery_config
        .devices
        .retain(|path| !blocked_paths.contains(&path.display().to_string()));
    for path in blocked_paths {
        warn!(device = %path, "status discovery deferred while a tape-motion operation is running");
    }
    let results = discover_sas_drives(&discovery_config).await;
    persist_sas_results(pool, &results).await?;
    if let Some(pool) = pool {
        probe_idle_loaded_tape_identities(
            pool,
            &discovery_config,
            native_tape_config,
            &results,
            cancellation,
        )
        .await?;
    }
    Ok(())
}

fn loaded_tape_identity_probe_due(health: &Value, restore_since: Option<DateTime<Utc>>) -> bool {
    // Reading file zero requires two rewinds. A confirmed identity on an
    // uninterrupted idle load should not keep the drive moving every 30s.
    // An observed unload, density change, write or long discovery gap clears
    // the saved identity immediately. Destructive operations re-read it.
    let refresh = if restore_since.is_none()
        && health["loaded_tape_identity_verified"] == true
        && health["loaded_tape_identity_status"] == "known"
    {
        chrono::TimeDelta::minutes(10)
    } else {
        chrono::TimeDelta::seconds(30)
    };
    health["loaded_tape_identity_observed_at"]
        .as_str()
        .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
        .is_none_or(|observed_at| {
            let observed_at = observed_at.with_timezone(&Utc);
            let age = Utc::now() - observed_at;
            restore_since.is_some_and(|since| observed_at < since)
                || age < chrono::TimeDelta::zero()
                || age >= refresh
        })
}

async fn probe_idle_loaded_tape_identities(
    pool: &sqlx::PgPool,
    config: &SasDiscoveryConfig,
    native_tape_config: &NativeTapeConfig,
    observations: &[SasProbeResult],
    cancellation: &CancellationToken,
) -> Result<()> {
    // `enabled` gates destructive qualification, not the bounded read-only
    // identity probe used to reconcile an idle tape at BOT.
    if cancellation.is_cancelled() {
        return Ok(());
    }
    let drives = store::list_drives(pool).await?;
    let restore_waiting = sqlx::query_as::<_, (Uuid, DateTime<Utc>)>(
        "SELECT drive_id, updated_at FROM native_restores WHERE state = 'waiting_for_media'",
    )
    .fetch_all(pool)
    .await?;
    for result in observations {
        let SasProbeResult::Observed(observation) = result else {
            continue;
        };
        if observation.accessible
            && observation.ready == Some(true)
            && observation.medium_loaded == Some(true)
            && observation.at_bot == Some(true)
            && observation.identity_verified
            && !observation.identity_conflict
            && observation.position_lost != Some(true)
            && observation.immediate_mode == Some(false)
            && observation.in_flight == Some(0)
        {
            let Some(drive) = drives.iter().find(|drive| {
                drive.stable_id == observation.stable_id
                    && drive.observed_path.as_deref() == Some(observation.observed_path.as_str())
            }) else {
                continue;
            };
            let restore_since = restore_waiting
                .iter()
                .find_map(|(id, at)| (*id == drive.id).then_some(*at));
            if drive.health["motion_position_uncertain"].as_bool() == Some(true)
                || !loaded_tape_identity_probe_due(&drive.health, restore_since)
            {
                continue;
            }
            let probe = native_tape_config
                .probe_identity(Path::new(&observation.observed_path), cancellation)
                .await;
            let mut exact_config = config.clone();
            exact_config
                .devices
                .retain(|device| device == Path::new(&observation.observed_path));
            let after = discover_sas_drives(&exact_config).await;
            persist_sas_results(Some(pool), &after).await?;
            let Some(after_observation) =
                matching_observation(&after, &observation.observed_path, &observation.stable_id)
            else {
                warn!(
                    stable_id = %observation.stable_id,
                    device = %observation.observed_path,
                    "loaded-tape identity probe finished without a matching post-observation"
                );
                continue;
            };
            let postcondition_ok = after_observation.accessible
                && after_observation.ready == Some(true)
                && after_observation.medium_loaded == Some(true)
                && after_observation.at_bot == Some(true)
                && after_observation.identity_verified
                && !after_observation.identity_conflict
                && after_observation.position_lost != Some(true)
                && after_observation.immediate_mode == Some(false)
                && after_observation.in_flight == Some(0);
            let detail = probe.evidence["detail"].as_str().or_else(|| {
                (!postcondition_ok)
                    .then_some("the label probe did not leave the drive ready at BOT")
            });
            let resolution = store::record_loaded_tape_identity(
                pool,
                drive.id,
                &observation.stable_id,
                &observation.observed_path,
                probe.volume_name.as_deref(),
                probe.kind == NativeTapeOutcomeKind::Passed && postcondition_ok,
                detail,
                after_observation.observed_at,
            )
            .await?;
            info!(
                stable_id = %observation.stable_id,
                device = %observation.observed_path,
                volume_name = ?probe.volume_name,
                resolution = ?resolution,
                "loaded tape identity observed"
            );
        }
    }
    Ok(())
}

async fn persist_sas_results(
    pool: Option<&sqlx::PgPool>,
    results: &[SasProbeResult],
) -> Result<()> {
    for result in results {
        match result {
            SasProbeResult::Observed(observation) => {
                info!(
                    stable_id = %observation.stable_id,
                    device = %observation.observed_path,
                    status = %observation.status,
                    identity_verified = observation.identity_verified,
                    identity_conflict = observation.identity_conflict,
                    "SAS tape drive observed"
                );
                if let Some(pool) = pool {
                    store::record_drive_observation(pool, observation).await?;
                }
            }
            SasProbeResult::Missing(missing) => {
                warn!(
                    device = %missing.observed_path,
                    reason = %missing.reason,
                    "configured SAS tape drive is unavailable"
                );
                if let Some(pool) = pool {
                    store::mark_drive_missing(pool, missing).await?;
                }
            }
        }
    }
    Ok(())
}

async fn process_qualification_runs(
    pool: &sqlx::PgPool,
    config: &SasDiscoveryConfig,
    native_tape_config: &NativeTapeConfig,
    worker_id: Uuid,
    cancellation: &CancellationToken,
) -> Result<()> {
    let expired = store::recover_expired_qualification_runs(pool).await?;
    if expired > 0 {
        warn!(
            expired_runs = expired,
            "expired destructive qualification runs require drive reconciliation"
        );
    }
    if !native_tape_config.enabled {
        let blocked = store::block_queued_qualification_runs(
            pool,
            "destructive lab tape qualification was disabled before worker execution",
        )
        .await?;
        if blocked > 0 {
            warn!(
                blocked_runs = blocked,
                "queued qualification runs were blocked"
            );
        }
        return Ok(());
    }
    if cancellation.is_cancelled() {
        return Ok(());
    }
    match store::claim_next_qualification_run(pool, worker_id).await? {
        store::ClaimQualificationRunResult::Claimed(claim) => {
            execute_claimed_qualification_run(
                pool,
                config,
                native_tape_config,
                &claim,
                cancellation,
            )
            .await?;
        }
        store::ClaimQualificationRunResult::Blocked { id, reason } => {
            warn!(qualification_run_id = %id, %reason, "tape qualification was blocked during worker revalidation");
        }
        store::ClaimQualificationRunResult::Empty => {}
    }
    Ok(())
}

async fn execute_claimed_qualification_run(
    pool: &sqlx::PgPool,
    config: &SasDiscoveryConfig,
    native_tape_config: &NativeTapeConfig,
    claim: &store::ClaimedQualificationRun,
    cancellation: &CancellationToken,
) -> Result<()> {
    let before = discover_sas_drives(config).await;
    persist_sas_results(Some(pool), &before).await?;
    let before_observation = matching_observation(
        &before,
        &claim.run.expected_path,
        &claim.run.expected_stable_id,
    );
    let Some(before_observation) = before_observation else {
        finish_qualification(
            pool,
            claim,
            store::QualificationTerminalState::Blocked,
            json!({
                "detail": "the exact configured drive identity was not observed immediately before destructive qualification",
                "position_uncertain": false,
                "command_dispatched": false
            }),
        )
        .await?;
        return Ok(());
    };
    if let Some(reason) = qualification_observation_blocker(before_observation, &claim.run) {
        finish_qualification(
            pool,
            claim,
            store::QualificationTerminalState::Blocked,
            json!({
                "detail": reason,
                "position_uncertain": false,
                "command_dispatched": false,
                "before": before_observation.health()
            }),
        )
        .await?;
        return Ok(());
    }
    // Never erase a cartridge on the strength of a cached drive report.
    // A swap may have happened after the operator confirmed preparation.
    let identity = native_tape_config
        .probe_identity(Path::new(&claim.run.expected_path), cancellation)
        .await;
    let refreshed = discover_sas_drives(config).await;
    persist_sas_results(Some(pool), &refreshed).await?;
    let after_probe = matching_observation(
        &refreshed,
        &claim.run.expected_path,
        &claim.run.expected_stable_id,
    );
    let probe_ready = after_probe.is_some_and(|observed| {
        qualification_observation_blocker(observed, &claim.run).is_none()
            && observed.at_bot == Some(true)
            && observed.position_lost != Some(true)
    });
    let resolution = if let Some(observed) = after_probe {
        store::record_loaded_tape_identity(
            pool,
            claim.run.drive_id,
            &claim.run.expected_stable_id,
            &claim.run.expected_path,
            identity.volume_name.as_deref(),
            probe_ready
                && identity.kind == NativeTapeOutcomeKind::Passed
                && !identity.position_uncertain,
            identity.evidence["detail"].as_str(),
            observed.observed_at,
        )
        .await?
    } else {
        store::LoadedTapeIdentityResolution::ProbeFailed
    };
    if let Some(reason) = qualification_identity_blocker(&claim.run, &identity, &resolution) {
        finish_qualification(
            pool,
            claim,
            store::QualificationTerminalState::Blocked,
            json!({
                "detail": reason,
                "position_uncertain": !probe_ready || identity.position_uncertain,
                "command_dispatched": false,
                "identity_probe": identity.evidence,
            }),
        )
        .await?;
        return Ok(());
    }
    if !store::renew_qualification_run_lease(pool, claim).await? {
        store::recover_expired_qualification_runs(pool).await?;
        warn!(
            qualification_run_id = %claim.run.id,
            "qualification lease expired after identification and before destructive tape dispatch"
        );
        return Ok(());
    }
    if cancellation.is_cancelled() {
        finish_qualification(
            pool,
            claim,
            store::QualificationTerminalState::Blocked,
            json!({
                "detail": "worker shutdown was requested before native tape dispatch",
                "position_uncertain": false,
                "command_dispatched": false
            }),
        )
        .await?;
        return Ok(());
    }

    info!(
        qualification_run_id = %claim.run.id,
        drive_id = %claim.run.drive_id,
        cartridge_id = %claim.run.cartridge_id,
        cartridge_label = %claim.run.expected_cartridge_label,
        stable_id = %claim.run.expected_stable_id,
        device = %claim.run.expected_path,
        fencing_token = claim.fencing_token,
        "starting destructive TapeScale native test on operator-designated scratch media"
    );
    let (outcome, lease_heartbeat_failure) =
        run_native_test_with_lease_heartbeat(pool, native_tape_config, claim, cancellation).await;
    let mut terminal = match outcome.kind {
        NativeTapeOutcomeKind::Passed => store::QualificationTerminalState::Passed,
        NativeTapeOutcomeKind::Failed => store::QualificationTerminalState::Failed,
        NativeTapeOutcomeKind::Blocked => store::QualificationTerminalState::Blocked,
        NativeTapeOutcomeKind::Interrupted => store::QualificationTerminalState::Interrupted,
    };
    // Keep the qualification evidence fields at the durable result root. Readiness queries use
    // the proven block size directly and must not depend on a second nested `evidence` object.
    let mut result = outcome.evidence.clone();
    insert_result_field(
        &mut result,
        "kind",
        json!(qualification_terminal_label(terminal)),
    );
    insert_result_field(
        &mut result,
        "position_uncertain",
        json!(outcome.position_uncertain),
    );
    insert_result_field(&mut result, "before", before_observation.health());
    let lease_heartbeat_failed = lease_heartbeat_failure.is_some();
    if let Some(detail) = lease_heartbeat_failure {
        terminal = store::QualificationTerminalState::Interrupted;
        insert_result_field(&mut result, "kind", json!("interrupted"));
        insert_result_field(&mut result, "position_uncertain", json!(true));
        insert_result_field(&mut result, "lease_heartbeat_failure", json!(detail));
    }

    if !store::renew_qualification_run_lease(pool, claim).await? {
        store::recover_expired_qualification_runs(pool).await?;
        warn!(
            qualification_run_id = %claim.run.id,
            "qualification lease expired before native tape evidence could be committed"
        );
        return Ok(());
    }

    if outcome.kind == NativeTapeOutcomeKind::Passed && !lease_heartbeat_failed {
        if cancellation.is_cancelled() {
            terminal = store::QualificationTerminalState::Interrupted;
            insert_result_field(&mut result, "kind", json!("interrupted"));
            insert_result_field(&mut result, "position_uncertain", json!(true));
            insert_result_field(
                &mut result,
                "detail",
                json!("worker shutdown was requested before the required post-test rewind"),
            );
        } else {
            let expected_identity =
                tapescale::native_tape::preparation_volume_identity(claim.run.cartridge_id);
            if result.get("on_tape_identity").and_then(Value::as_str)
                != Some(expected_identity.as_str())
            {
                terminal = store::QualificationTerminalState::Failed;
                insert_result_field(&mut result, "kind", json!("failed"));
                insert_result_field(&mut result, "position_uncertain", json!(true));
                insert_result_field(
                    &mut result,
                    "detail",
                    json!("native qualification passed its data readback but did not retain the exact cartridge preparation identity"),
                );
            }
            let cleanup = execute_sas_motion(
                config,
                Path::new(&claim.run.expected_path),
                SasMotionOperation::Rewind,
                cancellation,
            )
            .await;
            let after = discover_sas_drives(config).await;
            persist_sas_results(Some(pool), &after).await?;
            let after_observation = matching_observation(
                &after,
                &claim.run.expected_path,
                &claim.run.expected_stable_id,
            );
            match cleanup {
                Ok(output) => {
                    match verified_qualification_postcondition(after_observation, &claim.run) {
                        Ok(after_health) => {
                            if terminal == store::QualificationTerminalState::Passed {
                                let observed = after_observation.expect("verified postcondition");
                                let resolution = store::record_loaded_tape_identity(
                                    pool,
                                    claim.run.drive_id,
                                    &claim.run.expected_stable_id,
                                    &claim.run.expected_path,
                                    Some(&expected_identity),
                                    true,
                                    Some("The new preparation ID was read back successfully."),
                                    observed.observed_at,
                                )
                                .await?;
                                if !matches!(resolution, store::LoadedTapeIdentityResolution::Known(id)
                                    if id.cartridge_id == claim.run.cartridge_id)
                                {
                                    terminal = store::QualificationTerminalState::Failed;
                                    insert_result_field(&mut result, "kind", json!("failed"));
                                    insert_result_field(&mut result, "detail", json!("The new preparation ID could not be bound to the loaded cartridge."));
                                }
                            }
                            insert_result_field(
                                &mut result,
                                "cleanup",
                                json!({
                                    "action": "rewind",
                                    "postcondition": "ready_at_bot",
                                    "tool": output,
                                    "after": after_health
                                }),
                            );
                        }
                        Err(detail) => {
                            terminal = store::QualificationTerminalState::Failed;
                            insert_result_field(&mut result, "kind", json!("failed"));
                            insert_result_field(&mut result, "position_uncertain", json!(true));
                            insert_result_field(&mut result, "detail", json!(detail));
                            insert_result_field(
                                &mut result,
                                "cleanup",
                                json!({"action":"rewind","tool":output}),
                            );
                        }
                    }
                }
                Err(error) => {
                    terminal = if matches!(error, SasMotionError::Tool(ToolError::Cancelled { .. }))
                    {
                        store::QualificationTerminalState::Interrupted
                    } else {
                        store::QualificationTerminalState::Failed
                    };
                    insert_result_field(
                        &mut result,
                        "kind",
                        json!(qualification_terminal_label(terminal)),
                    );
                    insert_result_field(&mut result, "position_uncertain", json!(true));
                    insert_result_field(
                        &mut result,
                        "detail",
                        json!(format!("post-test rewind failed: {error}")),
                    );
                }
            }
        }
    } else if outcome.position_uncertain {
        let after = discover_sas_drives(config).await;
        persist_sas_results(Some(pool), &after).await?;
        insert_result_field(
            &mut result,
            "after",
            matching_observation(
                &after,
                &claim.run.expected_path,
                &claim.run.expected_stable_id,
            )
            .map(|observation| observation.health())
            .unwrap_or(Value::Null),
        );
    }

    let (result, evidence_overflow) = bound_qualification_result(result);
    if evidence_overflow && terminal == store::QualificationTerminalState::Passed {
        terminal = store::QualificationTerminalState::Failed;
    }
    finish_qualification(pool, claim, terminal, result).await
}

async fn run_native_test_with_lease_heartbeat(
    pool: &sqlx::PgPool,
    native_tape_config: &NativeTapeConfig,
    claim: &store::ClaimedQualificationRun,
    cancellation: &CancellationToken,
) -> (tapescale::native_tape::NativeTapeOutcome, Option<String>) {
    let operation_cancellation = cancellation.child_token();
    let execution = native_tape_config.qualify_and_prepare(
        claim.run.id,
        Path::new(&claim.run.expected_path),
        claim.run.cartridge_id,
        &claim.run.expected_stable_id,
        &operation_cancellation,
    );
    tokio::pin!(execution);
    let mut heartbeat = tokio::time::interval(Duration::from_secs(60));
    heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    heartbeat.tick().await;
    loop {
        tokio::select! {
            outcome = &mut execution => return (outcome, None),
            _ = heartbeat.tick() => {
                match store::renew_qualification_run_lease(pool, claim).await {
                    Ok(true) => {}
                    Ok(false) => {
                        operation_cancellation.cancel();
                        let outcome = execution.await;
                        return (
                            outcome,
                            Some("the fenced drive lease could not be renewed during native tape qualification; execution was cancelled".to_owned()),
                        );
                    }
                    Err(error) => {
                        operation_cancellation.cancel();
                        let outcome = execution.await;
                        return (
                            outcome,
                            Some(format!("the drive-lease heartbeat failed during native tape qualification: {error}")),
                        );
                    }
                }
            }
        }
    }
}

fn qualification_terminal_label(state: store::QualificationTerminalState) -> &'static str {
    match state {
        store::QualificationTerminalState::Passed => "passed",
        store::QualificationTerminalState::Failed => "failed",
        store::QualificationTerminalState::Blocked => "blocked",
        store::QualificationTerminalState::Interrupted => "interrupted",
    }
}

fn qualification_log_detail(result: &Value) -> String {
    const MAX_CHARS: usize = 512;
    let raw = result
        .get("detail")
        .and_then(Value::as_str)
        .unwrap_or("terminal qualification evidence was recorded");
    let mut characters = raw.chars().map(|character| {
        if character.is_control() {
            ' '
        } else {
            character
        }
    });
    let mut concise = characters.by_ref().take(MAX_CHARS).collect::<String>();
    if characters.next().is_some() {
        concise.push('…');
    }
    concise
}

fn insert_result_field(result: &mut Value, key: &str, value: Value) {
    if let Some(object) = result.as_object_mut() {
        object.insert(key.to_owned(), value);
    }
}

fn bound_qualification_result(result: Value) -> (Value, bool) {
    const MAX_RESULT_BYTES: usize = 900 * 1024;
    let serialized = serde_json::to_vec(&result).unwrap_or_default();
    if serialized.len() <= MAX_RESULT_BYTES {
        return (result, false);
    }
    let position_uncertain = result
        .get("position_uncertain")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let prior_kind = result
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("failed");
    let digest = Sha256::digest(&serialized)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    (
        json!({
            "kind": if prior_kind == "passed" {"failed"} else {prior_kind},
            "position_uncertain": position_uncertain,
            "detail": "qualification evidence exceeded its durable size budget; the run cannot pass",
            "evidence_reduced": true,
            "original_json_bytes": serialized.len(),
            "original_json_sha256": digest
        }),
        true,
    )
}

fn qualification_identity_blocker(
    run: &store::QualificationRunRecord,
    probe: &NativeTapeIdentityOutcome,
    resolution: &store::LoadedTapeIdentityResolution,
) -> Option<&'static str> {
    if probe.kind != NativeTapeOutcomeKind::Passed || probe.position_uncertain {
        return Some("Tape identification failed before preparation. No data was written.");
    }
    if probe.evidence["record_bytes"]
        .as_u64()
        .is_some_and(|n| n > 0)
    {
        return Some("The tape contains an unrecognized header. Use a known blank scratch tape.");
    }
    if run.result["expected_loaded_tape_volume_name"]
        .as_str()
        .is_some_and(|expected| probe.volume_name.as_deref() != Some(expected))
    {
        return Some("The tape ID changed after preparation was requested. No data was written.");
    }
    match resolution {
        store::LoadedTapeIdentityResolution::Known(identity)
            if identity.cartridge_id == run.cartridge_id
                && probe.cartridge_id == Some(run.cartridge_id) => None,
        // Attended first preparation of an explicitly selected scratch tape.
        store::LoadedTapeIdentityResolution::Unlabeled
            if probe.volume_name.is_none() && probe.cartridge_id.is_none() => None,
        _ => Some("The drive did not confirm the selected scratch tape. Check the loaded cartridge before retrying."),
    }
}

fn qualification_observation_blocker(
    observation: &tapescale::device::SasDriveObservation,
    run: &store::QualificationRunRecord,
) -> Option<&'static str> {
    if !observation.identity_verified || observation.identity_conflict {
        return Some("the current drive identity is unverified or conflicted");
    }
    if !observation.accessible {
        return Some("the current tape device is inaccessible");
    }
    if observation.immediate_mode != Some(false) {
        return Some("kernel immediate tape motion is enabled or unknown");
    }
    if observation.in_flight != Some(0) {
        return Some("the kernel reports outstanding or unknown tape I/O");
    }
    if observation.vendor != run.expected_vendor
        || observation.model != run.expected_model
        || observation.serial != run.expected_serial
        || observation.wwn != run.expected_wwn
        || observation.firmware != run.expected_firmware
    {
        return Some("drive model, serial, WWN, or firmware changed before qualification");
    }
    if observation.medium_loaded != Some(true) || observation.ready != Some(true) {
        return Some("no ready cartridge is loaded");
    }
    if observation.loaded_media_generation.is_none()
        || observation.loaded_media_generation != run.expected_media_generation
    {
        return Some("the loaded LTO generation is unknown or differs from the selected cartridge");
    }
    None
}

fn verified_qualification_postcondition(
    observation: Option<&tapescale::device::SasDriveObservation>,
    expected: &store::QualificationRunRecord,
) -> Result<Value, String> {
    let observation = observation.ok_or_else(|| {
        "the exact drive identity was not observed after the post-test rewind".to_owned()
    })?;
    if let Some(reason) = qualification_observation_blocker(observation, expected) {
        return Err(reason.to_owned());
    }
    if observation.at_bot != Some(true) {
        return Err(
            "native qualification passed, but the required cleanup rewind did not establish BOT"
                .to_owned(),
        );
    }
    Ok(observation.health())
}

async fn finish_qualification(
    pool: &sqlx::PgPool,
    claim: &store::ClaimedQualificationRun,
    state: store::QualificationTerminalState,
    result: Value,
) -> Result<()> {
    let detail = qualification_log_detail(&result);
    if !store::finish_qualification_run(pool, claim, state, result).await? {
        warn!(
            qualification_run_id = %claim.run.id,
            "qualification completion was rejected by its fencing token; reconciliation is required"
        );
    } else {
        info!(
            qualification_run_id = %claim.run.id,
            drive_id = %claim.run.drive_id,
            cartridge_id = %claim.run.cartridge_id,
            terminal_state = qualification_terminal_label(state),
            %detail,
            "destructive TapeScale native qualification reached a durable terminal state"
        );
    }
    Ok(())
}

async fn process_drive_operations(
    pool: &sqlx::PgPool,
    config: &SasDiscoveryConfig,
    enabled: bool,
    worker_id: Uuid,
    cancellation: &CancellationToken,
) -> Result<()> {
    let expired = store::recover_expired_drive_operations(pool).await?;
    if expired > 0 {
        warn!(
            expired_operations = expired,
            "expired tape-motion leases were blocked for reconciliation"
        );
    }
    if !enabled {
        let blocked = store::block_queued_drive_operations(
            pool,
            "unqualified lab tape motion was disabled before worker execution",
        )
        .await?;
        if blocked > 0 {
            warn!(
                blocked_operations = blocked,
                "queued tape motion was blocked"
            );
        }
        return Ok(());
    }

    for _ in 0..config.devices.len().max(1) {
        if cancellation.is_cancelled() {
            break;
        }
        match store::claim_next_drive_operation(pool, worker_id).await? {
            store::ClaimDriveOperationResult::Claimed(claim) => {
                execute_claimed_drive_operation(pool, config, &claim, cancellation).await?;
            }
            store::ClaimDriveOperationResult::Blocked { id, reason } => {
                warn!(operation_id = %id, %reason, "tape motion was blocked during worker revalidation");
            }
            store::ClaimDriveOperationResult::Empty => break,
        }
    }
    Ok(())
}

async fn execute_claimed_drive_operation(
    pool: &sqlx::PgPool,
    config: &SasDiscoveryConfig,
    claim: &store::ClaimedDriveOperation,
    cancellation: &CancellationToken,
) -> Result<()> {
    if !claim.operation.scratch_media_confirmed {
        finish_motion(
            pool,
            claim,
            store::DriveOperationTerminalState::Blocked,
            json!({
                "detail": "the persisted request does not confirm designated scratch media; execution is denied",
                "position_uncertain": false
            }),
        )
        .await?;
        return Ok(());
    }

    let operation = match claim.operation.action.as_str() {
        "rewind" => SasMotionOperation::Rewind,
        "unload" => SasMotionOperation::Unload,
        other => {
            finish_motion(
                pool,
                claim,
                store::DriveOperationTerminalState::Blocked,
                json!({
                    "detail": format!("unsupported persisted tape-motion action: {other}"),
                    "position_uncertain": false
                }),
            )
            .await?;
            return Ok(());
        }
    };

    let before = discover_sas_drives(config).await;
    persist_sas_results(Some(pool), &before).await?;
    let before_observation = matching_observation(
        &before,
        &claim.operation.expected_path,
        &claim.operation.expected_stable_id,
    );
    let Some(before_observation) = before_observation else {
        finish_motion(
            pool,
            claim,
            store::DriveOperationTerminalState::Blocked,
            json!({
                "detail": "the exact configured drive identity was not observed immediately before motion",
                "position_uncertain": false
            }),
        )
        .await?;
        return Ok(());
    };
    if let Some(reason) = observation_motion_blocker(before_observation, &claim.operation) {
        finish_motion(
            pool,
            claim,
            store::DriveOperationTerminalState::Blocked,
            json!({
                "detail": reason,
                "position_uncertain": false,
                "before": before_observation.health()
            }),
        )
        .await?;
        return Ok(());
    }

    if !store::renew_drive_operation_lease(pool, claim).await? {
        store::recover_expired_drive_operations(pool).await?;
        warn!(
            operation_id = %claim.operation.id,
            "tape-motion lease expired before command dispatch; no command was executed"
        );
        return Ok(());
    }
    if cancellation.is_cancelled() {
        finish_motion(
            pool,
            claim,
            store::DriveOperationTerminalState::Blocked,
            json!({
                "detail": "worker shutdown was requested before command dispatch",
                "position_uncertain": false
            }),
        )
        .await?;
        return Ok(());
    }

    info!(
        operation_id = %claim.operation.id,
        drive_id = %claim.operation.drive_id,
        stable_id = %claim.operation.expected_stable_id,
        action = operation.as_str(),
        fencing_token = claim.fencing_token,
        "executing allowlisted lab tape motion"
    );
    let execution = execute_sas_motion(
        config,
        Path::new(&claim.operation.expected_path),
        operation,
        cancellation,
    )
    .await;

    if matches!(
        &execution,
        Err(SasMotionError::Tool(ToolError::Cancelled { .. }))
    ) {
        finish_motion(
            pool,
            claim,
            store::DriveOperationTerminalState::Failed,
            json!({
                "detail": "worker shutdown interrupted tape motion; physical position requires reconciliation",
                "position_uncertain": true,
                "before": before_observation.health()
            }),
        )
        .await?;
        return Ok(());
    }

    let lease_renewed_after_execution = store::renew_drive_operation_lease(pool, claim).await?;

    let after = discover_sas_drives(config).await;
    persist_sas_results(Some(pool), &after).await?;
    let after_observation = matching_observation(
        &after,
        &claim.operation.expected_path,
        &claim.operation.expected_stable_id,
    );

    let (state, result) = match execution {
        Err(error) => (
            store::DriveOperationTerminalState::Failed,
            json!({
                "detail": error.to_string(),
                "position_uncertain": true,
                "before": before_observation.health(),
                "after": after_observation.map(|observation| observation.health())
            }),
        ),
        Ok(output) if !lease_renewed_after_execution => (
            store::DriveOperationTerminalState::Failed,
            json!({
                "detail": "the drive lease expired before the motion result could be committed",
                "position_uncertain": true,
                "before": before_observation.health(),
                "after": after_observation.map(|observation| observation.health()),
                "tool": output
            }),
        ),
        Ok(output) => {
            match verified_motion_postcondition(operation, after_observation, &claim.operation) {
                Ok(after_health) => (
                    store::DriveOperationTerminalState::Succeeded,
                    json!({
                        "detail": format!("{} completed with a verified postcondition", operation.as_str()),
                        "position_uncertain": false,
                        "before": before_observation.health(),
                        "after": after_health,
                        "tool": output
                    }),
                ),
                Err(reason) => (
                    store::DriveOperationTerminalState::Failed,
                    json!({
                        "detail": reason,
                        "position_uncertain": true,
                        "before": before_observation.health(),
                        "after": after_observation.map(|observation| observation.health()),
                        "tool": output
                    }),
                ),
            }
        }
    };
    finish_motion(pool, claim, state, result).await?;
    Ok(())
}

fn matching_observation<'a>(
    results: &'a [SasProbeResult],
    expected_path: &str,
    expected_stable_id: &str,
) -> Option<&'a tapescale::device::SasDriveObservation> {
    results.iter().find_map(|result| match result {
        SasProbeResult::Observed(observation)
            if observation.observed_path == expected_path
                && observation.stable_id == expected_stable_id =>
        {
            Some(observation.as_ref())
        }
        _ => None,
    })
}

fn observation_motion_blocker(
    observation: &tapescale::device::SasDriveObservation,
    operation: &store::DriveOperationRecord,
) -> Option<&'static str> {
    if !observation.identity_verified || observation.identity_conflict {
        return Some("the current drive identity is unverified or conflicted");
    }
    if !observation.accessible {
        return Some("the current tape device is inaccessible");
    }
    if observation.immediate_mode != Some(false) {
        return Some("kernel immediate tape motion is enabled or unknown");
    }
    if observation.in_flight != Some(0) {
        return Some("the kernel reports outstanding or unknown tape I/O");
    }
    if observation.vendor != operation.expected_vendor
        || observation.model != operation.expected_model
        || observation.serial != operation.expected_serial
        || observation.wwn != operation.expected_wwn
        || observation.firmware != operation.expected_firmware
    {
        return Some("drive model, serial, WWN, or firmware changed before execution");
    }
    if observation.medium_loaded != Some(true) || observation.ready != Some(true) {
        return Some("no ready cartridge is loaded");
    }
    None
}

fn verified_motion_postcondition(
    operation: SasMotionOperation,
    observation: Option<&tapescale::device::SasDriveObservation>,
    expected: &store::DriveOperationRecord,
) -> Result<Value, String> {
    let observation = observation.ok_or_else(|| {
        "the exact drive identity was not observed after the tape command".to_owned()
    })?;
    if !observation.identity_verified
        || observation.identity_conflict
        || !observation.accessible
        || observation.immediate_mode != Some(false)
        || observation.in_flight != Some(0)
    {
        return Err(
            "drive identity, access, immediate mode, or I/O state was not safe after motion"
                .to_owned(),
        );
    }
    if observation.vendor != expected.expected_vendor
        || observation.model != expected.expected_model
        || observation.serial != expected.expected_serial
        || observation.wwn != expected.expected_wwn
        || observation.firmware != expected.expected_firmware
    {
        return Err("drive model, serial, WWN, or firmware changed during motion".to_owned());
    }
    match operation {
        SasMotionOperation::Rewind
            if observation.medium_loaded == Some(true)
                && observation.ready == Some(true)
                && observation.at_bot == Some(true) => {}
        SasMotionOperation::Unload if observation.medium_loaded == Some(false) => {}
        SasMotionOperation::Rewind => {
            return Err("rewind returned without an observed ready cartridge at BOT".to_owned());
        }
        SasMotionOperation::Unload => {
            return Err("unload returned without an observed empty drive".to_owned());
        }
    }
    Ok(observation.health())
}

async fn finish_motion(
    pool: &sqlx::PgPool,
    claim: &store::ClaimedDriveOperation,
    state: store::DriveOperationTerminalState,
    result: Value,
) -> Result<()> {
    if !store::finish_drive_operation(pool, claim, state, result).await? {
        warn!(
            operation_id = %claim.operation.id,
            "tape-motion completion was rejected by its fencing token; reconciliation is required"
        );
    }
    Ok(())
}

fn init_tracing() {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("tapescale=info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .json()
        .init();
}

async fn shutdown_signal() {
    let control_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };
    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = control_c => {},
        () = terminate => {},
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tapescale::device::SasDriveObservation;

    fn observation() -> SasDriveObservation {
        SasDriveObservation {
            stable_id: "scsi:naa.5001".to_owned(),
            identity_verified: true,
            identity_conflict: false,
            identity_basis: "vpd_83".to_owned(),
            vendor: Some("IBM".to_owned()),
            model: Some("ULT3580-TD9".to_owned()),
            serial: Some("DRIVE-1".to_owned()),
            wwn: Some("naa.5001".to_owned()),
            firmware: Some("A1".to_owned()),
            generation: None,
            loaded_media_generation: Some(9),
            observed_path: "/dev/nst0".to_owned(),
            device_major: 9,
            device_minor: 128,
            scsi_address: Some("1:0:0:0".to_owned()),
            generic_path: None,
            sysfs_state: Some("running".to_owned()),
            position_lost: Some(false),
            driver_options: Some(0),
            immediate_mode: Some(false),
            in_flight: Some(0),
            at_bot: Some(false),
            accessible: true,
            ready: Some(true),
            medium_loaded: Some(true),
            status: "ready".to_owned(),
            status_detail: None,
            raw_status: Some("ONLINE".to_owned()),
            observed_at: chrono::Utc::now(),
        }
    }

    fn operation() -> store::DriveOperationRecord {
        let now = chrono::Utc::now();
        store::DriveOperationRecord {
            id: Uuid::now_v7(),
            drive_id: Uuid::now_v7(),
            expected_stable_id: "scsi:naa.5001".to_owned(),
            expected_path: "/dev/nst0".to_owned(),
            expected_vendor: Some("IBM".to_owned()),
            expected_model: Some("ULT3580-TD9".to_owned()),
            expected_serial: Some("DRIVE-1".to_owned()),
            expected_wwn: Some("naa.5001".to_owned()),
            expected_firmware: Some("A1".to_owned()),
            action: "rewind".to_owned(),
            scratch_media_confirmed: true,
            state: "running".to_owned(),
            requested_by_label: "test".to_owned(),
            correlation_id: Uuid::now_v7(),
            lease_id: Some(Uuid::now_v7()),
            fencing_token: Some(1),
            attempt: 1,
            result: json!({}),
            created_at: now,
            started_at: Some(now),
            finished_at: None,
        }
    }

    fn qualification_run() -> store::QualificationRunRecord {
        let now = chrono::Utc::now();
        store::QualificationRunRecord {
            id: Uuid::now_v7(),
            drive_id: Uuid::now_v7(),
            cartridge_id: Uuid::now_v7(),
            expected_stable_id: "scsi:naa.5001".to_owned(),
            expected_path: "/dev/nst0".to_owned(),
            expected_vendor: Some("IBM".to_owned()),
            expected_model: Some("ULT3580-TD9".to_owned()),
            expected_serial: Some("DRIVE-1".to_owned()),
            expected_wwn: Some("naa.5001".to_owned()),
            expected_firmware: Some("A1".to_owned()),
            expected_cartridge_label: "TS-SCRATCH-001".to_owned(),
            expected_media_generation: Some(9),
            expected_media_format: Some("LTO-9".to_owned()),
            engine_name: "TapeScale Native".to_owned(),
            engine_version: "1".to_owned(),
            test_kind: "native_tape_test".to_owned(),
            scratch_media_confirmed: true,
            destructive_overwrite_confirmed: true,
            state: "running".to_owned(),
            requested_by_label: "test".to_owned(),
            correlation_id: Uuid::now_v7(),
            lease_id: Some(Uuid::now_v7()),
            fencing_token: Some(1),
            attempt: 1,
            result: json!({}),
            created_at: now,
            started_at: Some(now),
            finished_at: None,
        }
    }

    #[test]
    fn catalog_validation_cli_requires_a_complete_roundtrip_identity() {
        assert!(Arguments::try_parse_from([
            "tapescale-worker",
            "--validate-bacula-roundtrip-catalog"
        ])
        .is_err());

        let arguments = Arguments::try_parse_from([
            "tapescale-worker",
            "--validate-bacula-roundtrip-catalog",
            "--catalog-backup-job-id",
            "1",
            "--catalog-verify-job-id",
            "2",
            "--catalog-restore-job-id",
            "3",
            "--catalog-run-id",
            "01a1d15f-c6ae-768a-85ff-27b5121d5c05",
            "--catalog-volume",
            "AA0344",
            "--catalog-volume",
            "AA0345",
        ])
        .expect("complete catalog tuple");
        assert!(arguments.validate_bacula_roundtrip_catalog);
        assert_eq!(arguments.catalog_volume, ["AA0344", "AA0345"]);
    }

    #[test]
    fn rewind_requires_an_affirmative_bot_postcondition() {
        let mut observed = observation();
        assert!(verified_motion_postcondition(
            SasMotionOperation::Rewind,
            Some(&observed),
            &operation()
        )
        .is_err());
        observed.at_bot = Some(true);
        observed.position_lost = Some(true);
        assert!(verified_motion_postcondition(
            SasMotionOperation::Rewind,
            Some(&observed),
            &operation()
        )
        .is_ok());
    }

    #[test]
    fn unload_requires_an_affirmative_empty_postcondition() {
        let mut observed = observation();
        observed.position_lost = None;
        observed.medium_loaded = None;
        observed.ready = None;
        assert!(verified_motion_postcondition(
            SasMotionOperation::Unload,
            Some(&observed),
            &operation()
        )
        .is_err());
        observed.medium_loaded = Some(false);
        assert!(verified_motion_postcondition(
            SasMotionOperation::Unload,
            Some(&observed),
            &operation()
        )
        .is_ok());
    }

    #[test]
    fn hardware_change_or_outstanding_io_blocks_motion() {
        let expected = operation();
        let mut observed = observation();
        observed.firmware = Some("A2".to_owned());
        assert!(observation_motion_blocker(&observed, &expected).is_some());

        observed.firmware = Some("A1".to_owned());
        observed.in_flight = Some(1);
        assert!(observation_motion_blocker(&observed, &expected).is_some());

        observed.in_flight = Some(0);
        observed.immediate_mode = Some(true);
        assert!(observation_motion_blocker(&observed, &expected).is_some());
    }

    #[test]
    fn rewind_and_unload_can_recover_an_unknown_or_lost_position() {
        let expected = operation();
        let mut observed = observation();
        observed.position_lost = None;
        assert!(observation_motion_blocker(&observed, &expected).is_none());
        observed.position_lost = Some(true);
        assert!(observation_motion_blocker(&observed, &expected).is_none());
    }

    #[test]
    fn idle_probe_reuses_a_known_tape_until_expiration_or_restore_handoff() {
        let now = Utc::now();
        let observed = now - chrono::TimeDelta::minutes(1);
        let mut health = json!({
            "loaded_tape_identity_verified": true,
            "loaded_tape_identity_status": "known",
            "loaded_tape_identity_observed_at": observed
        });
        assert!(!loaded_tape_identity_probe_due(&health, None));
        assert!(loaded_tape_identity_probe_due(&health, Some(now)));
        health["loaded_tape_identity_observed_at"] = json!(now);
        assert!(!loaded_tape_identity_probe_due(&health, Some(observed)));
        health["loaded_tape_identity_observed_at"] = json!(now - chrono::TimeDelta::minutes(11));
        assert!(loaded_tape_identity_probe_due(&health, None));
        assert!(loaded_tape_identity_probe_due(&json!({}), None));
    }

    #[test]
    fn preparation_accepts_blank_scratch_but_rejects_swaps_and_identity_failures() {
        use store::LoadedTapeIdentityResolution::{Known, ProbeFailed, Unlabeled};
        let mut run = qualification_run();
        let mut probe = NativeTapeIdentityOutcome {
            kind: NativeTapeOutcomeKind::Passed,
            position_uncertain: false,
            volume_name: None,
            cartridge_id: None,
            archive_id: None,
            volume_ordinal: None,
            evidence: json!({}),
        };
        assert!(qualification_identity_blocker(&run, &probe, &Unlabeled).is_none());
        probe.evidence = json!({"record_bytes": 4096, "recognized":false});
        assert!(qualification_identity_blocker(&run, &probe, &Unlabeled).is_some());
        probe.evidence = json!({});
        assert!(qualification_identity_blocker(&run, &probe, &ProbeFailed).is_some());
        let volume_name = tapescale::native_tape::preparation_volume_identity(run.cartridge_id);
        run.result = json!({"expected_loaded_tape_volume_name": volume_name});
        assert!(qualification_identity_blocker(&run, &probe, &Unlabeled).is_some());
        probe.volume_name = Some(volume_name.clone());
        probe.cartridge_id = Some(run.cartridge_id);
        let known = Known(store::LoadedTapeIdentityMatch {
            cartridge_id: run.cartridge_id,
            cartridge_label: run.expected_cartridge_label.clone(),
            volume_name,
        });
        assert!(qualification_identity_blocker(&run, &probe, &known).is_none());
        probe.cartridge_id = Some(Uuid::now_v7());
        assert!(qualification_identity_blocker(&run, &probe, &known).is_some());
        let mut observed = observation();
        observed.loaded_media_generation = Some(8);
        assert!(qualification_observation_blocker(&observed, &run).is_some());
        observed.loaded_media_generation = None;
        assert!(qualification_observation_blocker(&observed, &run).is_some());
    }

    #[test]
    fn qualification_pass_requires_exact_identity_and_cleanup_at_bot() {
        let expected = qualification_run();
        let mut observed = observation();
        assert!(qualification_observation_blocker(&observed, &expected).is_none());
        assert!(verified_qualification_postcondition(Some(&observed), &expected).is_err());

        observed.at_bot = Some(true);
        assert!(verified_qualification_postcondition(Some(&observed), &expected).is_ok());

        observed.serial = Some("REPLACED".to_owned());
        assert!(qualification_observation_blocker(&observed, &expected).is_some());
        assert!(verified_qualification_postcondition(Some(&observed), &expected).is_err());
    }

    #[test]
    fn oversized_qualification_evidence_fails_closed() {
        let (bounded, overflow) = bound_qualification_result(json!({
            "kind":"passed",
            "position_uncertain":false,
            "evidence":{"tool":{"stdout":"x".repeat(950 * 1024)}}
        }));
        assert!(overflow);
        assert_eq!(bounded["kind"], "failed");
        assert_eq!(bounded["position_uncertain"], false);
        assert_eq!(bounded["evidence_reduced"], true);
        assert!(serde_json::to_vec(&bounded).expect("json").len() < 2_048);
    }

    #[test]
    fn qualification_terminal_log_detail_is_safe_and_bounded() {
        let detail = qualification_log_detail(&json!({
            "detail": format!("first line\n{}", "x".repeat(600))
        }));
        assert!(!detail.contains('\n'));
        assert_eq!(detail.chars().count(), 513);
        assert!(detail.ends_with('…'));
        assert_eq!(
            qualification_log_detail(&json!({})),
            "terminal qualification evidence was recorded"
        );
    }
}
