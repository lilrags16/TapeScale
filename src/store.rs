use std::{
    path::{Component, Path},
    time::Duration,
};

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{pool::PoolConnection, postgres::PgPoolOptions, FromRow, PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    device::{MissingSasDrive, SasDriveObservation, SasMotionOperation},
    domain::lto::{can_read, can_write, DriveGeneration, MediaFormat},
    native_archive::{
        NATIVE_ADAPTER_VERSION, NATIVE_ENGINE_NAME, NATIVE_ENGINE_VERSION, NATIVE_FORMAT_NAME,
    },
    native_tape::{preparation_identity_cartridge_id, preparation_volume_identity},
};

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct OverviewCounts {
    pub protected_sources: i64,
    pub active_jobs: i64,
    pub required_actions: i64,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct RequiredActionRecord {
    pub id: String,
    pub title: String,
    pub detail: String,
    pub state: String,
    pub due_at: Option<DateTime<Utc>>,
    pub route: String,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct SourceRecord {
    pub id: Uuid,
    pub dataset_name: String,
    pub source_type: String,
    pub logical_root: String,
    pub representation: Option<String>,
    pub recovery_time: Option<DateTime<Utc>>,
    pub recovery_status: Option<String>,
    pub recovery_level: Option<String>,
    pub verified_points: i64,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct JobRecord {
    pub job_id: Uuid,
    pub external_id: String,
    pub kind: String,
    pub priority: i32,
    pub job_created_at: DateTime<Utc>,
    pub policy_name: Option<String>,
    pub representation: Option<String>,
    pub dataset_name: Option<String>,
    pub run_id: Option<Uuid>,
    pub state: Option<String>,
    pub attempt: Option<i32>,
    pub correlation_id: Option<Uuid>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub failure_class: Option<String>,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct JobTransitionRecord {
    pub occurred_at: DateTime<Utc>,
    pub from_state: Option<String>,
    pub to_state: String,
    pub reason: String,
    pub evidence: Value,
    pub correlation_id: Uuid,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct MediaRecord {
    pub id: Uuid,
    pub internal_label: String,
    pub barcode: Option<String>,
    pub media_generation: Option<i16>,
    pub media_format: Option<String>,
    pub identity_status: String,
    pub health_status: String,
    pub worm: bool,
    pub reserved_by: Option<String>,
    pub pool_name: Option<String>,
    pub location_name: Option<String>,
    pub active_holds: i64,
    pub has_content: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewMedia {
    pub internal_label: String,
    pub barcode: Option<String>,
    pub media_generation: i16,
    pub media_format: String,
    pub worm: bool,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct DriveRecord {
    pub id: Uuid,
    pub stable_id: String,
    pub vendor: Option<String>,
    pub model: Option<String>,
    pub serial: Option<String>,
    pub wwn: Option<String>,
    pub firmware: Option<String>,
    pub generation: Option<i16>,
    pub observed_path: Option<String>,
    pub expected_path: Option<String>,
    pub reconciled: bool,
    pub qualification_status: String,
    pub health: Value,
    pub last_observed_at: Option<DateTime<Utc>>,
    pub changer_stable_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedTapeIdentityMatch {
    pub cartridge_id: Uuid,
    pub cartridge_label: String,
    pub volume_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadedTapeIdentityResolution {
    Known(LoadedTapeIdentityMatch),
    Unlabeled,
    Foreign { volume_name: String },
    Ambiguous { volume_name: String },
    ProbeFailed,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct SlotRecord {
    pub id: Uuid,
    pub element_address: i32,
    pub kind: String,
    pub observed_barcode: Option<String>,
    pub observed_at: Option<DateTime<Utc>>,
    pub changer_stable_id: String,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct MovementRecord {
    pub id: Uuid,
    pub external_id: String,
    pub kind: String,
    pub required_media_ids: Vec<Uuid>,
    pub state: String,
    pub readiness: Value,
    pub due_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    pub source_name: Option<String>,
    pub destination_name: String,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct VerificationRecord {
    pub id: Uuid,
    pub kind: String,
    pub scope: Value,
    pub outcome: String,
    pub evidence: Value,
    pub correlation_id: Uuid,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub recovery_point_id: Uuid,
    pub recovery_time: DateTime<Utc>,
    pub dataset_name: String,
    pub drive_stable_id: Option<String>,
    pub media_labels: Vec<String>,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct RecoveryPointRecord {
    pub id: Uuid,
    pub representation: String,
    pub level: String,
    pub status: String,
    pub recovery_time: DateTime<Utc>,
    pub expires_at: Option<DateTime<Utc>>,
    pub indefinite: bool,
    pub coverage: Value,
    pub manifest_digest: Option<String>,
    pub dataset_name: String,
    pub media_labels: Vec<String>,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct RecoveryPointDetailRecord {
    pub id: Uuid,
    pub source_id: Uuid,
    pub run_id: Uuid,
    pub representation: String,
    pub level: String,
    pub source_scope_hash: String,
    pub format_version: String,
    pub key_lineage_id: Option<String>,
    pub status: String,
    pub recovery_time: DateTime<Utc>,
    pub expires_at: Option<DateTime<Utc>>,
    pub indefinite: bool,
    pub coverage: Value,
    pub manifest_digest: Option<String>,
    pub created_at: DateTime<Utc>,
    pub dataset_name: String,
    pub source_type: String,
    pub logical_root: String,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct RecoveryDependencyRecord {
    pub id: Uuid,
    pub representation: String,
    pub level: String,
    pub status: String,
    pub recovery_time: DateTime<Utc>,
    pub expires_at: Option<DateTime<Utc>>,
    pub indefinite: bool,
    pub format_version: String,
    pub key_lineage_id: Option<String>,
    pub manifest_digest: Option<String>,
    pub dependency_kind: String,
    pub depth: i32,
}

#[derive(Clone, Debug, FromRow)]
struct RecoveryVolumeRow {
    id: Uuid,
    recovery_point_id: Uuid,
    volume_order: i32,
    first_record: String,
    last_record: Option<String>,
    encoded_bytes: Option<i64>,
    finalized: bool,
    engine_record_id: String,
    cartridge_id: Uuid,
    internal_label: String,
    barcode: Option<String>,
    media_generation: Option<i16>,
    media_format: Option<String>,
    on_tape_identity: Option<String>,
    identity_status: String,
    health_status: String,
    worm: bool,
    reserved_by: Option<String>,
    location_id: Option<Uuid>,
    location_name: Option<String>,
    location_kind: Option<String>,
}

#[derive(Clone, Debug, FromRow)]
struct RecoveryDriveRow {
    id: Uuid,
    stable_id: String,
    generation: Option<i16>,
    vendor: Option<String>,
    model: Option<String>,
    serial: Option<String>,
    wwn: Option<String>,
    firmware: Option<String>,
    observed_path: Option<String>,
    last_observed_at: Option<DateTime<Utc>>,
    qualified_media: Value,
}

#[derive(Clone, Debug, Serialize)]
pub struct RecoveryDrivePrerequisite {
    pub id: Uuid,
    pub stable_id: String,
    pub generation: Option<i16>,
    pub vendor: Option<String>,
    pub model: Option<String>,
    pub serial: Option<String>,
    pub wwn: Option<String>,
    pub firmware: Option<String>,
    pub observed_path: Option<String>,
    pub last_observed_at: Option<DateTime<Utc>>,
    pub compatibility_basis: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RecoveryVolumeRecord {
    pub id: Uuid,
    pub recovery_point_id: Uuid,
    pub volume_order: i32,
    pub first_record: String,
    pub last_record: Option<String>,
    pub encoded_bytes: Option<i64>,
    pub finalized: bool,
    pub engine_record_id: String,
    pub cartridge_id: Uuid,
    pub internal_label: String,
    pub barcode: Option<String>,
    pub media_generation: Option<i16>,
    pub media_format: Option<String>,
    pub on_tape_identity: Option<String>,
    pub identity_status: String,
    pub health_status: String,
    pub worm: bool,
    pub reserved_by: Option<String>,
    pub location_id: Option<Uuid>,
    pub location_name: Option<String>,
    pub location_kind: Option<String>,
    pub available: bool,
    pub compatible_qualified_drives: Vec<RecoveryDrivePrerequisite>,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct RecoveryHoldRecord {
    pub id: Uuid,
    pub cartridge_id: Option<Uuid>,
    pub recovery_point_id: Option<Uuid>,
    pub kind: String,
    pub reason: String,
    pub expires_at: Option<DateTime<Utc>>,
    pub released_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub active: bool,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct RecoveryVerificationRecord {
    pub id: Uuid,
    pub recovery_point_id: Uuid,
    pub kind: String,
    pub scope: Value,
    pub outcome: String,
    pub evidence: Value,
    pub correlation_id: Uuid,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub drive_id: Option<Uuid>,
    pub drive_stable_id: Option<String>,
    pub media_ids: Vec<Uuid>,
    pub media_labels: Vec<String>,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct RecoveryOriginRecord {
    pub job_id: Uuid,
    pub job_external_id: String,
    pub job_kind: String,
    pub run_id: Uuid,
    pub run_state: String,
    pub attempt: i32,
    pub correlation_id: Uuid,
    pub engine_operation_id: Option<String>,
    pub run_created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub data_run_id: Option<Uuid>,
    pub workflow_kind: Option<String>,
    pub profile_name: Option<String>,
    pub engine_name: Option<String>,
    pub engine_version: Option<String>,
    pub adapter_version: Option<String>,
    pub data_run_result: Option<Value>,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct RecoveryEventRecord {
    pub source: String,
    pub event_id: String,
    pub event_type: String,
    pub detail: String,
    pub evidence: Value,
    pub correlation_id: Uuid,
    pub occurred_at: DateTime<Utc>,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct RecoveryArtifactRecord {
    pub id: i64,
    pub artifact_kind: String,
    pub sha256: String,
    pub size_bytes: i64,
    pub metadata: Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, FromRow)]
pub struct RecoveryPointManifestBinding {
    pub storage_ref: Option<String>,
    pub artifact_sha256: Option<String>,
    pub artifact_size_bytes: Option<i64>,
    pub manifest_digest: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RecoveryAggregateCaps {
    pub dependencies_truncated: bool,
    pub volumes_truncated: bool,
    pub holds_truncated: bool,
    pub verifications_truncated: bool,
    pub events_truncated: bool,
    pub artifacts_truncated: bool,
    pub values_truncated: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct RecoveryPointAggregate {
    pub recovery_point: RecoveryPointDetailRecord,
    pub volumes: Vec<RecoveryVolumeRecord>,
    pub dependencies: Vec<RecoveryDependencyRecord>,
    pub holds: Vec<RecoveryHoldRecord>,
    pub verifications: Vec<RecoveryVerificationRecord>,
    pub origin: RecoveryOriginRecord,
    pub events: Vec<RecoveryEventRecord>,
    pub artifacts: Vec<RecoveryArtifactRecord>,
    pub caps: RecoveryAggregateCaps,
}

#[derive(Clone, Debug)]
pub struct NewRestorePlan {
    pub selection: Value,
    pub dependency_chain: Vec<Uuid>,
    pub required_media_ids: Vec<Uuid>,
    pub key_lineage_ids: Vec<String>,
    pub destination: Value,
    pub conflict_policy: String,
    pub blockers: Value,
    pub estimates: Value,
    pub preview_hash: String,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct RestorePlanRecord {
    pub id: Uuid,
    pub selection: Value,
    pub dependency_chain: Vec<Uuid>,
    pub required_media_ids: Vec<Uuid>,
    pub key_lineage_ids: Vec<String>,
    pub destination: Value,
    pub conflict_policy: String,
    pub blockers: Value,
    pub estimates: Value,
    pub preview_hash: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RestoreRehearsalAttestations {
    pub confirmation: String,
    pub tape_loaded_confirmed: bool,
    pub isolated_destination_confirmed: bool,
    pub attended_confirmed: bool,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct RestoreRehearsalRunRecord {
    pub id: Uuid,
    pub restore_plan_id: Uuid,
    pub job_id: Uuid,
    pub job_run_id: Uuid,
    pub recovery_point_id: Uuid,
    pub original_data_run_id: Uuid,
    pub drive_id: Uuid,
    pub cartridge_id: Uuid,
    pub expected_stable_id: String,
    pub expected_path: String,
    pub expected_vendor: Option<String>,
    pub expected_model: Option<String>,
    pub expected_serial: Option<String>,
    pub expected_wwn: Option<String>,
    pub expected_firmware: Option<String>,
    pub expected_volume_label: String,
    pub expected_media_generation: Option<i16>,
    pub expected_media_format: Option<String>,
    pub expected_on_tape_identity: String,
    pub backup_job_id: i64,
    pub expected_engine_media_id: i64,
    pub expected_engine_record_id: String,
    pub source_manifest_artifact_id: i64,
    pub source_manifest_storage_ref: String,
    pub source_manifest_sha256: String,
    pub source_manifest_digest: String,
    pub source_manifest_size_bytes: i64,
    pub source_mount_path: String,
    pub logical_root: String,
    pub destination_subpath: String,
    pub estimated_required_bytes: i64,
    pub available_bytes: i64,
    pub required_free_reserve_bytes: i64,
    pub engine_name: String,
    pub engine_version: String,
    pub adapter_version: String,
    pub format_version: String,
    pub preview_hash: String,
    pub restore_scope: Value,
    pub production_eligible: bool,
    pub workflow_kind: String,
    pub volume_count: i32,
    pub state: String,
    pub phase: String,
    pub requested_by_label: String,
    pub correlation_id: Uuid,
    pub cancel_requested_at: Option<DateTime<Utc>>,
    pub cancel_requested_by_label: Option<String>,
    pub drive_lease_id: Option<Uuid>,
    pub drive_fencing_token: Option<i64>,
    pub media_lease_id: Option<Uuid>,
    pub media_fencing_token: Option<i64>,
    pub attempt: i32,
    pub result: Value,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct RestoreRehearsalVolumeRecord {
    pub id: Uuid,
    pub restore_rehearsal_id: Uuid,
    pub volume_order: i32,
    pub cartridge_id: Uuid,
    pub expected_cartridge_label: String,
    pub expected_media_generation: Option<i16>,
    pub expected_media_format: Option<String>,
    pub expected_volume_label: String,
    pub expected_on_tape_identity: String,
    pub expected_engine_media_id: i64,
    pub expected_engine_record_id: String,
    pub expected_first_record: String,
    pub expected_last_record: Option<String>,
    pub expected_encoded_bytes: Option<i64>,
    pub state: String,
    pub active: bool,
    pub media_lease_id: Option<Uuid>,
    pub media_fencing_token: Option<i64>,
    pub loaded_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct RestoreRehearsalMediaRequestRecord {
    pub id: Uuid,
    pub restore_rehearsal_id: Uuid,
    pub request_sequence: i32,
    pub volume_order: i32,
    pub expected_cartridge_id: Uuid,
    pub expected_cartridge_label: String,
    pub expected_engine_volume_name: String,
    pub state: String,
    pub authorized_cartridge_id: Option<Uuid>,
    pub requested_at: DateTime<Utc>,
    pub authorized_at: Option<DateTime<Utc>>,
    pub loaded_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub confirmation_evidence: Value,
}

#[derive(Clone, Debug)]
pub struct RestoreRehearsalMediaAuthorization {
    pub request_id: Uuid,
    pub drive_id: Uuid,
    pub expected_stable_id: String,
    pub cartridge_id: Uuid,
    pub typed_cartridge_label: String,
    pub volume_order: i32,
    pub loaded_media_confirmed: bool,
    pub attended_confirmed: bool,
    pub confirmation: String,
    pub actor_label: String,
}

#[derive(Clone, Debug)]
pub struct LoadedRestoreRehearsalMedia {
    pub request: RestoreRehearsalMediaRequestRecord,
    pub volume: RestoreRehearsalVolumeRecord,
    pub media_lease_id: Uuid,
    pub media_fencing_token: i64,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct RestoreRehearsalEventRecord {
    pub id: i64,
    pub event_type: String,
    pub evidence: Value,
    pub correlation_id: Uuid,
    pub occurred_at: DateTime<Utc>,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct RestoreRehearsalArtifactRecord {
    pub id: i64,
    pub artifact_kind: String,
    pub storage_ref: String,
    pub sha256: String,
    pub size_bytes: i64,
    pub metadata: Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug)]
pub struct ClaimedRestoreRehearsalRun {
    pub run: RestoreRehearsalRunRecord,
    pub drive_lease_id: Uuid,
    pub drive_fencing_token: i64,
    pub media_lease_id: Uuid,
    pub media_fencing_token: i64,
    pub worker_id: Uuid,
}

#[derive(Clone, Debug)]
pub enum QueueRestoreRehearsalResult {
    Queued(Box<RestoreRehearsalRunRecord>),
    NotFound,
    Blocked(String),
}

#[derive(Clone, Debug)]
pub enum ClaimRestoreRehearsalRunResult {
    Claimed(Box<ClaimedRestoreRehearsalRun>),
    Blocked { id: Uuid, reason: String },
    Empty,
}

#[derive(Clone, Debug)]
pub enum RestoreRehearsalMediaRequestResult {
    Ready(Box<RestoreRehearsalMediaRequestRecord>),
    FencedOut,
    Blocked(String),
}

#[derive(Clone, Debug)]
pub enum AuthorizedRestoreRehearsalMediaRequestResult {
    Waiting,
    Authorized {
        request: Box<RestoreRehearsalMediaRequestRecord>,
        volume: Box<RestoreRehearsalVolumeRecord>,
    },
    LoadedAfterRestart {
        request: Box<RestoreRehearsalMediaRequestRecord>,
        volume: Box<RestoreRehearsalVolumeRecord>,
    },
    FencedOut,
    Blocked(String),
}

#[derive(Clone, Debug)]
pub enum AuthorizeRestoreRehearsalMediaResult {
    Authorized {
        request: Box<RestoreRehearsalMediaRequestRecord>,
        volume: Box<RestoreRehearsalVolumeRecord>,
        idempotent_replay: bool,
    },
    NotFound,
    Blocked(String),
}

#[derive(Clone, Debug)]
pub enum LoadRestoreRehearsalMediaResult {
    Loaded(Box<LoadedRestoreRehearsalMedia>),
    FencedOut,
    Blocked(String),
}

#[derive(Clone, Debug)]
pub enum CancelRestoreRehearsalResult {
    Cancelled(Box<RestoreRehearsalRunRecord>),
    Requested(Box<RestoreRehearsalRunRecord>),
    AlreadyTerminal(Box<RestoreRehearsalRunRecord>),
    NotFound,
    Blocked(String),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RestoreRehearsalPhase {
    Restoring,
    Comparing,
}

impl RestoreRehearsalPhase {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Restoring => "restoring",
            Self::Comparing => "comparing",
        }
    }

    const fn allowed_previous(self) -> &'static [&'static str] {
        match self {
            Self::Restoring => &["preparing", "waiting_for_media"],
            Self::Comparing => &["restoring"],
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RestoreRehearsalTerminalState {
    Failed,
    Blocked,
    Interrupted,
    Cancelled,
}

impl RestoreRehearsalTerminalState {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Failed => "failed",
            Self::Blocked => "blocked",
            Self::Interrupted => "interrupted",
            Self::Cancelled => "cancelled",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FinalizeRestoreRehearsalResult {
    Passed { verification_record_id: Uuid },
    Rejected(String),
    FencedOut,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct InventoryCounts {
    pub installations: i64,
    pub truenas_instances: i64,
    pub drives: i64,
    pub accessible_drives: i64,
    pub reconciled_drives: i64,
    pub qualified_drives: i64,
    pub cartridges: i64,
}

#[derive(Clone, Debug)]
pub enum ReconcileDriveResult {
    Reconciled(Box<DriveRecord>),
    NotFound,
    Blocked,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct DriveOperationRecord {
    pub id: Uuid,
    pub drive_id: Uuid,
    pub expected_stable_id: String,
    pub expected_path: String,
    pub expected_vendor: Option<String>,
    pub expected_model: Option<String>,
    pub expected_serial: Option<String>,
    pub expected_wwn: Option<String>,
    pub expected_firmware: Option<String>,
    pub action: String,
    pub scratch_media_confirmed: bool,
    pub state: String,
    pub requested_by_label: String,
    pub correlation_id: Uuid,
    pub lease_id: Option<Uuid>,
    pub fencing_token: Option<i64>,
    pub attempt: i32,
    pub result: Value,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct QualificationRunRecord {
    pub id: Uuid,
    pub drive_id: Uuid,
    pub cartridge_id: Uuid,
    pub expected_stable_id: String,
    pub expected_path: String,
    pub expected_vendor: Option<String>,
    pub expected_model: Option<String>,
    pub expected_serial: Option<String>,
    pub expected_wwn: Option<String>,
    pub expected_firmware: Option<String>,
    pub expected_cartridge_label: String,
    pub expected_media_generation: Option<i16>,
    pub expected_media_format: Option<String>,
    pub engine_name: String,
    pub engine_version: String,
    pub test_kind: String,
    pub scratch_media_confirmed: bool,
    pub destructive_overwrite_confirmed: bool,
    pub state: String,
    pub requested_by_label: String,
    pub correlation_id: Uuid,
    pub lease_id: Option<Uuid>,
    pub fencing_token: Option<i64>,
    pub attempt: i32,
    pub result: Value,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct QualificationEventRecord {
    pub id: i64,
    pub event_type: String,
    pub evidence: Value,
    pub correlation_id: Uuid,
    pub occurred_at: DateTime<Utc>,
}

#[derive(Clone, Debug, FromRow)]
struct QualificationCartridge {
    id: Uuid,
    internal_label: String,
    media_generation: Option<i16>,
    media_format: Option<String>,
    identity_status: String,
    health_status: String,
    worm: bool,
    pool_id: Option<Uuid>,
    reserved_by: Option<String>,
    active_holds: i64,
    has_content: bool,
}

#[derive(Clone, Debug)]
pub struct ClaimedQualificationRun {
    pub run: QualificationRunRecord,
    pub lease_id: Uuid,
    pub fencing_token: i64,
    pub worker_id: Uuid,
}

#[derive(Clone, Debug)]
pub enum QueueQualificationRunResult {
    Queued(Box<QualificationRunRecord>),
    Existing(Box<QualificationRunRecord>),
    IdempotencyConflict,
    NotFound,
    Blocked(String),
}

#[derive(Clone, Debug)]
pub enum ClaimQualificationRunResult {
    Claimed(Box<ClaimedQualificationRun>),
    Blocked { id: Uuid, reason: String },
    Empty,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QualificationTerminalState {
    Passed,
    Failed,
    Blocked,
    Interrupted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewSingleTapeDataProfile {
    pub name: String,
    pub source_subpath: String,
    pub restore_subpath: String,
    pub source_mount_path: String,
    pub restore_root_path: String,
    pub immutable_snapshot_confirmed: bool,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct SingleTapeDataProfileRecord {
    pub id: Uuid,
    pub job_id: Uuid,
    pub source_id: Uuid,
    pub source_snapshot_id: Uuid,
    pub name: String,
    pub source_subpath: String,
    pub restore_subpath: String,
    pub source_mount_path: String,
    pub restore_root_path: String,
    pub logical_root: String,
    pub engine_name: String,
    pub engine_version: String,
    pub adapter_version: String,
    pub format_version: String,
    pub archive_codec: String,
    pub immutable_snapshot_confirmed: bool,
    pub enabled: bool,
    pub production_eligible: bool,
    pub workflow_kind: String,
    pub policy_id: Option<Uuid>,
    pub media_pool_id: Option<Uuid>,
    pub schedule_enabled: bool,
    pub retention_days: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct SingleTapeDataRunRecord {
    pub id: Uuid,
    pub profile_id: Uuid,
    pub job_run_id: Uuid,
    pub source_snapshot_id: Uuid,
    pub drive_id: Uuid,
    pub cartridge_id: Uuid,
    pub expected_stable_id: String,
    pub expected_path: String,
    pub expected_vendor: Option<String>,
    pub expected_model: Option<String>,
    pub expected_serial: Option<String>,
    pub expected_wwn: Option<String>,
    pub expected_firmware: Option<String>,
    pub expected_cartridge_label: String,
    pub expected_media_generation: Option<i16>,
    pub expected_media_format: Option<String>,
    pub source_mount_path: String,
    pub restore_root_path: String,
    pub logical_root: String,
    pub engine_name: String,
    pub engine_version: String,
    pub adapter_version: String,
    pub format_version: String,
    pub archive_id: Uuid,
    pub archive_codec: String,
    pub scratch_media_confirmed: bool,
    pub destructive_overwrite_confirmed: bool,
    pub encryption_deviation_confirmed: bool,
    pub media_write_started: bool,
    pub media_write_started_at: Option<DateTime<Utc>>,
    pub workflow_kind: String,
    pub trigger_kind: String,
    pub requested_level: String,
    pub scheduled_occurrence: Option<String>,
    pub retention_days: i32,
    pub compression_mode: String,
    pub resolved_compression: String,
    pub spanning_enabled: bool,
    pub data_delivery: String,
    pub cancel_requested_at: Option<DateTime<Utc>>,
    pub cancel_requested_by_label: Option<String>,
    pub state: String,
    pub requested_by_label: String,
    pub correlation_id: Uuid,
    pub drive_lease_id: Option<Uuid>,
    pub drive_fencing_token: Option<i64>,
    pub media_lease_id: Option<Uuid>,
    pub media_fencing_token: Option<i64>,
    pub attempt: i32,
    pub result: Value,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, FromRow, Serialize, PartialEq, Eq)]
pub struct DataRunVolumeRecord {
    pub id: Uuid,
    pub single_tape_data_run_id: Uuid,
    pub volume_order: i32,
    pub cartridge_id: Uuid,
    pub expected_cartridge_label: String,
    pub expected_media_generation: Option<i16>,
    pub expected_media_format: Option<String>,
    pub engine_volume_name: Option<String>,
    pub engine_media_id: Option<i64>,
    pub state: String,
    pub media_lease_id: Option<Uuid>,
    pub media_fencing_token: Option<i64>,
    pub media_write_started_at: Option<DateTime<Utc>>,
    pub written_at: Option<DateTime<Utc>>,
    pub verified_at: Option<DateTime<Utc>>,
    pub encoded_bytes: Option<i64>,
    pub first_record: Option<String>,
    pub last_record: Option<String>,
    pub archive_volume_id: Option<Uuid>,
    pub header_sha256: Option<String>,
    pub index_sha256: Option<String>,
    pub tape_file_count: Option<i32>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug)]
pub struct NativeStagedSegment {
    pub segment_order: i32,
    pub content_sha256: String,
    pub encoded_bytes: u64,
    pub storage_ref: String,
}

#[derive(Clone, Debug)]
pub struct NativeVerifiedVolume {
    pub volume_order: i32,
    pub archive_volume_id: Uuid,
    pub engine_volume_name: String,
    pub header_sha256: String,
    pub index_sha256: String,
    pub tape_file_count: i32,
    pub encoded_bytes: u64,
    pub first_record: String,
    pub last_record: String,
    /// Pairs of `(segment_order, one-based tape_file_number)`.
    pub segment_files: Vec<(i32, i32)>,
}

/// One independently finalized TapeScale Native v2 pack retained in the
/// rolling-spool ledger. `tape_file_count` covers the pack descriptor,
/// catalogue, and payload files; the pack is assigned to one contiguous
/// tape-file range.
#[derive(Clone, Debug)]
pub struct NativeV2StagedPack {
    pub pack_ordinal: i32,
    pub pack_id: Uuid,
    pub content_sha256: String,
    pub catalog_sha256: String,
    pub logical_bytes: u64,
    pub encoded_bytes: u64,
    pub storage_ref: String,
    pub manifest_entry_start: u64,
    pub manifest_entry_count: u64,
    pub tape_file_count: i32,
}

#[derive(Clone, Debug, FromRow, Serialize, PartialEq, Eq)]
pub struct NativeV2PackRecord {
    pub pack_ordinal: i32,
    pub pack_id: Uuid,
    pub content_sha256: String,
    pub catalog_sha256: String,
    pub logical_bytes: i64,
    pub encoded_bytes: i64,
    pub storage_ref: Option<String>,
    pub state: String,
    pub spool_state: String,
    pub volume_order: Option<i32>,
    pub first_tape_file_number: Option<i32>,
    pub tape_file_count: i32,
    pub manifest_entry_start: i64,
    pub manifest_entry_count: i64,
    pub written_at: Option<DateTime<Utc>>,
    pub verified_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, FromRow, Serialize, PartialEq, Eq)]
pub struct NativeV2VolumeRecord {
    pub volume_order: i32,
    pub cartridge_id: Uuid,
    pub engine_volume_name: Option<String>,
    pub state: String,
    pub native_layout_version: i16,
    pub archive_volume_id: Option<Uuid>,
    pub previous_archive_volume_id: Option<Uuid>,
    pub previous_index_sha256: Option<String>,
    pub header_sha256: Option<String>,
    pub index_sha256: Option<String>,
    pub tape_file_count: Option<i32>,
    pub encoded_bytes: Option<i64>,
    pub first_record: Option<String>,
    pub last_record: Option<String>,
    pub archive_final: bool,
    pub archive_seal_sha256: Option<String>,
    pub verified_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct NativeV2ResumeLedger {
    pub producer_state: String,
    pub spool_low_water_bytes: Option<i64>,
    pub spool_high_water_bytes: Option<i64>,
    pub produced_pack_count: Option<i64>,
    pub produced_encoded_bytes: Option<i64>,
    pub producer_root_sha256: Option<String>,
    pub producer_completed_at: Option<DateTime<Utc>>,
    pub archive_seal_sha256: Option<String>,
    pub archive_sealed_at: Option<DateTime<Utc>>,
    pub packs: Vec<NativeV2PackRecord>,
    pub volumes: Vec<NativeV2VolumeRecord>,
}

#[derive(Clone, Debug)]
pub struct NativeV2VerifiedVolume {
    pub volume_order: i32,
    pub archive_volume_id: Uuid,
    pub previous_archive_volume_id: Option<Uuid>,
    pub previous_index_sha256: Option<String>,
    pub engine_volume_name: String,
    pub header_sha256: String,
    pub index_sha256: String,
    pub tape_file_count: i32,
    pub encoded_bytes: u64,
    pub first_record: String,
    pub last_record: String,
    pub archive_final: bool,
    pub archive_seal_sha256: Option<String>,
    /// Pairs of `(pack_ordinal, first_tape_file_number)`.
    pub pack_files: Vec<(i32, i32)>,
}

#[derive(Clone, Debug)]
pub struct NativeV2ArchiveSealEvidence {
    pub final_archive_volume_id: Uuid,
    pub source_manifest_sha256: String,
    pub pack_catalog_root_sha256: String,
    pub volume_count: i32,
    pub pack_count: u64,
    pub total_encoded_bytes: u64,
    pub total_logical_bytes: u64,
    pub total_entries: u64,
    pub ordered_volume_index_sha256: String,
    pub ordered_pack_sha256: String,
    pub archive_set_sha256: String,
    pub evidence: Value,
    pub completed_at: DateTime<Utc>,
}

#[derive(Clone, Debug, FromRow, Serialize, PartialEq, Eq)]
pub struct NativeV2ArchiveSealRecord {
    pub single_tape_data_run_id: Uuid,
    pub archive_id: Uuid,
    pub final_archive_volume_id: Uuid,
    pub source_manifest_sha256: String,
    pub pack_catalog_root_sha256: String,
    pub volume_count: i32,
    pub pack_count: i64,
    pub total_encoded_bytes: i64,
    pub total_logical_bytes: i64,
    pub total_entries: i64,
    pub ordered_volume_index_sha256: String,
    pub ordered_pack_sha256: String,
    pub archive_set_sha256: String,
    pub evidence: Value,
    pub completed_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, FromRow, Serialize, PartialEq, Eq)]
pub struct DataRunMediaRequestRecord {
    pub id: Uuid,
    pub single_tape_data_run_id: Uuid,
    pub request_sequence: i32,
    pub phase: String,
    pub volume_order: i32,
    pub expected_cartridge_id: Option<Uuid>,
    pub expected_engine_volume_name: Option<String>,
    pub state: String,
    pub authorized_cartridge_id: Option<Uuid>,
    pub requested_at: DateTime<Utc>,
    pub authorized_at: Option<DateTime<Utc>>,
    pub loaded_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub confirmation_evidence: Value,
}

#[derive(Clone, Debug)]
pub struct NewDataRunMediaAuthorization<'a> {
    pub data_run_id: Uuid,
    pub request_id: Uuid,
    pub drive_id: Uuid,
    pub expected_stable_id: &'a str,
    pub cartridge_id: Uuid,
    pub typed_cartridge_label: &'a str,
    pub loaded_media_confirmed: bool,
    pub destructive_overwrite_confirmed: bool,
    pub confirmation_evidence: Value,
}

#[derive(Clone, Debug)]
pub enum DataRunMediaRequestResult {
    Ready(Box<DataRunMediaRequestRecord>),
    FencedOut,
    Blocked(String),
}

#[derive(Clone, Debug)]
pub enum AuthorizeDataRunMediaResult {
    Authorized {
        request: Box<DataRunMediaRequestRecord>,
        volume: Box<DataRunVolumeRecord>,
        idempotent_replay: bool,
    },
    NotFound,
    Blocked(String),
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct SingleTapeDataArtifactRecord {
    pub id: i64,
    pub artifact_kind: String,
    pub storage_ref: String,
    pub sha256: String,
    pub size_bytes: i64,
    pub metadata: Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, FromRow, Serialize)]
pub struct SingleTapeDataEventRecord {
    pub id: i64,
    pub event_type: String,
    pub evidence: Value,
    pub correlation_id: Uuid,
    pub occurred_at: DateTime<Utc>,
}

/// Latest live transfer measurement for one fenced physical-data run.
///
/// This is mutable operational telemetry rather than append-only audit evidence. The worker
/// replaces one bounded snapshot while the run is active so five-second sampling cannot grow the
/// event ledger without bound. Rates are integer bytes per second; `None` means the source could
/// not be measured for that window, while `Some(0)` is a measured idle interval.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SingleTapeLiveIoPhase {
    BackupWrite,
    FullReadback,
    Restore,
}

impl SingleTapeLiveIoPhase {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BackupWrite => "backup_write",
            Self::FullReadback => "full_readback",
            Self::Restore => "restore",
        }
    }
}

/// Server-derived description of what the physical data path is doing now.
///
/// A worker heartbeat is deliberately not an activity: these values require measured engine,
/// spool, or tape movement. `Idle` and `Stalled` keep a responsive worker distinct from an active
/// transfer so the UI never presents polling itself as progress.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SingleTapeLiveActivity {
    Starting,
    Buffering,
    Streaming,
    Despooling,
    Reading,
    Restoring,
    Waiting,
    Idle,
    Stalled,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SingleTapeLiveIoSample {
    pub phase: SingleTapeLiveIoPhase,
    pub sampled_at: DateTime<Utc>,
    pub sample_window_ms: Option<u64>,
    pub stale_after_seconds: u64,
    pub engine_job_id: u64,
    pub files_processed: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files_total: Option<u64>,
    pub progress_basis: &'static str,
    pub archive_entries_per_second: Option<f64>,
    pub pipeline_bytes_processed: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pipeline_bytes_total: Option<u64>,
    pub pipeline_bytes_per_second: Option<u64>,
    pub file_daemon_read_bytes_processed: Option<u64>,
    pub file_daemon_read_bytes_per_second: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_daemon_basis: Option<&'static str>,
    pub tape_read_bytes_per_second: Option<u64>,
    pub tape_write_bytes_per_second: Option<u64>,
    pub tape_read_counter_available: bool,
    pub tape_write_counter_available: bool,
    pub tape_counters_available: bool,
    pub pipeline_basis: &'static str,
    pub tape_basis: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine_state: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity: Option<SingleTapeLiveActivity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress_idle_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_progress_timeout_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spool_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spool_capacity_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spool_target_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spool_high_water_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spool_low_water_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spool_pack_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spool_reclaimed_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spool_file_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spool_fill_bytes_per_second: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spool_drain_bytes_per_second: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spool_basis: Option<&'static str>,
}

/// Last confirmed engine position for an active physical-data phase.
///
/// Unlike `SingleTapeLiveIoSample`, this snapshot deliberately contains no rates, spool
/// occupancy, activity inference, or staleness promise. It survives phase and terminal-state
/// cleanup so an operator can still see the last monotonically confirmed engine counters after
/// live telemetry is no longer meaningful.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SingleTapeTransferProgress {
    pub phase: SingleTapeLiveIoPhase,
    pub sampled_at: DateTime<Utc>,
    pub engine_job_id: u64,
    pub files_processed: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files_total: Option<u64>,
    pub progress_basis: &'static str,
    pub pipeline_bytes_processed: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pipeline_bytes_total: Option<u64>,
    pub pipeline_basis: &'static str,
}

impl From<&SingleTapeLiveIoSample> for SingleTapeTransferProgress {
    fn from(sample: &SingleTapeLiveIoSample) -> Self {
        Self {
            phase: sample.phase,
            sampled_at: sample.sampled_at,
            engine_job_id: sample.engine_job_id,
            files_processed: sample.files_processed,
            files_total: sample.files_total,
            progress_basis: sample.progress_basis,
            pipeline_bytes_processed: sample.pipeline_bytes_processed,
            pipeline_bytes_total: sample.pipeline_bytes_total,
            pipeline_basis: sample.pipeline_basis,
        }
    }
}

/// Latest aggregate source-manifest scan measurement for a fenced data run.
///
/// This is operational telemetry, not immutable recovery evidence. It deliberately contains no
/// source path or current filename. `logical_bytes_discovered` grows as the tree is walked and is
/// therefore not an authoritative total from which a completion percentage can be inferred.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SingleTapePreparationStage {
    SourceInventory,
    SourceStabilityCheck,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SingleTapePreparationProgress {
    pub stage: SingleTapePreparationStage,
    pub step: &'static str,
    pub started_at: DateTime<Utc>,
    pub sampled_at: DateTime<Utc>,
    pub elapsed_ms: u64,
    pub sample_window_ms: Option<u64>,
    pub stale_after_seconds: u64,
    pub entries_discovered: u64,
    pub files_discovered: u64,
    pub files_hashed: u64,
    pub logical_bytes_discovered: u64,
    pub bytes_hashed: u64,
    pub hash_bytes_per_second: Option<u64>,
    pub basis: &'static str,
}

#[derive(Clone, Debug)]
pub struct ClaimedSingleTapeDataRun {
    pub run: SingleTapeDataRunRecord,
    pub drive_lease_id: Uuid,
    pub drive_fencing_token: i64,
    pub media_lease_id: Uuid,
    pub media_fencing_token: i64,
    pub worker_id: Uuid,
}

#[derive(Clone, Debug)]
pub enum CreateSingleTapeDataProfileResult {
    Created(Box<SingleTapeDataProfileRecord>),
    NotFound,
    Blocked(String),
}

#[derive(Clone, Debug)]
pub enum QueueSingleTapeDataRunResult {
    Queued(Box<SingleTapeDataRunRecord>),
    NotFound,
    Blocked(String),
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct BackupMediaReadinessCandidate {
    pub drive_id: Uuid,
    pub stable_id: String,
    pub device_path: String,
    pub cartridge_id: Uuid,
    pub cartridge_label: String,
    pub media_generation: Option<i16>,
    pub media_format: Option<String>,
    pub qualification_run_id: Uuid,
    pub required_confirmation: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct BackupMediaReadinessBlocker {
    pub code: String,
    pub scope: String,
    pub resource_id: Option<Uuid>,
    pub related_resource_id: Option<Uuid>,
    pub message: String,
    pub action: String,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct BackupMediaReadinessCounts {
    pub drives_total: i64,
    pub drives_evaluated: usize,
    pub cartridges_total: i64,
    pub cartridges_evaluated: usize,
    pub pairs_evaluated: usize,
    pub candidates_matched: usize,
    pub candidates_returned: usize,
    pub blockers_matched: usize,
    pub blockers_returned: usize,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct BackupMediaReadinessLimits {
    pub drives: usize,
    pub cartridges: usize,
    pub pairs: usize,
    pub candidates: usize,
    pub blockers: usize,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct BackupMediaReadinessTruncation {
    pub drives: bool,
    pub cartridges: bool,
    pub pairs: bool,
    pub candidates: bool,
    pub blockers: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct BackupMediaReadiness {
    pub state: String,
    pub profile_id: Uuid,
    pub backup_request_id: Option<Uuid>,
    pub candidates: Vec<BackupMediaReadinessCandidate>,
    pub recommended_candidate: Option<BackupMediaReadinessCandidate>,
    pub blockers: Vec<BackupMediaReadinessBlocker>,
    pub counts: BackupMediaReadinessCounts,
    pub limits: BackupMediaReadinessLimits,
    pub truncated: BackupMediaReadinessTruncation,
}

#[derive(Clone, Debug)]
pub enum BackupMediaReadinessResult {
    Readiness(Box<BackupMediaReadiness>),
    NotFound,
}

#[derive(Clone, Debug)]
pub enum CancelSingleTapeDataRunResult {
    Cancelled(Box<SingleTapeDataRunRecord>),
    CancellationRequested(Box<SingleTapeDataRunRecord>),
    NotFound,
    Terminal(Box<SingleTapeDataRunRecord>),
}

#[derive(Clone, Debug)]
pub enum ClaimSingleTapeDataRunResult {
    Claimed(Box<ClaimedSingleTapeDataRun>),
    Blocked { id: Uuid, reason: String },
    Empty,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SingleTapeDataPhase {
    Inventorying,
    Writing,
    Written,
    Verifying,
    Restoring,
    Comparing,
}

impl SingleTapeDataPhase {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Inventorying => "inventorying",
            Self::Writing => "writing",
            Self::Written => "written",
            Self::Verifying => "verifying",
            Self::Restoring => "restoring",
            Self::Comparing => "comparing",
        }
    }

    const fn allowed_previous(self) -> &'static [&'static str] {
        match self {
            Self::Inventorying => &["preparing"],
            Self::Writing => &["preparing", "inventorying", "waiting_for_media"],
            Self::Written => &["writing"],
            Self::Verifying => &["written"],
            Self::Restoring => &["verifying"],
            Self::Comparing => &["restoring"],
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SingleTapeDataTerminalState {
    Failed,
    Blocked,
    Interrupted,
    Cancelled,
}

impl SingleTapeDataTerminalState {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Failed => "failed",
            Self::Blocked => "blocked",
            Self::Interrupted => "interrupted",
            Self::Cancelled => "cancelled",
        }
    }
}

#[derive(Clone, Debug)]
pub struct SingleTapePassEvidence {
    pub engine_operation_id: String,
    pub engine_volume_name: String,
    pub engine_record_id: String,
    pub first_record: String,
    pub last_record: Option<String>,
    pub logical_bytes: u64,
    pub encoded_bytes: u64,
    pub file_count: u64,
    pub coverage: Value,
    pub full_readback_evidence: Value,
    pub restore_test_evidence: Value,
    pub result: Value,
}

#[derive(Clone, Debug)]
struct FinalizedBackupVolume {
    run_volume_id: Uuid,
    volume_order: i32,
    cartridge_id: Uuid,
    engine_volume_name: String,
    engine_media_id: Option<i64>,
    archive_volume_id: Option<Uuid>,
    header_sha256: Option<String>,
    index_sha256: Option<String>,
    tape_file_count: Option<i32>,
    first_record: String,
    last_record: Option<String>,
    encoded_bytes: i64,
    engine_record_id: String,
}

fn validated_backup_volume_evidence(
    run_volumes: &[DataRunVolumeRecord],
    engine_write_metadata: &Value,
    evidence: &SingleTapePassEvidence,
) -> std::result::Result<Vec<FinalizedBackupVolume>, String> {
    if run_volumes.is_empty() {
        return Err("the backup has no ordered archive volumes".to_owned());
    }
    if run_volumes
        .iter()
        .enumerate()
        .any(|(index, volume)| volume.volume_order != i32::try_from(index + 1).unwrap_or(i32::MAX))
    {
        return Err("archive volume order is incomplete or non-contiguous".to_owned());
    }
    if run_volumes.iter().any(|volume| {
        volume.media_write_started_at.is_none()
            || matches!(
                volume.state.as_str(),
                "authorized" | "write_unverified" | "failed"
            )
    }) {
        return Err(
            "one or more archive volumes lack a durable successful write boundary".to_owned(),
        );
    }

    if engine_write_metadata
        .get("archive_codec")
        .and_then(Value::as_str)
        == Some("dar")
    {
        let catalog_volumes = engine_write_metadata
            .get("volumes")
            .and_then(Value::as_array)
            .ok_or_else(|| "native archive evidence has no ordered volume list".to_owned())?;
        if catalog_volumes.len() != run_volumes.len() {
            return Err(format!(
                "native archive evidence contains {} volumes but TapeScale authorized {}",
                catalog_volumes.len(),
                run_volumes.len()
            ));
        }
        let mut finalized = Vec::with_capacity(run_volumes.len());
        for (index, (run_volume, native_volume)) in
            run_volumes.iter().zip(catalog_volumes.iter()).enumerate()
        {
            let ordinal = native_volume
                .get("volume_order")
                .and_then(Value::as_i64)
                .and_then(|value| i32::try_from(value).ok())
                .filter(|value| *value == run_volume.volume_order)
                .ok_or_else(|| {
                    format!("native archive volume {} has an invalid order", index + 1)
                })?;
            let volume_name = native_volume
                .get("volume_name")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty() && !value.chars().any(char::is_control))
                .ok_or_else(|| format!("native archive volume {ordinal} has no identity"))?;
            let archive_volume_id = native_volume
                .get("archive_volume_id")
                .and_then(Value::as_str)
                .and_then(|value| Uuid::parse_str(value).ok())
                .filter(|value| !value.is_nil())
                .ok_or_else(|| format!("native archive volume {ordinal} has no volume UUID"))?;
            let digest = |key: &str| {
                native_volume
                    .get(key)
                    .and_then(Value::as_str)
                    .filter(|value| {
                        value.len() == 64
                            && value
                                .bytes()
                                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
                    })
                    .map(ToOwned::to_owned)
            };
            let header_sha256 = digest("header_sha256").ok_or_else(|| {
                format!("native archive volume {ordinal} has no valid header digest")
            })?;
            let index_sha256 = digest("index_sha256").ok_or_else(|| {
                format!("native archive volume {ordinal} has no valid index digest")
            })?;
            let encoded_bytes = native_volume
                .get("encoded_bytes")
                .and_then(Value::as_u64)
                .and_then(|value| i64::try_from(value).ok())
                .filter(|value| *value > 0)
                .ok_or_else(|| format!("native archive volume {ordinal} has no byte count"))?;
            let tape_file_count = native_volume
                .get("tape_file_count")
                .and_then(Value::as_i64)
                .and_then(|value| i32::try_from(value).ok())
                .filter(|value| *value >= 6)
                .ok_or_else(|| format!("native archive volume {ordinal} has no tape-file count"))?;
            let string = |key: &str| {
                native_volume
                    .get(key)
                    .and_then(Value::as_str)
                    .filter(|value| !value.is_empty() && !value.chars().any(char::is_control))
                    .map(ToOwned::to_owned)
            };
            let first_record = string("first_record")
                .ok_or_else(|| format!("native archive volume {ordinal} has no first record"))?;
            let last_record = string("last_record")
                .ok_or_else(|| format!("native archive volume {ordinal} has no last record"))?;
            let engine_record_id = string("engine_record_id")
                .ok_or_else(|| format!("native archive volume {ordinal} has no record identity"))?;
            if run_volume.state != "verified"
                || run_volume.engine_volume_name.as_deref() != Some(volume_name)
                || run_volume.archive_volume_id != Some(archive_volume_id)
                || run_volume.header_sha256.as_deref() != Some(&header_sha256)
                || run_volume.index_sha256.as_deref() != Some(&index_sha256)
                || run_volume.tape_file_count != Some(tape_file_count)
                || run_volume.encoded_bytes != Some(encoded_bytes)
                || run_volume.first_record.as_deref() != Some(&first_record)
                || run_volume.last_record.as_deref() != Some(&last_record)
            {
                return Err(format!(
                    "native archive volume {ordinal} does not match its verified physical ledger"
                ));
            }
            finalized.push(FinalizedBackupVolume {
                run_volume_id: run_volume.id,
                volume_order: ordinal,
                cartridge_id: run_volume.cartridge_id,
                engine_volume_name: volume_name.to_owned(),
                engine_media_id: None,
                archive_volume_id: Some(archive_volume_id),
                header_sha256: Some(header_sha256),
                index_sha256: Some(index_sha256),
                tape_file_count: Some(tape_file_count),
                first_record,
                last_record: Some(last_record),
                encoded_bytes,
                engine_record_id,
            });
        }
        let total_encoded = finalized.iter().try_fold(0_i64, |total, volume| {
            total.checked_add(volume.encoded_bytes)
        });
        if total_encoded != i64::try_from(evidence.encoded_bytes).ok() {
            return Err(
                "native archive bytes do not match the retained backup evidence".to_owned(),
            );
        }
        let first = finalized.first().expect("native volume list is non-empty");
        let last = finalized.last().expect("native volume list is non-empty");
        if evidence.engine_volume_name != first.engine_volume_name
            || evidence.engine_record_id != first.engine_record_id
            || evidence.first_record != first.first_record
            || evidence.last_record != last.last_record
        {
            return Err(
                "summary evidence does not match the ordered native volume chain".to_owned(),
            );
        }
        return Ok(finalized);
    }

    let Some(catalog_volumes) = engine_write_metadata
        .get("volumes")
        .and_then(Value::as_array)
    else {
        // Compatibility for pre-spanning, single-volume evidence retained by
        // older test fixtures and installations upgraded in place.
        if run_volumes.len() != 1 {
            return Err(
                "multi-volume engine evidence is missing its ordered volume list".to_owned(),
            );
        }
        let run_volume = &run_volumes[0];
        if run_volume.engine_volume_name.as_deref() != Some(&evidence.engine_volume_name) {
            return Err("the engine volume does not match the authorized first tape".to_owned());
        }
        let engine_media_id = evidence
            .engine_record_id
            .strip_prefix("bacula-media:")
            .and_then(|value| value.split(':').next())
            .and_then(|value| value.parse::<i64>().ok())
            .filter(|value| *value > 0)
            .ok_or_else(|| "the Bacula MediaId is invalid".to_owned())?;
        return Ok(vec![FinalizedBackupVolume {
            run_volume_id: run_volume.id,
            volume_order: 1,
            cartridge_id: run_volume.cartridge_id,
            engine_volume_name: evidence.engine_volume_name.clone(),
            engine_media_id: Some(engine_media_id),
            archive_volume_id: None,
            header_sha256: None,
            index_sha256: None,
            tape_file_count: None,
            first_record: evidence.first_record.clone(),
            last_record: evidence.last_record.clone(),
            encoded_bytes: i64::try_from(evidence.encoded_bytes)
                .map_err(|_| "encoded byte count exceeds the catalog range".to_owned())?,
            engine_record_id: evidence.engine_record_id.clone(),
        }]);
    };
    if catalog_volumes.len() != run_volumes.len() {
        return Err(format!(
            "Bacula reported {} archive volumes but TapeScale authorized {}",
            catalog_volumes.len(),
            run_volumes.len()
        ));
    }
    let segments = engine_write_metadata
        .get("segments")
        .and_then(Value::as_array)
        .ok_or_else(|| "multi-volume engine evidence is missing JobMedia segments".to_owned())?;
    let backup_job_id = evidence
        .engine_operation_id
        .strip_prefix("bacula-job:")
        .filter(|value| !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()))
        .ok_or_else(|| "the Bacula backup operation identity is invalid".to_owned())?;
    let mut finalized = Vec::with_capacity(run_volumes.len());
    for (index, (run_volume, catalog_volume)) in
        run_volumes.iter().zip(catalog_volumes.iter()).enumerate()
    {
        let volume_name = catalog_volume
            .get("volume_name")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty() && !value.chars().any(char::is_control))
            .ok_or_else(|| format!("archive volume {} has no valid engine label", index + 1))?;
        if run_volume.engine_volume_name.as_deref() != Some(volume_name) {
            return Err(format!(
                "archive volume {} does not match its authorized engine label",
                index + 1
            ));
        }
        let engine_media_id = catalog_volume
            .get("media_id")
            .and_then(Value::as_u64)
            .and_then(|value| i64::try_from(value).ok())
            .filter(|value| *value > 0)
            .ok_or_else(|| format!("archive volume {} has no valid Bacula MediaId", index + 1))?;
        let encoded_bytes = catalog_volume
            .get("volume_bytes")
            .and_then(Value::as_u64)
            .and_then(|value| i64::try_from(value).ok())
            .ok_or_else(|| format!("archive volume {} has an invalid byte count", index + 1))?;
        let volume_segments = segments
            .iter()
            .filter(|segment| {
                segment.get("volume_name").and_then(Value::as_str) == Some(volume_name)
            })
            .collect::<Vec<_>>();
        let first_segment = volume_segments
            .first()
            .ok_or_else(|| format!("archive volume {} has no JobMedia segment", index + 1))?;
        let last_segment = volume_segments
            .last()
            .expect("the first segment established a non-empty list");
        let coordinate = |segment: &Value, file_key: &str, block_key: &str| {
            let file = segment.get(file_key).and_then(Value::as_u64)?;
            let block = segment.get(block_key).and_then(Value::as_u64)?;
            Some(format!("file={file}:block={block}"))
        };
        let first_record = coordinate(first_segment, "start_file", "start_block")
            .ok_or_else(|| format!("archive volume {} has invalid start coordinates", index + 1))?;
        let last_record = coordinate(last_segment, "end_file", "end_block")
            .ok_or_else(|| format!("archive volume {} has invalid end coordinates", index + 1))?;
        finalized.push(FinalizedBackupVolume {
            run_volume_id: run_volume.id,
            volume_order: run_volume.volume_order,
            cartridge_id: run_volume.cartridge_id,
            engine_volume_name: volume_name.to_owned(),
            engine_media_id: Some(engine_media_id),
            archive_volume_id: None,
            header_sha256: None,
            index_sha256: None,
            tape_file_count: None,
            first_record,
            last_record: Some(last_record),
            encoded_bytes,
            engine_record_id: format!("bacula-media:{engine_media_id}:job:{backup_job_id}"),
        });
    }
    let total_encoded = finalized.iter().try_fold(0_i64, |total, volume| {
        total.checked_add(volume.encoded_bytes)
    });
    if total_encoded != i64::try_from(evidence.encoded_bytes).ok() {
        return Err("ordered archive bytes do not match the retained backup evidence".to_owned());
    }
    let first = finalized.first().expect("the volume list is non-empty");
    let last = finalized.last().expect("the volume list is non-empty");
    if evidence.engine_volume_name != first.engine_volume_name
        || evidence.engine_record_id != first.engine_record_id
        || evidence.first_record != first.first_record
        || evidence.last_record != last.last_record
    {
        return Err("summary evidence does not match the ordered Bacula volume chain".to_owned());
    }
    Ok(finalized)
}

fn validate_catalog_written_volume_chain(
    run_volumes: &[DataRunVolumeRecord],
    catalog_volume_names: &[String],
) -> std::result::Result<(), String> {
    if run_volumes.is_empty() || run_volumes.len() != catalog_volume_names.len() {
        return Err(
            "the catalog-proven volume count does not match the authorized archive".to_owned(),
        );
    }
    for (index, (volume, catalog_name)) in run_volumes
        .iter()
        .zip(catalog_volume_names.iter())
        .enumerate()
    {
        let expected_order = i32::try_from(index + 1).unwrap_or(i32::MAX);
        if volume.volume_order != expected_order
            || volume.media_write_started_at.is_none()
            || !matches!(volume.state.as_str(), "write_started" | "written")
            || volume.engine_volume_name.as_deref() != Some(catalog_name.as_str())
        {
            return Err(format!(
                "archive volume {} does not match the strict completed-backup catalog proof",
                index + 1
            ));
        }
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FinalizeSingleTapeDataResult {
    Passed {
        recovery_point_id: Uuid,
        volume_record_id: Uuid,
    },
    Rejected(String),
    FencedOut,
}

impl QualificationTerminalState {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::Blocked => "blocked",
            Self::Interrupted => "interrupted",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ClaimedDriveOperation {
    pub operation: DriveOperationRecord,
    pub lease_id: Uuid,
    pub fencing_token: i64,
    pub worker_id: Uuid,
}

#[derive(Clone, Debug)]
pub enum QueueDriveOperationResult {
    Queued(Box<DriveOperationRecord>),
    NotFound,
    Blocked(String),
}

#[derive(Clone, Debug)]
pub enum ClaimDriveOperationResult {
    Claimed(Box<ClaimedDriveOperation>),
    Blocked { id: Uuid, reason: String },
    Empty,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DriveOperationTerminalState {
    Succeeded,
    Failed,
    Blocked,
}

impl DriveOperationTerminalState {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Blocked => "blocked",
        }
    }
}

pub async fn connect(database_url: &str, timeout: Duration) -> Result<PgPool> {
    let pool = PgPoolOptions::new()
        .max_connections(12)
        .min_connections(1)
        .acquire_timeout(timeout)
        .connect(database_url)
        .await
        .context("failed to connect to PostgreSQL")?;

    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .context("failed to apply database migrations")?;

    Ok(pool)
}

pub async fn ready(pool: &PgPool) -> bool {
    sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(pool)
        .await
        .is_ok()
}

pub async fn acquire_worker_singleton(pool: &PgPool) -> Result<PoolConnection<Postgres>> {
    const WORKER_LOCK_ID: i64 = 0x5441_5045_574f_524b;
    let mut connection = pool
        .acquire()
        .await
        .context("failed to acquire the worker singleton connection")?;
    let acquired = sqlx::query_scalar::<_, bool>("SELECT pg_try_advisory_lock($1)")
        .bind(WORKER_LOCK_ID)
        .fetch_one(&mut *connection)
        .await
        .context("failed to acquire the worker singleton lock")?;
    anyhow::ensure!(
        acquired,
        "another TapeScale worker is already active for this database"
    );
    Ok(connection)
}

pub async fn release_worker_singleton(connection: &mut PoolConnection<Postgres>) -> Result<()> {
    const WORKER_LOCK_ID: i64 = 0x5441_5045_574f_524b;
    let released = sqlx::query_scalar::<_, bool>("SELECT pg_advisory_unlock($1)")
        .bind(WORKER_LOCK_ID)
        .fetch_one(&mut **connection)
        .await
        .context("failed to release the worker singleton lock")?;
    anyhow::ensure!(released, "the worker singleton lock was not held");
    Ok(())
}

pub async fn overview_counts(pool: &PgPool) -> Result<OverviewCounts, sqlx::Error> {
    sqlx::query_as(
        "WITH latest_job_runs AS (
            SELECT DISTINCT ON (run.job_id) run.*
            FROM job_runs run
            ORDER BY run.job_id, run.created_at DESC, run.id DESC
         )
         SELECT
            (SELECT count(*) FROM sources WHERE enabled) AS protected_sources,
            (SELECT count(*) FROM latest_job_runs
             WHERE state IN ('queued','preparing','inventorying','waiting_for_media','writing','written','verifying','restoring','comparing','blocked','interrupted')
               AND dismissed_at IS NULL
               AND finished_at IS NULL) AS active_jobs,
            ((SELECT count(*) FROM latest_job_runs
              WHERE state IN ('waiting_for_media','blocked','interrupted','failed')
                AND dismissed_at IS NULL
                AND (finished_at IS NULL OR finished_at >= now() - interval '7 days')) +
             (SELECT count(*) FROM movement_tasks
              WHERE state IN ('ready','departed','partially_confirmed','overdue','blocked')) +
             (SELECT count(*) FROM cartridges cartridge
              WHERE cartridge.identity_status IN ('mismatch', 'foreign')
                 OR cartridge.health_status IN (
                    'qualification_interrupted', 'qualification_failed',
                    'write_unverified', 'quarantined', 'failed'
                 )
                 OR (cartridge.identity_status = 'unknown' AND EXISTS (
                    SELECT 1 FROM volume_records volume
                    WHERE volume.cartridge_id = cartridge.id
                      AND volume.retired_at IS NULL
                 ))
                 OR (cartridge.confirmed_location_id IS NULL AND EXISTS (
                    SELECT 1 FROM volume_records volume
                    WHERE volume.cartridge_id = cartridge.id
                      AND volume.retired_at IS NULL AND volume.finalized
                 )))) AS required_actions",
    )
    .fetch_one(pool)
    .await
}

pub async fn list_required_actions(
    pool: &PgPool,
) -> Result<Vec<RequiredActionRecord>, sqlx::Error> {
    sqlx::query_as(
        "WITH latest_job_runs AS (
            SELECT DISTINCT ON (run.job_id) run.*
            FROM job_runs run
            ORDER BY run.job_id, run.created_at DESC, run.id DESC
         )
         SELECT action.id, action.title, action.detail, action.state,
                action.due_at, action.route
         FROM (
             SELECT movement.id::text AS id,
                    CASE movement.state
                        WHEN 'overdue' THEN 'Overdue tape movement'
                        WHEN 'blocked' THEN 'Blocked tape movement'
                        WHEN 'departed' THEN 'Confirm tape arrival'
                        WHEN 'partially_confirmed' THEN 'Complete partial tape delivery'
                        ELSE 'Tape movement ready'
                    END AS title,
                    concat_ws(' · ',
                        COALESCE(source.name, 'Unknown custody') || ' → ' || destination.name,
                        movement.external_id,
                        cardinality(movement.required_media_ids)::text || ' tape(s)') AS detail,
                    movement.state,
                    movement.due_at,
                    'movements/' || movement.id::text AS route,
                    movement.updated_at AS sort_at
             FROM movement_tasks movement
             LEFT JOIN locations source ON source.id = movement.source_location_id
             JOIN locations destination ON destination.id = movement.destination_location_id
             WHERE movement.state IN (
                 'ready', 'departed', 'partially_confirmed', 'overdue', 'blocked'
             )
             UNION ALL
             SELECT run.id::text,
                    CASE run.state
                        WHEN 'waiting_for_media' THEN 'Job is waiting for media'
                        WHEN 'interrupted' THEN 'Job was interrupted'
                        WHEN 'failed' THEN 'Job failed'
                        ELSE 'Job is blocked'
                    END,
                    concat_ws(' · ', job.external_id, run.failure_class),
                    run.state,
                    NULL::timestamptz,
                    CASE
                        WHEN request.id IS NOT NULL THEN 'jobs/' || request.id::text
                        ELSE 'jobs'
                    END,
                    COALESCE(run.finished_at, run.started_at, run.created_at)
             FROM latest_job_runs run
             JOIN jobs job ON job.id = run.job_id
             LEFT JOIN backup_requests request ON request.job_run_id = run.id
             WHERE run.state IN ('waiting_for_media', 'blocked', 'interrupted', 'failed')
               AND run.dismissed_at IS NULL
               AND (run.finished_at IS NULL OR run.finished_at >= now() - interval '7 days')
             UNION ALL
             SELECT 'media:' || cartridge.id::text,
                    CASE
                        WHEN cartridge.identity_status = 'mismatch'
                            THEN 'Resolve cartridge identity mismatch'
                        WHEN cartridge.identity_status = 'foreign'
                            THEN 'Review foreign cartridge'
                        WHEN cartridge.health_status IN (
                            'qualification_interrupted', 'qualification_failed', 'write_unverified',
                            'quarantined', 'failed'
                        ) THEN 'Review cartridge condition'
                        WHEN cartridge.identity_status = 'unknown'
                            THEN 'Review cartridge identity'
                        ELSE 'Confirm protected cartridge location'
                    END,
                    concat_ws(' · ',
                        cartridge.internal_label,
                        CASE
                            WHEN cartridge.identity_status IN ('mismatch', 'foreign')
                                THEN 'identity ' || cartridge.identity_status
                            WHEN cartridge.health_status IN (
                                'qualification_interrupted', 'qualification_failed', 'write_unverified',
                                'quarantined', 'failed'
                            ) THEN 'health ' || cartridge.health_status
                            WHEN cartridge.identity_status = 'unknown'
                                THEN 'identity unknown for recorded content'
                            ELSE 'finalized content has no confirmed location'
                        END),
                    CASE
                        WHEN cartridge.identity_status IN ('mismatch', 'foreign')
                          OR cartridge.health_status IN (
                            'qualification_interrupted', 'qualification_failed', 'write_unverified',
                            'quarantined', 'failed'
                          ) THEN 'blocked'
                        ELSE 'attention'
                    END,
                    NULL::timestamptz,
                    'tapes/' || cartridge.id::text,
                    cartridge.updated_at
             FROM cartridges cartridge
             WHERE cartridge.identity_status IN ('mismatch', 'foreign')
                OR cartridge.health_status IN (
                    'qualification_interrupted', 'qualification_failed',
                    'write_unverified', 'quarantined', 'failed'
                )
                OR (cartridge.identity_status = 'unknown' AND EXISTS (
                    SELECT 1 FROM volume_records volume
                    WHERE volume.cartridge_id = cartridge.id
                      AND volume.retired_at IS NULL
                ))
                OR (cartridge.confirmed_location_id IS NULL AND EXISTS (
                    SELECT 1 FROM volume_records volume
                    WHERE volume.cartridge_id = cartridge.id
                      AND volume.retired_at IS NULL AND volume.finalized
                ))
         ) action
         ORDER BY (action.state = 'overdue') DESC,
                  action.due_at NULLS LAST, action.sort_at DESC
         LIMIT 100",
    )
    .fetch_all(pool)
    .await
}

pub async fn list_sources(pool: &PgPool) -> Result<Vec<SourceRecord>, sqlx::Error> {
    sqlx::query_as(
        "SELECT s.id, s.dataset_name, s.source_type, s.logical_root,
                latest.representation, latest.recovery_time,
                latest.status AS recovery_status, latest.level AS recovery_level,
                (SELECT count(*) FROM recovery_points counted
                 WHERE counted.source_id = s.id AND counted.status = 'verified') AS verified_points
         FROM sources s
         LEFT JOIN LATERAL (
             SELECT rp.representation, rp.recovery_time, rp.status, rp.level
             FROM recovery_points rp
             WHERE rp.source_id = s.id
             ORDER BY rp.recovery_time DESC
             LIMIT 1
         ) latest ON true
         WHERE s.enabled
         ORDER BY s.dataset_name",
    )
    .fetch_all(pool)
    .await
}

const JOB_SELECT: &str = "SELECT j.id AS job_id, j.external_id, j.kind, j.priority,
            j.created_at AS job_created_at,
            COALESCE(p.name, data_profile.name,
                     CASE WHEN rehearsal.id IS NOT NULL THEN 'Restore run' END) AS policy_name,
            CASE WHEN data_profile.id IS NOT NULL OR rehearsal.id IS NOT NULL
                 THEN 'file' ELSE p.representation END AS representation,
            COALESCE(s.dataset_name, rehearsal_source.dataset_name) AS dataset_name,
            latest.id AS run_id,
            latest.state, latest.attempt, latest.correlation_id,
            latest.started_at, latest.finished_at, latest.failure_class
     FROM jobs j
     LEFT JOIN protection_policies p ON p.id = j.policy_id
     LEFT JOIN single_tape_data_profiles data_profile ON data_profile.job_id = j.id
     LEFT JOIN sources s ON s.id = COALESCE(p.source_id, data_profile.source_id)
     LEFT JOIN restore_rehearsals rehearsal ON rehearsal.job_id = j.id
     LEFT JOIN recovery_points rehearsal_point
       ON rehearsal_point.id = rehearsal.recovery_point_id
     LEFT JOIN sources rehearsal_source ON rehearsal_source.id = rehearsal_point.source_id
     LEFT JOIN LATERAL (
         SELECT jr.id, jr.state, jr.attempt, jr.correlation_id,
                jr.started_at, jr.finished_at, jr.failure_class, jr.created_at,
                jr.dismissed_at
         FROM job_runs jr
         WHERE jr.job_id = j.id
         ORDER BY jr.created_at DESC
         LIMIT 1
     ) latest ON true";

pub async fn list_jobs(pool: &PgPool) -> Result<Vec<JobRecord>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{JOB_SELECT}
         WHERE latest.dismissed_at IS NULL
         ORDER BY COALESCE(latest.created_at, j.created_at) DESC"
    ))
    .fetch_all(pool)
    .await
}

pub async fn get_job(pool: &PgPool, id: &str) -> Result<Option<JobRecord>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{JOB_SELECT}
         WHERE (j.external_id = $1 OR j.id::text = $1)
           AND latest.dismissed_at IS NULL"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await
}

pub async fn job_transitions(
    pool: &PgPool,
    run_id: Uuid,
) -> Result<Vec<JobTransitionRecord>, sqlx::Error> {
    sqlx::query_as(
        "SELECT occurred_at, from_state, to_state, reason, evidence, correlation_id
         FROM job_transitions WHERE run_id = $1 ORDER BY occurred_at",
    )
    .bind(run_id)
    .fetch_all(pool)
    .await
}

const MEDIA_SELECT: &str =
    "SELECT c.id, c.internal_label, c.barcode, c.media_generation, c.media_format,
            c.identity_status, c.health_status, c.worm, c.reserved_by,
            p.name AS pool_name, l.name AS location_name,
            (SELECT count(*) FROM holds h
             WHERE h.cartridge_id = c.id AND h.released_at IS NULL) AS active_holds,
            EXISTS (SELECT 1 FROM volume_records vr
                    WHERE vr.cartridge_id = c.id AND vr.retired_at IS NULL) AS has_content,
            c.created_at, c.updated_at
     FROM cartridges c
     LEFT JOIN media_pools p ON p.id = c.pool_id
     LEFT JOIN locations l ON l.id = c.confirmed_location_id";

pub async fn list_media(pool: &PgPool) -> Result<Vec<MediaRecord>, sqlx::Error> {
    sqlx::query_as(&format!("{MEDIA_SELECT} ORDER BY c.internal_label"))
        .fetch_all(pool)
        .await
}

/// Return the exact physical label expected for a cartridge.
///
/// A retained operational label wins. Otherwise the deterministic preparation
/// label is reconstructed from the cartridge UUID; callers must still prove it
/// by reading the loaded tape before any destructive action.
pub async fn media_on_tape_identity(
    pool: &PgPool,
    cartridge_id: Uuid,
) -> Result<Option<(String, String)>, sqlx::Error> {
    let record = sqlx::query_as::<_, (String, Option<String>, String)>(
        "SELECT internal_label, on_tape_identity, identity_status
           FROM cartridges
          WHERE id = $1",
    )
    .bind(cartridge_id)
    .fetch_optional(pool)
    .await?;
    Ok(
        record.map(|(internal_label, on_tape_identity, identity_status)| {
            let expected_identity = if identity_status == "reconciled" {
                on_tape_identity.unwrap_or_else(|| preparation_volume_identity(cartridge_id))
            } else {
                // The deterministic preparation identity is recoverable even if
                // the physical label write won the race with a lost DB commit.
                // The caller still has to read this exact value from the tape.
                preparation_volume_identity(cartridge_id)
            };
            (internal_label, expected_identity)
        }),
    )
}

pub async fn create_media(pool: &PgPool, media: &NewMedia) -> Result<MediaRecord, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let id = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO cartridges
            (internal_label, barcode, media_generation, media_format, worm,
             identity_status, health_status)
         VALUES ($1, $2, $3, $4, $5, 'unknown', 'unknown')
         RETURNING id",
    )
    .bind(&media.internal_label)
    .bind(&media.barcode)
    .bind(media.media_generation)
    .bind(&media.media_format)
    .bind(media.worm)
    .fetch_one(&mut *transaction)
    .await?;

    sqlx::query(
        "INSERT INTO audit_events
            (id, actor_label, action, object_type, object_id,
             requested, result, correlation_id)
         VALUES ($1, 'local-api', 'media.register', 'cartridge', $2,
                 $3, 'created', $4)",
    )
    .bind(Uuid::now_v7())
    .bind(id.to_string())
    .bind(json!({
        "internal_label": media.internal_label,
        "barcode": media.barcode,
        "media_generation": media.media_generation,
        "media_format": media.media_format,
        "worm": media.worm
    }))
    .bind(Uuid::now_v7())
    .execute(&mut *transaction)
    .await?;

    let record = sqlx::query_as(&format!("{MEDIA_SELECT} WHERE c.id = $1"))
        .bind(id)
        .fetch_one(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(record)
}

const DRIVE_SELECT: &str = "SELECT d.id, d.stable_id, d.vendor, d.model, d.serial, d.wwn,
                d.firmware, d.generation, d.observed_path, d.expected_path,
                d.reconciled, d.qualification_status, d.health,
                d.last_observed_at, c.stable_id AS changer_stable_id
         FROM drives d
         LEFT JOIN changers c ON c.id = d.changer_id";

pub async fn list_drives(pool: &PgPool) -> Result<Vec<DriveRecord>, sqlx::Error> {
    sqlx::query_as(&format!("{DRIVE_SELECT} ORDER BY d.stable_id"))
        .fetch_all(pool)
        .await
}

pub async fn record_drive_observation(
    pool: &PgPool,
    observation: &SasDriveObservation,
) -> Result<DriveRecord, sqlx::Error> {
    let mut transaction = pool.begin().await?;

    sqlx::query(
        "UPDATE drives
         SET reconciled = false,
             qualification_status = 'detected_unqualified',
             health = health || jsonb_build_object(
                 'present', false,
                 'accessible', false,
                 'status', 'identity_replaced',
                 'detail', 'A different stable identity was observed at this device path',
                 'observed_at', $1::timestamptz),
             last_observed_at = $1
         WHERE observed_path = $2 AND stable_id <> $3",
    )
    .bind(observation.observed_at)
    .bind(&observation.observed_path)
    .bind(&observation.stable_id)
    .execute(&mut *transaction)
    .await?;

    let health = observation.health();
    let id = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO drives
            (stable_id, vendor, model, serial, wwn, firmware, generation,
             observed_path, reconciled, qualification_status, health, last_observed_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7,
                 $8, false, 'detected_unqualified', $9, $10)
         ON CONFLICT (stable_id) DO UPDATE SET
             vendor = EXCLUDED.vendor,
             model = EXCLUDED.model,
             serial = EXCLUDED.serial,
             wwn = EXCLUDED.wwn,
             firmware = EXCLUDED.firmware,
             generation = COALESCE(EXCLUDED.generation, drives.generation),
             observed_path = EXCLUDED.observed_path,
             reconciled = drives.reconciled
                 AND drives.expected_path = EXCLUDED.observed_path
                 AND drives.vendor IS NOT DISTINCT FROM EXCLUDED.vendor
                 AND drives.model IS NOT DISTINCT FROM EXCLUDED.model
                 AND drives.firmware IS NOT DISTINCT FROM EXCLUDED.firmware
                 AND $11
                 AND NOT $12
                 AND $14
                 AND (($13 AND $15) OR (
                     EXCLUDED.health->>'status' IN ('io_in_flight', 'status_timeout', 'status_error')
                     AND (EXISTS (
                         SELECT 1 FROM single_tape_data_runs run
                         JOIN single_tape_data_media_requests request
                           ON request.single_tape_data_run_id = run.id
                         WHERE run.drive_id = drives.id AND run.state = 'running'
                           AND request.phase = 'backup_write'
                           AND request.state IN ('pending', 'authorized')
                     ) OR EXISTS (
                         SELECT 1 FROM native_restores nr
                          WHERE nr.drive_id = drives.id AND nr.state = 'waiting_for_media'
                     ))
                 )),
             qualification_status = CASE
                 WHEN drives.vendor IS DISTINCT FROM EXCLUDED.vendor
                   OR drives.model IS DISTINCT FROM EXCLUDED.model
                   OR drives.firmware IS DISTINCT FROM EXCLUDED.firmware
                   OR NOT $11
                   OR $12
                 THEN 'detected_unqualified'
                 ELSE drives.qualification_status
             END,
             health = EXCLUDED.health || CASE
                 WHEN drives.health->>'medium_loaded' = 'true'
                  AND EXCLUDED.health->>'medium_loaded' = 'true'
                  AND drives.last_observed_at >= EXCLUDED.last_observed_at - interval '2 minutes'
                  AND drives.observed_path IS NOT DISTINCT FROM EXCLUDED.observed_path
                  AND drives.health->'device_major' = EXCLUDED.health->'device_major'
                  AND drives.health->'device_minor' = EXCLUDED.health->'device_minor'
                  AND drives.health->'loaded_media_generation'
                      IS NOT DISTINCT FROM EXCLUDED.health->'loaded_media_generation'
                 THEN jsonb_build_object(
                     'loaded_tape_volume_name', drives.health->'loaded_tape_volume_name',
                     'loaded_tape_identity_status', drives.health->'loaded_tape_identity_status',
                     'loaded_tape_identity_verified', drives.health->'loaded_tape_identity_verified',
                     'loaded_tape_identity_observed_at', drives.health->'loaded_tape_identity_observed_at',
                     'loaded_cartridge_id', drives.health->'loaded_cartridge_id',
                     'loaded_cartridge_label', drives.health->'loaded_cartridge_label',
                     'loaded_tape_probe_detail', drives.health->'loaded_tape_probe_detail')
                 ELSE '{}'::jsonb
             END,
             last_observed_at = EXCLUDED.last_observed_at
         RETURNING id",
    )
    .bind(&observation.stable_id)
    .bind(&observation.vendor)
    .bind(&observation.model)
    .bind(&observation.serial)
    .bind(&observation.wwn)
    .bind(&observation.firmware)
    .bind(observation.generation)
    .bind(&observation.observed_path)
    .bind(health)
    .bind(observation.observed_at)
    .bind(observation.identity_verified)
    .bind(observation.identity_conflict)
    .bind(observation.accessible)
    .bind(observation.immediate_mode == Some(false))
    .bind(observation.in_flight == Some(0))
    .fetch_one(&mut *transaction)
    .await?;

    let record = sqlx::query_as(&format!("{DRIVE_SELECT} WHERE d.id = $1"))
        .bind(id)
        .fetch_one(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(record)
}

/// Invalidate a now-stale preparation record before a write, or forget a
/// successfully unloaded cartridge even if it is replaced between samples.
/// Both operations retain the drive's hardware binding.
async fn clear_data_run_tape_identity(
    transaction: &mut Transaction<'_, Postgres>,
    run: &SingleTapeDataRunRecord,
    unloaded: bool,
) -> Result<bool, sqlx::Error> {
    let status = if unloaded {
        json!({
            "ready": null, "medium_loaded": null, "at_bot": null,
            "loaded_media_generation": null, "raw_mt_status": null,
            "status": "waiting_for_media",
            "status_detail": "Previous tape unloaded. Waiting for the next prepared tape."
        })
    } else {
        json!({})
    };
    let cleared = sqlx::query(
        "UPDATE drives SET health = (health - ARRAY[
             'loaded_tape_volume_name', 'loaded_tape_identity_status',
             'loaded_tape_identity_verified', 'loaded_tape_identity_observed_at',
             'loaded_cartridge_id', 'loaded_cartridge_label', 'loaded_tape_probe_detail'
         ]) || $4::jsonb
         WHERE id = $1 AND stable_id = $2 AND observed_path = $3",
    )
    .bind(run.drive_id)
    .bind(&run.expected_stable_id)
    .bind(&run.expected_path)
    .bind(status)
    .execute(&mut **transaction)
    .await?;
    Ok(cleared.rows_affected() == 1)
}

/// Retain the native identity read from file zero on the currently loaded tape.
///
/// The worker calls this only while the drive is idle and after a closed TapeScale header
/// probe. Resolution is intentionally database-backed: an on-tape identity is
/// considered known only when it maps to exactly one registered cartridge through the exact
/// deterministic preparation UUID, the cartridge's current on-tape identity, or an ordered
/// archive-volume record. A normal drive observation clears these fields as soon as the kernel
/// reports no medium.
#[allow(clippy::too_many_arguments)]
pub async fn record_loaded_tape_identity(
    pool: &PgPool,
    drive_id: Uuid,
    expected_stable_id: &str,
    expected_path: &str,
    volume_name: Option<&str>,
    probe_succeeded: bool,
    detail: Option<&str>,
    observed_at: DateTime<Utc>,
) -> Result<LoadedTapeIdentityResolution, sqlx::Error> {
    let valid_volume_name = volume_name.is_none_or(|name| {
        !name.is_empty()
            && name.len() <= 127
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    });
    let probe_succeeded = probe_succeeded && valid_volume_name;
    let volume_name = valid_volume_name.then_some(volume_name).flatten();
    let mut transaction = pool.begin().await?;
    let matches = if let Some(volume_name) = volume_name {
        let preparation_cartridge_id = preparation_identity_cartridge_id(volume_name);
        sqlx::query_as::<_, (Uuid, String)>(
            "SELECT DISTINCT cartridge.id, cartridge.internal_label
               FROM cartridges cartridge
               LEFT JOIN single_tape_data_run_volumes archive_volume
                 ON archive_volume.cartridge_id = cartridge.id
              WHERE cartridge.on_tape_identity = $1
                 OR archive_volume.engine_volume_name = $1
                 OR cartridge.id = $2
              ORDER BY cartridge.internal_label, cartridge.id
              LIMIT 2",
        )
        .bind(volume_name)
        .bind(preparation_cartridge_id)
        .fetch_all(&mut *transaction)
        .await?
    } else {
        Vec::new()
    };
    let resolution = match (probe_succeeded, volume_name, matches.as_slice()) {
        (false, _, _) => LoadedTapeIdentityResolution::ProbeFailed,
        (true, None, _) => LoadedTapeIdentityResolution::Unlabeled,
        (true, Some(volume_name), [(cartridge_id, cartridge_label)]) => {
            LoadedTapeIdentityResolution::Known(LoadedTapeIdentityMatch {
                cartridge_id: *cartridge_id,
                cartridge_label: cartridge_label.clone(),
                volume_name: volume_name.to_owned(),
            })
        }
        (true, Some(volume_name), []) => LoadedTapeIdentityResolution::Foreign {
            volume_name: volume_name.to_owned(),
        },
        (true, Some(volume_name), _) => LoadedTapeIdentityResolution::Ambiguous {
            volume_name: volume_name.to_owned(),
        },
    };
    let (status, verified, cartridge_id, cartridge_label) = match &resolution {
        LoadedTapeIdentityResolution::Known(identity) => (
            "known",
            true,
            Some(identity.cartridge_id),
            Some(identity.cartridge_label.as_str()),
        ),
        LoadedTapeIdentityResolution::Unlabeled => ("unlabeled", false, None, None),
        LoadedTapeIdentityResolution::Foreign { .. } => ("foreign", false, None, None),
        LoadedTapeIdentityResolution::Ambiguous { .. } => ("ambiguous", false, None, None),
        LoadedTapeIdentityResolution::ProbeFailed => ("probe_failed", false, None, None),
    };
    let updated = sqlx::query(
        "UPDATE drives
            SET health = health || jsonb_build_object(
                    'loaded_tape_volume_name', $1::text,
                    'loaded_tape_identity_status', $2::text,
                    'loaded_tape_identity_verified', $3::boolean,
                    'loaded_tape_identity_observed_at', $4::timestamptz,
                    'loaded_cartridge_id', $5::uuid,
                    'loaded_cartridge_label', $6::text,
                    'loaded_tape_probe_detail', $7::text)
          WHERE id = $8 AND stable_id = $9 AND observed_path = $10
            AND last_observed_at = $4
            AND health->>'present' = 'true'
            AND health->>'accessible' = 'true'
            AND health->>'ready' = 'true'
            AND health->>'medium_loaded' = 'true'
            AND health->>'identity_verified' = 'true'
            AND COALESCE(health->>'identity_conflict', 'false') <> 'true'
            AND COALESCE(health->>'position_lost', 'false') <> 'true'
            AND COALESCE(health->>'motion_position_uncertain', 'false') <> 'true'
            AND health->>'immediate_mode' = 'false'
            AND health->>'in_flight' = '0'",
    )
    .bind(volume_name)
    .bind(status)
    .bind(verified)
    .bind(observed_at)
    .bind(cartridge_id)
    .bind(cartridge_label)
    .bind(detail)
    .bind(drive_id)
    .bind(expected_stable_id)
    .bind(expected_path)
    .execute(&mut *transaction)
    .await?;
    if updated.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(LoadedTapeIdentityResolution::ProbeFailed);
    }
    transaction.commit().await?;
    Ok(resolution)
}

pub async fn mark_drive_missing(
    pool: &PgPool,
    missing: &MissingSasDrive,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE drives
         SET reconciled = false,
             health = (health - ARRAY[
                 'loaded_tape_volume_name', 'loaded_tape_identity_status',
                 'loaded_tape_identity_verified', 'loaded_tape_identity_observed_at',
                 'loaded_cartridge_id', 'loaded_cartridge_label',
                 'loaded_tape_probe_detail'
             ]) || jsonb_build_object(
                 'present', false,
                 'accessible', false,
                 'ready', NULL,
                 'medium_loaded', NULL,
                 'status', 'missing',
                 'detail', $1::text,
                 'observed_at', $2::timestamptz),
             last_observed_at = $2
         WHERE observed_path = $3",
    )
    .bind(&missing.reason)
    .bind(missing.observed_at)
    .bind(&missing.observed_path)
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}

pub async fn reconcile_drive(
    pool: &PgPool,
    id: Uuid,
    stable_id: &str,
) -> Result<ReconcileDriveResult, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let updated_id = sqlx::query_scalar::<_, Uuid>(
        "UPDATE drives
         SET reconciled = true, expected_path = observed_path
         WHERE id = $1 AND stable_id = $2
           AND observed_path IS NOT NULL
           AND health->>'present' = 'true'
           AND health->>'accessible' = 'true'
           AND health->>'identity_verified' = 'true'
           AND COALESCE(health->>'identity_conflict', 'false') <> 'true'
           AND COALESCE(health->>'motion_position_uncertain', 'false') <> 'true'
           AND health->>'immediate_mode' = 'false'
           AND health->>'in_flight' = '0'
           AND last_observed_at >= now() - interval '2 minutes'
         RETURNING id",
    )
    .bind(id)
    .bind(stable_id)
    .fetch_optional(&mut *transaction)
    .await?;

    let Some(updated_id) = updated_id else {
        let exists =
            sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM drives WHERE id = $1)")
                .bind(id)
                .fetch_one(&mut *transaction)
                .await?;
        transaction.rollback().await?;
        return Ok(if exists {
            ReconcileDriveResult::Blocked
        } else {
            ReconcileDriveResult::NotFound
        });
    };

    sqlx::query(
        "INSERT INTO audit_events
            (id, actor_label, action, object_type, object_id,
             requested, result, correlation_id)
         SELECT $1, 'local-api', 'drive.reconcile', 'drive', d.id::text,
                jsonb_build_object('stable_id', d.stable_id,
                                   'observed_path', d.observed_path),
                'reconciled', $2
         FROM drives d WHERE d.id = $3",
    )
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(updated_id)
    .execute(&mut *transaction)
    .await?;

    let record = sqlx::query_as(&format!("{DRIVE_SELECT} WHERE d.id = $1"))
        .bind(updated_id)
        .fetch_one(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(ReconcileDriveResult::Reconciled(Box::new(record)))
}

const DRIVE_OPERATION_SELECT: &str = "SELECT id, drive_id, expected_stable_id, expected_path,
            expected_vendor, expected_model, expected_serial, expected_wwn, expected_firmware,
            action, scratch_media_confirmed, state, requested_by_label,
            correlation_id, lease_id, fencing_token,
            attempt, result, created_at, started_at, finished_at
     FROM drive_operations";

pub async fn list_drive_operations(
    pool: &PgPool,
) -> Result<Vec<DriveOperationRecord>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{DRIVE_OPERATION_SELECT}
         WHERE state IN ('queued', 'running')
            OR id IN (SELECT id FROM drive_operations ORDER BY created_at DESC LIMIT 100)
         ORDER BY created_at DESC"
    ))
    .fetch_all(pool)
    .await
}

pub async fn running_drive_operation_paths(pool: &PgPool) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT DISTINCT expected_path FROM (
             SELECT expected_path FROM drive_operations WHERE state = 'running'
             UNION ALL
             SELECT expected_path FROM qualification_runs WHERE state = 'running'
             UNION ALL
             SELECT expected_path FROM single_tape_data_runs WHERE state = 'running'
         ) active_paths ORDER BY expected_path",
    )
    .fetch_all(pool)
    .await
}

pub async fn queue_drive_operation(
    pool: &PgPool,
    drive_id: Uuid,
    expected_stable_id: &str,
    action: SasMotionOperation,
    scratch_media_confirmed: bool,
) -> Result<QueueDriveOperationResult, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let drive = sqlx::query_as::<_, DriveRecord>(&format!(
        "{DRIVE_SELECT} WHERE d.id = $1 FOR UPDATE OF d"
    ))
    .bind(drive_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(drive) = drive else {
        transaction.rollback().await?;
        return Ok(QueueDriveOperationResult::NotFound);
    };

    if drive.stable_id != expected_stable_id {
        transaction.rollback().await?;
        return Ok(QueueDriveOperationResult::Blocked(
            "the requested stable identity does not match the current drive".to_owned(),
        ));
    }
    if !scratch_media_confirmed {
        transaction.rollback().await?;
        return Ok(QueueDriveOperationResult::Blocked(
            "lab tape motion requires explicit confirmation that the loaded cartridge is designated scratch media"
                .to_owned(),
        ));
    }
    if let Some(reason) = drive_motion_blocker(&drive) {
        transaction.rollback().await?;
        return Ok(QueueDriveOperationResult::Blocked(reason));
    }

    let busy = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(
             SELECT 1 FROM drive_operations
             WHERE drive_id = $1 AND state IN ('queued', 'running')
             UNION ALL
             SELECT 1 FROM qualification_runs
             WHERE drive_id = $1 AND state IN ('queued', 'running')
             UNION ALL
             SELECT 1 FROM single_tape_data_runs
             WHERE drive_id = $1 AND state IN ('queued', 'running')
             UNION ALL
             SELECT 1 FROM resource_leases
             WHERE resource_kind = 'drive' AND resource_id = $1::text
               AND released_at IS NULL AND expires_at > now()
         )",
    )
    .bind(drive_id)
    .fetch_one(&mut *transaction)
    .await?;
    if busy {
        transaction.rollback().await?;
        return Ok(QueueDriveOperationResult::Blocked(
            "the drive already has queued work or an active controller lease".to_owned(),
        ));
    }

    let expected_path = drive
        .observed_path
        .as_deref()
        .expect("the motion gate requires an observed path");
    let operation_id = Uuid::now_v7();
    let correlation_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO drive_operations
            (id, drive_id, expected_stable_id, expected_path,
             expected_vendor, expected_model, expected_serial, expected_wwn, expected_firmware,
             action, scratch_media_confirmed, requested_by_label, correlation_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, 'local-api', $12)",
    )
    .bind(operation_id)
    .bind(drive_id)
    .bind(expected_stable_id)
    .bind(expected_path)
    .bind(&drive.vendor)
    .bind(&drive.model)
    .bind(&drive.serial)
    .bind(&drive.wwn)
    .bind(&drive.firmware)
    .bind(action.as_str())
    .bind(scratch_media_confirmed)
    .bind(correlation_id)
    .execute(&mut *transaction)
    .await?;

    sqlx::query(
        "INSERT INTO audit_events
            (id, actor_label, action, object_type, object_id,
             requested, result, correlation_id)
         VALUES ($1, 'local-api', 'drive.motion.request', 'drive_operation', $2,
                 jsonb_build_object('drive_id', $3::uuid,
                                    'stable_id', $4::text,
                                    'path', $5::text,
                                    'action', $6::text,
                                    'scratch_media_confirmed', $7::boolean),
                 'queued', $8)",
    )
    .bind(Uuid::now_v7())
    .bind(operation_id.to_string())
    .bind(drive_id)
    .bind(expected_stable_id)
    .bind(expected_path)
    .bind(action.as_str())
    .bind(scratch_media_confirmed)
    .bind(correlation_id)
    .execute(&mut *transaction)
    .await?;

    let operation = sqlx::query_as(&format!("{DRIVE_OPERATION_SELECT} WHERE id = $1"))
        .bind(operation_id)
        .fetch_one(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(QueueDriveOperationResult::Queued(Box::new(operation)))
}

pub async fn block_queued_drive_operations(
    pool: &PgPool,
    reason: &str,
) -> Result<u64, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let queued = sqlx::query_as::<_, DriveOperationRecord>(&format!(
        "{DRIVE_OPERATION_SELECT} WHERE state = 'queued' FOR UPDATE"
    ))
    .fetch_all(&mut *transaction)
    .await?;
    for operation in &queued {
        sqlx::query(
            "UPDATE drive_operations
             SET state = 'blocked', started_at = now(), finished_at = now(),
                 result = jsonb_build_object('detail', $1::text)
             WHERE id = $2",
        )
        .bind(reason)
        .bind(operation.id)
        .execute(&mut *transaction)
        .await?;
        append_drive_operation_audit(
            &mut transaction,
            operation,
            "drive.motion.block",
            "blocked",
            json!({"detail": reason}),
        )
        .await?;
    }
    transaction.commit().await?;
    Ok(queued.len() as u64)
}

pub async fn recover_expired_drive_operations(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let expired = sqlx::query_as::<_, DriveOperationRecord>(
        "SELECT o.id, o.drive_id, o.expected_stable_id, o.expected_path,
                o.expected_vendor, o.expected_model, o.expected_serial,
                o.expected_wwn, o.expected_firmware,
                o.action, o.scratch_media_confirmed, o.state,
                o.requested_by_label, o.correlation_id,
                o.lease_id, o.fencing_token, o.attempt, o.result,
                o.created_at, o.started_at, o.finished_at
         FROM drive_operations o
         LEFT JOIN resource_leases l ON l.id = o.lease_id
         WHERE o.state = 'running'
           AND (l.id IS NULL OR l.released_at IS NOT NULL OR l.expires_at <= now())
         FOR UPDATE OF o",
    )
    .fetch_all(&mut *transaction)
    .await?;
    for operation in &expired {
        let detail = "the worker lease expired during tape motion; physical position requires reconciliation";
        sqlx::query(
            "UPDATE drive_operations
             SET state = 'blocked', finished_at = now(),
                 result = result || jsonb_build_object('detail', $1::text,
                                                       'position_uncertain', true)
             WHERE id = $2",
        )
        .bind(detail)
        .bind(operation.id)
        .execute(&mut *transaction)
        .await?;
        mark_drive_motion_uncertain(&mut transaction, operation.drive_id, detail).await?;
        if let Some(lease_id) = operation.lease_id {
            sqlx::query("SELECT id FROM resource_leases WHERE id = $1 FOR UPDATE")
                .bind(lease_id)
                .fetch_optional(&mut *transaction)
                .await?;
            sqlx::query(
                "UPDATE resource_leases SET released_at = now()
                 WHERE id = $1 AND released_at IS NULL",
            )
            .bind(lease_id)
            .execute(&mut *transaction)
            .await?;
        }
        append_drive_operation_audit(
            &mut transaction,
            operation,
            "drive.motion.lease_expired",
            "blocked",
            json!({"detail": detail, "position_uncertain": true}),
        )
        .await?;
    }
    transaction.commit().await?;
    Ok(expired.len() as u64)
}

pub async fn claim_next_drive_operation(
    pool: &PgPool,
    worker_id: Uuid,
) -> Result<ClaimDriveOperationResult, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let operation = sqlx::query_as::<_, DriveOperationRecord>(&format!(
        "{DRIVE_OPERATION_SELECT}
         WHERE state = 'queued'
           AND NOT EXISTS (
               SELECT 1 FROM resource_leases l
               WHERE l.resource_kind = 'drive'
                 AND l.resource_id = drive_operations.drive_id::text
                 AND l.released_at IS NULL AND l.expires_at > now())
           AND NOT EXISTS (
               SELECT 1 FROM qualification_runs q
               WHERE q.drive_id = drive_operations.drive_id
                 AND q.state IN ('queued', 'running'))
           AND NOT EXISTS (
               SELECT 1 FROM single_tape_data_runs data_run
               WHERE data_run.drive_id = drive_operations.drive_id
                 AND data_run.state IN ('queued', 'running'))
         ORDER BY created_at
         FOR UPDATE SKIP LOCKED LIMIT 1"
    ))
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(operation) = operation else {
        transaction.rollback().await?;
        return Ok(ClaimDriveOperationResult::Empty);
    };

    let drive = sqlx::query_as::<_, DriveRecord>(&format!(
        "{DRIVE_SELECT} WHERE d.id = $1 FOR UPDATE OF d"
    ))
    .bind(operation.drive_id)
    .fetch_one(&mut *transaction)
    .await?;
    let blocker = if !operation.scratch_media_confirmed {
        Some(
            "the persisted request does not confirm designated scratch media; execution is denied"
                .to_owned(),
        )
    } else if drive.stable_id != operation.expected_stable_id {
        Some("the observed stable identity changed after this request was queued".to_owned())
    } else if drive.observed_path.as_deref() != Some(operation.expected_path.as_str()) {
        Some("the observed device path changed after this request was queued".to_owned())
    } else if drive.vendor != operation.expected_vendor
        || drive.model != operation.expected_model
        || drive.serial != operation.expected_serial
        || drive.wwn != operation.expected_wwn
        || drive.firmware != operation.expected_firmware
    {
        Some(
            "drive model, serial, WWN, or firmware changed after this request was queued"
                .to_owned(),
        )
    } else {
        drive_motion_blocker(&drive)
    };
    if let Some(reason) = blocker {
        sqlx::query(
            "UPDATE drive_operations
             SET state = 'blocked', started_at = now(), finished_at = now(),
                 result = jsonb_build_object('detail', $1::text)
             WHERE id = $2",
        )
        .bind(&reason)
        .bind(operation.id)
        .execute(&mut *transaction)
        .await?;
        append_drive_operation_audit(
            &mut transaction,
            &operation,
            "drive.motion.block",
            "blocked",
            json!({"detail": reason}),
        )
        .await?;
        transaction.commit().await?;
        return Ok(ClaimDriveOperationResult::Blocked {
            id: operation.id,
            reason,
        });
    }

    sqlx::query(
        "UPDATE resource_leases SET released_at = now()
         WHERE resource_kind = 'drive' AND resource_id = $1::text
           AND released_at IS NULL AND expires_at <= now()",
    )
    .bind(operation.drive_id)
    .execute(&mut *transaction)
    .await?;
    let lease_id = Uuid::now_v7();
    let fencing_token = sqlx::query_scalar::<_, i64>(
        "INSERT INTO resource_leases
            (id, resource_kind, resource_id, owner_id, fencing_token, expires_at)
         VALUES ($1, 'drive', $2::text, $3, nextval('resource_fencing_token_seq'),
                 now() + interval '16 minutes')
         ON CONFLICT DO NOTHING
         RETURNING fencing_token",
    )
    .bind(lease_id)
    .bind(operation.drive_id)
    .bind(worker_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(fencing_token) = fencing_token else {
        transaction.rollback().await?;
        return Ok(ClaimDriveOperationResult::Empty);
    };

    sqlx::query(
        "UPDATE drive_operations
         SET state = 'running', lease_id = $1, fencing_token = $2,
             attempt = attempt + 1, started_at = now()
         WHERE id = $3 AND state = 'queued'",
    )
    .bind(lease_id)
    .bind(fencing_token)
    .bind(operation.id)
    .execute(&mut *transaction)
    .await?;
    append_drive_operation_audit(
        &mut transaction,
        &operation,
        "drive.motion.start",
        "running",
        json!({"lease_id": lease_id, "fencing_token": fencing_token}),
    )
    .await?;
    let operation = sqlx::query_as(&format!("{DRIVE_OPERATION_SELECT} WHERE id = $1"))
        .bind(operation.id)
        .fetch_one(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(ClaimDriveOperationResult::Claimed(Box::new(
        ClaimedDriveOperation {
            operation,
            lease_id,
            fencing_token,
            worker_id,
        },
    )))
}

pub async fn finish_drive_operation(
    pool: &PgPool,
    claim: &ClaimedDriveOperation,
    state: DriveOperationTerminalState,
    result: Value,
) -> Result<bool, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let updated = sqlx::query(
        "UPDATE drive_operations o
         SET state = $1, result = $2, finished_at = now()
         FROM resource_leases l
         WHERE o.id = $3 AND o.state = 'running'
           AND o.lease_id = $4 AND o.fencing_token = $5
           AND l.id = o.lease_id AND l.owner_id = $6
           AND l.fencing_token = o.fencing_token
           AND l.released_at IS NULL AND l.expires_at > now()",
    )
    .bind(state.as_str())
    .bind(&result)
    .bind(claim.operation.id)
    .bind(claim.lease_id)
    .bind(claim.fencing_token)
    .bind(claim.worker_id)
    .execute(&mut *transaction)
    .await?;
    if updated.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(false);
    }

    let released = sqlx::query(
        "UPDATE resource_leases SET released_at = now()
         WHERE id = $1 AND owner_id = $2 AND fencing_token = $3 AND released_at IS NULL",
    )
    .bind(claim.lease_id)
    .bind(claim.worker_id)
    .bind(claim.fencing_token)
    .execute(&mut *transaction)
    .await?;
    if released.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(false);
    }
    let position_uncertain = result
        .get("position_uncertain")
        .and_then(Value::as_bool)
        .unwrap_or(state != DriveOperationTerminalState::Succeeded);
    if position_uncertain {
        let detail = result
            .get("detail")
            .and_then(Value::as_str)
            .unwrap_or("tape motion did not complete with a verified postcondition");
        mark_drive_motion_uncertain(&mut transaction, claim.operation.drive_id, detail).await?;
    }
    append_drive_operation_audit(
        &mut transaction,
        &claim.operation,
        "drive.motion.finish",
        state.as_str(),
        result,
    )
    .await?;
    transaction.commit().await?;
    Ok(true)
}

pub async fn renew_drive_operation_lease(
    pool: &PgPool,
    claim: &ClaimedDriveOperation,
) -> Result<bool, sqlx::Error> {
    let renewed = sqlx::query(
        "UPDATE resource_leases l
         SET expires_at = now() + interval '16 minutes'
         FROM drive_operations o
         WHERE l.id = $1 AND l.owner_id = $2 AND l.fencing_token = $3
           AND l.released_at IS NULL AND l.expires_at > now()
           AND o.id = $4 AND o.state = 'running'
           AND o.lease_id = l.id AND o.fencing_token = l.fencing_token",
    )
    .bind(claim.lease_id)
    .bind(claim.worker_id)
    .bind(claim.fencing_token)
    .bind(claim.operation.id)
    .execute(pool)
    .await?;
    Ok(renewed.rows_affected() == 1)
}

fn drive_motion_blocker(drive: &DriveRecord) -> Option<String> {
    let health = &drive.health;
    if !drive.reconciled {
        return Some("the drive identity has not been reconciled".to_owned());
    }
    if drive.observed_path.is_none() || drive.observed_path != drive.expected_path {
        return Some("the current device path does not match the trusted path".to_owned());
    }
    if drive
        .last_observed_at
        .is_none_or(|time| time < Utc::now() - chrono::TimeDelta::minutes(2))
    {
        return Some("the latest drive observation is stale".to_owned());
    }
    for (key, detail) in [
        ("present", "the configured tape device is not present"),
        ("accessible", "the worker cannot access the tape device"),
        (
            "identity_verified",
            "the drive does not have a verified stable SCSI identity",
        ),
        ("ready", "the loaded tape drive is not ready"),
        ("medium_loaded", "no ready cartridge is loaded"),
    ] {
        if health.get(key).and_then(Value::as_bool) != Some(true) {
            return Some(detail.to_owned());
        }
    }
    if health.get("identity_conflict").and_then(Value::as_bool) == Some(true) {
        return Some("the stable identity is present at more than one configured path".to_owned());
    }
    if health
        .get("motion_position_uncertain")
        .and_then(Value::as_bool)
        == Some(true)
    {
        return Some("a prior tape-motion result still requires reconciliation".to_owned());
    }
    if health.get("immediate_mode").and_then(Value::as_bool) != Some(false) {
        return Some("kernel immediate tape motion is enabled or unknown".to_owned());
    }
    if health.get("in_flight").and_then(Value::as_u64) != Some(0) {
        return Some("the kernel reports outstanding or unknown tape I/O".to_owned());
    }
    None
}

async fn mark_drive_motion_uncertain(
    transaction: &mut Transaction<'_, Postgres>,
    drive_id: Uuid,
    detail: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE drives
         SET reconciled = false,
             last_observed_at = NULL,
             health = health || jsonb_build_object(
                 'ready', NULL,
                 'medium_loaded', NULL,
                 'at_bot', NULL,
                 'position_lost', NULL,
                 'status', 'motion_reconciliation_required',
                 'status_detail', $1::text,
                 'motion_position_uncertain', true,
                 'observed_at', now())
         WHERE id = $2",
    )
    .bind(detail)
    .bind(drive_id)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

async fn append_drive_operation_audit(
    transaction: &mut Transaction<'_, Postgres>,
    operation: &DriveOperationRecord,
    action: &str,
    result_label: &str,
    evidence: Value,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO audit_events
            (id, actor_label, action, object_type, object_id,
             requested, result, correlation_id)
         VALUES ($1, 'tapescale-worker', $2, 'drive_operation', $3,
                 jsonb_build_object('drive_id', $4::uuid,
                                    'stable_id', $5::text,
                                    'path', $6::text,
                                    'action', $7::text,
                                    'scratch_media_confirmed', $8::boolean,
                                    'evidence', $9::jsonb),
                 $10, $11)",
    )
    .bind(Uuid::now_v7())
    .bind(action)
    .bind(operation.id.to_string())
    .bind(operation.drive_id)
    .bind(&operation.expected_stable_id)
    .bind(&operation.expected_path)
    .bind(&operation.action)
    .bind(operation.scratch_media_confirmed)
    .bind(evidence)
    .bind(result_label)
    .bind(operation.correlation_id)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

const QUALIFICATION_RUN_SELECT: &str = "SELECT id, drive_id, cartridge_id,
            expected_stable_id, expected_path, expected_vendor, expected_model,
            expected_serial, expected_wwn, expected_firmware,
            expected_cartridge_label, expected_media_generation, expected_media_format,
            engine_name, engine_version, test_kind,
            scratch_media_confirmed, destructive_overwrite_confirmed,
            state, requested_by_label, correlation_id, lease_id, fencing_token,
            attempt, result, created_at, started_at, finished_at
     FROM qualification_runs";

const QUALIFICATION_CARTRIDGE_SELECT: &str = "SELECT c.id, c.internal_label,
            c.media_generation, c.media_format, c.identity_status, c.health_status,
            c.worm, c.pool_id, c.reserved_by,
            (SELECT count(*) FROM holds h
             WHERE h.cartridge_id = c.id AND h.released_at IS NULL) AS active_holds,
            EXISTS (SELECT 1 FROM volume_records vr
                    WHERE vr.cartridge_id = c.id AND vr.retired_at IS NULL) AS has_content
     FROM cartridges c";

pub async fn list_qualification_runs(
    pool: &PgPool,
) -> Result<Vec<QualificationRunRecord>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{QUALIFICATION_RUN_SELECT}
         WHERE state IN ('queued', 'running')
            OR id IN (SELECT id FROM qualification_runs ORDER BY created_at DESC LIMIT 100)
         ORDER BY created_at DESC"
    ))
    .fetch_all(pool)
    .await
}

pub async fn get_qualification_run(
    pool: &PgPool,
    id: Uuid,
) -> Result<Option<QualificationRunRecord>, sqlx::Error> {
    sqlx::query_as(&format!("{QUALIFICATION_RUN_SELECT} WHERE id = $1"))
        .bind(id)
        .fetch_optional(pool)
        .await
}

pub async fn qualification_events(
    pool: &PgPool,
    id: Uuid,
) -> Result<Vec<QualificationEventRecord>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, event_type, evidence, correlation_id, occurred_at
         FROM qualification_events
         WHERE qualification_run_id = $1 ORDER BY occurred_at, id",
    )
    .bind(id)
    .fetch_all(pool)
    .await
}

pub async fn running_qualification_paths(pool: &PgPool) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT DISTINCT expected_path FROM qualification_runs
         WHERE state = 'running' ORDER BY expected_path",
    )
    .fetch_all(pool)
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn queue_qualification_run(
    pool: &PgPool,
    drive_id: Uuid,
    expected_stable_id: &str,
    cartridge_id: Uuid,
    typed_cartridge_label: &str,
    scratch_media_confirmed: bool,
    destructive_overwrite_confirmed: bool,
) -> Result<QueueQualificationRunResult, sqlx::Error> {
    queue_qualification_run_inner(
        pool,
        drive_id,
        expected_stable_id,
        cartridge_id,
        typed_cartridge_label,
        scratch_media_confirmed,
        destructive_overwrite_confirmed,
        None,
        true,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn queue_qualification_run_idempotent(
    pool: &PgPool,
    drive_id: Uuid,
    expected_stable_id: &str,
    cartridge_id: Uuid,
    typed_cartridge_label: &str,
    scratch_media_confirmed: bool,
    destructive_overwrite_confirmed: bool,
    idempotency_key: &str,
    request_fingerprint: &str,
    creation_enabled: bool,
) -> Result<QueueQualificationRunResult, sqlx::Error> {
    queue_qualification_run_inner(
        pool,
        drive_id,
        expected_stable_id,
        cartridge_id,
        typed_cartridge_label,
        scratch_media_confirmed,
        destructive_overwrite_confirmed,
        Some((idempotency_key, request_fingerprint)),
        creation_enabled,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn queue_qualification_run_inner(
    pool: &PgPool,
    drive_id: Uuid,
    expected_stable_id: &str,
    cartridge_id: Uuid,
    typed_cartridge_label: &str,
    scratch_media_confirmed: bool,
    destructive_overwrite_confirmed: bool,
    idempotency: Option<(&str, &str)>,
    creation_enabled: bool,
) -> Result<QueueQualificationRunResult, sqlx::Error> {
    if let Some((key, fingerprint)) = idempotency {
        if key.is_empty()
            || key.len() > 256
            || key.chars().any(char::is_control)
            || fingerprint.len() != 64
            || !fingerprint
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        {
            return Ok(QueueQualificationRunResult::Blocked(
                "the qualification idempotency key or request fingerprint is invalid".to_owned(),
            ));
        }
    }
    let mut transaction = pool.begin().await?;
    if let Some((key, fingerprint)) = idempotency {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
            .bind(format!("tapescale:qualification:{key}"))
            .execute(&mut *transaction)
            .await?;
        let existing = sqlx::query_as::<_, (Uuid, String)>(
            "SELECT id, request_fingerprint
             FROM qualification_runs
             WHERE idempotency_key = $1
             FOR UPDATE",
        )
        .bind(key)
        .fetch_optional(&mut *transaction)
        .await?;
        if let Some((id, existing_fingerprint)) = existing {
            if existing_fingerprint != fingerprint {
                transaction.rollback().await?;
                return Ok(QueueQualificationRunResult::IdempotencyConflict);
            }
            let run = sqlx::query_as(&format!("{QUALIFICATION_RUN_SELECT} WHERE id = $1"))
                .bind(id)
                .fetch_one(&mut *transaction)
                .await?;
            transaction.commit().await?;
            return Ok(QueueQualificationRunResult::Existing(Box::new(run)));
        }
        if !creation_enabled {
            transaction.rollback().await?;
            return Ok(QueueQualificationRunResult::Blocked(
                "destructive lab tape qualification is disabled; existing requests remain available for idempotent replay"
                    .to_owned(),
            ));
        }
    }
    let drive = sqlx::query_as::<_, DriveRecord>(&format!(
        "{DRIVE_SELECT} WHERE d.id = $1 FOR UPDATE OF d"
    ))
    .bind(drive_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(drive) = drive else {
        transaction.rollback().await?;
        return Ok(QueueQualificationRunResult::NotFound);
    };
    let cartridge = sqlx::query_as::<_, QualificationCartridge>(&format!(
        "{QUALIFICATION_CARTRIDGE_SELECT} WHERE c.id = $1 FOR UPDATE OF c"
    ))
    .bind(cartridge_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(mut cartridge) = cartridge else {
        transaction.rollback().await?;
        return Ok(QueueQualificationRunResult::NotFound);
    };

    let correlation_id = Uuid::now_v7();
    let observed_media_generation = loaded_media_generation(&drive);
    let blocker = if drive.stable_id != expected_stable_id {
        Some("the requested stable identity does not match the current drive".to_owned())
    } else if !scratch_media_confirmed || !destructive_overwrite_confirmed {
        Some(
            "qualification requires explicit scratch-media and destructive-overwrite confirmations"
                .to_owned(),
        )
    } else if cartridge.internal_label != typed_cartridge_label {
        Some("the typed cartridge label does not exactly match the selected cartridge".to_owned())
    } else if let Some(reason) = drive_motion_blocker(&drive) {
        Some(reason)
    } else if detected_loaded_cartridge_id(&drive).is_some_and(|id| id != cartridge.id) {
        Some("the loaded tape belongs to a different registered cartridge".to_owned())
    } else if observed_media_generation.is_none() {
        Some(
            "the loaded tape did not report a recognized LTO generation; TapeScale will not guess media capacity for a destructive preparation"
                .to_owned(),
        )
    } else if drive
        .generation
        .and_then(drive_generation)
        .zip(media_format(observed_media_generation, None))
        .is_some_and(|(drive, media)| !can_write(drive, media))
    {
        Some(
            "the selected drive cannot write the physically observed LTO media generation"
                .to_owned(),
        )
    } else {
        qualification_cartridge_blocker(&cartridge, None)
    };
    if let Some(reason) = blocker {
        transaction.rollback().await?;
        return Ok(QueueQualificationRunResult::Blocked(reason));
    }

    // A blank/legacy scratch record is operator-supplied metadata.  At the
    // attended destructive boundary the loaded medium's kernel-reported
    // density is stronger evidence. Correct an eligible empty record here so
    // capacity planning can never treat a physical LTO-5 tape as LTO-6.
    let observed_media_generation = observed_media_generation.expect("validated above");
    let observed_format = format!("LTO-{observed_media_generation}");
    if cartridge.media_generation != Some(observed_media_generation)
        || cartridge.media_format.as_deref() != Some(observed_format.as_str())
    {
        let previous_generation = cartridge.media_generation;
        let previous_format = cartridge.media_format.clone();
        sqlx::query(
            "UPDATE cartridges
                SET media_generation = $1, media_format = $2, updated_at = now()
              WHERE id = $3",
        )
        .bind(observed_media_generation)
        .bind(&observed_format)
        .bind(cartridge.id)
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "INSERT INTO audit_events
                (id, actor_label, action, object_type, object_id,
                 requested, result, correlation_id)
             VALUES ($1, 'local-api', 'media.generation_observed', 'cartridge', $2,
                     $3, 'corrected_from_loaded_media', $4)",
        )
        .bind(Uuid::now_v7())
        .bind(cartridge.id.to_string())
        .bind(json!({
            "previous_media_generation": previous_generation,
            "previous_media_format": previous_format,
            "observed_media_generation": observed_media_generation,
            "observed_media_format": observed_format,
            "evidence_basis": "linux_mt_loaded_media_density"
        }))
        .bind(correlation_id)
        .execute(&mut *transaction)
        .await?;
        cartridge.media_generation = Some(observed_media_generation);
        cartridge.media_format = Some(observed_format);
    }

    let busy = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(
             SELECT 1 FROM drive_operations
             WHERE drive_id = $1 AND state IN ('queued', 'running')
             UNION ALL
             SELECT 1 FROM qualification_runs
             WHERE (drive_id = $1 OR cartridge_id = $2) AND state IN ('queued', 'running')
             UNION ALL
             SELECT 1 FROM single_tape_data_runs
             WHERE (drive_id = $1 OR cartridge_id = $2) AND state IN ('queued', 'running')
             UNION ALL
             SELECT 1 FROM resource_leases
             WHERE ((resource_kind = 'drive' AND resource_id = $1::text)
                 OR (resource_kind = 'media' AND resource_id = $2::text))
               AND released_at IS NULL AND expires_at > now()
         )",
    )
    .bind(drive_id)
    .bind(cartridge_id)
    .fetch_one(&mut *transaction)
    .await?;
    if busy {
        transaction.rollback().await?;
        return Ok(QueueQualificationRunResult::Blocked(
            "the drive or cartridge already has queued work or an active controller lease"
                .to_owned(),
        ));
    }

    let expected_path = drive
        .observed_path
        .as_deref()
        .expect("the qualification gate requires an observed path");
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO qualification_runs
            (id, drive_id, cartridge_id, expected_stable_id, expected_path,
             expected_vendor, expected_model, expected_serial, expected_wwn, expected_firmware,
             expected_cartridge_label, expected_media_generation, expected_media_format,
             scratch_media_confirmed, destructive_overwrite_confirmed,
             idempotency_key, request_fingerprint, requested_by_label, correlation_id, result)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10,
                 $11, $12, $13, $14, $15, $16, $17, 'local-api', $18, $19)",
    )
    .bind(id)
    .bind(drive_id)
    .bind(cartridge_id)
    .bind(expected_stable_id)
    .bind(expected_path)
    .bind(&drive.vendor)
    .bind(&drive.model)
    .bind(&drive.serial)
    .bind(&drive.wwn)
    .bind(&drive.firmware)
    .bind(&cartridge.internal_label)
    .bind(cartridge.media_generation)
    .bind(&cartridge.media_format)
    .bind(scratch_media_confirmed)
    .bind(destructive_overwrite_confirmed)
    .bind(idempotency.map(|(key, _)| key))
    .bind(idempotency.map(|(_, fingerprint)| fingerprint))
    .bind(correlation_id)
    .bind(json!({
        "expected_loaded_tape_volume_name": drive.health["loaded_tape_volume_name"]
    }))
    .execute(&mut *transaction)
    .await?;
    let reservation = format!("qualification:{id}");
    sqlx::query("UPDATE cartridges SET reserved_by = $1, updated_at = now() WHERE id = $2")
        .bind(&reservation)
        .bind(cartridge_id)
        .execute(&mut *transaction)
        .await?;
    append_qualification_event(
        &mut transaction,
        id,
        correlation_id,
        "queued",
        json!({
            "drive_id": drive_id,
            "stable_id": expected_stable_id,
            "path": expected_path,
            "cartridge_id": cartridge_id,
            "cartridge_label": cartridge.internal_label,
            "engine": "TapeScale Native",
            "engine_version": "1",
            "test_kind": "native_tape_test",
            "destructive": true
        }),
        "local-api",
    )
    .await?;
    let run = sqlx::query_as(&format!("{QUALIFICATION_RUN_SELECT} WHERE id = $1"))
        .bind(id)
        .fetch_one(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(QueueQualificationRunResult::Queued(Box::new(run)))
}

pub async fn recover_expired_qualification_runs(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let expired = sqlx::query_as::<_, QualificationRunRecord>(&format!(
        "{QUALIFICATION_RUN_SELECT}
         WHERE id IN (
             SELECT q.id FROM qualification_runs q
             LEFT JOIN resource_leases l ON l.id = q.lease_id
             WHERE q.state = 'running'
               AND (l.id IS NULL OR l.released_at IS NOT NULL OR l.expires_at <= now())
         ) FOR UPDATE"
    ))
    .fetch_all(&mut *transaction)
    .await?;
    let mut recovered = 0_u64;
    for run in &expired {
        let lease_expired = match run.lease_id {
            Some(lease_id) => sqlx::query_scalar::<_, bool>(
                "SELECT released_at IS NOT NULL OR expires_at <= now()
                 FROM resource_leases WHERE id = $1 FOR UPDATE",
            )
            .bind(lease_id)
            .fetch_optional(&mut *transaction)
            .await?
            .unwrap_or(true),
            None => true,
        };
        if !lease_expired {
            continue;
        }
        let detail =
            "the worker lease expired during destructive tape qualification; tape position and contents require reconciliation";
        sqlx::query(
            "UPDATE qualification_runs
             SET state = 'interrupted', finished_at = now(),
                 result = result || jsonb_build_object(
                     'detail', $1::text, 'position_uncertain', true)
             WHERE id = $2",
        )
        .bind(detail)
        .bind(run.id)
        .execute(&mut *transaction)
        .await?;
        release_qualification_resources(&mut transaction, run).await?;
        mark_drive_motion_uncertain(&mut transaction, run.drive_id, detail).await?;
        sqlx::query(
            "UPDATE cartridges
             SET on_tape_identity = NULL, identity_status = 'unknown',
                 health_status = 'qualification_interrupted', updated_at = now()
             WHERE id = $1",
        )
        .bind(run.cartridge_id)
        .execute(&mut *transaction)
        .await?;
        append_qualification_event(
            &mut transaction,
            run.id,
            run.correlation_id,
            "interrupted",
            json!({"detail": detail, "position_uncertain": true}),
            "tapescale-worker",
        )
        .await?;
        recovered += 1;
    }
    transaction.commit().await?;
    Ok(recovered)
}

pub async fn block_queued_qualification_runs(
    pool: &PgPool,
    reason: &str,
) -> Result<u64, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let queued = sqlx::query_as::<_, QualificationRunRecord>(&format!(
        "{QUALIFICATION_RUN_SELECT} WHERE state = 'queued' FOR UPDATE"
    ))
    .fetch_all(&mut *transaction)
    .await?;
    for run in &queued {
        sqlx::query(
            "UPDATE qualification_runs
             SET state = 'blocked', started_at = now(), finished_at = now(),
                 result = jsonb_build_object('detail', $1::text)
             WHERE id = $2",
        )
        .bind(reason)
        .bind(run.id)
        .execute(&mut *transaction)
        .await?;
        clear_qualification_reservation(&mut transaction, run).await?;
        append_qualification_event(
            &mut transaction,
            run.id,
            run.correlation_id,
            "blocked",
            json!({"detail": reason}),
            "tapescale-worker",
        )
        .await?;
    }
    transaction.commit().await?;
    Ok(queued.len() as u64)
}

pub async fn claim_next_qualification_run(
    pool: &PgPool,
    worker_id: Uuid,
) -> Result<ClaimQualificationRunResult, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let run = sqlx::query_as::<_, QualificationRunRecord>(&format!(
        "{QUALIFICATION_RUN_SELECT}
         WHERE state = 'queued'
           AND NOT EXISTS (
               SELECT 1 FROM resource_leases l
               WHERE ((l.resource_kind = 'drive'
                        AND l.resource_id = qualification_runs.drive_id::text)
                   OR (l.resource_kind = 'media'
                        AND l.resource_id = qualification_runs.cartridge_id::text))
                 AND l.released_at IS NULL AND l.expires_at > now())
           AND NOT EXISTS (
               SELECT 1 FROM single_tape_data_runs data_run
               WHERE (data_run.drive_id = qualification_runs.drive_id
                   OR data_run.cartridge_id = qualification_runs.cartridge_id)
                 AND data_run.state IN ('queued', 'running'))
         ORDER BY created_at FOR UPDATE SKIP LOCKED LIMIT 1"
    ))
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(run) = run else {
        transaction.rollback().await?;
        return Ok(ClaimQualificationRunResult::Empty);
    };
    let drive = sqlx::query_as::<_, DriveRecord>(&format!(
        "{DRIVE_SELECT} WHERE d.id = $1 FOR UPDATE OF d"
    ))
    .bind(run.drive_id)
    .fetch_one(&mut *transaction)
    .await?;
    let cartridge = sqlx::query_as::<_, QualificationCartridge>(&format!(
        "{QUALIFICATION_CARTRIDGE_SELECT} WHERE c.id = $1 FOR UPDATE OF c"
    ))
    .bind(run.cartridge_id)
    .fetch_one(&mut *transaction)
    .await?;
    let expected_reservation = format!("qualification:{}", run.id);
    let motion_waiting = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(
             SELECT 1 FROM drive_operations
             WHERE drive_id = $1 AND state IN ('queued', 'running')
             UNION ALL
             SELECT 1 FROM single_tape_data_runs
             WHERE (drive_id = $1 OR cartridge_id = $2)
               AND state IN ('queued', 'running'))",
    )
    .bind(run.drive_id)
    .bind(run.cartridge_id)
    .fetch_one(&mut *transaction)
    .await?;
    let blocker = if motion_waiting {
        Some("a tape-motion request is already queued for this drive".to_owned())
    } else {
        qualification_run_blocker(&run, &drive, &cartridge, &expected_reservation)
    };
    if let Some(reason) = blocker {
        sqlx::query(
            "UPDATE qualification_runs SET state = 'blocked', started_at = now(),
                    finished_at = now(), result = jsonb_build_object('detail', $1::text)
             WHERE id = $2",
        )
        .bind(&reason)
        .bind(run.id)
        .execute(&mut *transaction)
        .await?;
        clear_qualification_reservation(&mut transaction, &run).await?;
        append_qualification_event(
            &mut transaction,
            run.id,
            run.correlation_id,
            "blocked",
            json!({"detail": reason}),
            "tapescale-worker",
        )
        .await?;
        transaction.commit().await?;
        return Ok(ClaimQualificationRunResult::Blocked { id: run.id, reason });
    }

    sqlx::query(
        "UPDATE resource_leases SET released_at = now()
         WHERE resource_kind = 'drive' AND resource_id = $1::text
           AND released_at IS NULL AND expires_at <= now()",
    )
    .bind(run.drive_id)
    .execute(&mut *transaction)
    .await?;
    let lease_id = Uuid::now_v7();
    let fencing_token = sqlx::query_scalar::<_, i64>(
        "INSERT INTO resource_leases
            (id, resource_kind, resource_id, owner_id, fencing_token, expires_at)
         VALUES ($1, 'drive', $2::text, $3, nextval('resource_fencing_token_seq'),
                 now() + interval '30 minutes')
         ON CONFLICT DO NOTHING RETURNING fencing_token",
    )
    .bind(lease_id)
    .bind(run.drive_id)
    .bind(worker_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(fencing_token) = fencing_token else {
        transaction.rollback().await?;
        return Ok(ClaimQualificationRunResult::Empty);
    };
    sqlx::query(
        "UPDATE qualification_runs
         SET state = 'running', lease_id = $1, fencing_token = $2,
             attempt = attempt + 1, started_at = now()
         WHERE id = $3 AND state = 'queued'",
    )
    .bind(lease_id)
    .bind(fencing_token)
    .bind(run.id)
    .execute(&mut *transaction)
    .await?;
    append_qualification_event(
        &mut transaction,
        run.id,
        run.correlation_id,
        "started",
        json!({"lease_id": lease_id, "fencing_token": fencing_token}),
        "tapescale-worker",
    )
    .await?;
    let run = sqlx::query_as(&format!("{QUALIFICATION_RUN_SELECT} WHERE id = $1"))
        .bind(run.id)
        .fetch_one(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(ClaimQualificationRunResult::Claimed(Box::new(
        ClaimedQualificationRun {
            run,
            lease_id,
            fencing_token,
            worker_id,
        },
    )))
}

pub async fn renew_qualification_run_lease(
    pool: &PgPool,
    claim: &ClaimedQualificationRun,
) -> Result<bool, sqlx::Error> {
    let renewed = sqlx::query(
        "UPDATE resource_leases l SET expires_at = now() + interval '30 minutes'
         FROM qualification_runs q
         WHERE l.id = $1 AND l.owner_id = $2 AND l.fencing_token = $3
           AND l.released_at IS NULL AND l.expires_at > now()
           AND q.id = $4 AND q.state = 'running'
           AND q.lease_id = l.id AND q.fencing_token = l.fencing_token",
    )
    .bind(claim.lease_id)
    .bind(claim.worker_id)
    .bind(claim.fencing_token)
    .bind(claim.run.id)
    .execute(pool)
    .await?;
    Ok(renewed.rows_affected() == 1)
}

pub async fn finish_qualification_run(
    pool: &PgPool,
    claim: &ClaimedQualificationRun,
    state: QualificationTerminalState,
    result: Value,
) -> Result<bool, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let updated = sqlx::query(
        "UPDATE qualification_runs q
         SET state = $1, result = $2, finished_at = now()
         FROM resource_leases l
         WHERE q.id = $3 AND q.state = 'running'
           AND q.lease_id = $4 AND q.fencing_token = $5
           AND l.id = q.lease_id AND l.owner_id = $6
           AND l.fencing_token = q.fencing_token
           AND l.released_at IS NULL AND l.expires_at > now()",
    )
    .bind(state.as_str())
    .bind(&result)
    .bind(claim.run.id)
    .bind(claim.lease_id)
    .bind(claim.fencing_token)
    .bind(claim.worker_id)
    .execute(&mut *transaction)
    .await?;
    if updated.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(false);
    }
    release_qualification_resources(&mut transaction, &claim.run).await?;
    let position_uncertain = result
        .get("position_uncertain")
        .and_then(Value::as_bool)
        .unwrap_or(state != QualificationTerminalState::Passed);
    if position_uncertain {
        let detail = result
            .get("detail")
            .and_then(Value::as_str)
            .unwrap_or("destructive tape qualification did not leave a verified tape position");
        mark_drive_motion_uncertain(&mut transaction, claim.run.drive_id, detail).await?;
    }
    let cartridge_health = if state == QualificationTerminalState::Passed {
        "qualified_scratch"
    } else {
        "qualification_failed"
    };
    let on_tape_identity = (state == QualificationTerminalState::Passed)
        .then(|| result.get("on_tape_identity").and_then(Value::as_str))
        .flatten()
        .filter(|identity| {
            !identity.is_empty()
                && identity.len() <= 127
                && identity
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        });
    // A pre-dispatch refusal must not erase the selected cartridge's
    // inventory or quarantine when the operator inserted a different tape.
    if state != QualificationTerminalState::Blocked || result["command_dispatched"] != false {
        sqlx::query(
            "UPDATE cartridges
             SET on_tape_identity = $1,
                 identity_status = CASE WHEN $1::text IS NULL THEN 'unknown' ELSE 'reconciled' END,
                 health_status = $2, updated_at = now()
             WHERE id = $3",
        )
        .bind(on_tape_identity)
        .bind(cartridge_health)
        .bind(claim.run.cartridge_id)
        .execute(&mut *transaction)
        .await?;
    }
    append_qualification_event(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        state.as_str(),
        result,
        "tapescale-worker",
    )
    .await?;
    transaction.commit().await?;
    Ok(true)
}

fn qualification_run_blocker(
    run: &QualificationRunRecord,
    drive: &DriveRecord,
    cartridge: &QualificationCartridge,
    expected_reservation: &str,
) -> Option<String> {
    if run.created_at < Utc::now() - chrono::TimeDelta::minutes(5) {
        return Some(
            "the attended destructive confirmation expired before worker dispatch; inspect the loaded cartridge and queue a new run"
                .to_owned(),
        );
    }
    if run.engine_name != "TapeScale Native"
        || !matches!(run.engine_version.as_str(), "1" | "2")
        || run.test_kind != "native_tape_test"
    {
        return Some(
            "the queued qualification belongs to the retired Bacula test path; queue a new native tape preparation"
                .to_owned(),
        );
    }
    if !run.scratch_media_confirmed || !run.destructive_overwrite_confirmed {
        return Some("persisted destructive scratch-media confirmations are missing".to_owned());
    }
    if drive.stable_id != run.expected_stable_id
        || drive.observed_path.as_deref() != Some(run.expected_path.as_str())
        || drive.vendor != run.expected_vendor
        || drive.model != run.expected_model
        || drive.serial != run.expected_serial
        || drive.wwn != run.expected_wwn
        || drive.firmware != run.expected_firmware
    {
        return Some("the drive identity, path, model, serial, WWN, or firmware changed after the request was queued".to_owned());
    }
    if let Some(reason) = drive_motion_blocker(drive) {
        return Some(reason);
    }
    if detected_loaded_cartridge_id(drive).is_some_and(|id| id != cartridge.id)
        || loaded_media_generation(drive) != run.expected_media_generation
    {
        return Some(
            "the loaded tape identity or LTO generation changed before preparation".to_owned(),
        );
    }
    if cartridge.id != run.cartridge_id
        || cartridge.internal_label != run.expected_cartridge_label
        || cartridge.media_generation != run.expected_media_generation
        || cartridge.media_format != run.expected_media_format
    {
        return Some(
            "the registered cartridge metadata changed after the request was queued".to_owned(),
        );
    }
    qualification_cartridge_blocker(cartridge, Some(expected_reservation))
}

fn qualification_cartridge_blocker(
    cartridge: &QualificationCartridge,
    expected_reservation: Option<&str>,
) -> Option<String> {
    if cartridge.worm {
        return Some("WORM media cannot be used for a destructive tape workflow".to_owned());
    }
    if cartridge.active_holds > 0 || cartridge.has_content {
        return Some("the cartridge has protected content or an active hold".to_owned());
    }
    if matches!(cartridge.identity_status.as_str(), "foreign" | "mismatch") {
        return Some(
            "foreign or identity-mismatched media cannot be selected as scratch".to_owned(),
        );
    }
    match (expected_reservation, cartridge.reserved_by.as_deref()) {
        (None, Some(_)) => Some("the cartridge is already reserved".to_owned()),
        (Some(expected), Some(actual)) if expected == actual => None,
        (Some(_), _) => Some("the cartridge reservation changed after queuing".to_owned()),
        (None, None) => None,
    }
}

async fn clear_qualification_reservation(
    transaction: &mut Transaction<'_, Postgres>,
    run: &QualificationRunRecord,
) -> Result<(), sqlx::Error> {
    let reservation = format!("qualification:{}", run.id);
    sqlx::query(
        "UPDATE cartridges SET reserved_by = NULL, updated_at = now()
         WHERE id = $1 AND reserved_by = $2",
    )
    .bind(run.cartridge_id)
    .bind(reservation)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

async fn release_qualification_resources(
    transaction: &mut Transaction<'_, Postgres>,
    run: &QualificationRunRecord,
) -> Result<(), sqlx::Error> {
    if let Some(lease_id) = run.lease_id {
        sqlx::query(
            "UPDATE resource_leases SET released_at = now()
             WHERE id = $1 AND released_at IS NULL",
        )
        .bind(lease_id)
        .execute(&mut **transaction)
        .await?;
    }
    clear_qualification_reservation(transaction, run).await
}

async fn append_qualification_event(
    transaction: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    correlation_id: Uuid,
    event_type: &str,
    evidence: Value,
    actor_label: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO qualification_events
            (qualification_run_id, event_type, evidence, correlation_id)
         VALUES ($1, $2, $3, $4)",
    )
    .bind(run_id)
    .bind(event_type)
    .bind(&evidence)
    .bind(correlation_id)
    .execute(&mut **transaction)
    .await?;
    sqlx::query(
        "INSERT INTO audit_events
            (id, actor_label, action, object_type, object_id,
             requested, result, correlation_id)
         VALUES ($1, $2, $3, 'qualification_run', $4, $5, $6, $7)",
    )
    .bind(Uuid::now_v7())
    .bind(actor_label)
    .bind(format!("qualification.{event_type}"))
    .bind(run_id.to_string())
    .bind(evidence)
    .bind(event_type)
    .bind(correlation_id)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

const SINGLE_TAPE_DATA_PROFILE_SELECT: &str = "SELECT id, job_id, source_id,
            source_snapshot_id, name, source_subpath, restore_subpath,
            source_mount_path, restore_root_path, logical_root,
            engine_name, engine_version, adapter_version, format_version, archive_codec,
            immutable_snapshot_confirmed, enabled, production_eligible,
            workflow_kind, policy_id, media_pool_id, schedule_enabled, retention_days,
            created_at, updated_at
     FROM single_tape_data_profiles";

const SINGLE_TAPE_DATA_RUN_SELECT: &str = "SELECT id, profile_id, job_run_id,
            source_snapshot_id, drive_id, cartridge_id,
            expected_stable_id, expected_path, expected_vendor, expected_model,
            expected_serial, expected_wwn, expected_firmware,
            expected_cartridge_label, expected_media_generation, expected_media_format,
            source_mount_path, restore_root_path, logical_root,
            engine_name, engine_version, adapter_version, format_version,
            archive_id, archive_codec,
            scratch_media_confirmed, destructive_overwrite_confirmed,
            encryption_deviation_confirmed,
            media_write_started, media_write_started_at,
            workflow_kind, trigger_kind, requested_level, scheduled_occurrence,
            retention_days, compression_mode, resolved_compression, spanning_enabled,
            data_delivery,
            cancel_requested_at, cancel_requested_by_label,
            state, requested_by_label, correlation_id,
            drive_lease_id, drive_fencing_token, media_lease_id, media_fencing_token,
            attempt, result, created_at, started_at, finished_at
     FROM single_tape_data_runs";

const DATA_RUN_VOLUME_SELECT: &str = "SELECT id, single_tape_data_run_id,
            volume_order, cartridge_id, expected_cartridge_label,
            expected_media_generation, expected_media_format,
            engine_volume_name, engine_media_id, state, media_lease_id,
            media_fencing_token, media_write_started_at, written_at, verified_at,
            encoded_bytes, first_record, last_record, created_at, updated_at
            , archive_volume_id, header_sha256, index_sha256, tape_file_count
     FROM single_tape_data_run_volumes";

const NATIVE_V2_PACK_SELECT: &str = "SELECT segment_order AS pack_ordinal,
            pack_id, content_sha256, catalog_sha256,
            logical_bytes, encoded_bytes, storage_ref, state, spool_state,
            volume_order, tape_file_number AS first_tape_file_number,
            (metadata->>'tape_file_count')::integer AS tape_file_count,
            manifest_entry_start, manifest_entry_count,
            written_at, verified_at
     FROM single_tape_data_run_segments";

const NATIVE_V2_VOLUME_SELECT: &str = "SELECT volume_order, cartridge_id,
            engine_volume_name, state, native_layout_version,
            archive_volume_id, previous_archive_volume_id, previous_index_sha256,
            header_sha256, index_sha256, tape_file_count, encoded_bytes,
            first_record, last_record,
            archive_final, archive_seal_sha256, verified_at
     FROM single_tape_data_run_volumes";

const NATIVE_V2_ARCHIVE_SEAL_SELECT: &str = "SELECT single_tape_data_run_id,
            archive_id, final_archive_volume_id, source_manifest_sha256,
            pack_catalog_root_sha256, volume_count, pack_count,
            total_encoded_bytes, total_logical_bytes, total_entries,
            ordered_volume_index_sha256, ordered_pack_sha256,
            archive_set_sha256, evidence, completed_at, created_at
     FROM native_archive_set_seals";

const DATA_RUN_MEDIA_REQUEST_SELECT: &str = "SELECT id, single_tape_data_run_id,
            request_sequence, phase, volume_order, expected_cartridge_id,
            expected_engine_volume_name, state, authorized_cartridge_id,
            requested_at, authorized_at, loaded_at, completed_at,
            confirmation_evidence
     FROM single_tape_data_media_requests";

#[derive(Clone, Debug, FromRow)]
struct SingleTapeSnapshotBinding {
    id: Uuid,
    source_id: Uuid,
    snapshot_guid: String,
    snapshot_name: String,
    logical_root: String,
    physical_path: Option<String>,
    released_at: Option<DateTime<Utc>>,
}

pub async fn create_single_tape_data_profile(
    pool: &PgPool,
    profile: &NewSingleTapeDataProfile,
) -> Result<CreateSingleTapeDataProfileResult, sqlx::Error> {
    let name = profile.name.trim();
    if name.is_empty() || name.chars().count() > 128 || name.chars().any(char::is_control) {
        return Ok(CreateSingleTapeDataProfileResult::Blocked(
            "profile name must contain 1 to 128 printable characters".to_owned(),
        ));
    }
    if !profile.immutable_snapshot_confirmed {
        return Ok(CreateSingleTapeDataProfileResult::Blocked(
            "the selected source must be verified as an immutable mounted snapshot or expendable read-only fixture"
                .to_owned(),
        ));
    }
    let source_subpath = match normalize_single_tape_subpath(&profile.source_subpath) {
        Ok(path) => path,
        Err(reason) => return Ok(CreateSingleTapeDataProfileResult::Blocked(reason)),
    };
    let restore_subpath = match normalize_single_tape_subpath(&profile.restore_subpath) {
        Ok(path) => path,
        Err(reason) => return Ok(CreateSingleTapeDataProfileResult::Blocked(reason)),
    };
    for (label, path) in [
        ("source mount", profile.source_mount_path.as_str()),
        ("restore root", profile.restore_root_path.as_str()),
    ] {
        if let Some(reason) = single_tape_path_blocker(path, label) {
            return Ok(CreateSingleTapeDataProfileResult::Blocked(reason));
        }
    }
    let source_path = Path::new(&profile.source_mount_path);
    let restore_path = Path::new(&profile.restore_root_path);
    if !source_path.ends_with(Path::new(&source_subpath))
        || !restore_path.ends_with(Path::new(&restore_subpath))
    {
        return Ok(CreateSingleTapeDataProfileResult::Blocked(
            "resolved source and restore paths must end in their normalized contained subpaths"
                .to_owned(),
        ));
    }
    if source_path.starts_with(restore_path) || restore_path.starts_with(source_path) {
        return Ok(CreateSingleTapeDataProfileResult::Blocked(
            "the source mount and restore root must be separate, non-nested paths".to_owned(),
        ));
    }
    let logical_root = format!("/{source_subpath}");

    let mut transaction = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('tapescale:g0.2-local-source-binding'))")
        .execute(&mut *transaction)
        .await?;
    let name_exists = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM single_tape_data_profiles WHERE name = $1)",
    )
    .bind(name)
    .fetch_one(&mut *transaction)
    .await?;
    if name_exists {
        transaction.rollback().await?;
        return Ok(CreateSingleTapeDataProfileResult::Blocked(
            "a single-tape source profile already uses that name".to_owned(),
        ));
    }

    let profile_id = Uuid::now_v7();
    let installation_id = match sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM installations
         WHERE name = 'G0.2 local mounted-source laboratory' AND mode = 'simulation'
         ORDER BY created_at LIMIT 1 FOR UPDATE",
    )
    .fetch_optional(&mut *transaction)
    .await?
    {
        Some(id) => id,
        None => {
            sqlx::query_scalar::<_, Uuid>(
                "INSERT INTO installations (name, site_timezone, mode)
                 VALUES ('G0.2 local mounted-source laboratory', 'UTC', 'simulation')
                 RETURNING id",
            )
            .fetch_one(&mut *transaction)
            .await?
        }
    };
    let truenas_id = match sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM truenas_instances
         WHERE credential_secret_ref = 'g0.2-local-mounted-source:no-api'
         ORDER BY created_at LIMIT 1 FOR UPDATE",
    )
    .fetch_optional(&mut *transaction)
    .await?
    {
        Some(id) => id,
        None => {
            sqlx::query_scalar::<_, Uuid>(
                "INSERT INTO truenas_instances
                    (name, websocket_url, certificate_fingerprint,
                     api_version, software_version, credential_secret_ref)
                 VALUES ('G0.2 local read-only mount (not API connected)',
                         'wss://local-mounted-source.invalid',
                         'not-applicable-local-mounted-source',
                         'not-connected', 'verified-read-only-mounted-fixture',
                         'g0.2-local-mounted-source:no-api')
                 RETURNING id",
            )
            .fetch_one(&mut *transaction)
            .await?
        }
    };
    let source_scope_hash =
        sqlx::query_scalar::<_, String>("SELECT encode(digest($1::text, 'sha256'), 'hex')")
            .bind(format!(
                "g0.2-mounted-source-v1\n{source_subpath}\n{}\n{logical_root}",
                profile.source_mount_path
            ))
            .fetch_one(&mut *transaction)
            .await?;
    let dataset_guid = format!("g0.2-mounted:{source_scope_hash}");
    let source_id = match sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM sources
         WHERE truenas_instance_id = $1 AND dataset_guid = $2
         FOR UPDATE",
    )
    .bind(truenas_id)
    .bind(&dataset_guid)
    .fetch_optional(&mut *transaction)
    .await?
    {
        Some(id) => id,
        None => {
            sqlx::query_scalar::<_, Uuid>(
                "INSERT INTO sources
                    (truenas_instance_id, dataset_guid, dataset_name, source_type,
                     logical_root, selection, scope_hash, enabled)
                 VALUES ($1, $2, $3, 'filesystem', $4, $5, $6, true)
                 RETURNING id",
            )
            .bind(truenas_id)
            .bind(&dataset_guid)
            .bind(&source_subpath)
            .bind(&logical_root)
            .bind(json!({
                "binding": "verified_read_only_mounted_source",
                "source_subpath": source_subpath,
                "physical_path": profile.source_mount_path,
                "immutable_snapshot_confirmed": true,
                "production_eligible": false
            }))
            .bind(&source_scope_hash)
            .fetch_one(&mut *transaction)
            .await?
        }
    };
    let base_snapshot_guid = format!("g0.2-attested:{source_scope_hash}");
    let existing_snapshot = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM snapshots
         WHERE source_id = $1 AND snapshot_guid = $2 AND released_at IS NULL
         FOR UPDATE",
    )
    .bind(source_id)
    .bind(&base_snapshot_guid)
    .fetch_optional(&mut *transaction)
    .await?;
    let source_snapshot_id = if let Some(id) = existing_snapshot {
        id
    } else {
        let snapshot_guid = if sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM snapshots WHERE source_id = $1 AND snapshot_guid = $2)",
        )
        .bind(source_id)
        .bind(&base_snapshot_guid)
        .fetch_one(&mut *transaction)
        .await?
        {
            format!("{base_snapshot_guid}:{profile_id}")
        } else {
            base_snapshot_guid
        };
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO snapshots
                (source_id, snapshot_guid, snapshot_name, physical_path, logical_root,
                 consistency, application_owned, created_at)
             VALUES ($1, $2, $3, $4, $5, 'crash_consistent', false, now())
             RETURNING id",
        )
        .bind(source_id)
        .bind(snapshot_guid)
        .bind(format!("verified-read-only-mounted:{source_subpath}"))
        .bind(&profile.source_mount_path)
        .bind(&logical_root)
        .fetch_one(&mut *transaction)
        .await?
    };
    let job_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO jobs (id, external_id, kind, priority)
         VALUES ($1, $2, 'backup', 50)",
    )
    .bind(job_id)
    .bind(format!("g0.2-file-roundtrip-{profile_id}"))
    .execute(&mut *transaction)
    .await?;
    sqlx::query(
        "INSERT INTO single_tape_data_profiles
            (id, job_id, source_id, source_snapshot_id, name,
             source_subpath, restore_subpath, source_mount_path, restore_root_path,
             logical_root, engine_name, engine_version, adapter_version,
             format_version, archive_codec, immutable_snapshot_confirmed)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10,
                 'TapeScale Native', '1', 'native-v1', 'tapescale-native-v1',
                 'dar', $11)",
    )
    .bind(profile_id)
    .bind(job_id)
    .bind(source_id)
    .bind(source_snapshot_id)
    .bind(name)
    .bind(&source_subpath)
    .bind(&restore_subpath)
    .bind(&profile.source_mount_path)
    .bind(&profile.restore_root_path)
    .bind(&logical_root)
    .bind(profile.immutable_snapshot_confirmed)
    .execute(&mut *transaction)
    .await?;
    sqlx::query(
        "INSERT INTO audit_events
            (id, actor_label, action, object_type, object_id,
             requested, result, correlation_id)
         VALUES ($1, 'local-api', 'g0_2.profile.create', 'single_tape_data_profile', $2,
                 $3, 'created', $4)",
    )
    .bind(Uuid::now_v7())
    .bind(profile_id.to_string())
    .bind(json!({
        "name": name,
        "installation_id": installation_id,
        "truenas_instance_id": truenas_id,
        "source_id": source_id,
        "source_snapshot_id": source_snapshot_id,
        "source_subpath": source_subpath,
        "restore_subpath": restore_subpath,
        "source_mount_path": profile.source_mount_path,
        "restore_root_path": profile.restore_root_path,
        "logical_root": logical_root,
        "immutable_snapshot_confirmed": true,
        "scope": "laboratory single-tape full-file physical restore exercise",
        "production_eligible": false
    }))
    .bind(Uuid::now_v7())
    .execute(&mut *transaction)
    .await?;
    let record = sqlx::query_as(&format!("{SINGLE_TAPE_DATA_PROFILE_SELECT} WHERE id = $1"))
        .bind(profile_id)
        .fetch_one(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(CreateSingleTapeDataProfileResult::Created(Box::new(record)))
}

pub async fn list_single_tape_data_profiles(
    pool: &PgPool,
) -> Result<Vec<SingleTapeDataProfileRecord>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{SINGLE_TAPE_DATA_PROFILE_SELECT}
         WHERE workflow_kind = 'recovery_exercise' ORDER BY created_at DESC"
    ))
    .fetch_all(pool)
    .await
}

pub async fn list_single_tape_data_runs(
    pool: &PgPool,
) -> Result<Vec<SingleTapeDataRunRecord>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{SINGLE_TAPE_DATA_RUN_SELECT}
         WHERE workflow_kind = 'recovery_exercise'
           AND (state IN ('queued', 'running')
            OR id IN (SELECT id FROM single_tape_data_runs
                      WHERE workflow_kind = 'recovery_exercise'
                      ORDER BY created_at DESC LIMIT 100))
         ORDER BY created_at DESC"
    ))
    .fetch_all(pool)
    .await
}

pub async fn get_single_tape_data_run(
    pool: &PgPool,
    id: Uuid,
) -> Result<Option<SingleTapeDataRunRecord>, sqlx::Error> {
    sqlx::query_as(&format!("{SINGLE_TAPE_DATA_RUN_SELECT} WHERE id = $1"))
        .bind(id)
        .fetch_optional(pool)
        .await
}

pub async fn data_run_volumes(
    pool: &PgPool,
    id: Uuid,
) -> Result<Vec<DataRunVolumeRecord>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{DATA_RUN_VOLUME_SELECT}
         WHERE single_tape_data_run_id = $1 ORDER BY volume_order"
    ))
    .bind(id)
    .fetch_all(pool)
    .await
}

pub async fn open_data_run_media_request(
    pool: &PgPool,
    id: Uuid,
) -> Result<Option<DataRunMediaRequestRecord>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{DATA_RUN_MEDIA_REQUEST_SELECT}
         WHERE single_tape_data_run_id = $1
           AND state IN ('pending', 'authorized', 'loaded')
         ORDER BY request_sequence DESC LIMIT 1"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await
}

pub async fn replayable_data_run_media_request(
    pool: &PgPool,
    id: Uuid,
    volume_order: i32,
    cartridge_id: Uuid,
    confirmation_evidence: &Value,
) -> Result<Option<DataRunMediaRequestRecord>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{DATA_RUN_MEDIA_REQUEST_SELECT}
         WHERE single_tape_data_run_id = $1 AND volume_order = $2
           AND authorized_cartridge_id = $3
           AND state IN ('authorized', 'loaded', 'completed')
           AND confirmation_evidence =
               jsonb_build_object('phase', phase) || $4::jsonb
         ORDER BY request_sequence DESC LIMIT 1"
    ))
    .bind(id)
    .bind(volume_order)
    .bind(cartridge_id)
    .bind(confirmation_evidence)
    .fetch_optional(pool)
    .await
}

pub async fn single_tape_data_artifacts(
    pool: &PgPool,
    id: Uuid,
) -> Result<Vec<SingleTapeDataArtifactRecord>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, artifact_kind, storage_ref, sha256, size_bytes, metadata, created_at
         FROM single_tape_data_artifacts
         WHERE single_tape_data_run_id = $1 ORDER BY created_at, id",
    )
    .bind(id)
    .fetch_all(pool)
    .await
}

pub async fn cancel_single_tape_data_run(
    pool: &PgPool,
    id: Uuid,
    actor_label: &str,
    reason: &str,
) -> Result<CancelSingleTapeDataRunResult, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let run = sqlx::query_as::<_, SingleTapeDataRunRecord>(&format!(
        "{SINGLE_TAPE_DATA_RUN_SELECT} WHERE id = $1 FOR UPDATE"
    ))
    .bind(id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(run) = run else {
        transaction.rollback().await?;
        return Ok(CancelSingleTapeDataRunResult::NotFound);
    };
    if !matches!(run.state.as_str(), "queued" | "running") {
        transaction.rollback().await?;
        return Ok(CancelSingleTapeDataRunResult::Terminal(Box::new(run)));
    }
    let actor_label = actor_label.trim();
    let actor_label = if actor_label.is_empty() {
        "local-api"
    } else {
        actor_label
    };
    if run.state == "queued" {
        sqlx::query(
            "UPDATE single_tape_data_runs
             SET state = 'cancelled', cancel_requested_at = COALESCE(cancel_requested_at, now()),
                 cancel_requested_by_label = COALESCE(cancel_requested_by_label, $1),
                 result = $2, started_at = COALESCE(started_at, now()), finished_at = now()
             WHERE id = $3 AND state = 'queued'",
        )
        .bind(actor_label)
        .bind(json!({
            "detail": "cancelled before the worker claimed the drive or touched media",
            "reason": reason,
            "media_write_started": false,
            "position_uncertain": false
        }))
        .bind(run.id)
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "UPDATE job_runs
             SET state = 'cancelled', failure_class = 'operator_cancelled',
                 failure_detail = $1, finished_at = now()
             WHERE id = $2 AND state = 'queued' AND finished_at IS NULL",
        )
        .bind(json!({
            "detail": "operator cancelled before media access",
            "reason": reason
        }))
        .bind(run.job_run_id)
        .execute(&mut *transaction)
        .await?;
        append_job_transition(
            &mut transaction,
            run.job_run_id,
            Some("queued"),
            "cancelled",
            "operator cancelled before media access",
            json!({
                "reason": reason,
                "media_write_started": false,
                "position_uncertain": false
            }),
            run.correlation_id,
        )
        .await?;
        append_single_tape_data_event(
            &mut transaction,
            run.id,
            run.correlation_id,
            "cancelled",
            json!({
                "detail": "cancelled before the worker claimed the operation",
                "reason": reason,
                "media_write_started": false,
                "position_uncertain": false
            }),
            actor_label,
        )
        .await?;
        sqlx::query(
            "UPDATE backup_requests
             SET cancelled_at = COALESCE(cancelled_at, now()),
                 cancelled_by_label = COALESCE(cancelled_by_label, $2)
             WHERE assigned_data_run_id = $1",
        )
        .bind(run.id)
        .bind(actor_label)
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "INSERT INTO backup_request_events
                (backup_request_id, event_type, evidence, actor_label, correlation_id)
             SELECT request.id, 'cancelled', $2, $3, request.correlation_id
             FROM backup_requests request
             WHERE request.assigned_data_run_id = $1",
        )
        .bind(run.id)
        .bind(json!({
            "detail": "cancelled after media assignment and before worker claim",
            "reason": reason,
            "media_write_started": false,
            "tape_command_dispatched": false
        }))
        .bind(actor_label)
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "UPDATE cartridges SET reserved_by = NULL, updated_at = now()
             WHERE id = $1 AND reserved_by = $2",
        )
        .bind(run.cartridge_id)
        .bind(format!("single_tape_data:{}", run.id))
        .execute(&mut *transaction)
        .await?;
        let updated = sqlx::query_as(&format!("{SINGLE_TAPE_DATA_RUN_SELECT} WHERE id = $1"))
            .bind(run.id)
            .fetch_one(&mut *transaction)
            .await?;
        transaction.commit().await?;
        return Ok(CancelSingleTapeDataRunResult::Cancelled(Box::new(updated)));
    }

    if run.cancel_requested_at.is_none() {
        sqlx::query(
            "UPDATE single_tape_data_runs
             SET cancel_requested_at = now(), cancel_requested_by_label = $1
             WHERE id = $2 AND state = 'running' AND cancel_requested_at IS NULL",
        )
        .bind(actor_label)
        .bind(run.id)
        .execute(&mut *transaction)
        .await?;
        append_single_tape_data_event(
            &mut transaction,
            run.id,
            run.correlation_id,
            "cancel_requested",
            json!({
                "detail": "operator requested cancellation; the worker will stop at the next safe observation boundary",
                "reason": reason,
                "media_write_started": run.media_write_started
            }),
            actor_label,
        )
        .await?;
    }
    let updated = sqlx::query_as(&format!("{SINGLE_TAPE_DATA_RUN_SELECT} WHERE id = $1"))
        .bind(run.id)
        .fetch_one(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(CancelSingleTapeDataRunResult::CancellationRequested(
        Box::new(updated),
    ))
}

pub async fn single_tape_data_cancel_requested(
    pool: &PgPool,
    id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT cancel_requested_at IS NOT NULL
         FROM single_tape_data_runs WHERE id = $1",
    )
    .bind(id)
    .fetch_one(pool)
    .await
}

pub async fn single_tape_data_events(
    pool: &PgPool,
    id: Uuid,
) -> Result<Vec<SingleTapeDataEventRecord>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, event_type, evidence, correlation_id, occurred_at
         FROM single_tape_data_events
         WHERE single_tape_data_run_id = $1 ORDER BY occurred_at, id",
    )
    .bind(id)
    .fetch_all(pool)
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn queue_single_tape_data_run(
    pool: &PgPool,
    profile_id: Uuid,
    drive_id: Uuid,
    expected_stable_id: &str,
    cartridge_id: Uuid,
    typed_cartridge_label: &str,
    scratch_media_confirmed: bool,
    destructive_overwrite_confirmed: bool,
    encryption_deviation_confirmed: bool,
) -> Result<QueueSingleTapeDataRunResult, sqlx::Error> {
    queue_single_tape_data_run_inner(
        pool,
        profile_id,
        drive_id,
        expected_stable_id,
        cartridge_id,
        typed_cartridge_label,
        scratch_media_confirmed,
        destructive_overwrite_confirmed,
        encryption_deviation_confirmed,
        None,
    )
    .await
}

#[derive(Clone, Debug)]
struct ExistingBackupRequest {
    request_id: Uuid,
    job_run_id: Uuid,
    trigger_kind: String,
    scheduled_occurrence: Option<String>,
    retention_days: i32,
}

const BACKUP_READINESS_DRIVE_LIMIT: usize = 16;
const BACKUP_READINESS_CARTRIDGE_LIMIT: usize = 256;
const BACKUP_READINESS_PAIR_LIMIT: usize =
    BACKUP_READINESS_DRIVE_LIMIT * BACKUP_READINESS_CARTRIDGE_LIMIT;
const BACKUP_READINESS_CANDIDATE_LIMIT: usize = 256;
const BACKUP_READINESS_BLOCKER_LIMIT: usize = 256;

fn backup_media_readiness_limits() -> BackupMediaReadinessLimits {
    BackupMediaReadinessLimits {
        drives: BACKUP_READINESS_DRIVE_LIMIT,
        cartridges: BACKUP_READINESS_CARTRIDGE_LIMIT,
        pairs: BACKUP_READINESS_PAIR_LIMIT,
        candidates: BACKUP_READINESS_CANDIDATE_LIMIT,
        blockers: BACKUP_READINESS_BLOCKER_LIMIT,
    }
}

fn unevaluated_backup_media_readiness_counts(blocker_count: usize) -> BackupMediaReadinessCounts {
    BackupMediaReadinessCounts {
        drives_total: 0,
        drives_evaluated: 0,
        cartridges_total: 0,
        cartridges_evaluated: 0,
        pairs_evaluated: 0,
        candidates_matched: 0,
        candidates_returned: 0,
        blockers_matched: blocker_count,
        blockers_returned: blocker_count,
    }
}

#[must_use]
pub fn blocked_backup_media_readiness(
    profile_id: Uuid,
    backup_request_id: Option<Uuid>,
    blocker: BackupMediaReadinessBlocker,
) -> BackupMediaReadiness {
    BackupMediaReadiness {
        state: "blocked".to_owned(),
        profile_id,
        backup_request_id,
        candidates: Vec::new(),
        recommended_candidate: None,
        blockers: vec![blocker],
        counts: unevaluated_backup_media_readiness_counts(1),
        limits: backup_media_readiness_limits(),
        truncated: BackupMediaReadinessTruncation::default(),
    }
}

#[must_use]
pub fn assigned_backup_media_readiness(
    profile_id: Uuid,
    backup_request_id: Uuid,
) -> BackupMediaReadiness {
    BackupMediaReadiness {
        state: "assigned".to_owned(),
        profile_id,
        backup_request_id: Some(backup_request_id),
        candidates: Vec::new(),
        recommended_candidate: None,
        blockers: Vec::new(),
        counts: unevaluated_backup_media_readiness_counts(0),
        limits: backup_media_readiness_limits(),
        truncated: BackupMediaReadinessTruncation::default(),
    }
}

fn backup_media_blocker(
    code: &str,
    scope: &str,
    resource_id: Option<Uuid>,
    related_resource_id: Option<Uuid>,
    message: impl Into<String>,
    action: &str,
) -> BackupMediaReadinessBlocker {
    BackupMediaReadinessBlocker {
        code: code.to_owned(),
        scope: scope.to_owned(),
        resource_id,
        related_resource_id,
        message: message.into(),
        action: action.to_owned(),
    }
}

fn drive_readiness_code(reason: &str) -> (&'static str, &'static str) {
    if reason.contains("not been reconciled") {
        ("drive_identity_unconfirmed", "reconcile_drive")
    } else if reason.contains("trusted path") {
        ("drive_path_changed", "reconcile_drive")
    } else if reason.contains("observation is stale") {
        ("drive_observation_stale", "refresh")
    } else if reason.contains("not present") {
        ("drive_not_present", "connect_drive")
    } else if reason.contains("cannot access") {
        ("drive_inaccessible", "check_device_access")
    } else if reason.contains("verified stable") || reason.contains("more than one configured") {
        ("drive_identity_ambiguous", "reconcile_drive")
    } else if reason.contains("not ready") || reason.contains("no ready cartridge") {
        ("tape_not_loaded", "load_tape")
    } else if reason.contains("tape-motion") {
        ("drive_position_uncertain", "reconcile_drive")
    } else {
        ("drive_io_busy", "wait")
    }
}

fn cartridge_readiness_code(reason: &str) -> (&'static str, &'static str) {
    if reason.contains("WORM") {
        ("media_worm", "choose_other_tape")
    } else if reason.contains("protected content") || reason.contains("active hold") {
        ("media_protected", "open_media")
    } else if reason.contains("foreign") || reason.contains("mismatched") {
        ("media_identity_conflict", "reconcile_media")
    } else if reason.contains("reserved") {
        ("media_reserved", "wait")
    } else {
        ("media_ineligible", "open_media")
    }
}

fn missing_readback_qualification_blocker(
    drive_id: Uuid,
    cartridge_id: Uuid,
) -> BackupMediaReadinessBlocker {
    backup_media_blocker(
        "readback_setup_evidence_missing",
        "pair",
        Some(drive_id),
        Some(cartridge_id),
        "the retained setup evidence for this exact drive and archive tape is missing; do not run a destructive tape-preparation test on archive media",
        "open_backup",
    )
}

fn readback_identity_status_blocker(identity_status: &str) -> Option<&'static str> {
    matches!(identity_status, "foreign" | "mismatch")
        .then_some("the archive tape has a known foreign or mismatched identity")
}

fn detected_loaded_cartridge_id(drive: &DriveRecord) -> Option<Uuid> {
    (drive.health["loaded_tape_identity_verified"].as_bool() == Some(true)
        && drive.health["loaded_tape_identity_status"].as_str() == Some("known"))
    .then(|| drive.health["loaded_cartridge_id"].as_str())
    .flatten()
    .and_then(|id| Uuid::parse_str(id).ok())
}

fn loaded_media_generation(drive: &DriveRecord) -> Option<i16> {
    drive.health["loaded_media_generation"]
        .as_i64()
        .and_then(|value| i16::try_from(value).ok())
        .filter(|value| (1..=10).contains(value))
}

fn loaded_prepared_cartridge_id(drive: &DriveRecord) -> Option<Uuid> {
    let id = detected_loaded_cartridge_id(drive)?;
    (drive.health["at_bot"].as_bool() == Some(true)
        && drive.health["position_lost"].as_bool() != Some(true)
        && drive.health["loaded_tape_volume_name"]
            .as_str()
            .and_then(preparation_identity_cartridge_id)
            == Some(id))
    .then_some(id)
}

fn loaded_tape_identity_blocker(drive: &DriveRecord) -> Option<&'static str> {
    match drive.health["loaded_tape_identity_status"].as_str() {
        None => None,
        Some("known")
            if detected_loaded_cartridge_id(drive).is_some()
                && drive.health["loaded_tape_volume_name"]
                    .as_str()
                    .is_some_and(|name| !name.is_empty()) =>
        {
            None
        }
        Some("known") => Some("the loaded tape identity evidence is incomplete"),
        Some("unlabeled") => Some("the loaded tape has no readable TapeScale/Bacula identity"),
        Some("foreign") => Some("the loaded tape identity is not registered in TapeScale"),
        Some("ambiguous") => {
            Some("the loaded tape identity resolves to more than one inventory record")
        }
        Some("probe_failed") => Some("TapeScale could not read the loaded tape identity"),
        Some(_) => Some("the loaded tape identity is not trustworthy"),
    }
}

/// Returns a live preview for the exact ordered archive volume requested by a
/// Bacula full-readback job. Already-written media is intentionally eligible,
/// but the retained hardware binding, drive motion gates, worker lease, and
/// exact passed drive/cartridge qualification must all still hold. The media
/// authorization transaction repeats these checks under locks.
pub async fn backup_readback_media_readiness(
    pool: &PgPool,
    profile_id: Uuid,
    backup_request_id: Uuid,
    data_run_id: Uuid,
    media_request_id: Uuid,
) -> Result<BackupMediaReadinessResult, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let run = sqlx::query_as::<_, SingleTapeDataRunRecord>(&format!(
        "{SINGLE_TAPE_DATA_RUN_SELECT} WHERE id = $1 AND profile_id = $2"
    ))
    .bind(data_run_id)
    .bind(profile_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(run) = run else {
        transaction.rollback().await?;
        return Ok(BackupMediaReadinessResult::NotFound);
    };
    let media_request = sqlx::query_as::<_, DataRunMediaRequestRecord>(&format!(
        "{DATA_RUN_MEDIA_REQUEST_SELECT}
         WHERE id = $1 AND single_tape_data_run_id = $2"
    ))
    .bind(media_request_id)
    .bind(run.id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(media_request) = media_request else {
        transaction.rollback().await?;
        return Ok(BackupMediaReadinessResult::NotFound);
    };
    let volume = sqlx::query_as::<_, DataRunVolumeRecord>(&format!(
        "{DATA_RUN_VOLUME_SELECT}
         WHERE single_tape_data_run_id = $1 AND volume_order = $2"
    ))
    .bind(run.id)
    .bind(media_request.volume_order)
    .fetch_optional(&mut *transaction)
    .await?;
    let drive = sqlx::query_as::<_, DriveRecord>(&format!("{DRIVE_SELECT} WHERE d.id = $1"))
        .bind(run.drive_id)
        .fetch_optional(&mut *transaction)
        .await?;
    let cartridge = if let Some(volume) = &volume {
        sqlx::query_as::<_, QualificationCartridge>(&format!(
            "{QUALIFICATION_CARTRIDGE_SELECT} WHERE c.id = $1"
        ))
        .bind(volume.cartridge_id)
        .fetch_optional(&mut *transaction)
        .await?
    } else {
        None
    };
    let parent_waiting = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(
             SELECT 1 FROM backup_requests request
             JOIN job_runs job ON job.id = request.job_run_id
             WHERE request.id = $1 AND request.profile_id = $2
               AND request.assigned_data_run_id = $3
               AND request.cancelled_at IS NULL
               AND job.id = $4 AND job.state = 'waiting_for_media'
               AND job.finished_at IS NULL)",
    )
    .bind(backup_request_id)
    .bind(profile_id)
    .bind(run.id)
    .bind(run.job_run_id)
    .fetch_one(&mut *transaction)
    .await?;
    let drive_lease_live = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(
             SELECT 1 FROM resource_leases lease
             WHERE lease.id = $1 AND lease.resource_kind = 'drive'
               AND lease.resource_id = $2::text
               AND lease.fencing_token = $3
               AND lease.released_at IS NULL AND lease.expires_at > now())",
    )
    .bind(run.drive_lease_id)
    .bind(run.drive_id)
    .bind(run.drive_fencing_token)
    .fetch_one(&mut *transaction)
    .await?;
    let volume_lease_live = if let Some(volume) = &volume {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(
                 SELECT 1
                   FROM resource_leases media_lease
                   JOIN resource_leases drive_lease ON drive_lease.id = $1
                  WHERE media_lease.id = $2
                    AND media_lease.resource_kind = 'media'
                    AND media_lease.resource_id = $3::text
                    AND media_lease.fencing_token = $4
                    AND media_lease.owner_id = drive_lease.owner_id
                    AND media_lease.released_at IS NULL
                    AND media_lease.expires_at > now()
                    AND drive_lease.released_at IS NULL
                    AND drive_lease.expires_at > now())",
        )
        .bind(run.drive_lease_id)
        .bind(volume.media_lease_id)
        .bind(volume.cartridge_id)
        .bind(volume.media_fencing_token)
        .fetch_one(&mut *transaction)
        .await?
    } else {
        false
    };

    let mut blockers = Vec::new();
    if run.workflow_kind != "backup"
        || run.state != "running"
        || media_request.phase != "full_readback"
        || media_request.state != "pending"
        || !parent_waiting
    {
        blockers.push(backup_media_blocker(
            "request_not_waiting_for_media",
            "request",
            Some(backup_request_id),
            Some(media_request.id),
            "the backup is no longer waiting for this readback tape",
            "open_backup",
        ));
    }
    if !drive_lease_live {
        blockers.push(backup_media_blocker(
            "resource_lease_lost",
            "drive",
            Some(run.drive_id),
            None,
            "the backup worker no longer owns the tape drive",
            "refresh",
        ));
    }
    if !volume_lease_live {
        blockers.push(backup_media_blocker(
            "media_lease_lost",
            "media",
            volume.as_ref().map(|volume| volume.cartridge_id),
            volume.as_ref().map(|volume| volume.id),
            "the backup worker no longer owns the requested archive tape",
            "refresh",
        ));
    }
    if volume.as_ref().is_none_or(|volume| {
        media_request.expected_cartridge_id != Some(volume.cartridge_id)
            || media_request.expected_engine_volume_name.as_deref()
                != volume.engine_volume_name.as_deref()
            || !matches!(volume.state.as_str(), "written" | "verified")
    }) {
        blockers.push(backup_media_blocker(
            "archive_volume_mismatch",
            "media",
            media_request.expected_cartridge_id,
            Some(media_request.id),
            "the requested readback tape no longer matches the retained archive order",
            "open_backup",
        ));
    }

    let mut qualification_run_id = None;
    if let Some(drive) = &drive {
        if drive.stable_id != run.expected_stable_id
            || drive.observed_path.as_deref() != Some(run.expected_path.as_str())
            || drive.vendor != run.expected_vendor
            || drive.model != run.expected_model
            || drive.serial != run.expected_serial
            || drive.wwn != run.expected_wwn
            || drive.firmware != run.expected_firmware
        {
            blockers.push(backup_media_blocker(
                "drive_binding_changed",
                "drive",
                Some(drive.id),
                None,
                "the tape drive no longer matches the hardware binding retained by this backup",
                "reconcile_drive",
            ));
        } else if let Some(reason) = drive_motion_blocker(drive) {
            let (code, action) = drive_readiness_code(&reason);
            blockers.push(backup_media_blocker(
                code,
                "drive",
                Some(drive.id),
                None,
                reason,
                action,
            ));
        } else if let Some(reason) = loaded_tape_identity_blocker(drive) {
            blockers.push(backup_media_blocker(
                "loaded_tape_identity_unknown",
                "drive",
                Some(drive.id),
                media_request.expected_cartridge_id,
                reason,
                "check_loaded_tape",
            ));
        } else if detected_loaded_cartridge_id(drive)
            .is_some_and(|loaded_id| Some(loaded_id) != media_request.expected_cartridge_id)
        {
            blockers.push(backup_media_blocker(
                "wrong_tape_loaded",
                "drive",
                Some(drive.id),
                media_request.expected_cartridge_id,
                "the loaded tape does not match the archive volume requested for readback",
                "load_tape",
            ));
        }
    } else {
        blockers.push(backup_media_blocker(
            "drive_not_present",
            "drive",
            Some(run.drive_id),
            None,
            "the retained tape drive is no longer registered",
            "connect_drive",
        ));
    }

    if let (Some(drive), Some(volume), Some(cartridge)) = (&drive, &volume, &cartridge) {
        if let Some(reason) = readback_identity_status_blocker(&cartridge.identity_status) {
            blockers.push(backup_media_blocker(
                "media_identity_conflict",
                "media",
                Some(cartridge.id),
                Some(volume.id),
                reason,
                "reconcile_media",
            ));
        } else if cartridge.internal_label != volume.expected_cartridge_label
            || cartridge.media_generation != volume.expected_media_generation
            || cartridge.media_format != volume.expected_media_format
        {
            blockers.push(backup_media_blocker(
                "media_identity_conflict",
                "media",
                Some(cartridge.id),
                Some(volume.id),
                "the registered tape metadata no longer matches the retained archive volume",
                "reconcile_media",
            ));
        } else {
            qualification_run_id =
                single_tape_qualification_passed_id(&mut transaction, drive, cartridge.id).await?;
            if qualification_run_id.is_none() {
                blockers.push(missing_readback_qualification_blocker(
                    drive.id,
                    cartridge.id,
                ));
            }
        }
    } else if volume.is_some() && cartridge.is_none() {
        blockers.push(backup_media_blocker(
            "media_not_registered",
            "media",
            volume.as_ref().map(|volume| volume.cartridge_id),
            volume.as_ref().map(|volume| volume.id),
            "the requested archive tape is no longer registered",
            "reconcile_media",
        ));
    }

    let candidate = if blockers.is_empty() {
        let drive = drive
            .as_ref()
            .expect("readback readiness checked the drive");
        let volume = volume
            .as_ref()
            .expect("readback readiness checked the volume");
        let cartridge = cartridge
            .as_ref()
            .expect("readback readiness checked the cartridge");
        Some(BackupMediaReadinessCandidate {
            drive_id: drive.id,
            stable_id: drive.stable_id.clone(),
            device_path: drive
                .observed_path
                .clone()
                .expect("motion-safe readiness requires an observed path"),
            cartridge_id: cartridge.id,
            cartridge_label: cartridge.internal_label.clone(),
            media_generation: cartridge.media_generation,
            media_format: cartridge.media_format.clone(),
            qualification_run_id: qualification_run_id
                .expect("readback readiness requires a passed setup test"),
            required_confirmation: Some(format!(
                "LOAD {} FOR BACKUP {} READBACK VOLUME {}",
                volume.expected_cartridge_label, backup_request_id, volume.volume_order
            )),
        })
    } else {
        None
    };
    let candidates = candidate.iter().cloned().collect::<Vec<_>>();
    let blockers_matched = blockers.len();
    let candidate_count = usize::from(candidate.is_some());
    let readiness = BackupMediaReadiness {
        state: if candidate.is_some() {
            "ready".to_owned()
        } else {
            "blocked".to_owned()
        },
        profile_id,
        backup_request_id: Some(backup_request_id),
        candidates,
        recommended_candidate: candidate,
        blockers,
        counts: BackupMediaReadinessCounts {
            drives_total: i64::from(drive.is_some()),
            drives_evaluated: usize::from(drive.is_some()),
            cartridges_total: i64::from(cartridge.is_some()),
            cartridges_evaluated: usize::from(cartridge.is_some()),
            pairs_evaluated: usize::from(drive.is_some() && cartridge.is_some()),
            candidates_matched: candidate_count,
            candidates_returned: candidate_count,
            blockers_matched,
            blockers_returned: blockers_matched,
        },
        limits: backup_media_readiness_limits(),
        truncated: BackupMediaReadinessTruncation::default(),
    };
    transaction.commit().await?;
    Ok(BackupMediaReadinessResult::Readiness(Box::new(readiness)))
}

#[derive(Debug, FromRow)]
struct BackupMediaReadinessPairRow {
    drive_id: Uuid,
    cartridge_id: Uuid,
    qualification_run_id: Option<Uuid>,
    busy: bool,
}

/// Returns a read-only preview of exact media pairs that the destructive
/// assignment transaction would currently accept. The mutation and worker
/// always repeat every gate under locks; callers must not treat this preview as
/// authority to write.
pub async fn backup_media_readiness(
    pool: &PgPool,
    profile_id: Uuid,
    backup_request: Option<(Uuid, Uuid)>,
) -> Result<BackupMediaReadinessResult, sqlx::Error> {
    backup_media_readiness_inner(pool, profile_id, backup_request, None).await
}

pub async fn backup_continuation_media_readiness(
    pool: &PgPool,
    profile_id: Uuid,
    data_run_id: Uuid,
) -> Result<BackupMediaReadinessResult, sqlx::Error> {
    backup_media_readiness_inner(pool, profile_id, None, Some(data_run_id)).await
}

async fn backup_media_readiness_inner(
    pool: &PgPool,
    profile_id: Uuid,
    backup_request: Option<(Uuid, Uuid)>,
    ignored_data_run_id: Option<Uuid>,
) -> Result<BackupMediaReadinessResult, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let profile = sqlx::query_as::<_, SingleTapeDataProfileRecord>(&format!(
        "{SINGLE_TAPE_DATA_PROFILE_SELECT} WHERE id = $1"
    ))
    .bind(profile_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(profile) = profile else {
        transaction.rollback().await?;
        return Ok(BackupMediaReadinessResult::NotFound);
    };
    let request_id = backup_request.map(|(request_id, _)| request_id);
    let mut blockers = Vec::new();
    if let Some((request_id, job_run_id)) = backup_request {
        let waiting = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(
                 SELECT 1
                 FROM backup_requests request
                 JOIN job_runs run ON run.id = request.job_run_id
                 WHERE request.id = $1 AND request.profile_id = $2
                   AND request.job_run_id = $3
                   AND request.assigned_data_run_id IS NULL
                   AND request.cancelled_at IS NULL
                   AND run.state = 'waiting_for_media'
                   AND run.finished_at IS NULL)",
        )
        .bind(request_id)
        .bind(profile_id)
        .bind(job_run_id)
        .fetch_one(&mut *transaction)
        .await?;
        if !waiting {
            blockers.push(backup_media_blocker(
                "request_not_waiting_for_media",
                "request",
                Some(request_id),
                None,
                "the backup request is no longer waiting for a tape",
                "open_backup",
            ));
        }
    }
    if profile.workflow_kind != "backup" {
        blockers.push(backup_media_blocker(
            "profile_wrong_workflow",
            "profile",
            Some(profile_id),
            None,
            "the selected profile is not an operational backup",
            "open_backup",
        ));
    }
    if !profile.enabled {
        blockers.push(backup_media_blocker(
            "profile_disabled",
            "profile",
            Some(profile_id),
            None,
            "the selected backup is disabled",
            "open_backup",
        ));
    }
    if profile.production_eligible || !profile.immutable_snapshot_confirmed {
        blockers.push(backup_media_blocker(
            "profile_safety_contract_invalid",
            "profile",
            Some(profile_id),
            None,
            "the backup profile no longer has the required read-only snapshot safety contract",
            "choose_snapshot",
        ));
    }
    let snapshot = sqlx::query_as::<_, SingleTapeSnapshotBinding>(
        "SELECT id, source_id, snapshot_guid, snapshot_name, logical_root,
                physical_path, released_at
         FROM snapshots WHERE id = $1",
    )
    .bind(profile.source_snapshot_id)
    .fetch_optional(&mut *transaction)
    .await?;
    if snapshot.as_ref().is_none_or(|snapshot| {
        snapshot.source_id != profile.source_id
            || snapshot.released_at.is_some()
            || snapshot.logical_root != profile.logical_root
            || snapshot.physical_path.as_deref() != Some(profile.source_mount_path.as_str())
    }) {
        blockers.push(backup_media_blocker(
            "snapshot_unavailable",
            "profile",
            Some(profile_id),
            None,
            "the saved read-only snapshot is unavailable or no longer matches this backup",
            "choose_snapshot",
        ));
    }
    if !blockers.is_empty() {
        let counts = unevaluated_backup_media_readiness_counts(blockers.len());
        transaction.commit().await?;
        return Ok(BackupMediaReadinessResult::Readiness(Box::new(
            BackupMediaReadiness {
                state: "blocked".to_owned(),
                profile_id,
                backup_request_id: request_id,
                candidates: Vec::new(),
                recommended_candidate: None,
                blockers,
                counts,
                limits: backup_media_readiness_limits(),
                truncated: BackupMediaReadinessTruncation::default(),
            },
        )));
    }

    let drives_total = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM drives")
        .fetch_one(&mut *transaction)
        .await?;
    let drives = sqlx::query_as::<_, DriveRecord>(&format!(
        "{DRIVE_SELECT}
         ORDER BY d.reconciled DESC,
                  (d.observed_path IS NOT NULL AND d.observed_path = d.expected_path) DESC,
                  d.last_observed_at DESC NULLS LAST, d.stable_id, d.id
         LIMIT $1"
    ))
    .bind(BACKUP_READINESS_DRIVE_LIMIT as i64)
    .fetch_all(&mut *transaction)
    .await?;
    let cartridges_total = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM cartridges c
         WHERE $1::uuid IS NULL OR c.pool_id = $1",
    )
    .bind(profile.media_pool_id)
    .fetch_one(&mut *transaction)
    .await?;
    let cartridges = sqlx::query_as::<_, QualificationCartridge>(&format!(
        "{QUALIFICATION_CARTRIDGE_SELECT}
         WHERE $1::uuid IS NULL OR c.pool_id = $1
         ORDER BY c.worm,
                  (c.health_status IN ('write_in_progress', 'write_unverified')),
                  (c.identity_status IN ('foreign', 'mismatch')),
                  (c.reserved_by IS NOT NULL), active_holds, has_content,
                  c.internal_label, c.id
         LIMIT $2"
    ))
    .bind(profile.media_pool_id)
    .bind(BACKUP_READINESS_CARTRIDGE_LIMIT as i64)
    .fetch_all(&mut *transaction)
    .await?;
    let drives_evaluated = drives.len();
    let cartridges_evaluated = cartridges.len();
    let mut truncated = BackupMediaReadinessTruncation {
        drives: drives_total > drives_evaluated as i64,
        cartridges: cartridges_total > cartridges_evaluated as i64,
        ..BackupMediaReadinessTruncation::default()
    };
    if drives_total == 0 {
        blockers.push(backup_media_blocker(
            "no_tape_drive",
            "system",
            None,
            None,
            "no tape drive has been discovered",
            "connect_drive",
        ));
    }
    if cartridges_total == 0 {
        blockers.push(backup_media_blocker(
            if profile.media_pool_id.is_some() {
                "no_media_in_pool"
            } else {
                "no_registered_media"
            },
            "system",
            None,
            profile.media_pool_id,
            if profile.media_pool_id.is_some() {
                "no tape is registered in this backup's media pool"
            } else {
                "no scratch tape has been registered"
            },
            if profile.media_pool_id.is_some() {
                "open_media"
            } else {
                "prepare_tape"
            },
        ));
    }
    let native_continuation =
        ignored_data_run_id.is_some() && profile.format_version == NATIVE_FORMAT_NAME;
    let mut ready_drives = Vec::new();
    for drive in drives {
        if let Some(reason) = drive_motion_blocker(&drive) {
            let (code, action) = drive_readiness_code(&reason);
            blockers.push(backup_media_blocker(
                code,
                "drive",
                Some(drive.id),
                None,
                reason,
                action,
            ));
        } else if native_continuation && loaded_prepared_cartridge_id(&drive).is_none() {
            blockers.push(backup_media_blocker(
                "loaded_tape_preparation_required",
                "drive",
                Some(drive.id),
                None,
                "Load a prepared scratch tape and wait for TapeScale to read its ID.",
                "load_tape",
            ));
        } else if let Some(reason) = loaded_tape_identity_blocker(&drive) {
            blockers.push(backup_media_blocker(
                "loaded_tape_identity_unknown",
                "drive",
                Some(drive.id),
                None,
                reason,
                "prepare_tape",
            ));
        } else {
            ready_drives.push(drive);
        }
    }
    let mut ready_cartridges = Vec::new();
    for cartridge in cartridges {
        let reason = if matches!(
            cartridge.health_status.as_str(),
            "write_in_progress" | "write_unverified"
        ) {
            Some("the tape has an unverified prior write".to_owned())
        } else {
            qualification_cartridge_blocker(&cartridge, None)
        };
        if let Some(reason) = reason {
            let (code, action) = if reason.contains("unverified prior write") {
                ("media_write_unverified", "prepare_tape")
            } else {
                cartridge_readiness_code(&reason)
            };
            blockers.push(backup_media_blocker(
                code,
                "cartridge",
                Some(cartridge.id),
                None,
                reason,
                action,
            ));
        } else {
            ready_cartridges.push(cartridge);
        }
    }

    let ready_drive_ids = ready_drives
        .iter()
        .map(|drive| drive.id)
        .collect::<Vec<_>>();
    let ready_cartridge_ids = ready_cartridges
        .iter()
        .map(|cartridge| cartridge.id)
        .collect::<Vec<_>>();
    let pair_count = ready_drive_ids
        .len()
        .saturating_mul(ready_cartridge_ids.len());
    let pair_rows = if ready_drive_ids.is_empty() || ready_cartridge_ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as::<_, BackupMediaReadinessPairRow>(
            "WITH drive_ids AS (
                 SELECT drive_id, drive_order
                 FROM unnest($1::uuid[]) WITH ORDINALITY AS selected(drive_id, drive_order)
             ), cartridge_ids AS (
                 SELECT cartridge_id, cartridge_order
                 FROM unnest($2::uuid[]) WITH ORDINALITY AS selected(cartridge_id, cartridge_order)
             ), pairs AS (
                 SELECT drive_id, cartridge_id, drive_order, cartridge_order
                 FROM drive_ids CROSS JOIN cartridge_ids
             )
             SELECT pair.drive_id, pair.cartridge_id,
                    CASE WHEN latest.state = 'passed'
                                   AND latest.result->>'maximum_block_size_bytes' = '262144'
                              THEN latest.id END
                        AS qualification_run_id,
                    EXISTS(
                        SELECT 1 FROM drive_operations operation
                        WHERE operation.drive_id = pair.drive_id
                          AND operation.state IN ('queued', 'running')
                        UNION ALL
                        SELECT 1 FROM qualification_runs active_qualification
                        WHERE (active_qualification.drive_id = pair.drive_id
                               OR active_qualification.cartridge_id = pair.cartridge_id)
                          AND active_qualification.state IN ('queued', 'running')
                        UNION ALL
                        SELECT 1 FROM single_tape_data_runs data_run
                        WHERE (data_run.profile_id = $3
                               OR data_run.drive_id = pair.drive_id
                               OR data_run.cartridge_id = pair.cartridge_id)
                          AND ($5::uuid IS NULL OR data_run.id <> $5)
                          AND data_run.state IN ('queued', 'running')
                        UNION ALL
                        SELECT 1 FROM resource_leases lease
                        WHERE ((lease.resource_kind = 'drive'
                                AND lease.resource_id = pair.drive_id::text)
                               OR (lease.resource_kind = 'media'
                                   AND lease.resource_id = pair.cartridge_id::text))
                          AND lease.released_at IS NULL AND lease.expires_at > now()
                          AND NOT ($5::uuid IS NOT NULL AND (
                              lease.id = (SELECT drive_lease_id
                                            FROM single_tape_data_runs
                                           WHERE id = $5)
                              OR lease.id IN (
                                  SELECT media_lease_id
                                    FROM single_tape_data_run_volumes
                                   WHERE single_tape_data_run_id = $5
                                     AND media_lease_id IS NOT NULL)))
                    ) AS busy
             FROM pairs pair
             JOIN drives drive ON drive.id = pair.drive_id
             JOIN cartridges cartridge ON cartridge.id = pair.cartridge_id
             LEFT JOIN LATERAL (
                 SELECT qualification.id, qualification.state, qualification.result
                 FROM qualification_runs qualification
                 WHERE qualification.drive_id = drive.id
                   AND qualification.cartridge_id = cartridge.id
                   AND qualification.expected_stable_id = drive.stable_id
                   AND qualification.expected_path = drive.observed_path
                   AND qualification.expected_vendor IS NOT DISTINCT FROM drive.vendor
                   AND qualification.expected_model IS NOT DISTINCT FROM drive.model
                   AND qualification.expected_serial IS NOT DISTINCT FROM drive.serial
                   AND qualification.expected_wwn IS NOT DISTINCT FROM drive.wwn
                   AND qualification.expected_firmware IS NOT DISTINCT FROM drive.firmware
                   AND qualification.expected_cartridge_label = cartridge.internal_label
                   AND qualification.expected_media_generation
                       IS NOT DISTINCT FROM cartridge.media_generation
                   AND qualification.expected_media_format
                       IS NOT DISTINCT FROM cartridge.media_format
                   AND qualification.engine_name = 'TapeScale Native'
                   AND qualification.engine_version IN ('1', '2')
                   AND qualification.test_kind = 'native_tape_test'
                   AND qualification.attempt > 0
                 ORDER BY qualification.created_at DESC, qualification.id DESC
                 LIMIT 1
             ) latest ON true
             ORDER BY pair.drive_order, pair.cartridge_order
             LIMIT $4",
        )
        .bind(&ready_drive_ids)
        .bind(&ready_cartridge_ids)
        .bind(profile_id)
        .bind(BACKUP_READINESS_PAIR_LIMIT as i64)
        .bind(ignored_data_run_id)
        .fetch_all(&mut *transaction)
        .await?
    };
    truncated.pairs = pair_count > pair_rows.len();
    let mut candidates = Vec::new();
    for pair in pair_rows {
        let drive = ready_drives
            .iter()
            .find(|drive| drive.id == pair.drive_id)
            .expect("the bounded pair query only returns selected drives");
        if detected_loaded_cartridge_id(drive)
            .is_some_and(|loaded_id| loaded_id != pair.cartridge_id)
        {
            continue;
        }
        let cartridge = ready_cartridges
            .iter()
            .find(|cartridge| cartridge.id == pair.cartridge_id)
            .expect("the bounded pair query only returns selected cartridges");
        if loaded_media_generation(drive).is_none()
            || loaded_media_generation(drive) != cartridge.media_generation
        {
            blockers.push(backup_media_blocker(
                "loaded_tape_generation_mismatch",
                "pair",
                Some(pair.drive_id),
                Some(pair.cartridge_id),
                "The drive did not report the expected LTO generation for this tape.",
                if native_continuation {
                    "load_tape"
                } else {
                    "prepare_tape"
                },
            ));
            continue;
        }
        if pair.busy {
            blockers.push(backup_media_blocker(
                "resource_busy",
                "pair",
                Some(pair.drive_id),
                Some(pair.cartridge_id),
                "the backup, drive, or tape already has active work",
                "wait",
            ));
            continue;
        }
        let Some(qualification_run_id) = pair.qualification_run_id else {
            blockers.push(backup_media_blocker(
                "setup_test_required",
                "pair",
                Some(pair.drive_id),
                Some(pair.cartridge_id),
                "this exact drive and tape need the setup test before backup use",
                if native_continuation {
                    "load_tape"
                } else {
                    "prepare_tape"
                },
            ));
            continue;
        };
        let required_confirmation = request_id.map(|request_id| {
            format!(
                "OVERWRITE {} FOR BACKUP {request_id}",
                cartridge.internal_label
            )
        });
        candidates.push(BackupMediaReadinessCandidate {
            drive_id: drive.id,
            stable_id: drive.stable_id.clone(),
            device_path: drive
                .observed_path
                .clone()
                .expect("drive readiness requires an observed path"),
            cartridge_id: cartridge.id,
            cartridge_label: cartridge.internal_label.clone(),
            media_generation: cartridge.media_generation,
            media_format: cartridge.media_format.clone(),
            qualification_run_id,
            required_confirmation,
        });
    }
    if truncated.drives || truncated.cartridges || truncated.pairs {
        blockers.insert(
            0,
            backup_media_blocker(
                "readiness_scan_truncated",
                "system",
                None,
                None,
                "the bounded readiness preview did not inspect the complete drive and tape inventory",
                "open_media",
            ),
        );
    }
    let candidates_matched = candidates.len();
    truncated.candidates = candidates_matched > BACKUP_READINESS_CANDIDATE_LIMIT;
    candidates.truncate(BACKUP_READINESS_CANDIDATE_LIMIT);
    let recommended_candidate = (candidates_matched == 1).then(|| candidates[0].clone());
    let state = if candidates_matched == 0 {
        "blocked"
    } else if candidates_matched == 1 {
        "ready"
    } else {
        "selection_required"
    };
    let blockers_matched = blockers.len();
    truncated.blockers = blockers_matched > BACKUP_READINESS_BLOCKER_LIMIT;
    blockers.truncate(BACKUP_READINESS_BLOCKER_LIMIT);
    let counts = BackupMediaReadinessCounts {
        drives_total,
        drives_evaluated,
        cartridges_total,
        cartridges_evaluated,
        pairs_evaluated: pair_count.min(BACKUP_READINESS_PAIR_LIMIT),
        candidates_matched,
        candidates_returned: candidates.len(),
        blockers_matched,
        blockers_returned: blockers.len(),
    };
    transaction.commit().await?;
    Ok(BackupMediaReadinessResult::Readiness(Box::new(
        BackupMediaReadiness {
            state: state.to_owned(),
            profile_id,
            backup_request_id: request_id,
            candidates,
            recommended_candidate,
            blockers,
            counts,
            limits: backup_media_readiness_limits(),
            truncated,
        },
    )))
}

#[allow(clippy::too_many_arguments)]
pub async fn attach_single_tape_backup_run(
    pool: &PgPool,
    profile_id: Uuid,
    request_id: Uuid,
    job_run_id: Uuid,
    trigger_kind: &str,
    scheduled_occurrence: Option<&str>,
    retention_days: i32,
    drive_id: Uuid,
    expected_stable_id: &str,
    cartridge_id: Uuid,
    typed_cartridge_label: &str,
    loaded_media_confirmed: bool,
    destructive_overwrite_confirmed: bool,
    encryption_deviation_confirmed: bool,
) -> Result<QueueSingleTapeDataRunResult, sqlx::Error> {
    queue_single_tape_data_run_inner(
        pool,
        profile_id,
        drive_id,
        expected_stable_id,
        cartridge_id,
        typed_cartridge_label,
        loaded_media_confirmed,
        destructive_overwrite_confirmed,
        encryption_deviation_confirmed,
        Some(ExistingBackupRequest {
            request_id,
            job_run_id,
            trigger_kind: trigger_kind.to_owned(),
            scheduled_occurrence: scheduled_occurrence.map(ToOwned::to_owned),
            retention_days,
        }),
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn queue_single_tape_data_run_inner(
    pool: &PgPool,
    profile_id: Uuid,
    drive_id: Uuid,
    expected_stable_id: &str,
    cartridge_id: Uuid,
    typed_cartridge_label: &str,
    scratch_media_confirmed: bool,
    destructive_overwrite_confirmed: bool,
    encryption_deviation_confirmed: bool,
    backup_request: Option<ExistingBackupRequest>,
) -> Result<QueueSingleTapeDataRunResult, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let profile = sqlx::query_as::<_, SingleTapeDataProfileRecord>(&format!(
        "{SINGLE_TAPE_DATA_PROFILE_SELECT} WHERE id = $1 FOR UPDATE"
    ))
    .bind(profile_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(mut profile) = profile else {
        transaction.rollback().await?;
        return Ok(QueueSingleTapeDataRunResult::NotFound);
    };
    let snapshot = sqlx::query_as::<_, SingleTapeSnapshotBinding>(
        "SELECT id, source_id, snapshot_guid, snapshot_name, logical_root,
                physical_path, released_at
         FROM snapshots WHERE id = $1 FOR UPDATE",
    )
    .bind(profile.source_snapshot_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let drive = sqlx::query_as::<_, DriveRecord>(&format!(
        "{DRIVE_SELECT} WHERE d.id = $1 FOR UPDATE OF d"
    ))
    .bind(drive_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let cartridge = sqlx::query_as::<_, QualificationCartridge>(&format!(
        "{QUALIFICATION_CARTRIDGE_SELECT} WHERE c.id = $1 FOR UPDATE OF c"
    ))
    .bind(cartridge_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let (Some(snapshot), Some(drive), Some(cartridge)) = (snapshot, drive, cartridge) else {
        transaction.rollback().await?;
        return Ok(QueueSingleTapeDataRunResult::NotFound);
    };

    let is_backup = backup_request.is_some();
    let (compression_mode, resolved_compression, spanning_enabled, data_delivery) = if is_backup {
        let Some(policy_id) = profile.policy_id else {
            transaction.rollback().await?;
            return Ok(QueueSingleTapeDataRunResult::Blocked(
                "the backup profile has no protection policy".to_owned(),
            ));
        };
        let settings = sqlx::query_as::<_, (String, bool, String)>(
            "SELECT compression_mode, spanning_enabled, data_delivery
               FROM protection_policies WHERE id = $1 FOR SHARE",
        )
        .bind(policy_id)
        .fetch_optional(&mut *transaction)
        .await?;
        let Some((requested, spanning, data_delivery)) = settings else {
            transaction.rollback().await?;
            return Ok(QueueSingleTapeDataRunResult::Blocked(
                "the backup protection policy is unavailable".to_owned(),
            ));
        };
        let resolved = match requested.as_str() {
            "auto" | "zstd" => "zstd",
            "none" => "none",
            "gzip" => "gzip",
            "lzo" | "lz4" => "lz4",
            _ => {
                transaction.rollback().await?;
                return Ok(QueueSingleTapeDataRunResult::Blocked(
                    "the configured compression mode is unsupported".to_owned(),
                ));
            }
        };
        if data_delivery != "disk_spool" {
            transaction.rollback().await?;
            return Ok(QueueSingleTapeDataRunResult::Blocked(
                "TapeScale Native requires complete disk staging before tape motion".to_owned(),
            ));
        }
        (requested, resolved.to_owned(), spanning, data_delivery)
    } else {
        (
            "none".to_owned(),
            "none".to_owned(),
            false,
            "disk_spool".to_owned(),
        )
    };
    if let Some(request) = &backup_request {
        let valid_request = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(
                 SELECT 1
                 FROM backup_requests request
                 JOIN job_runs run ON run.id = request.job_run_id
                 WHERE request.id = $1 AND request.profile_id = $2
                   AND request.job_run_id = $3
                   AND request.assigned_data_run_id IS NULL
                   AND request.cancelled_at IS NULL
                   AND run.state = 'waiting_for_media'
                   AND run.finished_at IS NULL)",
        )
        .bind(request.request_id)
        .bind(profile_id)
        .bind(request.job_run_id)
        .fetch_one(&mut *transaction)
        .await?;
        if !valid_request {
            transaction.rollback().await?;
            return Ok(QueueSingleTapeDataRunResult::Blocked(
                "the backup request is no longer waiting for media".to_owned(),
            ));
        }
        if profile.workflow_kind == "backup"
            && (profile.engine_name != NATIVE_ENGINE_NAME
                || profile.engine_version != NATIVE_ENGINE_VERSION
                || profile.adapter_version != NATIVE_ADAPTER_VERSION
                || profile.format_version != NATIVE_FORMAT_NAME
                || profile.archive_codec != "dar")
        {
            let request_correlation_id =
                sqlx::query_scalar::<_, Uuid>("SELECT correlation_id FROM job_runs WHERE id = $1")
                    .bind(request.job_run_id)
                    .fetch_one(&mut *transaction)
                    .await?;
            let previous_binding = json!({
                "engine_name": &profile.engine_name,
                "engine_version": &profile.engine_version,
                "adapter_version": &profile.adapter_version,
                "format_version": &profile.format_version,
                "archive_codec": &profile.archive_codec
            });
            let updated = sqlx::query(
                "UPDATE single_tape_data_profiles
                    SET engine_name = $1, engine_version = $2,
                        adapter_version = $3, format_version = $4,
                        archive_codec = 'dar', updated_at = now()
                  WHERE id = $5 AND workflow_kind = 'backup'",
            )
            .bind(NATIVE_ENGINE_NAME)
            .bind(NATIVE_ENGINE_VERSION)
            .bind(NATIVE_ADAPTER_VERSION)
            .bind(NATIVE_FORMAT_NAME)
            .bind(profile_id)
            .execute(&mut *transaction)
            .await?;
            if updated.rows_affected() != 1 {
                transaction.rollback().await?;
                return Ok(QueueSingleTapeDataRunResult::Blocked(
                    "the operational backup profile could not be upgraded to TapeScale Native v2"
                        .to_owned(),
                ));
            }
            sqlx::query(
                "INSERT INTO audit_events
                    (id, actor_label, action, object_type, object_id,
                     requested, result, correlation_id)
                 VALUES ($1, 'TapeScale backup controller',
                         'backup.profile.engine_upgrade',
                         'single_tape_data_profile', $2, $3, 'upgraded', $4)",
            )
            .bind(Uuid::now_v7())
            .bind(profile_id.to_string())
            .bind(json!({
                "from": previous_binding,
                "to": {
                    "engine_name": NATIVE_ENGINE_NAME,
                    "engine_version": NATIVE_ENGINE_VERSION,
                    "adapter_version": NATIVE_ADAPTER_VERSION,
                    "format_version": NATIVE_FORMAT_NAME,
                    "archive_codec": "dar"
                },
                "reason": "media assignment requires the bounded rolling-spool writer",
                "backup_request_id": request.request_id
            }))
            .bind(request_correlation_id)
            .execute(&mut *transaction)
            .await?;
            profile.engine_name = NATIVE_ENGINE_NAME.to_owned();
            profile.engine_version = NATIVE_ENGINE_VERSION.to_owned();
            profile.adapter_version = NATIVE_ADAPTER_VERSION.to_owned();
            profile.format_version = NATIVE_FORMAT_NAME.to_owned();
            profile.archive_codec = "dar".to_owned();
        }
    }

    let qualification_passed =
        single_tape_write_qualification_passed(&mut transaction, &drive, cartridge_id).await?;
    let blocker = if profile.workflow_kind
        != if is_backup {
            "backup"
        } else {
            "recovery_exercise"
        } {
        Some("the selected profile belongs to a different physical workflow".to_owned())
    } else if !profile.enabled {
        Some("the selected source profile is disabled".to_owned())
    } else if profile.production_eligible {
        Some("this test-qualified single-volume workflow cannot be production eligible".to_owned())
    } else if !profile.immutable_snapshot_confirmed {
        Some(
            "the profile lacks persisted immutable-snapshot or read-only-source verification"
                .to_owned(),
        )
    } else if snapshot.source_id != profile.source_id
        || snapshot.released_at.is_some()
        || snapshot.logical_root != profile.logical_root
        || snapshot.physical_path.as_deref() != Some(profile.source_mount_path.as_str())
    {
        Some(
            "the selected active snapshot does not match the profile source and logical root"
                .to_owned(),
        )
    } else if drive.stable_id != expected_stable_id {
        Some("the requested stable identity does not match the current drive".to_owned())
    } else if !scratch_media_confirmed
        || !destructive_overwrite_confirmed
        || !encryption_deviation_confirmed
    {
        Some("loaded-media, destructive-overwrite, and unencrypted test-slice confirmations are all required".to_owned())
    } else if cartridge.internal_label != typed_cartridge_label {
        Some("the typed cartridge label does not exactly match the selected cartridge".to_owned())
    } else if profile
        .media_pool_id
        .is_some_and(|pool_id| cartridge.pool_id != Some(pool_id))
    {
        Some("the cartridge is not assigned to the backup profile's media pool".to_owned())
    } else if let Some(reason) = drive_motion_blocker(&drive) {
        Some(reason)
    } else if detected_loaded_cartridge_id(&drive).is_some_and(|id| id != cartridge.id)
        || loaded_media_generation(&drive).is_none()
        || loaded_media_generation(&drive) != cartridge.media_generation
    {
        Some(
            "the loaded tape identity or LTO generation does not match the selected cartridge"
                .to_owned(),
        )
    } else if let Some(reason) = qualification_cartridge_blocker(&cartridge, None) {
        Some(reason)
    } else if matches!(
        cartridge.health_status.as_str(),
        "write_in_progress" | "write_unverified"
    ) {
        Some(
            "the cartridge has an unverified prior write; reconcile or requalify it before another write"
                .to_owned(),
        )
    } else if !qualification_passed {
        Some("the exact drive, firmware, path, and cartridge need a passed physical qualification before a data write".to_owned())
    } else {
        None
    };
    if let Some(reason) = blocker {
        transaction.rollback().await?;
        return Ok(QueueSingleTapeDataRunResult::Blocked(reason));
    }

    let busy = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(
             SELECT 1 FROM drive_operations
             WHERE drive_id = $1 AND state IN ('queued', 'running')
             UNION ALL
             SELECT 1 FROM qualification_runs
             WHERE (drive_id = $1 OR cartridge_id = $2)
               AND state IN ('queued', 'running')
             UNION ALL
             SELECT 1 FROM single_tape_data_runs
             WHERE (profile_id = $3 OR drive_id = $1 OR cartridge_id = $2)
               AND state IN ('queued', 'running')
             UNION ALL
             SELECT 1 FROM resource_leases
             WHERE ((resource_kind = 'drive' AND resource_id = $1::text)
                 OR (resource_kind = 'media' AND resource_id = $2::text))
               AND released_at IS NULL AND expires_at > now()
         )",
    )
    .bind(drive_id)
    .bind(cartridge_id)
    .bind(profile_id)
    .fetch_one(&mut *transaction)
    .await?;
    if busy {
        transaction.rollback().await?;
        return Ok(QueueSingleTapeDataRunResult::Blocked(
            "the profile, drive, or cartridge already has queued work or an active controller lease"
                .to_owned(),
        ));
    }

    let expected_path = drive
        .observed_path
        .as_deref()
        .expect("the data gate requires an observed path");
    let id = Uuid::now_v7();
    let (
        job_run_id,
        correlation_id,
        workflow_kind,
        trigger_kind,
        scheduled_occurrence,
        retention_days,
        transition_from,
    ) = if let Some(request) = &backup_request {
        let correlation_id = sqlx::query_scalar::<_, Uuid>(
            "SELECT correlation_id FROM job_runs WHERE id = $1 FOR UPDATE",
        )
        .bind(request.job_run_id)
        .fetch_one(&mut *transaction)
        .await?;
        let updated = sqlx::query(
            "UPDATE job_runs
             SET state = 'queued', source_snapshot_id = $1
             WHERE id = $2 AND job_id = $3 AND state = 'waiting_for_media'
               AND finished_at IS NULL",
        )
        .bind(snapshot.id)
        .bind(request.job_run_id)
        .bind(profile.job_id)
        .execute(&mut *transaction)
        .await?;
        if updated.rows_affected() != 1 {
            transaction.rollback().await?;
            return Ok(QueueSingleTapeDataRunResult::Blocked(
                "the backup request changed while media was being assigned".to_owned(),
            ));
        }
        (
            request.job_run_id,
            correlation_id,
            "backup".to_owned(),
            request.trigger_kind.clone(),
            request.scheduled_occurrence.clone(),
            request.retention_days,
            Some("waiting_for_media"),
        )
    } else {
        let job_run_id = Uuid::now_v7();
        let correlation_id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO job_runs
                (id, job_id, attempt, state, correlation_id, source_snapshot_id)
             VALUES ($1, $2, 1, 'queued', $3, $4)",
        )
        .bind(job_run_id)
        .bind(profile.job_id)
        .bind(correlation_id)
        .bind(snapshot.id)
        .execute(&mut *transaction)
        .await?;
        (
            job_run_id,
            correlation_id,
            "recovery_exercise".to_owned(),
            "attended".to_owned(),
            None,
            28,
            None,
        )
    };
    // New operational work always uses the bounded rolling layout. The
    // mutable profile was normalized above, while already-created run rows
    // remain untouched as immutable historical evidence.
    let native_layout_version = if is_backup { 2_i16 } else { 1_i16 };
    sqlx::query(
        "INSERT INTO single_tape_data_runs
            (id, profile_id, job_run_id, source_snapshot_id, drive_id, cartridge_id,
             expected_stable_id, expected_path, expected_vendor, expected_model,
             expected_serial, expected_wwn, expected_firmware,
             expected_cartridge_label, expected_media_generation, expected_media_format,
             source_mount_path, restore_root_path, logical_root,
             engine_name, engine_version, adapter_version, format_version,
             scratch_media_confirmed, destructive_overwrite_confirmed,
             encryption_deviation_confirmed, workflow_kind, trigger_kind,
             requested_level, scheduled_occurrence, retention_days,
             compression_mode, resolved_compression, spanning_enabled, data_delivery,
             requested_by_label, correlation_id, native_layout_version)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10,
                 $11, $12, $13, $14, $15, $16, $17, $18, $19,
                 $20, $21, $22, $23, $24, $25, $26, $27, $28,
                 'full', $29, $30, $31, $32, $33, $34, 'local-api', $35, $36)",
    )
    .bind(id)
    .bind(profile_id)
    .bind(job_run_id)
    .bind(snapshot.id)
    .bind(drive_id)
    .bind(cartridge_id)
    .bind(expected_stable_id)
    .bind(expected_path)
    .bind(&drive.vendor)
    .bind(&drive.model)
    .bind(&drive.serial)
    .bind(&drive.wwn)
    .bind(&drive.firmware)
    .bind(&cartridge.internal_label)
    .bind(cartridge.media_generation)
    .bind(&cartridge.media_format)
    .bind(&profile.source_mount_path)
    .bind(&profile.restore_root_path)
    .bind(&profile.logical_root)
    .bind(&profile.engine_name)
    .bind(&profile.engine_version)
    .bind(&profile.adapter_version)
    .bind(&profile.format_version)
    .bind(scratch_media_confirmed)
    .bind(destructive_overwrite_confirmed)
    .bind(encryption_deviation_confirmed)
    .bind(&workflow_kind)
    .bind(&trigger_kind)
    .bind(&scheduled_occurrence)
    .bind(retention_days)
    .bind(&compression_mode)
    .bind(&resolved_compression)
    .bind(spanning_enabled)
    .bind(&data_delivery)
    .bind(correlation_id)
    .bind(native_layout_version)
    .execute(&mut *transaction)
    .await?;
    sqlx::query(
        "INSERT INTO single_tape_data_run_volumes
            (single_tape_data_run_id, volume_order, cartridge_id,
             expected_cartridge_label, expected_media_generation,
             expected_media_format, state, native_layout_version)
         VALUES ($1, 1, $2, $3, $4, $5, 'authorized', $6)",
    )
    .bind(id)
    .bind(cartridge_id)
    .bind(&cartridge.internal_label)
    .bind(cartridge.media_generation)
    .bind(&cartridge.media_format)
    .bind(native_layout_version)
    .execute(&mut *transaction)
    .await?;
    if let Some(request) = &backup_request {
        let assigned = sqlx::query(
            "UPDATE backup_requests SET assigned_data_run_id = $1
             WHERE id = $2 AND assigned_data_run_id IS NULL AND cancelled_at IS NULL",
        )
        .bind(id)
        .bind(request.request_id)
        .execute(&mut *transaction)
        .await?;
        if assigned.rows_affected() != 1 {
            transaction.rollback().await?;
            return Ok(QueueSingleTapeDataRunResult::Blocked(
                "the backup request could not retain its exact media assignment".to_owned(),
            ));
        }
        sqlx::query(
            "INSERT INTO backup_request_events
                (backup_request_id, event_type, evidence, actor_label, correlation_id)
             VALUES ($1, 'assignment_recorded', $2, 'local-api', $3)",
        )
        .bind(request.request_id)
        .bind(json!({
            "single_tape_data_run_id": id,
            "drive_id": drive_id,
            "stable_id": expected_stable_id,
            "cartridge_id": cartridge_id,
            "cartridge_label": typed_cartridge_label,
            "assignment_only": true,
            "safety_authority": false
        }))
        .bind(correlation_id)
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "INSERT INTO audit_events
                (id, actor_label, action, object_type, object_id,
                 requested, result, correlation_id)
             VALUES ($1, 'local-api', 'backup.request.assign', 'backup_request',
                     $2, $3, 'queued', $4)",
        )
        .bind(Uuid::now_v7())
        .bind(request.request_id.to_string())
        .bind(json!({
            "single_tape_data_run_id": id,
            "drive_id": drive_id,
            "cartridge_id": cartridge_id
        }))
        .bind(correlation_id)
        .execute(&mut *transaction)
        .await?;
    }
    let reservation = format!("single_tape_data:{id}");
    sqlx::query("UPDATE cartridges SET reserved_by = $1, updated_at = now() WHERE id = $2")
        .bind(&reservation)
        .bind(cartridge_id)
        .execute(&mut *transaction)
        .await?;
    append_job_transition(
        &mut transaction,
        job_run_id,
        transition_from,
        "queued",
        if is_backup {
            "exact drive and cartridge assigned to attended full backup"
        } else {
            "G0.2 single-tape full-file recovery exercise queued"
        },
        json!({
            "single_tape_data_run_id": id,
            "workflow_kind": &workflow_kind,
            "trigger_kind": &trigger_kind,
            "scheduled_occurrence": &scheduled_occurrence,
            "production_eligible": false
        }),
        correlation_id,
    )
    .await?;
    append_single_tape_data_event(
        &mut transaction,
        id,
        correlation_id,
        "queued",
        json!({
            "job_run_id": job_run_id,
            "snapshot_id": snapshot.id,
            "snapshot_guid": snapshot.snapshot_guid,
            "snapshot_name": snapshot.snapshot_name,
            "immutable_snapshot_confirmed": profile.immutable_snapshot_confirmed,
            "drive_id": drive_id,
            "stable_id": expected_stable_id,
            "path": expected_path,
            "cartridge_id": cartridge_id,
            "cartridge_label": cartridge.internal_label,
            "engine": profile.engine_name,
            "engine_version": profile.engine_version,
            "encryption_deviation_confirmed": encryption_deviation_confirmed,
            "compression_mode": &compression_mode,
            "resolved_compression": &resolved_compression,
            "spanning_enabled": spanning_enabled,
            "data_delivery": &data_delivery,
            "workflow_kind": &workflow_kind,
            "trigger_kind": &trigger_kind,
            "scheduled_occurrence": &scheduled_occurrence,
            "scope": if is_backup {
                "attended full-file backup with complete physical-media readback"
            } else {
                "laboratory single-tape full-file backup and physical restore comparison"
            },
            "production_eligible": false
        }),
        "local-api",
    )
    .await?;
    let run = sqlx::query_as(&format!("{SINGLE_TAPE_DATA_RUN_SELECT} WHERE id = $1"))
        .bind(id)
        .fetch_one(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(QueueSingleTapeDataRunResult::Queued(Box::new(run)))
}

pub async fn claim_next_single_tape_data_run(
    pool: &PgPool,
    worker_id: Uuid,
) -> Result<ClaimSingleTapeDataRunResult, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let run = sqlx::query_as::<_, SingleTapeDataRunRecord>(&format!(
        "{SINGLE_TAPE_DATA_RUN_SELECT}
         WHERE state = 'queued'
         ORDER BY created_at FOR UPDATE SKIP LOCKED LIMIT 1"
    ))
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(run) = run else {
        transaction.rollback().await?;
        return Ok(ClaimSingleTapeDataRunResult::Empty);
    };
    let profile = sqlx::query_as::<_, SingleTapeDataProfileRecord>(&format!(
        "{SINGLE_TAPE_DATA_PROFILE_SELECT} WHERE id = $1 FOR UPDATE"
    ))
    .bind(run.profile_id)
    .fetch_one(&mut *transaction)
    .await?;
    let drive = sqlx::query_as::<_, DriveRecord>(&format!(
        "{DRIVE_SELECT} WHERE d.id = $1 FOR UPDATE OF d"
    ))
    .bind(run.drive_id)
    .fetch_one(&mut *transaction)
    .await?;
    let cartridge = sqlx::query_as::<_, QualificationCartridge>(&format!(
        "{QUALIFICATION_CARTRIDGE_SELECT} WHERE c.id = $1 FOR UPDATE OF c"
    ))
    .bind(run.cartridge_id)
    .fetch_one(&mut *transaction)
    .await?;
    let snapshot = sqlx::query_as::<_, SingleTapeSnapshotBinding>(
        "SELECT id, source_id, snapshot_guid, snapshot_name, logical_root,
                physical_path, released_at
         FROM snapshots WHERE id = $1 FOR UPDATE",
    )
    .bind(run.source_snapshot_id)
    .fetch_one(&mut *transaction)
    .await?;
    let expected_reservation = format!("single_tape_data:{}", run.id);
    let conflicts = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(
             SELECT 1 FROM drive_operations
             WHERE drive_id = $1 AND state IN ('queued', 'running')
             UNION ALL
             SELECT 1 FROM qualification_runs
             WHERE (drive_id = $1 OR cartridge_id = $2)
               AND state IN ('queued', 'running')
         )",
    )
    .bind(run.drive_id)
    .bind(run.cartridge_id)
    .fetch_one(&mut *transaction)
    .await?;
    let qualification_passed =
        single_tape_write_qualification_passed(&mut transaction, &drive, run.cartridge_id).await?;
    let blocker = if run.cancel_requested_at.is_some() {
        Some("cancellation was requested before the worker claimed the tape".to_owned())
    } else if run.created_at < Utc::now() - chrono::TimeDelta::minutes(15) {
        Some("the attended destructive confirmation expired before worker dispatch; inspect the source, drive, and loaded cartridge and assign media again".to_owned())
    } else if conflicts {
        Some("a qualification or tape-motion request conflicts with this data operation".to_owned())
    } else if !profile.enabled
        || profile.production_eligible
        || profile.workflow_kind != run.workflow_kind
        || profile.source_mount_path != run.source_mount_path
        || profile.restore_root_path != run.restore_root_path
        || profile.logical_root != run.logical_root
        || profile.engine_name != run.engine_name
        || profile.engine_version != run.engine_version
        || profile.adapter_version != run.adapter_version
        || profile.format_version != run.format_version
        || !profile.immutable_snapshot_confirmed
    {
        Some("the source profile or pinned engine binding changed after queuing".to_owned())
    } else if snapshot.id != profile.source_snapshot_id
        || snapshot.source_id != profile.source_id
        || snapshot.released_at.is_some()
        || snapshot.logical_root != run.logical_root
        || snapshot.physical_path.as_deref() != Some(run.source_mount_path.as_str())
    {
        Some("the bound source snapshot is released or no longer matches the profile".to_owned())
    } else if !run.scratch_media_confirmed
        || !run.destructive_overwrite_confirmed
        || !run.encryption_deviation_confirmed
    {
        Some("persisted scratch-media, destructive-overwrite, and unencrypted-test-data deviation confirmations are required".to_owned())
    } else if drive.stable_id != run.expected_stable_id
        || drive.observed_path.as_deref() != Some(run.expected_path.as_str())
        || drive.vendor != run.expected_vendor
        || drive.model != run.expected_model
        || drive.serial != run.expected_serial
        || drive.wwn != run.expected_wwn
        || drive.firmware != run.expected_firmware
    {
        Some(
            "the drive identity, path, model, serial, WWN, or firmware changed after queuing"
                .to_owned(),
        )
    } else if let Some(reason) = drive_motion_blocker(&drive) {
        Some(reason)
    } else if cartridge.id != run.cartridge_id
        || cartridge.internal_label != run.expected_cartridge_label
        || cartridge.media_generation != run.expected_media_generation
        || cartridge.media_format != run.expected_media_format
    {
        Some("the registered cartridge metadata changed after queuing".to_owned())
    } else if detected_loaded_cartridge_id(&drive).is_some_and(|id| id != cartridge.id)
        || loaded_media_generation(&drive).is_none()
        || loaded_media_generation(&drive) != cartridge.media_generation
    {
        Some("the loaded tape identity or LTO generation changed after queuing".to_owned())
    } else if profile
        .media_pool_id
        .is_some_and(|pool_id| cartridge.pool_id != Some(pool_id))
    {
        Some("the cartridge no longer belongs to the backup profile's media pool".to_owned())
    } else if let Some(reason) =
        qualification_cartridge_blocker(&cartridge, Some(&expected_reservation))
    {
        Some(reason)
    } else if matches!(
        cartridge.health_status.as_str(),
        "write_in_progress" | "write_unverified"
    ) {
        Some(
            "the cartridge entered write-unverified quarantine after queuing; run a fresh destructive native qualification"
                .to_owned(),
        )
    } else if !qualification_passed {
        Some("the exact passed physical qualification is no longer present for this drive and cartridge".to_owned())
    } else {
        None
    };
    if let Some(reason) = blocker {
        block_single_tape_data_run_in_transaction(&mut transaction, &run, &reason).await?;
        transaction.commit().await?;
        return Ok(ClaimSingleTapeDataRunResult::Blocked { id: run.id, reason });
    }

    sqlx::query(
        "UPDATE resource_leases SET released_at = now()
         WHERE ((resource_kind = 'drive' AND resource_id = $1::text)
             OR (resource_kind = 'media' AND resource_id = $2::text))
           AND released_at IS NULL AND expires_at <= now()",
    )
    .bind(run.drive_id)
    .bind(run.cartridge_id)
    .execute(&mut *transaction)
    .await?;

    let drive_lease_id = Uuid::now_v7();
    let drive_fencing_token = sqlx::query_scalar::<_, i64>(
        "INSERT INTO resource_leases
            (id, resource_kind, resource_id, owner_id, fencing_token, expires_at)
         VALUES ($1, 'drive', $2::text, $3, nextval('resource_fencing_token_seq'),
                 now() + interval '30 minutes')
         ON CONFLICT DO NOTHING RETURNING fencing_token",
    )
    .bind(drive_lease_id)
    .bind(run.drive_id)
    .bind(worker_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(drive_fencing_token) = drive_fencing_token else {
        transaction.rollback().await?;
        return Ok(ClaimSingleTapeDataRunResult::Empty);
    };
    let media_lease_id = Uuid::now_v7();
    let media_fencing_token = sqlx::query_scalar::<_, i64>(
        "INSERT INTO resource_leases
            (id, resource_kind, resource_id, owner_id, fencing_token, expires_at)
         VALUES ($1, 'media', $2::text, $3, nextval('resource_fencing_token_seq'),
                 now() + interval '30 minutes')
         ON CONFLICT DO NOTHING RETURNING fencing_token",
    )
    .bind(media_lease_id)
    .bind(run.cartridge_id)
    .bind(worker_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(media_fencing_token) = media_fencing_token else {
        transaction.rollback().await?;
        return Ok(ClaimSingleTapeDataRunResult::Empty);
    };

    sqlx::query(
        "UPDATE single_tape_data_runs
         SET state = 'running', drive_lease_id = $1, drive_fencing_token = $2,
             media_lease_id = $3, media_fencing_token = $4,
             attempt = attempt + 1, started_at = now()
         WHERE id = $5 AND state = 'queued'",
    )
    .bind(drive_lease_id)
    .bind(drive_fencing_token)
    .bind(media_lease_id)
    .bind(media_fencing_token)
    .bind(run.id)
    .execute(&mut *transaction)
    .await?;
    let volume_lease_updated = sqlx::query(
        "UPDATE single_tape_data_run_volumes
            SET media_lease_id = $1, media_fencing_token = $2, updated_at = now()
          WHERE single_tape_data_run_id = $3 AND volume_order = 1
            AND cartridge_id = $4 AND media_lease_id IS NULL",
    )
    .bind(media_lease_id)
    .bind(media_fencing_token)
    .bind(run.id)
    .bind(run.cartridge_id)
    .execute(&mut *transaction)
    .await?;
    if volume_lease_updated.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(ClaimSingleTapeDataRunResult::Blocked {
            id: run.id,
            reason: "the first ordered tape assignment could not be fenced".to_owned(),
        });
    }
    sqlx::query(
        "UPDATE job_runs SET state = 'preparing', started_at = now()
         WHERE id = $1 AND state = 'queued'",
    )
    .bind(run.job_run_id)
    .execute(&mut *transaction)
    .await?;
    append_job_transition(
        &mut transaction,
        run.job_run_id,
        Some("queued"),
        "preparing",
        if run.workflow_kind == "backup" {
            "worker claimed the fenced full backup"
        } else {
            "worker claimed the fenced G0.2 recovery exercise"
        },
        json!({
            "drive_lease_id": drive_lease_id,
            "drive_fencing_token": drive_fencing_token,
            "media_lease_id": media_lease_id,
            "media_fencing_token": media_fencing_token,
            "workflow_kind": &run.workflow_kind,
            "production_eligible": false
        }),
        run.correlation_id,
    )
    .await?;
    append_single_tape_data_event(
        &mut transaction,
        run.id,
        run.correlation_id,
        "started",
        json!({
            "drive_lease_id": drive_lease_id,
            "drive_fencing_token": drive_fencing_token,
            "media_lease_id": media_lease_id,
            "media_fencing_token": media_fencing_token,
            "phase": "preparing",
            "workflow_kind": &run.workflow_kind,
            "detail": "worker claimed the fenced operation and is validating the source, catalog, drive, and tape"
        }),
        "tapescale-worker",
    )
    .await?;
    let run = sqlx::query_as(&format!("{SINGLE_TAPE_DATA_RUN_SELECT} WHERE id = $1"))
        .bind(run.id)
        .fetch_one(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(ClaimSingleTapeDataRunResult::Claimed(Box::new(
        ClaimedSingleTapeDataRun {
            run,
            drive_lease_id,
            drive_fencing_token,
            media_lease_id,
            media_fencing_token,
            worker_id,
        },
    )))
}

/// Publish one durable manual-media request while the same fenced archive
/// operation remains active. Operator wait time is represented as state
/// rather than as a failed or restarted backup.
pub async fn ensure_data_run_media_request(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    phase: &str,
    volume_order: i32,
    expected_cartridge_id: Option<Uuid>,
    expected_engine_volume_name: Option<&str>,
) -> Result<DataRunMediaRequestResult, sqlx::Error> {
    let active_phase = match phase {
        "backup_write" => "writing",
        "full_readback" => "verifying",
        "restore" => "restoring",
        _ => {
            return Ok(DataRunMediaRequestResult::Blocked(
                "media request phase is unsupported".to_owned(),
            ))
        }
    };
    if volume_order <= 0
        || expected_engine_volume_name.is_some_and(|value| {
            value.is_empty()
                || value.len() > 127
                || !value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        })
    {
        return Ok(DataRunMediaRequestResult::Blocked(
            "media request identity is invalid".to_owned(),
        ));
    }
    if phase == "backup_write"
        && (expected_cartridge_id.is_some() || expected_engine_volume_name.is_some())
    {
        return Ok(DataRunMediaRequestResult::Blocked(
            "a write continuation must request a new eligible scratch tape".to_owned(),
        ));
    }
    if phase != "backup_write"
        && (expected_cartridge_id.is_none() || expected_engine_volume_name.is_none())
    {
        return Ok(DataRunMediaRequestResult::Blocked(
            "read requests must name the exact retained tape and engine volume".to_owned(),
        ));
    }

    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(DataRunMediaRequestResult::FencedOut);
    }
    let existing = sqlx::query_as::<_, DataRunMediaRequestRecord>(&format!(
        "{DATA_RUN_MEDIA_REQUEST_SELECT}
         WHERE single_tape_data_run_id = $1
           AND state IN ('pending', 'authorized', 'loaded')
         ORDER BY request_sequence DESC LIMIT 1 FOR UPDATE"
    ))
    .bind(claim.run.id)
    .fetch_optional(&mut *transaction)
    .await?;
    if let Some(existing) = existing {
        let exact = existing.phase == phase
            && existing.volume_order == volume_order
            && existing.expected_cartridge_id == expected_cartridge_id
            && existing.expected_engine_volume_name.as_deref() == expected_engine_volume_name;
        transaction.commit().await?;
        return if exact {
            Ok(DataRunMediaRequestResult::Ready(Box::new(existing)))
        } else {
            Ok(DataRunMediaRequestResult::Blocked(
                "a different media request is already active for this backup".to_owned(),
            ))
        };
    }
    if claim.run.workflow_kind != "backup" {
        transaction.rollback().await?;
        return Ok(DataRunMediaRequestResult::Blocked(
            "manual multi-volume continuation is enabled only for operational backups".to_owned(),
        ));
    }
    if phase == "backup_write" && (!claim.run.spanning_enabled || volume_order <= 1) {
        transaction.rollback().await?;
        return Ok(DataRunMediaRequestResult::Blocked(
            "this backup policy does not allow another tape".to_owned(),
        ));
    }
    let current =
        sqlx::query_scalar::<_, String>("SELECT state FROM job_runs WHERE id = $1 FOR UPDATE")
            .bind(claim.run.job_run_id)
            .fetch_one(&mut *transaction)
            .await?;
    if current != active_phase {
        transaction.rollback().await?;
        return Ok(DataRunMediaRequestResult::Blocked(format!(
            "the backup is in {current}, not {active_phase}"
        )));
    }
    if phase == "backup_write" {
        let next_order = sqlx::query_scalar::<_, i32>(
            "SELECT COALESCE(max(volume_order), 0) + 1
               FROM single_tape_data_run_volumes
              WHERE single_tape_data_run_id = $1",
        )
        .bind(claim.run.id)
        .fetch_one(&mut *transaction)
        .await?;
        if volume_order != next_order {
            transaction.rollback().await?;
            return Ok(DataRunMediaRequestResult::Blocked(
                "the continuation tape order is not the next archive volume".to_owned(),
            ));
        }
        // The native writer has successfully unloaded the previous volume.
        // A fast swap may never produce an empty-drive observation. Invalidate
        // its label atomically with publishing the new prompt, even then.
        if claim.run.format_version == NATIVE_FORMAT_NAME
            && !clear_data_run_tape_identity(&mut transaction, &claim.run, true).await?
        {
            transaction.rollback().await?;
            return Ok(DataRunMediaRequestResult::FencedOut);
        }
    } else {
        let exact_retained = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(
                 SELECT 1 FROM single_tape_data_run_volumes
                  WHERE single_tape_data_run_id = $1 AND volume_order = $2
                    AND cartridge_id = $3 AND engine_volume_name = $4)",
        )
        .bind(claim.run.id)
        .bind(volume_order)
        .bind(expected_cartridge_id)
        .bind(expected_engine_volume_name)
        .fetch_one(&mut *transaction)
        .await?;
        if !exact_retained {
            transaction.rollback().await?;
            return Ok(DataRunMediaRequestResult::Blocked(
                "the requested read tape is not part of this ordered archive".to_owned(),
            ));
        }
    }

    let request_sequence = sqlx::query_scalar::<_, i32>(
        "SELECT COALESCE(max(request_sequence), 0) + 1
           FROM single_tape_data_media_requests
          WHERE single_tape_data_run_id = $1",
    )
    .bind(claim.run.id)
    .fetch_one(&mut *transaction)
    .await?;
    let request_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO single_tape_data_media_requests
            (id, single_tape_data_run_id, request_sequence, phase, volume_order,
             expected_cartridge_id, expected_engine_volume_name)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(request_id)
    .bind(claim.run.id)
    .bind(request_sequence)
    .bind(phase)
    .bind(volume_order)
    .bind(expected_cartridge_id)
    .bind(expected_engine_volume_name)
    .execute(&mut *transaction)
    .await?;
    sqlx::query(
        "UPDATE single_tape_data_runs
            SET result = result - 'live_io' - 'preparation_progress'
          WHERE id = $1 AND state = 'running'",
    )
    .bind(claim.run.id)
    .execute(&mut *transaction)
    .await?;
    sqlx::query("UPDATE job_runs SET state = 'waiting_for_media' WHERE id = $1")
        .bind(claim.run.job_run_id)
        .execute(&mut *transaction)
        .await?;
    let evidence = json!({
        "phase": phase,
        "volume_order": volume_order,
        "expected_cartridge_id": expected_cartridge_id,
        "expected_engine_volume_name": expected_engine_volume_name,
        "detail": if phase == "backup_write" {
            format!("load and authorize an eligible scratch tape for archive volume {volume_order}")
        } else {
            format!("load the exact archive tape required for {phase}, volume {volume_order}")
        }
    });
    append_job_transition(
        &mut transaction,
        claim.run.job_run_id,
        Some(active_phase),
        "waiting_for_media",
        "the archive operation requires a manual tape change",
        evidence.clone(),
        claim.run.correlation_id,
    )
    .await?;
    append_single_tape_data_event(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        "media_required",
        evidence,
        "tapescale-worker",
    )
    .await?;
    let record = sqlx::query_as::<_, DataRunMediaRequestRecord>(&format!(
        "{DATA_RUN_MEDIA_REQUEST_SELECT} WHERE id = $1"
    ))
    .bind(request_id)
    .fetch_one(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(DataRunMediaRequestResult::Ready(Box::new(record)))
}

/// Authorize the inventory identity that the operator attests is currently
/// loaded for a pending manual-media request. The worker still revalidates the
/// drive before motion; standalone SAS drives generally cannot machine-read a
/// scratch cartridge barcode, so this is not a claim of automatic wrong-media
/// detection.
pub async fn authorize_data_run_media(
    pool: &PgPool,
    authorization: &NewDataRunMediaAuthorization<'_>,
) -> Result<AuthorizeDataRunMediaResult, sqlx::Error> {
    if !authorization.loaded_media_confirmed || !authorization.confirmation_evidence.is_object() {
        return Ok(AuthorizeDataRunMediaResult::Blocked(
            "loaded-media confirmation and structured confirmation evidence are required"
                .to_owned(),
        ));
    }
    let mut transaction = pool.begin().await?;
    let run = sqlx::query_as::<_, SingleTapeDataRunRecord>(&format!(
        "{SINGLE_TAPE_DATA_RUN_SELECT} WHERE id = $1 FOR UPDATE"
    ))
    .bind(authorization.data_run_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(run) = run else {
        transaction.rollback().await?;
        return Ok(AuthorizeDataRunMediaResult::NotFound);
    };
    let request = sqlx::query_as::<_, DataRunMediaRequestRecord>(&format!(
        "{DATA_RUN_MEDIA_REQUEST_SELECT}
         WHERE id = $1 AND single_tape_data_run_id = $2 FOR UPDATE"
    ))
    .bind(authorization.request_id)
    .bind(run.id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(request) = request else {
        transaction.rollback().await?;
        return Ok(AuthorizeDataRunMediaResult::NotFound);
    };
    if request.state != "pending" {
        if request.authorized_cartridge_id == Some(authorization.cartridge_id)
            && request.confirmation_evidence == authorization.confirmation_evidence
        {
            let volume = sqlx::query_as::<_, DataRunVolumeRecord>(&format!(
                "{DATA_RUN_VOLUME_SELECT}
                 WHERE single_tape_data_run_id = $1 AND volume_order = $2"
            ))
            .bind(run.id)
            .bind(request.volume_order)
            .fetch_optional(&mut *transaction)
            .await?;
            if let Some(volume) = volume {
                transaction.commit().await?;
                return Ok(AuthorizeDataRunMediaResult::Authorized {
                    request: Box::new(request),
                    volume: Box::new(volume),
                    idempotent_replay: true,
                });
            }
        }
        transaction.rollback().await?;
        return Ok(AuthorizeDataRunMediaResult::Blocked(
            "the media request was already answered differently".to_owned(),
        ));
    }
    if run.state != "running" || run.workflow_kind != "backup" {
        transaction.rollback().await?;
        return Ok(AuthorizeDataRunMediaResult::Blocked(
            "the backup is not actively waiting for a tape".to_owned(),
        ));
    }
    if !matches!(request.phase.as_str(), "backup_write" | "full_readback") {
        transaction.rollback().await?;
        return Ok(AuthorizeDataRunMediaResult::Blocked(
            "the backup media request has an unsupported phase".to_owned(),
        ));
    }
    let job_state =
        sqlx::query_scalar::<_, String>("SELECT state FROM job_runs WHERE id = $1 FOR UPDATE")
            .bind(run.job_run_id)
            .fetch_one(&mut *transaction)
            .await?;
    if job_state != "waiting_for_media" {
        transaction.rollback().await?;
        return Ok(AuthorizeDataRunMediaResult::Blocked(
            "the parent backup is no longer waiting for media".to_owned(),
        ));
    }
    let drive = sqlx::query_as::<_, DriveRecord>(&format!(
        "{DRIVE_SELECT} WHERE d.id = $1 FOR UPDATE OF d"
    ))
    .bind(authorization.drive_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let cartridge = sqlx::query_as::<_, QualificationCartridge>(&format!(
        "{QUALIFICATION_CARTRIDGE_SELECT} WHERE c.id = $1 FOR UPDATE OF c"
    ))
    .bind(authorization.cartridge_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let (Some(drive), Some(cartridge)) = (drive, cartridge) else {
        transaction.rollback().await?;
        return Ok(AuthorizeDataRunMediaResult::NotFound);
    };
    if drive.id != run.drive_id
        || drive.stable_id != run.expected_stable_id
        || drive.stable_id != authorization.expected_stable_id
        || drive.observed_path.as_deref() != Some(run.expected_path.as_str())
        || cartridge.internal_label != authorization.typed_cartridge_label
    {
        transaction.rollback().await?;
        return Ok(AuthorizeDataRunMediaResult::Blocked(
            "the loaded drive or cartridge does not match the pending media request".to_owned(),
        ));
    }
    if let Some(reason) = drive_motion_blocker(&drive) {
        transaction.rollback().await?;
        return Ok(AuthorizeDataRunMediaResult::Blocked(reason));
    }
    if request.phase == "full_readback"
        && !single_tape_qualification_passed(&mut transaction, &drive, cartridge.id).await?
    {
        transaction.rollback().await?;
        return Ok(AuthorizeDataRunMediaResult::Blocked(
            "the retained setup evidence for this exact drive and archive tape is missing; do not run a destructive tape-preparation test on archive media"
                .to_owned(),
        ));
    }
    if request.phase == "full_readback" {
        if let Some(reason) = readback_identity_status_blocker(&cartridge.identity_status) {
            transaction.rollback().await?;
            return Ok(AuthorizeDataRunMediaResult::Blocked(reason.to_owned()));
        }
    }
    let owner_id = sqlx::query_scalar::<_, Uuid>(
        "SELECT owner_id FROM resource_leases
          WHERE id = $1 AND resource_kind = 'drive' AND resource_id = $2::text
            AND fencing_token = $3 AND released_at IS NULL AND expires_at > now()",
    )
    .bind(run.drive_lease_id)
    .bind(run.drive_id)
    .bind(run.drive_fencing_token)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(owner_id) = owner_id else {
        transaction.rollback().await?;
        return Ok(AuthorizeDataRunMediaResult::Blocked(
            "the backup worker no longer owns the drive".to_owned(),
        ));
    };

    let volume = if request.phase == "backup_write" {
        if !run.spanning_enabled || !authorization.destructive_overwrite_confirmed {
            transaction.rollback().await?;
            return Ok(AuthorizeDataRunMediaResult::Blocked(
                "another destructive tape requires a spanning-enabled policy and overwrite confirmation"
                    .to_owned(),
            ));
        }
        if run.format_version == NATIVE_FORMAT_NAME
            && (loaded_prepared_cartridge_id(&drive) != Some(cartridge.id)
                || loaded_media_generation(&drive).is_none()
                || loaded_media_generation(&drive) != cartridge.media_generation)
        {
            transaction.rollback().await?;
            return Ok(AuthorizeDataRunMediaResult::Blocked(
                "load the exact prepared continuation tape and wait for its identity and LTO generation to be read".to_owned(),
            ));
        }
        if matches!(
            cartridge.health_status.as_str(),
            "write_in_progress" | "write_unverified"
        ) {
            transaction.rollback().await?;
            return Ok(AuthorizeDataRunMediaResult::Blocked(
                "the continuation tape has an unverified prior write".to_owned(),
            ));
        }
        let profile_pool = sqlx::query_scalar::<_, Option<Uuid>>(
            "SELECT media_pool_id FROM single_tape_data_profiles WHERE id = $1 FOR SHARE",
        )
        .bind(run.profile_id)
        .fetch_one(&mut *transaction)
        .await?;
        if profile_pool.is_some_and(|pool_id| cartridge.pool_id != Some(pool_id)) {
            transaction.rollback().await?;
            return Ok(AuthorizeDataRunMediaResult::Blocked(
                "the continuation tape is not in this backup's media pool".to_owned(),
            ));
        }
        let expected_reservation = format!("single_tape_data:{}", run.id);
        if let Some(reason) = qualification_cartridge_blocker(&cartridge, None) {
            transaction.rollback().await?;
            return Ok(AuthorizeDataRunMediaResult::Blocked(reason));
        }
        if !single_tape_write_qualification_passed(&mut transaction, &drive, cartridge.id).await? {
            transaction.rollback().await?;
            return Ok(AuthorizeDataRunMediaResult::Blocked(
                "the exact drive and continuation cartridge need a current passed qualification"
                    .to_owned(),
            ));
        }
        let already_used = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(
                 SELECT 1 FROM single_tape_data_run_volumes
                  WHERE single_tape_data_run_id = $1 AND cartridge_id = $2)",
        )
        .bind(run.id)
        .bind(cartridge.id)
        .fetch_one(&mut *transaction)
        .await?;
        if already_used {
            transaction.rollback().await?;
            return Ok(AuthorizeDataRunMediaResult::Blocked(
                "a continuation tape cannot be reused within the same archive".to_owned(),
            ));
        }
        let media_lease_id = Uuid::now_v7();
        let media_fencing_token = sqlx::query_scalar::<_, i64>(
            "INSERT INTO resource_leases
                (id, resource_kind, resource_id, owner_id, fencing_token, expires_at)
             VALUES ($1, 'media', $2::text, $3, nextval('resource_fencing_token_seq'),
                     now() + interval '30 minutes')
             ON CONFLICT DO NOTHING RETURNING fencing_token",
        )
        .bind(media_lease_id)
        .bind(cartridge.id)
        .bind(owner_id)
        .fetch_optional(&mut *transaction)
        .await?;
        let Some(media_fencing_token) = media_fencing_token else {
            transaction.rollback().await?;
            return Ok(AuthorizeDataRunMediaResult::Blocked(
                "the continuation tape is reserved by another operation".to_owned(),
            ));
        };
        sqlx::query("UPDATE cartridges SET reserved_by = $1, updated_at = now() WHERE id = $2")
            .bind(&expected_reservation)
            .bind(cartridge.id)
            .execute(&mut *transaction)
            .await?;
        let (native_layout_version, previous_archive_volume_id, previous_index_sha256) =
            if run.engine_name == "TapeScale Native"
                && run.engine_version == "2"
                && run.format_version == "tapescale-native-v2"
            {
                let previous = sqlx::query_as::<_, (Option<Uuid>, Option<String>)>(
                    "SELECT archive_volume_id, index_sha256
                       FROM single_tape_data_run_volumes
                      WHERE single_tape_data_run_id = $1 AND volume_order = $2
                        AND native_layout_version = 2 AND state = 'verified'
                      FOR SHARE",
                )
                .bind(run.id)
                .bind(request.volume_order.saturating_sub(1))
                .fetch_optional(&mut *transaction)
                .await?;
                let Some((Some(volume_id), Some(index_sha256))) = previous else {
                    transaction.rollback().await?;
                    return Ok(AuthorizeDataRunMediaResult::Blocked(
                        "the preceding Native v2 archive volume is not durably verified".to_owned(),
                    ));
                };
                (2_i16, Some(volume_id), Some(index_sha256))
            } else {
                (1_i16, None, None)
            };
        let volume_id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO single_tape_data_run_volumes
                (id, single_tape_data_run_id, volume_order, cartridge_id,
                 expected_cartridge_label, expected_media_generation,
                 expected_media_format, media_lease_id, media_fencing_token, state,
                 native_layout_version, previous_archive_volume_id,
                 previous_index_sha256)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 'authorized',
                     $10, $11, $12)",
        )
        .bind(volume_id)
        .bind(run.id)
        .bind(request.volume_order)
        .bind(cartridge.id)
        .bind(&cartridge.internal_label)
        .bind(cartridge.media_generation)
        .bind(&cartridge.media_format)
        .bind(media_lease_id)
        .bind(media_fencing_token)
        .bind(native_layout_version)
        .bind(previous_archive_volume_id)
        .bind(previous_index_sha256)
        .execute(&mut *transaction)
        .await?;
        sqlx::query_as::<_, DataRunVolumeRecord>(&format!("{DATA_RUN_VOLUME_SELECT} WHERE id = $1"))
            .bind(volume_id)
            .fetch_one(&mut *transaction)
            .await?
    } else {
        if request.expected_cartridge_id != Some(cartridge.id) {
            transaction.rollback().await?;
            return Ok(AuthorizeDataRunMediaResult::Blocked(
                "the loaded tape is not the exact archive volume requested for readback".to_owned(),
            ));
        }
        let volume = sqlx::query_as::<_, DataRunVolumeRecord>(&format!(
            "{DATA_RUN_VOLUME_SELECT}
             WHERE single_tape_data_run_id = $1 AND volume_order = $2
               AND cartridge_id = $3 FOR UPDATE"
        ))
        .bind(run.id)
        .bind(request.volume_order)
        .bind(cartridge.id)
        .fetch_optional(&mut *transaction)
        .await?;
        let Some(volume) = volume else {
            transaction.rollback().await?;
            return Ok(AuthorizeDataRunMediaResult::Blocked(
                "the requested readback volume is missing from the archive".to_owned(),
            ));
        };
        if volume.expected_cartridge_label != authorization.typed_cartridge_label
            || volume.engine_volume_name.as_deref()
                != request.expected_engine_volume_name.as_deref()
        {
            transaction.rollback().await?;
            return Ok(AuthorizeDataRunMediaResult::Blocked(
                "the loaded tape label does not match the required engine volume".to_owned(),
            ));
        }
        let media_lease_live = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(
                 SELECT 1 FROM resource_leases
                  WHERE id = $1 AND resource_kind = 'media'
                    AND resource_id = $2::text AND owner_id = $3
                    AND fencing_token = $4 AND released_at IS NULL
                    AND expires_at > now())",
        )
        .bind(volume.media_lease_id)
        .bind(volume.cartridge_id)
        .bind(owner_id)
        .bind(volume.media_fencing_token)
        .fetch_one(&mut *transaction)
        .await?;
        if !media_lease_live {
            transaction.rollback().await?;
            return Ok(AuthorizeDataRunMediaResult::Blocked(
                "the backup worker no longer owns the requested archive tape".to_owned(),
            ));
        }
        volume
    };

    sqlx::query(
        "UPDATE single_tape_data_media_requests
            SET state = 'authorized', authorized_cartridge_id = $1,
                authorized_at = now(), confirmation_evidence = $2
          WHERE id = $3 AND state = 'pending'",
    )
    .bind(cartridge.id)
    .bind(&authorization.confirmation_evidence)
    .bind(request.id)
    .execute(&mut *transaction)
    .await?;
    append_single_tape_data_event(
        &mut transaction,
        run.id,
        run.correlation_id,
        "media_authorized",
        json!({
            "media_request_id": request.id,
            "phase": request.phase,
            "volume_order": request.volume_order,
            "cartridge_id": cartridge.id,
            "cartridge_label": cartridge.internal_label,
            "destructive": request.phase == "backup_write",
            "loaded_media_identity_basis": if request.phase == "backup_write" && run.format_version == NATIVE_FORMAT_NAME {
                "native_preparation_header"
            } else {
                "operator_attestation_and_inventory_binding"
            },
            "machine_verified_loaded_cartridge": request.phase == "backup_write" && run.format_version == NATIVE_FORMAT_NAME
        }),
        "local-api",
    )
    .await?;
    let request = sqlx::query_as::<_, DataRunMediaRequestRecord>(&format!(
        "{DATA_RUN_MEDIA_REQUEST_SELECT} WHERE id = $1"
    ))
    .bind(request.id)
    .fetch_one(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(AuthorizeDataRunMediaResult::Authorized {
        request: Box::new(request),
        volume: Box::new(volume),
        idempotent_replay: false,
    })
}

pub async fn authorized_data_run_media_request(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
) -> Result<Option<(DataRunMediaRequestRecord, DataRunVolumeRecord)>, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(None);
    }
    let request = sqlx::query_as::<_, DataRunMediaRequestRecord>(&format!(
        "{DATA_RUN_MEDIA_REQUEST_SELECT}
         WHERE single_tape_data_run_id = $1 AND state = 'authorized'
         ORDER BY request_sequence DESC LIMIT 1 FOR UPDATE"
    ))
    .bind(claim.run.id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(request) = request else {
        transaction.commit().await?;
        return Ok(None);
    };
    let volume = sqlx::query_as::<_, DataRunVolumeRecord>(&format!(
        "{DATA_RUN_VOLUME_SELECT}
         WHERE single_tape_data_run_id = $1 AND volume_order = $2"
    ))
    .bind(claim.run.id)
    .bind(request.volume_order)
    .fetch_one(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(Some((request, volume)))
}

pub async fn mark_data_run_media_loaded(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    request_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let request = sqlx::query_as::<_, DataRunMediaRequestRecord>(&format!(
        "{DATA_RUN_MEDIA_REQUEST_SELECT} WHERE id = $1
           AND single_tape_data_run_id = $2 FOR UPDATE"
    ))
    .bind(request_id)
    .bind(claim.run.id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(request) = request else {
        transaction.rollback().await?;
        return Ok(false);
    };
    if request.state == "loaded" {
        transaction.commit().await?;
        return Ok(true);
    }
    if request.state != "authorized" {
        transaction.rollback().await?;
        return Ok(false);
    }
    let resume_state = match request.phase.as_str() {
        "backup_write" => "writing",
        "full_readback" => "verifying",
        "restore" => "restoring",
        _ => {
            transaction.rollback().await?;
            return Ok(false);
        }
    };
    sqlx::query(
        "UPDATE single_tape_data_media_requests
            SET state = 'loaded', loaded_at = now()
          WHERE id = $1 AND state = 'authorized'",
    )
    .bind(request.id)
    .execute(&mut *transaction)
    .await?;
    let parent = sqlx::query(
        "UPDATE job_runs SET state = $1
          WHERE id = $2 AND state = 'waiting_for_media'",
    )
    .bind(resume_state)
    .bind(claim.run.job_run_id)
    .execute(&mut *transaction)
    .await?;
    if parent.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(false);
    }
    let evidence = json!({
        "media_request_id": request.id,
        "phase": request.phase,
        "volume_order": request.volume_order,
        "cartridge_id": request.authorized_cartridge_id,
        "engine_volume_name": request.expected_engine_volume_name
    });
    append_job_transition(
        &mut transaction,
        claim.run.job_run_id,
        Some("waiting_for_media"),
        resume_state,
        "authorized tape loaded; resuming the same archive operation",
        evidence.clone(),
        claim.run.correlation_id,
    )
    .await?;
    append_single_tape_data_event(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        "media_loaded",
        evidence,
        "tapescale-worker",
    )
    .await?;
    transaction.commit().await?;
    Ok(true)
}

pub async fn complete_data_run_media_request(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    request_id: Uuid,
    media_exhausted: bool,
) -> Result<bool, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let request = sqlx::query_as::<_, DataRunMediaRequestRecord>(&format!(
        "{DATA_RUN_MEDIA_REQUEST_SELECT} WHERE id = $1
           AND single_tape_data_run_id = $2 FOR UPDATE"
    ))
    .bind(request_id)
    .bind(claim.run.id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(request) = request else {
        transaction.rollback().await?;
        return Ok(false);
    };
    if request.state == "completed" {
        transaction.commit().await?;
        return Ok(true);
    }
    // Native v2 completes this request inside the volume readback transaction.
    if request.state != "loaded"
        || (request.phase == "backup_write" && claim.run.format_version == NATIVE_FORMAT_NAME)
    {
        transaction.rollback().await?;
        return Ok(false);
    }
    sqlx::query(
        "UPDATE single_tape_data_media_requests
            SET state = 'completed', completed_at = now()
          WHERE id = $1 AND state = 'loaded'",
    )
    .bind(request.id)
    .execute(&mut *transaction)
    .await?;
    match request.phase.as_str() {
        "backup_write" => {
            let updated = sqlx::query(
                "UPDATE single_tape_data_run_volumes
                    SET state = 'written', written_at = COALESCE(written_at, now()),
                        updated_at = now()
                  WHERE single_tape_data_run_id = $1 AND volume_order = $2
                    AND state IN ('write_started', 'written')",
            )
            .bind(claim.run.id)
            .bind(request.volume_order)
            .execute(&mut *transaction)
            .await?;
            if updated.rows_affected() != 1 {
                transaction.rollback().await?;
                return Ok(false);
            }
        }
        "full_readback" => {
            let updated = sqlx::query(
                "UPDATE single_tape_data_run_volumes
                    SET state = 'written', written_at = COALESCE(written_at, now()),
                        verified_at = NULL, updated_at = now()
                  WHERE single_tape_data_run_id = $1 AND volume_order = $2
                    AND media_write_started_at IS NOT NULL
                    AND state IN ('write_started', 'written', 'verified')",
            )
            .bind(claim.run.id)
            .bind(request.volume_order)
            .execute(&mut *transaction)
            .await?;
            if updated.rows_affected() != 1 {
                transaction.rollback().await?;
                return Ok(false);
            }
        }
        "restore" => {}
        _ => {
            transaction.rollback().await?;
            return Ok(false);
        }
    }
    append_single_tape_data_event(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        match request.phase.as_str() {
            // This proves Bacula advanced past the presented tape. The entire
            // archive becomes verified only when the verify Job terminates
            // successfully and atomic finalization validates every volume.
            "full_readback" => "media_read",
            "backup_write" if media_exhausted => "media_full",
            _ => "written",
        },
        json!({
            "media_request_id": request.id,
            "phase": request.phase,
            "volume_order": request.volume_order,
            "cartridge_id": request.authorized_cartridge_id,
            "media_exhausted": media_exhausted
        }),
        "tapescale-worker",
    )
    .await?;
    transaction.commit().await?;
    Ok(true)
}

pub async fn renew_single_tape_data_run_leases(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
) -> Result<bool, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let valid = lock_valid_single_tape_claim(&mut transaction, claim).await?;
    if !valid {
        transaction.rollback().await?;
        return Ok(false);
    }
    let drive = sqlx::query(
        "UPDATE resource_leases SET expires_at = now() + interval '30 minutes'
         WHERE id = $1 AND owner_id = $2 AND fencing_token = $3
           AND released_at IS NULL AND expires_at > now()",
    )
    .bind(claim.drive_lease_id)
    .bind(claim.worker_id)
    .bind(claim.drive_fencing_token)
    .execute(&mut *transaction)
    .await?;
    let media = sqlx::query(
        "UPDATE resource_leases SET expires_at = now() + interval '30 minutes'
         WHERE id = $1 AND owner_id = $2 AND fencing_token = $3
           AND released_at IS NULL AND expires_at > now()",
    )
    .bind(claim.media_lease_id)
    .bind(claim.worker_id)
    .bind(claim.media_fencing_token)
    .execute(&mut *transaction)
    .await?;
    if drive.rows_affected() != 1 || media.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(false);
    }
    let additional_expected = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM single_tape_data_run_volumes
          WHERE single_tape_data_run_id = $1 AND volume_order > 1
            AND media_lease_id IS NOT NULL",
    )
    .bind(claim.run.id)
    .fetch_one(&mut *transaction)
    .await?;
    let additional = sqlx::query(
        "UPDATE resource_leases lease
            SET expires_at = now() + interval '30 minutes'
           FROM single_tape_data_run_volumes volume
          WHERE volume.single_tape_data_run_id = $1 AND volume.volume_order > 1
            AND volume.media_lease_id = lease.id
            AND volume.media_fencing_token = lease.fencing_token
            AND lease.owner_id = $2 AND lease.released_at IS NULL
            AND lease.expires_at > now()",
    )
    .bind(claim.run.id)
    .bind(claim.worker_id)
    .execute(&mut *transaction)
    .await?;
    if i64::try_from(additional.rows_affected()).unwrap_or(i64::MAX) != additional_expected {
        transaction.rollback().await?;
        return Ok(false);
    }
    transaction.commit().await?;
    Ok(true)
}

/// Replace the latest live I/O snapshot for an actively fenced physical-data run.
///
/// Live samples deliberately do not create audit events. The terminal result replaces this
/// ephemeral value, while phase transitions and safety evidence remain append-only elsewhere.
fn monotonic_single_tape_live_sample(
    current_result: &Value,
    sample: &SingleTapeLiveIoSample,
) -> Option<SingleTapeLiveIoSample> {
    let mut monotonic = sample.clone();
    let Some(previous) = current_result
        .get("transfer_progress")
        .and_then(Value::as_object)
    else {
        if let Some(total) = monotonic.files_total {
            monotonic.files_processed = monotonic.files_processed.min(total);
        }
        return Some(monotonic);
    };
    if previous.get("phase").and_then(Value::as_str) != Some(sample.phase.as_str()) {
        if let Some(total) = monotonic.files_total {
            monotonic.files_processed = monotonic.files_processed.min(total);
        }
        return Some(monotonic);
    }
    let native_stage_reset = sample.progress_basis.starts_with("native_archive_")
        || sample.progress_basis.starts_with("native_v2_");
    if previous.get("engine_job_id").and_then(Value::as_u64) != Some(sample.engine_job_id) {
        if native_stage_reset {
            if let Some(total) = monotonic.files_total {
                monotonic.files_processed = monotonic.files_processed.min(total);
            }
            if let Some(total) = monotonic.pipeline_bytes_total {
                monotonic.pipeline_bytes_processed = monotonic.pipeline_bytes_processed.min(total);
            }
            return Some(monotonic);
        }
        return None;
    }
    if previous
        .get("sampled_at")
        .and_then(Value::as_str)
        .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
        .is_some_and(|previous| sample.sampled_at < previous.with_timezone(&Utc))
    {
        return None;
    }
    if previous
        .get("progress_basis")
        .and_then(Value::as_str)
        .is_some_and(|basis| basis != sample.progress_basis)
    {
        if native_stage_reset {
            if let Some(total) = monotonic.files_total {
                monotonic.files_processed = monotonic.files_processed.min(total);
            }
            if let Some(total) = monotonic.pipeline_bytes_total {
                monotonic.pipeline_bytes_processed = monotonic.pipeline_bytes_processed.min(total);
            }
            return Some(monotonic);
        }
        return None;
    }

    monotonic.files_processed = monotonic.files_processed.max(
        previous
            .get("files_processed")
            .and_then(Value::as_u64)
            .unwrap_or(0),
    );
    monotonic.pipeline_bytes_processed = monotonic.pipeline_bytes_processed.max(
        previous
            .get("pipeline_bytes_processed")
            // Alpha.10 and earlier named the same Bacula JobBytes counter as
            // logical bytes. Retain monotonicity for an in-flight upgraded
            // record without perpetuating that misleading serialized name.
            .or_else(|| previous.get("logical_bytes_processed"))
            .and_then(Value::as_u64)
            .unwrap_or(0),
    );

    match (
        previous.get("files_total").and_then(Value::as_u64),
        sample.files_total,
    ) {
        (Some(files), Some(sample_files)) if files != sample_files => return None,
        (Some(files), None) => monotonic.files_total = Some(files),
        _ => {}
    }
    match (
        previous.get("pipeline_bytes_total").and_then(Value::as_u64),
        sample.pipeline_bytes_total,
    ) {
        (Some(bytes), Some(sample_bytes)) if bytes != sample_bytes => return None,
        (Some(bytes), None) => monotonic.pipeline_bytes_total = Some(bytes),
        _ => {}
    }
    if let Some(total) = monotonic.files_total {
        monotonic.files_processed = monotonic.files_processed.min(total);
    }
    Some(monotonic)
}

fn valid_single_tape_progress_basis(basis: &str) -> bool {
    matches!(
        basis,
        "bacula_job_files_over_manifest_entries"
            | "bacula_job_files_over_backup_job_files"
            | "bacula_job_files_over_selected_manifest_entries"
            | "native_archive_slices_or_entries"
            | "native_archive_bytes_over_staged_bytes"
            | "native_v2_complete_packs"
    )
}

fn valid_live_current_file(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= crate::engine::bacula::MAX_LIVE_CURRENT_FILE_BYTES
        && !value.chars().any(char::is_control)
        && !Path::new(value).is_absolute()
        && Path::new(value)
            .components()
            .all(|component| matches!(component, Component::Normal(_) | Component::CurDir))
}

fn valid_single_tape_live_io_sample(sample: &SingleTapeLiveIoSample) -> bool {
    !(sample.engine_job_id == 0
        || sample.files_total.is_none()
        || !valid_single_tape_progress_basis(sample.progress_basis)
        || sample
            .archive_entries_per_second
            .is_some_and(|rate| !rate.is_finite() || rate < 0.0)
        || !(5..=300).contains(&sample.stale_after_seconds)
        || !matches!(
            sample.pipeline_basis,
            "bacula_job_bytes_delta"
                | "bacula_storage_running_job_bytes_delta"
                | "native_archive_bytes"
                | "native_v2_pack_bytes"
        )
        || sample
            .tape_basis
            .is_some_and(|basis| basis != "linux_scsi_tape_sysfs_counter_delta")
        || sample.tape_counters_available
            != (sample.tape_read_counter_available || sample.tape_write_counter_available)
        || (sample.tape_counters_available != sample.tape_basis.is_some())
        || sample.spool_basis.is_some_and(|basis| {
            !matches!(
                basis,
                "run_scoped_bacula_spool_regular_file_bytes"
                    | "run_scoped_native_archive_regular_file_bytes"
                    | "run_scoped_native_v2_regular_file_bytes"
            )
        })
        || sample
            .file_daemon_basis
            .is_some_and(|basis| basis != "bacula_file_daemon_read_bytes_delta")
        || sample.file_daemon_basis.is_some() != sample.file_daemon_read_bytes_processed.is_some()
        || sample.file_daemon_read_bytes_per_second.is_some()
            && sample.file_daemon_read_bytes_processed.is_none()
        || sample
            .current_file
            .as_deref()
            .is_some_and(|value| !valid_live_current_file(value))
        || sample.spool_fill_bytes_per_second.is_some()
            && sample.spool_drain_bytes_per_second.is_some()
        || (sample.spool_fill_bytes_per_second.is_some()
            || sample.spool_drain_bytes_per_second.is_some())
            && sample.spool_basis.is_none()
        || sample.spool_basis.is_some()
            != (sample.spool_bytes.is_some()
                && sample.spool_capacity_bytes.is_some()
                && sample.spool_target_bytes.is_some()
                && sample.spool_file_count.is_some())
        || sample.spool_capacity_bytes == Some(0)
        || sample.spool_target_bytes == Some(0)
        || sample
            .spool_target_bytes
            .zip(sample.spool_capacity_bytes)
            .is_some_and(|(target, capacity)| target > capacity)
        || sample.pipeline_bytes_total == Some(0)
        || sample
            .pipeline_bytes_total
            .is_some_and(|total| sample.pipeline_bytes_processed > total)
        || sample.activity.is_some()
            != (sample.engine_state.is_some()
                && sample.progress_idle_ms.is_some()
                && sample.no_progress_timeout_ms.is_some())
        || sample.engine_state.is_some_and(|state| {
            !matches!(
                state,
                "created"
                    | "blocked"
                    | "waiting_for_file_daemon"
                    | "waiting_for_storage_daemon"
                    | "waiting_for_mount"
                    | "waiting_for_media"
                    | "waiting_for_resource"
                    | "running"
                    | "running_with_errors"
                    | "committing"
                    | "succeeded"
                    | "completed_with_errors"
                    | "completed_with_warnings"
                    | "verify_differences"
                    | "cancelled"
                    | "failed"
                    | "incomplete"
                    | "unknown"
                    | "packing"
                    | "validating"
                    | "writing_native_volume"
                    | "reading_native_volume"
                    | "refilling_spool"
                    | "packing_pack"
                    | "hashing_pack"
                    | "validating_pack"
                    | "writing_native_pack"
                    | "writing_native_volume_header"
                    | "closing_native_volume"
                    | "reading_native_pack"
            )
        })
        || sample
            .no_progress_timeout_ms
            .is_some_and(|timeout| !(300_000..=86_400_000).contains(&timeout))
        || sample
            .progress_idle_ms
            .zip(sample.no_progress_timeout_ms)
            .is_some_and(|(idle, timeout)| idle > timeout.saturating_mul(2))
        || matches!(sample.activity, Some(SingleTapeLiveActivity::Stalled))
            && sample
                .progress_idle_ms
                .zip(sample.no_progress_timeout_ms)
                .is_none_or(|(idle, timeout)| idle < timeout))
}

pub async fn record_single_tape_data_live_io(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    sample: &SingleTapeLiveIoSample,
) -> Result<bool, sqlx::Error> {
    if !valid_single_tape_live_io_sample(sample) {
        return Ok(false);
    }

    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let (job_state, current_result, media_phase) =
        sqlx::query_as::<_, (String, Value, Option<String>)>(
            "SELECT job.state, data_run.result,
                (SELECT request.phase
                   FROM single_tape_data_media_requests request
                  WHERE request.single_tape_data_run_id = data_run.id
                    AND request.state IN ('pending', 'authorized', 'loaded')
                  ORDER BY request.request_sequence DESC LIMIT 1)
           FROM job_runs job
           JOIN single_tape_data_runs data_run ON data_run.job_run_id = job.id
          WHERE job.id = $1 AND data_run.id = $2
          FOR UPDATE OF job, data_run",
        )
        .bind(claim.run.job_run_id)
        .bind(claim.run.id)
        .fetch_one(&mut *transaction)
        .await?;
    let phase_matches = match job_state.as_str() {
        "writing" => sample.phase == SingleTapeLiveIoPhase::BackupWrite,
        "verifying" => sample.phase == SingleTapeLiveIoPhase::FullReadback,
        "restoring" => sample.phase == SingleTapeLiveIoPhase::Restore,
        "waiting_for_media" => media_phase.as_deref() == Some(sample.phase.as_str()),
        _ => false,
    };
    if !phase_matches {
        transaction.rollback().await?;
        return Ok(false);
    }
    let sample = match monotonic_single_tape_live_sample(&current_result, sample) {
        Some(sample) => sample,
        None => {
            transaction.rollback().await?;
            return Ok(false);
        }
    };
    let progress = SingleTapeTransferProgress::from(&sample);
    let updated = if job_state == "waiting_for_media" {
        sqlx::query(
            "UPDATE single_tape_data_runs
                SET result = jsonb_set(
                    result - 'live_io' - 'preparation_progress',
                    '{transfer_progress}', $1::jsonb, true)
              WHERE id = $2 AND state = 'running'",
        )
        .bind(json!(progress))
        .bind(claim.run.id)
        .execute(&mut *transaction)
        .await?
    } else {
        sqlx::query(
            "UPDATE single_tape_data_runs
                SET result = jsonb_set(
                    jsonb_set(
                        result - 'preparation_progress',
                        '{live_io}', $1::jsonb, true),
                    '{transfer_progress}', $2::jsonb, true)
              WHERE id = $3 AND state = 'running'",
        )
        .bind(json!(sample))
        .bind(json!(progress))
        .bind(claim.run.id)
        .execute(&mut *transaction)
        .await?
    };
    if updated.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(false);
    }
    transaction.commit().await?;
    Ok(true)
}

/// Replace the bounded live source-scan snapshot for an actively fenced data run.
///
/// The sample is intentionally mutable and does not append an event every five seconds. Durable
/// phase transitions retain the audit trail; final manifest evidence retains the completed facts.
pub async fn record_single_tape_data_preparation_progress(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    sample: &SingleTapePreparationProgress,
) -> Result<bool, sqlx::Error> {
    if !(5..=300).contains(&sample.stale_after_seconds)
        || sample.basis != "sha256_source_bytes_read"
        || !matches!(
            sample.step,
            "discovering_and_hashing" | "sorting" | "writing_manifest" | "digesting_manifest"
        )
        || sample.files_hashed > sample.files_discovered
        || sample.files_discovered > sample.entries_discovered
        || sample.bytes_hashed > sample.logical_bytes_discovered
        || sample.sampled_at < sample.started_at
    {
        return Ok(false);
    }

    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let current =
        sqlx::query_scalar::<_, String>("SELECT state FROM job_runs WHERE id = $1 FOR UPDATE")
            .bind(claim.run.job_run_id)
            .fetch_one(&mut *transaction)
            .await?;
    let expected = match sample.stage {
        SingleTapePreparationStage::SourceInventory => "inventorying",
        SingleTapePreparationStage::SourceStabilityCheck => "verifying",
    };
    if current != expected {
        transaction.rollback().await?;
        return Ok(false);
    }
    let updated = sqlx::query(
        "UPDATE single_tape_data_runs
            SET result = jsonb_set(
                result - 'live_io', '{preparation_progress}', $1::jsonb, true
            )
          WHERE id = $2 AND state = 'running'",
    )
    .bind(json!(sample))
    .bind(claim.run.id)
    .execute(&mut *transaction)
    .await?;
    if updated.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(false);
    }
    transaction.commit().await?;
    Ok(true)
}

pub async fn transition_single_tape_data_phase(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    phase: SingleTapeDataPhase,
    evidence: Value,
) -> Result<bool, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let current =
        sqlx::query_scalar::<_, String>("SELECT state FROM job_runs WHERE id = $1 FOR UPDATE")
            .bind(claim.run.job_run_id)
            .fetch_one(&mut *transaction)
            .await?;
    if !phase.allowed_previous().contains(&current.as_str()) {
        transaction.rollback().await?;
        return Ok(false);
    }
    // A rate belongs only to the exact engine phase and sampling window that produced it. Drop
    // the mutable snapshot before publishing the next durable phase so an old write rate can
    // never appear as a current readback or restore rate.
    sqlx::query(
        "UPDATE single_tape_data_runs
            SET result = result - 'live_io' - 'preparation_progress'
         WHERE id = $1 AND state = 'running'",
    )
    .bind(claim.run.id)
    .execute(&mut *transaction)
    .await?;
    sqlx::query("UPDATE job_runs SET state = $1 WHERE id = $2")
        .bind(phase.as_str())
        .bind(claim.run.job_run_id)
        .execute(&mut *transaction)
        .await?;
    append_job_transition(
        &mut transaction,
        claim.run.job_run_id,
        Some(&current),
        phase.as_str(),
        if claim.run.workflow_kind == "backup" {
            "attended full backup advanced"
        } else {
            "G0.2 physical recovery exercise advanced"
        },
        evidence.clone(),
        claim.run.correlation_id,
    )
    .await?;
    append_single_tape_data_event(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        phase.as_str(),
        evidence,
        "tapescale-worker",
    )
    .await?;
    transaction.commit().await?;
    Ok(true)
}

/// Persist the irreversible media boundary before the archive engine is
/// allowed to identify or write the cartridge. The run marker and cartridge
/// quarantine change are committed in one fenced transaction.
pub async fn mark_single_tape_media_write_started(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    expected_engine_volume: &str,
) -> Result<bool, sqlx::Error> {
    mark_data_run_volume_write_started(pool, claim, 1, expected_engine_volume).await
}

pub async fn mark_data_run_volume_write_started(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    volume_order: i32,
    expected_engine_volume: &str,
) -> Result<bool, sqlx::Error> {
    if expected_engine_volume.is_empty()
        || expected_engine_volume.len() > 127
        || !expected_engine_volume
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Ok(false);
    }
    if volume_order <= 0 {
        return Ok(false);
    }
    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let job_state =
        sqlx::query_scalar::<_, String>("SELECT state FROM job_runs WHERE id = $1 FOR UPDATE")
            .bind(claim.run.job_run_id)
            .fetch_one(&mut *transaction)
            .await?;
    if job_state != "writing" {
        transaction.rollback().await?;
        return Ok(false);
    }
    let volume = sqlx::query_as::<_, DataRunVolumeRecord>(&format!(
        "{DATA_RUN_VOLUME_SELECT}
         WHERE single_tape_data_run_id = $1 AND volume_order = $2 FOR UPDATE"
    ))
    .bind(claim.run.id)
    .bind(volume_order)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(volume) = volume else {
        transaction.rollback().await?;
        return Ok(false);
    };
    if volume.state != "authorized" || volume.engine_volume_name.is_some() {
        transaction.rollback().await?;
        return Ok(false);
    }
    if volume_order == 1 {
        let updated = sqlx::query(
            "UPDATE single_tape_data_runs
             SET media_write_started = true, media_write_started_at = now(),
                 result = result || jsonb_build_object(
                     'media_write_started', true,
                     'expected_engine_volume', $1::text)
             WHERE id = $2 AND state = 'running' AND NOT media_write_started",
        )
        .bind(expected_engine_volume)
        .bind(claim.run.id)
        .execute(&mut *transaction)
        .await?;
        if updated.rows_affected() != 1 {
            transaction.rollback().await?;
            return Ok(false);
        }
    }
    let volume_updated = sqlx::query(
        "UPDATE single_tape_data_run_volumes
            SET state = 'write_started', media_write_started_at = now(),
                engine_volume_name = $1, updated_at = now()
          WHERE id = $2 AND state = 'authorized' AND engine_volume_name IS NULL",
    )
    .bind(expected_engine_volume)
    .bind(volume.id)
    .execute(&mut *transaction)
    .await?;
    if volume_updated.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(false);
    }
    let cartridge_updated = sqlx::query(
        "UPDATE cartridges
         SET on_tape_identity = NULL, identity_status = 'unknown',
             health_status = 'write_in_progress', updated_at = now()
         WHERE id = $1 AND reserved_by = $2",
    )
    .bind(volume.cartridge_id)
    .bind(format!("single_tape_data:{}", claim.run.id))
    .execute(&mut *transaction)
    .await?;
    if cartridge_updated.rows_affected() != 1
        || !clear_data_run_tape_identity(&mut transaction, &claim.run, false).await?
    {
        transaction.rollback().await?;
        return Ok(false);
    }
    append_single_tape_data_event(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        "media_write_started",
        json!({
            "phase": "writing",
            "media_write_started": true,
            "volume_order": volume_order,
            "cartridge_id": volume.cartridge_id,
            "expected_engine_volume": expected_engine_volume,
            "detail": "durable media-write boundary committed before archive media identification"
        }),
        "tapescale-worker",
    )
    .await?;
    transaction.commit().await?;
    Ok(true)
}

/// Record the exact on-tape identity immediately after writing the media header or label.
///
/// This is identity evidence, not write-completion evidence: the cartridge remains
/// `write_in_progress` until the backup and physical readback gates finish.  Retaining it here
/// lets an idle label probe identify the cartridge even when a later write or verification step
/// fails.
pub async fn mark_data_run_volume_labeled(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    volume_order: i32,
    engine_volume_name: &str,
) -> Result<bool, sqlx::Error> {
    if volume_order <= 0
        || engine_volume_name.is_empty()
        || engine_volume_name.len() > 127
        || !engine_volume_name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Ok(false);
    }
    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let volume = sqlx::query_as::<_, DataRunVolumeRecord>(&format!(
        "{DATA_RUN_VOLUME_SELECT}
         WHERE single_tape_data_run_id = $1 AND volume_order = $2 FOR UPDATE"
    ))
    .bind(claim.run.id)
    .bind(volume_order)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(volume) = volume else {
        transaction.rollback().await?;
        return Ok(false);
    };
    if volume.state != "write_started"
        || volume.engine_volume_name.as_deref() != Some(engine_volume_name)
    {
        transaction.rollback().await?;
        return Ok(false);
    }
    let updated = sqlx::query(
        "UPDATE cartridges
            SET on_tape_identity = $1, identity_status = 'reconciled', updated_at = now()
          WHERE id = $2 AND reserved_by = $3
            AND health_status = 'write_in_progress'",
    )
    .bind(engine_volume_name)
    .bind(volume.cartridge_id)
    .bind(format!("single_tape_data:{}", claim.run.id))
    .execute(&mut *transaction)
    .await?;
    if updated.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(false);
    }
    append_single_tape_data_event(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        "media_identified",
        json!({
            "phase": "writing",
            "volume_order": volume_order,
            "cartridge_id": volume.cartridge_id,
            "engine_volume_name": engine_volume_name,
            "detail": "the exact on-tape identity was written and retained for automatic loaded-tape identification"
        }),
        "tapescale-worker",
    )
    .await?;
    transaction.commit().await?;
    Ok(true)
}

/// Promote every authorized archive volume to `written` only after the
/// completed Bacula backup has supplied an exact, ordered JobMedia/catalog
/// proof. This closes the initial-volume gap: volume one has no manual-media
/// request to complete, so it cannot be inferred written from request state.
pub async fn mark_data_run_backup_volumes_written(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    catalog_volume_names: &[String],
) -> Result<bool, sqlx::Error> {
    if catalog_volume_names.is_empty()
        || catalog_volume_names.iter().any(|name| {
            name.is_empty()
                || name.len() > 127
                || !name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        })
    {
        return Ok(false);
    }

    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let job_state =
        sqlx::query_scalar::<_, String>("SELECT state FROM job_runs WHERE id = $1 FOR UPDATE")
            .bind(claim.run.job_run_id)
            .fetch_one(&mut *transaction)
            .await?;
    if claim.run.workflow_kind != "backup" || job_state != "writing" {
        transaction.rollback().await?;
        return Ok(false);
    }
    let volumes = sqlx::query_as::<_, DataRunVolumeRecord>(&format!(
        "{DATA_RUN_VOLUME_SELECT}
         WHERE single_tape_data_run_id = $1 ORDER BY volume_order FOR UPDATE"
    ))
    .bind(claim.run.id)
    .fetch_all(&mut *transaction)
    .await?;
    if validate_catalog_written_volume_chain(&volumes, catalog_volume_names).is_err() {
        transaction.rollback().await?;
        return Ok(false);
    }

    let updated = sqlx::query(
        "UPDATE single_tape_data_run_volumes
            SET state = 'written', written_at = COALESCE(written_at, now()),
                updated_at = now()
          WHERE single_tape_data_run_id = $1
            AND state IN ('write_started', 'written')",
    )
    .bind(claim.run.id)
    .execute(&mut *transaction)
    .await?;
    if usize::try_from(updated.rows_affected()).ok() != Some(volumes.len()) {
        transaction.rollback().await?;
        return Ok(false);
    }
    transaction.commit().await?;
    Ok(true)
}

/// Append fenced physical-media or engine-dispatch evidence without changing the job phase.
pub async fn append_single_tape_data_evidence_event(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    event_type: &str,
    evidence: Value,
) -> Result<bool, sqlx::Error> {
    if !matches!(event_type, "media_prepared" | "engine_dispatched") || !evidence.is_object() {
        return Ok(false);
    }
    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    append_single_tape_data_event(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        event_type,
        evidence,
        "tapescale-worker",
    )
    .await?;
    transaction.commit().await?;
    Ok(true)
}

/// A worker that has lost its fencing lease may still know that physical media
/// was touched. Quarantine every ordered cartridge whose durable write
/// boundary was crossed and revoke drive trust, but never release or rewrite
/// resources owned by a newer controller.
pub async fn quarantine_fenced_single_tape_write(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    detail: &str,
) -> Result<bool, sqlx::Error> {
    if detail.is_empty() || detail.len() > 4096 || detail.chars().any(char::is_control) {
        return Ok(false);
    }
    let mut transaction = pool.begin().await?;
    let record = sqlx::query_as::<_, (String, bool, Uuid, Uuid, Uuid)>(
        "SELECT state, media_write_started, cartridge_id, drive_id, correlation_id
         FROM single_tape_data_runs WHERE id = $1 FOR UPDATE",
    )
    .bind(claim.run.id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some((state, media_write_started, cartridge_id, drive_id, correlation_id)) = record else {
        transaction.rollback().await?;
        return Ok(false);
    };
    if state == "passed"
        || !media_write_started
        || cartridge_id != claim.run.cartridge_id
        || drive_id != claim.run.drive_id
        || correlation_id != claim.run.correlation_id
    {
        transaction.rollback().await?;
        return Ok(false);
    }
    let quarantined_media_ids = sqlx::query_scalar::<_, Uuid>(
        "UPDATE cartridges cartridge
            SET on_tape_identity = NULL, identity_status = 'unknown',
                health_status = 'write_unverified', updated_at = now()
           FROM single_tape_data_run_volumes volume
          WHERE volume.single_tape_data_run_id = $1
            AND volume.cartridge_id = cartridge.id
            AND volume.media_write_started_at IS NOT NULL
          RETURNING cartridge.id",
    )
    .bind(claim.run.id)
    .fetch_all(&mut *transaction)
    .await?;
    sqlx::query(
        "UPDATE single_tape_data_run_volumes
            SET state = 'write_unverified', updated_at = now()
          WHERE single_tape_data_run_id = $1
            AND media_write_started_at IS NOT NULL",
    )
    .bind(claim.run.id)
    .execute(&mut *transaction)
    .await?;
    mark_drive_motion_uncertain(&mut transaction, drive_id, detail).await?;
    let event_exists = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(
             SELECT 1 FROM single_tape_data_events
             WHERE single_tape_data_run_id = $1 AND event_type = 'fenced_out')",
    )
    .bind(claim.run.id)
    .fetch_one(&mut *transaction)
    .await?;
    if !event_exists {
        append_single_tape_data_event(
            &mut transaction,
            claim.run.id,
            correlation_id,
            "fenced_out",
            json!({
                "detail": detail,
                "media_write_started": true,
                "quarantined_media_ids": quarantined_media_ids,
                "position_uncertain": true,
                "reconciliation_required": true
            }),
            "tapescale-worker",
        )
        .await?;
    }
    transaction.commit().await?;
    Ok(true)
}

#[allow(clippy::too_many_arguments)]
pub async fn append_single_tape_data_artifact(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    artifact_kind: &str,
    storage_ref: &str,
    sha256: &str,
    size_bytes: u64,
    metadata: Value,
) -> Result<bool, sqlx::Error> {
    if !matches!(
        artifact_kind,
        "source_manifest" | "engine_write" | "restored_manifest" | "comparison" | "evidence_report"
    ) || storage_ref.is_empty()
        || storage_ref.chars().any(char::is_control)
        || sha256.len() != 64
        || !sha256
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        || i64::try_from(size_bytes).is_err()
    {
        return Ok(false);
    }
    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let inserted = sqlx::query(
        "INSERT INTO single_tape_data_artifacts
            (single_tape_data_run_id, artifact_kind, storage_ref, sha256, size_bytes, metadata)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (single_tape_data_run_id, artifact_kind) DO NOTHING",
    )
    .bind(claim.run.id)
    .bind(artifact_kind)
    .bind(storage_ref)
    .bind(sha256)
    .bind(i64::try_from(size_bytes).expect("size was checked"))
    .bind(metadata)
    .execute(&mut *transaction)
    .await?;
    if inserted.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(false);
    }
    transaction.commit().await?;
    Ok(true)
}

/// Retain the complete staged native archive ledger before any tape is touched.
///
/// Segment paths point only at the dedicated worker spool and are never exposed
/// through the public API. Hashes and byte counts remain after spool cleanup.
pub async fn record_native_staged_segments(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    segments: &[NativeStagedSegment],
) -> Result<bool, sqlx::Error> {
    if segments.is_empty()
        || segments.iter().enumerate().any(|(index, segment)| {
            segment.segment_order != i32::try_from(index + 1).unwrap_or(i32::MAX)
                || segment.encoded_bytes == 0
                || segment.content_sha256.len() != 64
                || !segment
                    .content_sha256
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
                || segment.storage_ref.is_empty()
                || segment.storage_ref.chars().any(char::is_control)
                || i64::try_from(segment.encoded_bytes).is_err()
        })
    {
        return Ok(false);
    }
    let Some(encoded_bytes) = segments.iter().try_fold(0_u64, |total, segment| {
        total.checked_add(segment.encoded_bytes)
    }) else {
        return Ok(false);
    };
    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let current =
        sqlx::query_scalar::<_, String>("SELECT state FROM job_runs WHERE id = $1 FOR UPDATE")
            .bind(claim.run.job_run_id)
            .fetch_one(&mut *transaction)
            .await?;
    if current != "writing" || claim.run.archive_codec != "dar" {
        transaction.rollback().await?;
        return Ok(false);
    }
    let existing = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM single_tape_data_run_segments
          WHERE single_tape_data_run_id = $1",
    )
    .bind(claim.run.id)
    .fetch_one(&mut *transaction)
    .await?;
    if existing != 0 {
        transaction.rollback().await?;
        return Ok(false);
    }
    for segment in segments {
        sqlx::query(
            "INSERT INTO single_tape_data_run_segments
                (single_tape_data_run_id, segment_order, segment_kind,
                 content_sha256, encoded_bytes, storage_ref, metadata,
                 native_layout_version)
             VALUES ($1, $2, 'dar_slice', $3, $4, $5,
                     jsonb_build_object('codec', 'dar'), 1)
             ",
        )
        .bind(claim.run.id)
        .bind(segment.segment_order)
        .bind(&segment.content_sha256)
        .bind(i64::try_from(segment.encoded_bytes).expect("segment size was checked"))
        .bind(&segment.storage_ref)
        .execute(&mut *transaction)
        .await?;
    }
    append_single_tape_data_event(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        "archive_staged",
        json!({
            "archive_id": claim.run.archive_id,
            "archive_codec": claim.run.archive_codec,
            "segment_count": segments.len(),
            "encoded_bytes": encoded_bytes,
            "detail": "the complete DAR archive is staged and hashed; tape streaming has not started"
        }),
        "tapescale-worker",
    )
    .await?;
    transaction.commit().await?;
    Ok(true)
}

fn native_digest_valid(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn native_digest_bytes(value: &str) -> Option<[u8; 32]> {
    if !native_digest_valid(value) {
        return None;
    }
    let mut raw = [0_u8; 32];
    for (index, pair) in value.as_bytes().chunks_exact(2).enumerate() {
        let high = (pair[0] as char).to_digit(16)? as u8;
        let low = (pair[1] as char).to_digit(16)? as u8;
        raw[index] = (high << 4) | low;
    }
    Some(raw)
}

fn native_ordered_digest<'a>(values: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let mut digest = Sha256::new();
    let mut count = 0_u64;
    for value in values {
        digest.update(native_digest_bytes(value)?);
        count = count.checked_add(1)?;
    }
    (count > 0).then(|| format!("{:x}", digest.finalize()))
}

#[allow(clippy::too_many_arguments)]
fn native_archive_set_digest<'a>(
    archive_id: Uuid,
    source_manifest_sha256: &str,
    pack_catalog_root_sha256: &str,
    ordered_pack_sha256: &str,
    volume_count: u32,
    pack_count: u32,
    total_encoded_bytes: u64,
    total_logical_bytes: u64,
    total_entries: u64,
    volumes: impl IntoIterator<Item = (Uuid, &'a str)>,
) -> Option<String> {
    if archive_id.is_nil() || volume_count == 0 || pack_count == 0 || total_entries == 0 {
        return None;
    }
    let mut digest = Sha256::new();
    digest.update(archive_id.as_bytes());
    digest.update(native_digest_bytes(source_manifest_sha256)?);
    digest.update(native_digest_bytes(pack_catalog_root_sha256)?);
    digest.update(native_digest_bytes(ordered_pack_sha256)?);
    digest.update(volume_count.to_be_bytes());
    digest.update(pack_count.to_be_bytes());
    digest.update(total_encoded_bytes.to_be_bytes());
    digest.update(total_logical_bytes.to_be_bytes());
    digest.update(total_entries.to_be_bytes());
    let mut actual_volume_count = 0_u32;
    for (archive_volume_id, index_sha256) in volumes {
        if archive_volume_id.is_nil() {
            return None;
        }
        digest.update(archive_volume_id.as_bytes());
        digest.update(native_digest_bytes(index_sha256)?);
        actual_volume_count = actual_volume_count.checked_add(1)?;
    }
    (actual_volume_count == volume_count).then(|| format!("{:x}", digest.finalize()))
}

/// Establish the bounded-spool window before producing any Native v2 pack.
/// Replays are accepted only when the exact fenced run already carries the
/// same window; a caller cannot resize an in-progress archive implicitly.
pub async fn begin_native_v2_producer(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    low_water_bytes: u64,
    high_water_bytes: u64,
) -> Result<bool, sqlx::Error> {
    let (Ok(low), Ok(high)) = (
        i64::try_from(low_water_bytes),
        i64::try_from(high_water_bytes),
    ) else {
        return Ok(false);
    };
    if low <= 0 || low >= high || claim.run.format_version != "tapescale-native-v2" {
        return Ok(false);
    }
    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let job_state =
        sqlx::query_scalar::<_, String>("SELECT state FROM job_runs WHERE id = $1 FOR UPDATE")
            .bind(claim.run.job_run_id)
            .fetch_one(&mut *transaction)
            .await?;
    let current = sqlx::query_as::<_, (i16, String, Option<i64>, Option<i64>)>(
        "SELECT native_layout_version, native_producer_state,
                native_spool_low_water_bytes, native_spool_high_water_bytes
           FROM single_tape_data_runs WHERE id = $1 FOR UPDATE",
    )
    .bind(claim.run.id)
    .fetch_one(&mut *transaction)
    .await?;
    if job_state != "writing" || current.0 != 2 {
        transaction.rollback().await?;
        return Ok(false);
    }
    if current.1 == "running" && current.2 == Some(low) && current.3 == Some(high) {
        transaction.commit().await?;
        return Ok(true);
    }
    if !matches!(current.1.as_str(), "not_started" | "paused") {
        transaction.rollback().await?;
        return Ok(false);
    }
    let producer_event = if current.1 == "not_started" {
        "producer_started"
    } else {
        "producer_resumed"
    };
    let updated = sqlx::query(
        "UPDATE single_tape_data_runs
            SET native_producer_state = 'running',
                native_spool_low_water_bytes = $1,
                native_spool_high_water_bytes = $2
          WHERE id = $3 AND native_layout_version = 2
            AND native_producer_state IN ('not_started', 'paused')",
    )
    .bind(low)
    .bind(high)
    .bind(claim.run.id)
    .execute(&mut *transaction)
    .await?;
    if updated.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(false);
    }
    append_single_tape_data_event(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        producer_event,
        json!({
            "native_layout_version": 2,
            "low_water_bytes": low_water_bytes,
            "high_water_bytes": high_water_bytes,
            "detail": if producer_event == "producer_started" {
                "bounded Native v2 pack production started"
            } else {
                "bounded Native v2 pack production resumed"
            }
        }),
        "tapescale-worker",
    )
    .await?;
    transaction.commit().await?;
    Ok(true)
}

/// Incrementally retain one complete, fsynced and tested DAR pack. Exact
/// retries are idempotent; changed content under an existing order or UUID is
/// rejected rather than silently replacing recovery evidence.
pub async fn record_native_v2_staged_pack(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    pack: &NativeV2StagedPack,
) -> Result<bool, sqlx::Error> {
    if pack.pack_ordinal <= 0
        || pack.pack_id.is_nil()
        || !native_digest_valid(&pack.content_sha256)
        || !native_digest_valid(&pack.catalog_sha256)
        || pack.encoded_bytes == 0
        || pack.manifest_entry_start == 0
        || pack.manifest_entry_count == 0
        || pack.tape_file_count < 3
        || pack.storage_ref.is_empty()
        || pack.storage_ref.chars().any(char::is_control)
        || i64::try_from(pack.logical_bytes).is_err()
        || i64::try_from(pack.encoded_bytes).is_err()
        || i64::try_from(pack.manifest_entry_start).is_err()
        || i64::try_from(pack.manifest_entry_count).is_err()
    {
        return Ok(false);
    }
    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let run = sqlx::query_as::<_, (String, i16, String)>(
        "SELECT job.state, data_run.native_layout_version,
                data_run.native_producer_state
           FROM job_runs job
           JOIN single_tape_data_runs data_run ON data_run.job_run_id = job.id
          WHERE data_run.id = $1 FOR UPDATE OF job, data_run",
    )
    .bind(claim.run.id)
    .fetch_one(&mut *transaction)
    .await?;
    if run.0 != "writing" || run.1 != 2 || run.2 != "running" {
        transaction.rollback().await?;
        return Ok(false);
    }
    let existing = sqlx::query_as::<_, NativeV2PackRecord>(&format!(
        "{NATIVE_V2_PACK_SELECT}
          WHERE single_tape_data_run_id = $1 AND native_layout_version = 2
            AND (segment_order = $2 OR pack_id = $3)
          FOR UPDATE"
    ))
    .bind(claim.run.id)
    .bind(pack.pack_ordinal)
    .bind(pack.pack_id)
    .fetch_optional(&mut *transaction)
    .await?;
    if let Some(existing) = existing {
        let exact = existing.pack_ordinal == pack.pack_ordinal
            && existing.pack_id == pack.pack_id
            && existing.content_sha256 == pack.content_sha256
            && existing.catalog_sha256 == pack.catalog_sha256
            && existing.logical_bytes == i64::try_from(pack.logical_bytes).expect("checked")
            && existing.encoded_bytes == i64::try_from(pack.encoded_bytes).expect("checked")
            && (existing.storage_ref.as_deref() == Some(&pack.storage_ref)
                || existing.spool_state == "reclaimed")
            && existing.manifest_entry_start
                == i64::try_from(pack.manifest_entry_start).expect("checked")
            && existing.manifest_entry_count
                == i64::try_from(pack.manifest_entry_count).expect("checked")
            && existing.tape_file_count == pack.tape_file_count;
        transaction.commit().await?;
        return Ok(exact);
    }
    let next_order = sqlx::query_scalar::<_, i32>(
        "SELECT COALESCE(max(segment_order), 0) + 1
           FROM single_tape_data_run_segments
          WHERE single_tape_data_run_id = $1",
    )
    .bind(claim.run.id)
    .fetch_one(&mut *transaction)
    .await?;
    if next_order != pack.pack_ordinal {
        transaction.rollback().await?;
        return Ok(false);
    }
    let previous_manifest_end = sqlx::query_scalar::<_, Option<i64>>(
        "SELECT manifest_entry_start + manifest_entry_count
           FROM single_tape_data_run_segments
          WHERE single_tape_data_run_id = $1 AND native_layout_version = 2
          ORDER BY segment_order DESC LIMIT 1",
    )
    .bind(claim.run.id)
    .fetch_optional(&mut *transaction)
    .await?
    .flatten()
    .unwrap_or(1);
    if previous_manifest_end != i64::try_from(pack.manifest_entry_start).expect("checked") {
        transaction.rollback().await?;
        return Ok(false);
    }
    sqlx::query(
        "INSERT INTO single_tape_data_run_segments
            (single_tape_data_run_id, segment_order, segment_kind,
             content_sha256, logical_bytes, encoded_bytes, storage_ref,
             native_layout_version, pack_id, pack_kind, catalog_sha256,
             manifest_entry_start, manifest_entry_count, spool_state, metadata)
         VALUES ($1, $2, 'dar_pack', $3, $4, $5, $6,
                 2, $7, 'dar_archive', $8, $9, $10, 'present',
                 jsonb_build_object('codec', 'dar', 'tape_file_count', $11::integer))",
    )
    .bind(claim.run.id)
    .bind(pack.pack_ordinal)
    .bind(&pack.content_sha256)
    .bind(i64::try_from(pack.logical_bytes).expect("checked"))
    .bind(i64::try_from(pack.encoded_bytes).expect("checked"))
    .bind(&pack.storage_ref)
    .bind(pack.pack_id)
    .bind(&pack.catalog_sha256)
    .bind(i64::try_from(pack.manifest_entry_start).expect("checked"))
    .bind(i64::try_from(pack.manifest_entry_count).expect("checked"))
    .bind(pack.tape_file_count)
    .execute(&mut *transaction)
    .await?;
    append_single_tape_data_event(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        "pack_staged",
        json!({
            "pack_ordinal": pack.pack_ordinal,
            "pack_id": pack.pack_id,
            "content_sha256": pack.content_sha256,
            "catalog_sha256": pack.catalog_sha256,
            "logical_bytes": pack.logical_bytes,
            "encoded_bytes": pack.encoded_bytes,
            "manifest_entry_start": pack.manifest_entry_start,
            "manifest_entry_count": pack.manifest_entry_count,
            "tape_file_count": pack.tape_file_count,
            "detail": "one complete Native v2 DAR pack is staged and tested"
        }),
        "tapescale-worker",
    )
    .await?;
    transaction.commit().await?;
    Ok(true)
}

pub async fn native_v2_pack_ledger(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
) -> Result<Vec<NativeV2PackRecord>, sqlx::Error> {
    sqlx::query_as::<_, NativeV2PackRecord>(&format!(
        "{NATIVE_V2_PACK_SELECT}
          WHERE single_tape_data_run_id = $1 AND native_layout_version = 2
          ORDER BY segment_order"
    ))
    .bind(claim.run.id)
    .fetch_all(pool)
    .await
}

pub async fn native_v2_volume_ledger(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
) -> Result<Vec<NativeV2VolumeRecord>, sqlx::Error> {
    sqlx::query_as::<_, NativeV2VolumeRecord>(&format!(
        "{NATIVE_V2_VOLUME_SELECT}
          WHERE single_tape_data_run_id = $1 AND native_layout_version = 2
          ORDER BY volume_order"
    ))
    .bind(claim.run.id)
    .fetch_all(pool)
    .await
}

/// Return all durable state needed to resume a bounded-spool Native v2 run.
/// The returned paths include only packs whose spool bytes still exist; a
/// reclaimed pack retains its immutable hashes and tape position with a NULL
/// `storage_ref`.
pub async fn native_v2_resume_ledger(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
) -> Result<Option<NativeV2ResumeLedger>, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(None);
    }
    let producer = sqlx::query_as::<
        _,
        (
            i16,
            String,
            Option<i64>,
            Option<i64>,
            Option<i64>,
            Option<i64>,
            Option<String>,
            Option<DateTime<Utc>>,
            Option<String>,
            Option<DateTime<Utc>>,
        ),
    >(
        "SELECT native_layout_version, native_producer_state,
                native_spool_low_water_bytes, native_spool_high_water_bytes,
                native_produced_pack_count, native_produced_encoded_bytes,
                native_producer_root_sha256, native_producer_completed_at,
                native_archive_seal_sha256, native_archive_sealed_at
           FROM single_tape_data_runs WHERE id = $1 FOR SHARE",
    )
    .bind(claim.run.id)
    .fetch_one(&mut *transaction)
    .await?;
    if producer.0 != 2 {
        transaction.rollback().await?;
        return Ok(None);
    }
    let packs = sqlx::query_as::<_, NativeV2PackRecord>(&format!(
        "{NATIVE_V2_PACK_SELECT}
          WHERE single_tape_data_run_id = $1 AND native_layout_version = 2
          ORDER BY segment_order FOR SHARE"
    ))
    .bind(claim.run.id)
    .fetch_all(&mut *transaction)
    .await?;
    let volumes = sqlx::query_as::<_, NativeV2VolumeRecord>(&format!(
        "{NATIVE_V2_VOLUME_SELECT}
          WHERE single_tape_data_run_id = $1 AND native_layout_version = 2
          ORDER BY volume_order FOR SHARE"
    ))
    .bind(claim.run.id)
    .fetch_all(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(Some(NativeV2ResumeLedger {
        producer_state: producer.1,
        spool_low_water_bytes: producer.2,
        spool_high_water_bytes: producer.3,
        produced_pack_count: producer.4,
        produced_encoded_bytes: producer.5,
        producer_root_sha256: producer.6,
        producer_completed_at: producer.7,
        archive_seal_sha256: producer.8,
        archive_sealed_at: producer.9,
        packs,
        volumes,
    }))
}

pub async fn assign_native_v2_pack(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    pack_ordinal: i32,
    volume_order: i32,
    first_tape_file_number: i32,
) -> Result<bool, sqlx::Error> {
    if pack_ordinal <= 0 || volume_order <= 0 || first_tape_file_number < 2 {
        return Ok(false);
    }
    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let pack = sqlx::query_as::<_, NativeV2PackRecord>(&format!(
        "{NATIVE_V2_PACK_SELECT}
          WHERE single_tape_data_run_id = $1 AND segment_order = $2
            AND native_layout_version = 2 FOR UPDATE"
    ))
    .bind(claim.run.id)
    .bind(pack_ordinal)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(pack) = pack else {
        transaction.rollback().await?;
        return Ok(false);
    };
    if matches!(
        pack.state.as_str(),
        "assigned" | "write_started" | "written" | "verified"
    ) && pack.volume_order == Some(volume_order)
        && pack.first_tape_file_number == Some(first_tape_file_number)
    {
        transaction.commit().await?;
        return Ok(true);
    }
    if pack.state != "staged" || pack.spool_state != "present" {
        transaction.rollback().await?;
        return Ok(false);
    }
    let volume_state = sqlx::query_as::<_, (String, i16)>(
        "SELECT state, native_layout_version
           FROM single_tape_data_run_volumes
          WHERE single_tape_data_run_id = $1 AND volume_order = $2 FOR UPDATE",
    )
    .bind(claim.run.id)
    .bind(volume_order)
    .fetch_optional(&mut *transaction)
    .await?;
    if !volume_state.is_some_and(|value| value.0 == "write_started" && value.1 == 2) {
        transaction.rollback().await?;
        return Ok(false);
    }
    let end = first_tape_file_number.checked_add(pack.tape_file_count);
    let Some(end) = end else {
        transaction.rollback().await?;
        return Ok(false);
    };
    let overlap = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (
             SELECT 1 FROM single_tape_data_run_segments
              WHERE single_tape_data_run_id = $1 AND native_layout_version = 2
                AND volume_order = $2 AND tape_file_number IS NOT NULL
                AND tape_file_number < $4
                AND tape_file_number + (metadata->>'tape_file_count')::integer > $3
         )",
    )
    .bind(claim.run.id)
    .bind(volume_order)
    .bind(first_tape_file_number)
    .bind(end)
    .fetch_one(&mut *transaction)
    .await?;
    if overlap {
        transaction.rollback().await?;
        return Ok(false);
    }
    let updated = sqlx::query(
        "UPDATE single_tape_data_run_segments
            SET state = 'assigned', volume_order = $1, tape_file_number = $2,
                updated_at = now()
          WHERE single_tape_data_run_id = $3 AND segment_order = $4
            AND native_layout_version = 2 AND state = 'staged'
            AND volume_order IS NULL AND tape_file_number IS NULL",
    )
    .bind(volume_order)
    .bind(first_tape_file_number)
    .bind(claim.run.id)
    .bind(pack_ordinal)
    .execute(&mut *transaction)
    .await?;
    if updated.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(false);
    }
    append_single_tape_data_event(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        "pack_assigned",
        json!({
            "pack_ordinal": pack_ordinal,
            "pack_id": pack.pack_id,
            "volume_order": volume_order,
            "first_tape_file_number": first_tape_file_number,
            "tape_file_count": pack.tape_file_count,
            "detail": "pack tape-file range committed before physical write"
        }),
        "tapescale-worker",
    )
    .await?;
    transaction.commit().await?;
    Ok(true)
}

pub async fn mark_native_v2_pack_write_started(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    pack_ordinal: i32,
) -> Result<bool, sqlx::Error> {
    if pack_ordinal <= 0 {
        return Ok(false);
    }
    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let state = sqlx::query_scalar::<_, String>(
        "SELECT state FROM single_tape_data_run_segments
          WHERE single_tape_data_run_id = $1 AND segment_order = $2
            AND native_layout_version = 2 FOR UPDATE",
    )
    .bind(claim.run.id)
    .bind(pack_ordinal)
    .fetch_optional(&mut *transaction)
    .await?;
    if matches!(
        state.as_deref(),
        Some("write_started") | Some("written") | Some("verified")
    ) {
        transaction.commit().await?;
        return Ok(true);
    }
    if state.as_deref() != Some("assigned") {
        transaction.rollback().await?;
        return Ok(false);
    }
    sqlx::query(
        "UPDATE single_tape_data_run_segments SET state = 'write_started', updated_at = now()
          WHERE single_tape_data_run_id = $1 AND segment_order = $2
            AND native_layout_version = 2 AND state = 'assigned'",
    )
    .bind(claim.run.id)
    .bind(pack_ordinal)
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(true)
}

pub async fn mark_native_v2_pack_written(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    pack_ordinal: i32,
) -> Result<bool, sqlx::Error> {
    if pack_ordinal <= 0 {
        return Ok(false);
    }
    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let state = sqlx::query_scalar::<_, String>(
        "SELECT state FROM single_tape_data_run_segments
          WHERE single_tape_data_run_id = $1 AND segment_order = $2
            AND native_layout_version = 2 FOR UPDATE",
    )
    .bind(claim.run.id)
    .bind(pack_ordinal)
    .fetch_optional(&mut *transaction)
    .await?;
    if matches!(state.as_deref(), Some("written") | Some("verified")) {
        transaction.commit().await?;
        return Ok(true);
    }
    if state.as_deref() != Some("write_started") {
        transaction.rollback().await?;
        return Ok(false);
    }
    let updated = sqlx::query(
        "UPDATE single_tape_data_run_segments
            SET state = 'written', written_at = now(), updated_at = now()
          WHERE single_tape_data_run_id = $1 AND segment_order = $2
            AND native_layout_version = 2 AND state = 'write_started'",
    )
    .bind(claim.run.id)
    .bind(pack_ordinal)
    .execute(&mut *transaction)
    .await?;
    if updated.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(false);
    }
    append_single_tape_data_event(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        "pack_written",
        json!({
            "pack_ordinal": pack_ordinal,
            "detail": "all pack tape files and trailing filemark were written"
        }),
        "tapescale-worker",
    )
    .await?;
    transaction.commit().await?;
    Ok(true)
}

/// Forget the disposable spool pathname only after the pack has crossed its
/// durable write boundary. The retained hash, size, media position and pack
/// identity remain available for later full-volume readback.
pub async fn mark_native_v2_pack_spool_reclaimed(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    pack_ordinal: i32,
) -> Result<bool, sqlx::Error> {
    if pack_ordinal <= 0 {
        return Ok(false);
    }
    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let current = sqlx::query_as::<_, (String, String, i64)>(
        "SELECT state, spool_state, encoded_bytes
           FROM single_tape_data_run_segments
          WHERE single_tape_data_run_id = $1 AND segment_order = $2
            AND native_layout_version = 2 FOR UPDATE",
    )
    .bind(claim.run.id)
    .bind(pack_ordinal)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some((state, spool_state, encoded_bytes)) = current else {
        transaction.rollback().await?;
        return Ok(false);
    };
    if spool_state == "reclaimed" {
        transaction.commit().await?;
        return Ok(true);
    }
    if !matches!(state.as_str(), "written" | "verified") || spool_state != "present" {
        transaction.rollback().await?;
        return Ok(false);
    }
    sqlx::query(
        "UPDATE single_tape_data_run_segments
            SET spool_state = 'reclaimed', storage_ref = NULL,
                spool_reclaimed_at = now(), updated_at = now()
          WHERE single_tape_data_run_id = $1 AND segment_order = $2
            AND native_layout_version = 2 AND spool_state = 'present'
            AND state IN ('written', 'verified')",
    )
    .bind(claim.run.id)
    .bind(pack_ordinal)
    .execute(&mut *transaction)
    .await?;
    append_single_tape_data_event(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        "spool_reclaimed",
        json!({
            "pack_ordinal": pack_ordinal,
            "reclaimed_bytes": encoded_bytes,
            "detail": "written pack bytes were reclaimed from the bounded spool"
        }),
        "tapescale-worker",
    )
    .await?;
    transaction.commit().await?;
    Ok(true)
}

/// Close the Native v2 producer ledger after the last pack is staged. This is
/// independent of tape consumption: earlier packs may already be written and
/// reclaimed, but their immutable commitments must still form one contiguous
/// manifest and pack sequence.
pub async fn mark_native_v2_producer_complete(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    expected_pack_count: u64,
    expected_encoded_bytes: u64,
    expected_root_sha256: &str,
) -> Result<bool, sqlx::Error> {
    let (Ok(pack_count), Ok(encoded_bytes)) = (
        i64::try_from(expected_pack_count),
        i64::try_from(expected_encoded_bytes),
    ) else {
        return Ok(false);
    };
    if pack_count <= 0 || encoded_bytes <= 0 || !native_digest_valid(expected_root_sha256) {
        return Ok(false);
    }
    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let job_state =
        sqlx::query_scalar::<_, String>("SELECT state FROM job_runs WHERE id = $1 FOR UPDATE")
            .bind(claim.run.job_run_id)
            .fetch_one(&mut *transaction)
            .await?;
    let producer = sqlx::query_as::<
        _,
        (
            i16,
            String,
            Option<i64>,
            Option<i64>,
            Option<String>,
            Option<DateTime<Utc>>,
        ),
    >(
        "SELECT native_layout_version, native_producer_state,
                native_produced_pack_count, native_produced_encoded_bytes,
                native_producer_root_sha256, native_producer_completed_at
           FROM single_tape_data_runs WHERE id = $1 FOR UPDATE",
    )
    .bind(claim.run.id)
    .fetch_one(&mut *transaction)
    .await?;
    if producer.0 != 2 {
        transaction.rollback().await?;
        return Ok(false);
    }
    if producer.1 == "complete" {
        let exact = producer.2 == Some(pack_count)
            && producer.3 == Some(encoded_bytes)
            && producer.4.as_deref() == Some(expected_root_sha256)
            && producer.5.is_some();
        transaction.commit().await?;
        return Ok(exact);
    }
    if job_state != "writing" || producer.1 != "running" {
        transaction.rollback().await?;
        return Ok(false);
    }
    let packs = sqlx::query_as::<_, NativeV2PackRecord>(&format!(
        "{NATIVE_V2_PACK_SELECT}
          WHERE single_tape_data_run_id = $1 AND native_layout_version = 2
          ORDER BY segment_order FOR UPDATE"
    ))
    .bind(claim.run.id)
    .fetch_all(&mut *transaction)
    .await?;
    if i64::try_from(packs.len()).ok() != Some(pack_count) {
        transaction.rollback().await?;
        return Ok(false);
    }
    let mut expected_manifest_start = 1_i64;
    let mut actual_encoded_bytes = 0_i64;
    for (position, pack) in packs.iter().enumerate() {
        let expected_ordinal = i32::try_from(position + 1).unwrap_or(i32::MAX);
        if pack.pack_ordinal != expected_ordinal
            || pack.manifest_entry_start != expected_manifest_start
            || pack.manifest_entry_count <= 0
            || pack.encoded_bytes <= 0
            || pack.state == "failed"
            || !matches!(pack.spool_state.as_str(), "present" | "reclaimed")
        {
            transaction.rollback().await?;
            return Ok(false);
        }
        let Some(next_manifest_start) =
            expected_manifest_start.checked_add(pack.manifest_entry_count)
        else {
            transaction.rollback().await?;
            return Ok(false);
        };
        let Some(next_encoded_bytes) = actual_encoded_bytes.checked_add(pack.encoded_bytes) else {
            transaction.rollback().await?;
            return Ok(false);
        };
        expected_manifest_start = next_manifest_start;
        actual_encoded_bytes = next_encoded_bytes;
    }
    let actual_root = native_ordered_digest(packs.iter().map(|pack| pack.content_sha256.as_str()));
    if actual_encoded_bytes != encoded_bytes || actual_root.as_deref() != Some(expected_root_sha256)
    {
        transaction.rollback().await?;
        return Ok(false);
    }
    let updated = sqlx::query(
        "UPDATE single_tape_data_runs
            SET native_producer_state = 'complete',
                native_produced_pack_count = $1,
                native_produced_encoded_bytes = $2,
                native_producer_root_sha256 = $3,
                native_producer_completed_at = now()
          WHERE id = $4 AND native_layout_version = 2
            AND native_producer_state = 'running'",
    )
    .bind(pack_count)
    .bind(encoded_bytes)
    .bind(expected_root_sha256)
    .bind(claim.run.id)
    .execute(&mut *transaction)
    .await?;
    if updated.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(false);
    }
    append_single_tape_data_event(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        "producer_complete",
        json!({
            "native_layout_version": 2,
            "pack_count": expected_pack_count,
            "encoded_bytes": expected_encoded_bytes,
            "ordered_pack_sha256": expected_root_sha256,
            "detail": "the complete Native v2 producer ledger is committed"
        }),
        "tapescale-worker",
    )
    .await?;
    transaction.commit().await?;
    Ok(true)
}

/// Commit one Native v2 member after its complete on-tape pack range, index,
/// chain link, and (for the final member) archive-set seal have been read back.
pub async fn mark_native_v2_volume_verified(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    evidence: &NativeV2VerifiedVolume,
) -> Result<bool, sqlx::Error> {
    let chain_shape_valid = if evidence.volume_order == 1 {
        evidence.previous_archive_volume_id.is_none() && evidence.previous_index_sha256.is_none()
    } else {
        evidence.previous_archive_volume_id.is_some()
            && evidence
                .previous_index_sha256
                .as_deref()
                .is_some_and(native_digest_valid)
    };
    let final_shape_valid = match (
        evidence.archive_final,
        evidence.archive_seal_sha256.as_deref(),
    ) {
        (false, None) => true,
        (true, Some(digest)) => native_digest_valid(digest),
        _ => false,
    };
    if evidence.volume_order <= 0
        || evidence.archive_volume_id.is_nil()
        || !chain_shape_valid
        || !final_shape_valid
        || evidence.engine_volume_name.is_empty()
        || evidence.engine_volume_name.len() > 127
        || !evidence
            .engine_volume_name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        || !native_digest_valid(&evidence.header_sha256)
        || !native_digest_valid(&evidence.index_sha256)
        || evidence.tape_file_count < 5
        || evidence.encoded_bytes == 0
        || i64::try_from(evidence.encoded_bytes).is_err()
        || evidence.first_record.is_empty()
        || evidence.first_record.chars().any(char::is_control)
        || evidence.last_record.is_empty()
        || evidence.last_record.chars().any(char::is_control)
        || evidence.pack_files.is_empty()
    {
        return Ok(false);
    }
    let mut expected_pack_files = evidence.pack_files.clone();
    expected_pack_files.sort_unstable();
    if expected_pack_files
        .windows(2)
        .any(|pair| pair[0].0 == pair[1].0)
        || expected_pack_files
            .iter()
            .any(|(pack_ordinal, tape_file)| *pack_ordinal <= 0 || *tape_file < 2)
    {
        return Ok(false);
    }

    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let job_state =
        sqlx::query_scalar::<_, String>("SELECT state FROM job_runs WHERE id = $1 FOR UPDATE")
            .bind(claim.run.job_run_id)
            .fetch_one(&mut *transaction)
            .await?;
    let producer_state = sqlx::query_scalar::<_, String>(
        "SELECT native_producer_state FROM single_tape_data_runs
          WHERE id = $1 AND native_layout_version = 2 FOR UPDATE",
    )
    .bind(claim.run.id)
    .fetch_optional(&mut *transaction)
    .await?;
    if job_state != "writing"
        || producer_state.is_none()
        || (evidence.archive_final && producer_state.as_deref() != Some("complete"))
    {
        transaction.rollback().await?;
        return Ok(false);
    }
    let volume = sqlx::query_as::<_, NativeV2VolumeRecord>(&format!(
        "{NATIVE_V2_VOLUME_SELECT}
          WHERE single_tape_data_run_id = $1 AND volume_order = $2
            AND native_layout_version = 2 FOR UPDATE"
    ))
    .bind(claim.run.id)
    .bind(evidence.volume_order)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(volume) = volume else {
        transaction.rollback().await?;
        return Ok(false);
    };
    if !matches!(
        volume.state.as_str(),
        "write_started" | "written" | "verified"
    ) || volume.engine_volume_name.as_deref() != Some(&evidence.engine_volume_name)
    {
        transaction.rollback().await?;
        return Ok(false);
    }
    if evidence.volume_order > 1 {
        let previous = sqlx::query_as::<_, NativeV2VolumeRecord>(&format!(
            "{NATIVE_V2_VOLUME_SELECT}
              WHERE single_tape_data_run_id = $1 AND volume_order = $2
                AND native_layout_version = 2 FOR UPDATE"
        ))
        .bind(claim.run.id)
        .bind(evidence.volume_order - 1)
        .fetch_optional(&mut *transaction)
        .await?;
        if !previous.is_some_and(|previous| {
            previous.state == "verified"
                && previous.archive_volume_id == evidence.previous_archive_volume_id
                && previous.index_sha256 == evidence.previous_index_sha256
                && !previous.archive_final
        }) {
            transaction.rollback().await?;
            return Ok(false);
        }
    }
    if evidence.archive_final {
        let later_exists = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (
                 SELECT 1 FROM single_tape_data_run_volumes
                  WHERE single_tape_data_run_id = $1 AND volume_order > $2
             )",
        )
        .bind(claim.run.id)
        .bind(evidence.volume_order)
        .fetch_one(&mut *transaction)
        .await?;
        if later_exists {
            transaction.rollback().await?;
            return Ok(false);
        }
    }
    let packs = sqlx::query_as::<_, NativeV2PackRecord>(&format!(
        "{NATIVE_V2_PACK_SELECT}
          WHERE single_tape_data_run_id = $1 AND native_layout_version = 2
            AND volume_order = $2 ORDER BY segment_order FOR UPDATE"
    ))
    .bind(claim.run.id)
    .bind(evidence.volume_order)
    .fetch_all(&mut *transaction)
    .await?;
    let actual_pack_files = packs
        .iter()
        .filter_map(|pack| {
            pack.first_tape_file_number
                .map(|tape_file| (pack.pack_ordinal, tape_file))
        })
        .collect::<Vec<_>>();
    if packs.is_empty()
        || actual_pack_files.len() != packs.len()
        || actual_pack_files != expected_pack_files
    {
        transaction.rollback().await?;
        return Ok(false);
    }
    let mut expected_tape_file = 2_i32;
    let mut expected_pack_ordinal = packs[0].pack_ordinal;
    let mut volume_encoded_bytes = 0_i64;
    for pack in &packs {
        if pack.pack_ordinal != expected_pack_ordinal
            || pack.first_tape_file_number != Some(expected_tape_file)
            || !matches!(pack.state.as_str(), "written" | "verified")
        {
            transaction.rollback().await?;
            return Ok(false);
        }
        let (Some(next_tape_file), Some(next_encoded_bytes)) = (
            expected_tape_file.checked_add(pack.tape_file_count),
            volume_encoded_bytes.checked_add(pack.encoded_bytes),
        ) else {
            transaction.rollback().await?;
            return Ok(false);
        };
        let Some(next_pack_ordinal) = expected_pack_ordinal.checked_add(1) else {
            transaction.rollback().await?;
            return Ok(false);
        };
        expected_pack_ordinal = next_pack_ordinal;
        expected_tape_file = next_tape_file;
        volume_encoded_bytes = next_encoded_bytes;
    }
    if expected_tape_file >= evidence.tape_file_count
        || volume_encoded_bytes != i64::try_from(evidence.encoded_bytes).expect("checked")
    {
        transaction.rollback().await?;
        return Ok(false);
    }
    if volume.state == "verified" {
        let exact = volume.archive_volume_id == Some(evidence.archive_volume_id)
            && volume.previous_archive_volume_id == evidence.previous_archive_volume_id
            && volume.previous_index_sha256 == evidence.previous_index_sha256
            && volume.header_sha256.as_deref() == Some(&evidence.header_sha256)
            && volume.index_sha256.as_deref() == Some(&evidence.index_sha256)
            && volume.tape_file_count == Some(evidence.tape_file_count)
            && volume.encoded_bytes == Some(volume_encoded_bytes)
            && volume.first_record.as_deref() == Some(&evidence.first_record)
            && volume.last_record.as_deref() == Some(&evidence.last_record)
            && volume.archive_final == evidence.archive_final
            && volume.archive_seal_sha256 == evidence.archive_seal_sha256
            && packs.iter().all(|pack| pack.state == "verified");
        transaction.commit().await?;
        return Ok(exact);
    }
    let pack_update = sqlx::query(
        "UPDATE single_tape_data_run_segments
            SET state = 'verified', verified_at = now(), updated_at = now()
          WHERE single_tape_data_run_id = $1 AND native_layout_version = 2
            AND volume_order = $2 AND state = 'written'",
    )
    .bind(claim.run.id)
    .bind(evidence.volume_order)
    .execute(&mut *transaction)
    .await?;
    if usize::try_from(pack_update.rows_affected()).ok() != Some(packs.len()) {
        transaction.rollback().await?;
        return Ok(false);
    }
    let volume_update = sqlx::query(
        "UPDATE single_tape_data_run_volumes
            SET state = 'verified', written_at = COALESCE(written_at, now()),
                verified_at = now(), encoded_bytes = $1, first_record = $2,
                last_record = $3, archive_volume_id = $4, header_sha256 = $5,
                index_sha256 = $6, tape_file_count = $7,
                native_layout_version = 2, previous_archive_volume_id = $8,
                previous_index_sha256 = $9, archive_final = $10,
                archive_seal_sha256 = $11, updated_at = now()
          WHERE single_tape_data_run_id = $12 AND volume_order = $13
            AND native_layout_version = 2 AND state IN ('write_started', 'written')",
    )
    .bind(volume_encoded_bytes)
    .bind(&evidence.first_record)
    .bind(&evidence.last_record)
    .bind(evidence.archive_volume_id)
    .bind(&evidence.header_sha256)
    .bind(&evidence.index_sha256)
    .bind(evidence.tape_file_count)
    .bind(evidence.previous_archive_volume_id)
    .bind(&evidence.previous_index_sha256)
    .bind(evidence.archive_final)
    .bind(&evidence.archive_seal_sha256)
    .bind(claim.run.id)
    .bind(evidence.volume_order)
    .execute(&mut *transaction)
    .await?;
    if volume_update.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(false);
    }
    // A loaded request occupies the one open slot for this run. Release it
    // atomically with physical readback so a third tape can be requested and
    // a final continuation cannot be marked cancelled by terminal cleanup.
    let media_request_id = if evidence.volume_order > 1 {
        let completed = sqlx::query_scalar::<_, Uuid>(
            "UPDATE single_tape_data_media_requests
                SET state = 'completed', completed_at = now()
              WHERE single_tape_data_run_id = $1 AND volume_order = $2
                AND authorized_cartridge_id = $3 AND phase = 'backup_write'
                AND state = 'loaded' RETURNING id",
        )
        .bind(claim.run.id)
        .bind(evidence.volume_order)
        .bind(volume.cartridge_id)
        .fetch_optional(&mut *transaction)
        .await?;
        if completed.is_none() {
            transaction.rollback().await?;
            return Ok(false);
        }
        completed
    } else {
        None
    };
    append_single_tape_data_event(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        "media_verified",
        json!({
            "media_request_id": media_request_id,
            "native_layout_version": 2,
            "archive_id": claim.run.archive_id,
            "archive_volume_id": evidence.archive_volume_id,
            "previous_archive_volume_id": evidence.previous_archive_volume_id,
            "previous_index_sha256": evidence.previous_index_sha256,
            "volume_order": evidence.volume_order,
            "cartridge_id": volume.cartridge_id,
            "engine_volume_name": evidence.engine_volume_name,
            "header_sha256": evidence.header_sha256,
            "index_sha256": evidence.index_sha256,
            "archive_final": evidence.archive_final,
            "archive_seal_sha256": evidence.archive_seal_sha256,
            "pack_count": packs.len(),
            "tape_file_count": evidence.tape_file_count,
            "encoded_bytes": evidence.encoded_bytes,
            "physical_media_readback": true
        }),
        "tapescale-worker",
    )
    .await?;
    transaction.commit().await?;
    Ok(true)
}

/// Append the final Native v2 archive-set commitment. The seal can be stored
/// only after production is closed, every pack has been read back and its
/// disposable spool bytes reclaimed, and every ordered volume forms one
/// verified hash chain ending in this exact seal.
pub async fn commit_native_v2_archive_seal(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    evidence: &NativeV2ArchiveSealEvidence,
) -> Result<bool, sqlx::Error> {
    let (
        Ok(pack_count),
        Ok(pack_count_u32),
        Ok(total_encoded_bytes),
        Ok(total_logical_bytes),
        Ok(total_entries),
        Ok(volume_count_u32),
    ) = (
        i64::try_from(evidence.pack_count),
        u32::try_from(evidence.pack_count),
        i64::try_from(evidence.total_encoded_bytes),
        i64::try_from(evidence.total_logical_bytes),
        i64::try_from(evidence.total_entries),
        u32::try_from(evidence.volume_count),
    )
    else {
        return Ok(false);
    };
    let evidence_size = serde_json::to_vec(&evidence.evidence)
        .map(|encoded| encoded.len())
        .unwrap_or(usize::MAX);
    if evidence.final_archive_volume_id.is_nil()
        || evidence.volume_count <= 0
        || pack_count <= 0
        || total_encoded_bytes <= 0
        || total_logical_bytes < 0
        || total_entries <= 0
        || !evidence.evidence.is_object()
        || evidence_size > 1_048_576
        || [
            evidence.source_manifest_sha256.as_str(),
            evidence.pack_catalog_root_sha256.as_str(),
            evidence.ordered_volume_index_sha256.as_str(),
            evidence.ordered_pack_sha256.as_str(),
            evidence.archive_set_sha256.as_str(),
        ]
        .iter()
        .any(|digest| !native_digest_valid(digest))
    {
        return Ok(false);
    }

    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let job_state =
        sqlx::query_scalar::<_, String>("SELECT state FROM job_runs WHERE id = $1 FOR UPDATE")
            .bind(claim.run.job_run_id)
            .fetch_one(&mut *transaction)
            .await?;
    let run = sqlx::query_as::<
        _,
        (
            i16,
            String,
            Option<i64>,
            Option<i64>,
            Option<String>,
            Option<DateTime<Utc>>,
            Option<String>,
            Option<DateTime<Utc>>,
        ),
    >(
        "SELECT native_layout_version, native_producer_state,
                native_produced_pack_count, native_produced_encoded_bytes,
                native_producer_root_sha256, native_producer_completed_at,
                native_archive_seal_sha256, native_archive_sealed_at
           FROM single_tape_data_runs WHERE id = $1 FOR UPDATE",
    )
    .bind(claim.run.id)
    .fetch_one(&mut *transaction)
    .await?;
    if run.0 != 2 || run.1 != "complete" {
        transaction.rollback().await?;
        return Ok(false);
    }
    let existing = sqlx::query_as::<_, NativeV2ArchiveSealRecord>(&format!(
        "{NATIVE_V2_ARCHIVE_SEAL_SELECT} WHERE single_tape_data_run_id = $1 FOR SHARE"
    ))
    .bind(claim.run.id)
    .fetch_optional(&mut *transaction)
    .await?;
    if let Some(existing) = existing {
        let exact = existing.archive_id == claim.run.archive_id
            && existing.final_archive_volume_id == evidence.final_archive_volume_id
            && existing.source_manifest_sha256 == evidence.source_manifest_sha256
            && existing.pack_catalog_root_sha256 == evidence.pack_catalog_root_sha256
            && existing.volume_count == evidence.volume_count
            && existing.pack_count == pack_count
            && existing.total_encoded_bytes == total_encoded_bytes
            && existing.total_logical_bytes == total_logical_bytes
            && existing.total_entries == total_entries
            && existing.ordered_volume_index_sha256 == evidence.ordered_volume_index_sha256
            && existing.ordered_pack_sha256 == evidence.ordered_pack_sha256
            && existing.archive_set_sha256 == evidence.archive_set_sha256
            && existing.evidence == evidence.evidence
            && existing.completed_at == evidence.completed_at
            && run.6.as_deref() == Some(&evidence.archive_set_sha256)
            && run.7.is_some();
        transaction.commit().await?;
        return Ok(exact);
    }
    if job_state != "writing"
        || run.2 != Some(pack_count)
        || run.3 != Some(total_encoded_bytes)
        || run.4.as_deref() != Some(&evidence.ordered_pack_sha256)
        || run.5.is_none()
        || run
            .5
            .is_some_and(|completed_at| completed_at > evidence.completed_at)
        || run.6.is_some()
        || run.7.is_some()
    {
        transaction.rollback().await?;
        return Ok(false);
    }
    let source_manifest_sha256 = sqlx::query_scalar::<_, String>(
        "SELECT sha256
           FROM single_tape_data_artifacts
          WHERE single_tape_data_run_id = $1 AND artifact_kind = 'source_manifest'
          FOR SHARE",
    )
    .bind(claim.run.id)
    .fetch_optional(&mut *transaction)
    .await?;
    if source_manifest_sha256.as_deref() != Some(&evidence.source_manifest_sha256) {
        transaction.rollback().await?;
        return Ok(false);
    }

    let packs = sqlx::query_as::<_, NativeV2PackRecord>(&format!(
        "{NATIVE_V2_PACK_SELECT}
          WHERE single_tape_data_run_id = $1 AND native_layout_version = 2
          ORDER BY segment_order FOR UPDATE"
    ))
    .bind(claim.run.id)
    .fetch_all(&mut *transaction)
    .await?;
    if i64::try_from(packs.len()).ok() != Some(pack_count) {
        transaction.rollback().await?;
        return Ok(false);
    }
    let mut actual_encoded_bytes = 0_i64;
    let mut actual_logical_bytes = 0_i64;
    let mut actual_entries = 0_i64;
    let mut expected_manifest_start = 1_i64;
    for (position, pack) in packs.iter().enumerate() {
        if pack.pack_ordinal != i32::try_from(position + 1).unwrap_or(i32::MAX)
            || pack.state != "verified"
            || pack.spool_state != "reclaimed"
            || pack.storage_ref.is_some()
            || pack.verified_at.is_none()
            || pack.volume_order.is_none()
            || pack.first_tape_file_number.is_none()
            || pack.manifest_entry_start != expected_manifest_start
        {
            transaction.rollback().await?;
            return Ok(false);
        }
        let (Some(encoded), Some(logical), Some(entries), Some(next_manifest_start)) = (
            actual_encoded_bytes.checked_add(pack.encoded_bytes),
            actual_logical_bytes.checked_add(pack.logical_bytes),
            actual_entries.checked_add(pack.manifest_entry_count),
            expected_manifest_start.checked_add(pack.manifest_entry_count),
        ) else {
            transaction.rollback().await?;
            return Ok(false);
        };
        actual_encoded_bytes = encoded;
        actual_logical_bytes = logical;
        actual_entries = entries;
        expected_manifest_start = next_manifest_start;
    }
    let ordered_pack_sha256 =
        native_ordered_digest(packs.iter().map(|pack| pack.content_sha256.as_str()));
    let pack_catalog_root_sha256 =
        native_ordered_digest(packs.iter().map(|pack| pack.catalog_sha256.as_str()));
    if actual_encoded_bytes != total_encoded_bytes
        || actual_logical_bytes != total_logical_bytes
        || actual_entries != total_entries
        || ordered_pack_sha256.as_deref() != Some(&evidence.ordered_pack_sha256)
        || pack_catalog_root_sha256.as_deref() != Some(&evidence.pack_catalog_root_sha256)
    {
        transaction.rollback().await?;
        return Ok(false);
    }

    let volumes = sqlx::query_as::<_, NativeV2VolumeRecord>(&format!(
        "{NATIVE_V2_VOLUME_SELECT}
          WHERE single_tape_data_run_id = $1 AND native_layout_version = 2
          ORDER BY volume_order FOR UPDATE"
    ))
    .bind(claim.run.id)
    .fetch_all(&mut *transaction)
    .await?;
    if i32::try_from(volumes.len()).ok() != Some(evidence.volume_count) {
        transaction.rollback().await?;
        return Ok(false);
    }
    let mut previous_volume_id = None;
    let mut previous_index_sha256: Option<String> = None;
    let mut expected_pack_ordinal = 1_i32;
    let mut volume_identities = Vec::with_capacity(volumes.len());
    for (position, volume) in volumes.iter().enumerate() {
        let is_final = position + 1 == volumes.len();
        let Some(archive_volume_id) = volume.archive_volume_id else {
            transaction.rollback().await?;
            return Ok(false);
        };
        let Some(index_sha256) = volume.index_sha256.as_deref() else {
            transaction.rollback().await?;
            return Ok(false);
        };
        if volume.volume_order != i32::try_from(position + 1).unwrap_or(i32::MAX)
            || volume.state != "verified"
            || volume.verified_at.is_none()
            || volume.previous_archive_volume_id != previous_volume_id
            || volume.previous_index_sha256 != previous_index_sha256
            || volume.archive_final != is_final
            || (is_final
                && (archive_volume_id != evidence.final_archive_volume_id
                    || volume.archive_seal_sha256.as_deref() != Some(&evidence.archive_set_sha256)))
            || (!is_final && volume.archive_seal_sha256.is_some())
            || !native_digest_valid(index_sha256)
        {
            transaction.rollback().await?;
            return Ok(false);
        }
        let volume_packs = packs
            .iter()
            .filter(|pack| pack.volume_order == Some(volume.volume_order))
            .collect::<Vec<_>>();
        if volume_packs.is_empty() || volume_packs[0].pack_ordinal != expected_pack_ordinal {
            transaction.rollback().await?;
            return Ok(false);
        }
        let volume_encoded_bytes = volume_packs
            .iter()
            .try_fold(0_i64, |total, pack| total.checked_add(pack.encoded_bytes));
        if volume_encoded_bytes != volume.encoded_bytes {
            transaction.rollback().await?;
            return Ok(false);
        }
        let Some(next_pack_ordinal) = expected_pack_ordinal
            .checked_add(i32::try_from(volume_packs.len()).unwrap_or(i32::MAX))
        else {
            transaction.rollback().await?;
            return Ok(false);
        };
        expected_pack_ordinal = next_pack_ordinal;
        previous_volume_id = Some(archive_volume_id);
        previous_index_sha256 = Some(index_sha256.to_owned());
        volume_identities.push((archive_volume_id, index_sha256));
    }
    if expected_pack_ordinal.checked_sub(1) != i32::try_from(evidence.pack_count).ok()
        || previous_volume_id != Some(evidence.final_archive_volume_id)
        || native_ordered_digest(volume_identities.iter().map(|(_, digest)| *digest)).as_deref()
            != Some(&evidence.ordered_volume_index_sha256)
        || native_archive_set_digest(
            claim.run.archive_id,
            &evidence.source_manifest_sha256,
            &evidence.pack_catalog_root_sha256,
            &evidence.ordered_pack_sha256,
            volume_count_u32,
            pack_count_u32,
            evidence.total_encoded_bytes,
            evidence.total_logical_bytes,
            evidence.total_entries,
            volume_identities.iter().map(|(id, digest)| (*id, *digest)),
        )
        .as_deref()
            != Some(&evidence.archive_set_sha256)
    {
        transaction.rollback().await?;
        return Ok(false);
    }

    let inserted = sqlx::query(
        "INSERT INTO native_archive_set_seals
            (single_tape_data_run_id, archive_id, format_version,
             final_archive_volume_id, source_manifest_sha256,
             pack_catalog_root_sha256, volume_count, pack_count,
             total_encoded_bytes, total_logical_bytes, total_entries,
             ordered_volume_index_sha256, ordered_pack_sha256,
             archive_set_sha256, evidence, completed_at)
         VALUES ($1, $2, 2, $3, $4, $5, $6, $7, $8, $9, $10,
                 $11, $12, $13, $14, $15)
         ON CONFLICT DO NOTHING",
    )
    .bind(claim.run.id)
    .bind(claim.run.archive_id)
    .bind(evidence.final_archive_volume_id)
    .bind(&evidence.source_manifest_sha256)
    .bind(&evidence.pack_catalog_root_sha256)
    .bind(evidence.volume_count)
    .bind(pack_count)
    .bind(total_encoded_bytes)
    .bind(total_logical_bytes)
    .bind(total_entries)
    .bind(&evidence.ordered_volume_index_sha256)
    .bind(&evidence.ordered_pack_sha256)
    .bind(&evidence.archive_set_sha256)
    .bind(&evidence.evidence)
    .bind(evidence.completed_at)
    .execute(&mut *transaction)
    .await?;
    if inserted.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(false);
    }
    let run_update = sqlx::query(
        "UPDATE single_tape_data_runs
            SET native_archive_seal_sha256 = $1, native_archive_sealed_at = $2
          WHERE id = $3 AND native_layout_version = 2
            AND native_producer_state = 'complete'
            AND native_archive_seal_sha256 IS NULL
            AND native_archive_sealed_at IS NULL",
    )
    .bind(&evidence.archive_set_sha256)
    .bind(evidence.completed_at)
    .bind(claim.run.id)
    .execute(&mut *transaction)
    .await?;
    if run_update.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(false);
    }
    append_single_tape_data_event(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        "archive_sealed",
        json!({
            "native_layout_version": 2,
            "archive_id": claim.run.archive_id,
            "archive_set_sha256": evidence.archive_set_sha256,
            "final_archive_volume_id": evidence.final_archive_volume_id,
            "volume_count": evidence.volume_count,
            "pack_count": evidence.pack_count,
            "total_encoded_bytes": evidence.total_encoded_bytes,
            "total_logical_bytes": evidence.total_logical_bytes,
            "total_entries": evidence.total_entries,
            "detail": "the append-only Native v2 archive-set commitment is durable"
        }),
        "tapescale-worker",
    )
    .await?;
    transaction.commit().await?;
    Ok(true)
}

/// Commit one native volume only after its header, catalog, manifest, archive
/// slices, index, and trailer have all been physically read back and verified.
pub async fn mark_native_volume_verified(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    evidence: &NativeVerifiedVolume,
) -> Result<bool, sqlx::Error> {
    let digest_valid = |value: &str| {
        value.len() == 64
            && value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    };
    if evidence.volume_order <= 0
        || evidence.archive_volume_id.is_nil()
        || evidence.engine_volume_name.is_empty()
        || evidence.engine_volume_name.len() > 127
        || !evidence
            .engine_volume_name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        || !digest_valid(&evidence.header_sha256)
        || !digest_valid(&evidence.index_sha256)
        || evidence.tape_file_count < 6
        || evidence.encoded_bytes == 0
        || i64::try_from(evidence.encoded_bytes).is_err()
        || evidence.first_record.is_empty()
        || evidence.last_record.is_empty()
        || evidence.segment_files.is_empty()
        || evidence.segment_files.iter().any(|(order, tape_file)| {
            *order <= 0 || *tape_file < 3 || *tape_file >= evidence.tape_file_count
        })
    {
        return Ok(false);
    }
    let mut segment_orders = evidence
        .segment_files
        .iter()
        .map(|(order, _)| *order)
        .collect::<Vec<_>>();
    segment_orders.sort_unstable();
    segment_orders.dedup();
    if segment_orders.len() != evidence.segment_files.len() {
        return Ok(false);
    }

    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let current =
        sqlx::query_scalar::<_, String>("SELECT state FROM job_runs WHERE id = $1 FOR UPDATE")
            .bind(claim.run.job_run_id)
            .fetch_one(&mut *transaction)
            .await?;
    if current != "writing" || claim.run.archive_codec != "dar" {
        transaction.rollback().await?;
        return Ok(false);
    }
    let volume = sqlx::query_as::<_, DataRunVolumeRecord>(&format!(
        "{DATA_RUN_VOLUME_SELECT}
         WHERE single_tape_data_run_id = $1 AND volume_order = $2 FOR UPDATE"
    ))
    .bind(claim.run.id)
    .bind(evidence.volume_order)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(volume) = volume else {
        transaction.rollback().await?;
        return Ok(false);
    };
    if !matches!(volume.state.as_str(), "write_started" | "written")
        || volume.engine_volume_name.as_deref() != Some(&evidence.engine_volume_name)
        || volume.media_write_started_at.is_none()
    {
        transaction.rollback().await?;
        return Ok(false);
    }
    for (segment_order, tape_file_number) in &evidence.segment_files {
        let updated = sqlx::query(
            "UPDATE single_tape_data_run_segments
                SET state = 'verified', volume_order = $1, tape_file_number = $2,
                    written_at = COALESCE(written_at, now()), verified_at = now(),
                    updated_at = now()
              WHERE single_tape_data_run_id = $3 AND segment_order = $4
                AND state = 'staged' AND volume_order IS NULL",
        )
        .bind(evidence.volume_order)
        .bind(tape_file_number)
        .bind(claim.run.id)
        .bind(segment_order)
        .execute(&mut *transaction)
        .await?;
        if updated.rows_affected() != 1 {
            transaction.rollback().await?;
            return Ok(false);
        }
    }
    let updated = sqlx::query(
        "UPDATE single_tape_data_run_volumes
            SET state = 'verified', written_at = COALESCE(written_at, now()),
                verified_at = now(), encoded_bytes = $1, first_record = $2,
                last_record = $3, archive_volume_id = $4, header_sha256 = $5,
                index_sha256 = $6, tape_file_count = $7, updated_at = now()
          WHERE id = $8 AND state IN ('write_started', 'written')",
    )
    .bind(i64::try_from(evidence.encoded_bytes).expect("volume size was checked"))
    .bind(&evidence.first_record)
    .bind(&evidence.last_record)
    .bind(evidence.archive_volume_id)
    .bind(&evidence.header_sha256)
    .bind(&evidence.index_sha256)
    .bind(evidence.tape_file_count)
    .bind(volume.id)
    .execute(&mut *transaction)
    .await?;
    if updated.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(false);
    }
    append_single_tape_data_event(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        "media_verified",
        json!({
            "archive_id": claim.run.archive_id,
            "archive_volume_id": evidence.archive_volume_id,
            "volume_order": evidence.volume_order,
            "cartridge_id": volume.cartridge_id,
            "engine_volume_name": evidence.engine_volume_name,
            "header_sha256": evidence.header_sha256,
            "index_sha256": evidence.index_sha256,
            "tape_file_count": evidence.tape_file_count,
            "encoded_bytes": evidence.encoded_bytes,
            "physical_media_readback": true
        }),
        "tapescale-worker",
    )
    .await?;
    transaction.commit().await?;
    Ok(true)
}

fn preserve_single_tape_transfer_progress(result: &mut Value, current_result: &Value) {
    let Some(progress) = current_result.get("transfer_progress") else {
        return;
    };
    if let Some(object) = result.as_object_mut() {
        object.insert("transfer_progress".to_owned(), progress.clone());
    }
}

pub async fn finish_single_tape_data_run(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    state: SingleTapeDataTerminalState,
    mut result: Value,
) -> Result<bool, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let current =
        sqlx::query_scalar::<_, String>("SELECT state FROM job_runs WHERE id = $1 FOR UPDATE")
            .bind(claim.run.job_run_id)
            .fetch_one(&mut *transaction)
            .await?;
    let (media_write_started, cancel_requested_by_label, current_result) =
        sqlx::query_as::<_, (bool, Option<String>, Value)>(
            "SELECT media_write_started, cancel_requested_by_label, result
             FROM single_tape_data_runs WHERE id = $1",
        )
        .bind(claim.run.id)
        .fetch_one(&mut *transaction)
        .await?;
    if media_write_started {
        if let Some(object) = result.as_object_mut() {
            object.insert("media_write_started".to_owned(), Value::Bool(true));
        }
    }
    preserve_single_tape_transfer_progress(&mut result, &current_result);
    sqlx::query(
        "UPDATE single_tape_data_runs
         SET state = $1, result = $2, finished_at = now()
         WHERE id = $3 AND state = 'running'",
    )
    .bind(state.as_str())
    .bind(&result)
    .bind(claim.run.id)
    .execute(&mut *transaction)
    .await?;
    sqlx::query(
        "UPDATE job_runs
         SET state = $1, failure_class = $2, failure_detail = $3, finished_at = now()
         WHERE id = $4 AND finished_at IS NULL",
    )
    .bind(state.as_str())
    .bind(format!("{}_{}", claim.run.workflow_kind, state.as_str()))
    .bind(&result)
    .bind(claim.run.job_run_id)
    .execute(&mut *transaction)
    .await?;
    append_job_transition(
        &mut transaction,
        claim.run.job_run_id,
        Some(&current),
        state.as_str(),
        if claim.run.workflow_kind == "backup" {
            "full backup ended without a verified recovery point"
        } else {
            "G0.2 physical recovery exercise ended without a verified recovery point"
        },
        result.clone(),
        claim.run.correlation_id,
    )
    .await?;
    append_single_tape_data_event(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        state.as_str(),
        result.clone(),
        "tapescale-worker",
    )
    .await?;
    let position_uncertain = result
        .get("position_uncertain")
        .and_then(Value::as_bool)
        .unwrap_or(matches!(
            state,
            SingleTapeDataTerminalState::Failed | SingleTapeDataTerminalState::Interrupted
        ));
    if position_uncertain {
        let detail = result
            .get("detail")
            .and_then(Value::as_str)
            .unwrap_or("the physical data exercise did not leave a verified tape position");
        mark_drive_motion_uncertain(&mut transaction, claim.run.drive_id, detail).await?;
    }
    if media_write_started {
        let quarantined_media_ids = sqlx::query_scalar::<_, Uuid>(
            "UPDATE cartridges cartridge
                SET on_tape_identity = NULL, identity_status = 'unknown',
                    health_status = 'write_unverified', updated_at = now()
               FROM single_tape_data_run_volumes volume
              WHERE volume.single_tape_data_run_id = $1
                AND volume.cartridge_id = cartridge.id
                AND volume.media_write_started_at IS NOT NULL
              RETURNING cartridge.id",
        )
        .bind(claim.run.id)
        .fetch_all(&mut *transaction)
        .await?;
        sqlx::query(
            "UPDATE single_tape_data_run_volumes
                SET state = 'write_unverified', updated_at = now()
              WHERE single_tape_data_run_id = $1
                AND media_write_started_at IS NOT NULL",
        )
        .bind(claim.run.id)
        .execute(&mut *transaction)
        .await?;
        if let Some(object) = result.as_object_mut() {
            object.insert(
                "quarantined_media_ids".to_owned(),
                serde_json::to_value(quarantined_media_ids)
                    .expect("UUID lists always serialize as JSON"),
            );
        }
        sqlx::query("UPDATE single_tape_data_runs SET result = $1 WHERE id = $2")
            .bind(&result)
            .bind(claim.run.id)
            .execute(&mut *transaction)
            .await?;
        sqlx::query("UPDATE job_runs SET failure_detail = $1 WHERE id = $2")
            .bind(&result)
            .bind(claim.run.job_run_id)
            .execute(&mut *transaction)
            .await?;
    }
    if state == SingleTapeDataTerminalState::Cancelled {
        let cancel_actor = cancel_requested_by_label
            .as_deref()
            .unwrap_or("tapescale-worker");
        sqlx::query(
            "UPDATE backup_requests
             SET cancelled_at = COALESCE(cancelled_at, now()),
                 cancelled_by_label = COALESCE(cancelled_by_label, $2)
             WHERE assigned_data_run_id = $1",
        )
        .bind(claim.run.id)
        .bind(cancel_actor)
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "INSERT INTO backup_request_events
                (backup_request_id, event_type, evidence, actor_label, correlation_id)
             SELECT request.id, 'cancelled', $2, $3, request.correlation_id
             FROM backup_requests request
             WHERE request.assigned_data_run_id = $1",
        )
        .bind(claim.run.id)
        .bind(json!({
            "detail": "the assigned physical backup reached its safe cancelled terminal state",
            "media_write_started": media_write_started,
            "result": &result
        }))
        .bind(cancel_actor)
        .execute(&mut *transaction)
        .await?;
    }
    release_single_tape_data_resources(&mut transaction, &claim.run).await?;
    transaction.commit().await?;
    Ok(true)
}

pub async fn finalize_single_tape_data_pass(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    evidence: &SingleTapePassEvidence,
) -> Result<FinalizeSingleTapeDataResult, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(FinalizeSingleTapeDataResult::FencedOut);
    }
    let (current, media_write_started, current_result) =
        sqlx::query_as::<_, (String, bool, Value)>(
            "SELECT job.state, data_run.media_write_started, data_run.result
         FROM job_runs job
         JOIN single_tape_data_runs data_run ON data_run.job_run_id = job.id
         WHERE job.id = $1 FOR UPDATE OF job, data_run",
        )
        .bind(claim.run.job_run_id)
        .fetch_one(&mut *transaction)
        .await?;
    if current != "comparing" {
        transaction.rollback().await?;
        return Ok(FinalizeSingleTapeDataResult::Rejected(
            "a pass can be finalized only after readback, isolated restore, and comparison phases"
                .to_owned(),
        ));
    }
    if !media_write_started {
        transaction.rollback().await?;
        return Ok(FinalizeSingleTapeDataResult::Rejected(
            "the durable pre-label media-write boundary is missing".to_owned(),
        ));
    }
    let artifacts = sqlx::query_as::<_, SingleTapeDataArtifactRecord>(
        "SELECT id, artifact_kind, storage_ref, sha256, size_bytes, metadata, created_at
         FROM single_tape_data_artifacts
         WHERE single_tape_data_run_id = $1 ORDER BY id FOR SHARE",
    )
    .bind(claim.run.id)
    .fetch_all(&mut *transaction)
    .await?;
    let source_manifest = artifacts
        .iter()
        .find(|artifact| artifact.artifact_kind == "source_manifest");
    let engine_write = artifacts
        .iter()
        .find(|artifact| artifact.artifact_kind == "engine_write");
    let restored_manifest = artifacts
        .iter()
        .find(|artifact| artifact.artifact_kind == "restored_manifest");
    let comparison = artifacts
        .iter()
        .find(|artifact| artifact.artifact_kind == "comparison");
    let (Some(source_manifest), Some(engine_write), Some(restored_manifest), Some(comparison)) =
        (source_manifest, engine_write, restored_manifest, comparison)
    else {
        transaction.rollback().await?;
        return Ok(FinalizeSingleTapeDataResult::Rejected(
            "source, finalized engine-write, restored-manifest, and comparison artifacts are all required"
                .to_owned(),
        ));
    };
    let evidence_strings_valid = [
        evidence.engine_operation_id.as_str(),
        evidence.engine_volume_name.as_str(),
        evidence.engine_record_id.as_str(),
        evidence.first_record.as_str(),
    ]
    .iter()
    .all(|value| !value.is_empty() && !value.chars().any(char::is_control));
    let manifests_match = source_manifest.sha256 == restored_manifest.sha256;
    let comparison_passed =
        comparison.metadata.get("matched").and_then(Value::as_bool) == Some(true);
    let engine_finalized = engine_write
        .metadata
        .get("finalized")
        .and_then(Value::as_bool)
        == Some(true);
    let physical_readback = evidence
        .full_readback_evidence
        .get("physical_media_readback")
        .and_then(Value::as_bool)
        == Some(true);
    let restore_matched = evidence
        .restore_test_evidence
        .get("matched")
        .and_then(Value::as_bool)
        == Some(true);
    let sizes_fit = i64::try_from(evidence.logical_bytes).is_ok()
        && i64::try_from(evidence.encoded_bytes).is_ok()
        && i64::try_from(evidence.file_count).is_ok();
    if !evidence_strings_valid
        || !manifests_match
        || !comparison_passed
        || !engine_finalized
        || !physical_readback
        || !restore_matched
        || !sizes_fit
    {
        transaction.rollback().await?;
        return Ok(FinalizeSingleTapeDataResult::Rejected(
            "pass evidence must prove a finalized engine write, matching normalized manifests, physical-media readback, and a matching isolated restore"
                .to_owned(),
        ));
    }

    let (source_id, source_scope_hash) = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT p.source_id, s.scope_hash
         FROM single_tape_data_profiles p JOIN sources s ON s.id = p.source_id
         WHERE p.id = $1 FOR SHARE OF p, s",
    )
    .bind(claim.run.profile_id)
    .fetch_one(&mut *transaction)
    .await?;
    let recovery_point_id = Uuid::now_v7();
    let volume_record_id = Uuid::now_v7();
    let recovery_time = Utc::now();
    let coverage = json!({
        "scope": "G0.2 laboratory single-tape full-file physical restore exercise",
        "production_eligible": false,
        "logical_root": claim.run.logical_root,
        "source_snapshot_id": claim.run.source_snapshot_id,
        "file_count": evidence.file_count,
        "logical_bytes": evidence.logical_bytes,
        "encoded_bytes": evidence.encoded_bytes,
        "source_manifest_artifact_id": source_manifest.id,
        "restored_manifest_artifact_id": restored_manifest.id,
        "comparison_artifact_id": comparison.id,
        "declared_coverage": evidence.coverage
    });
    sqlx::query(
        "INSERT INTO recovery_points
            (id, source_id, run_id, representation, level, source_scope_hash,
             format_version, status, recovery_time, expires_at, indefinite,
             coverage, manifest_digest)
         VALUES ($1, $2, $3, 'file', 'full', $4, $5, 'verified', $6,
                 $6 + interval '28 days', false, $7, $8)",
    )
    .bind(recovery_point_id)
    .bind(source_id)
    .bind(claim.run.job_run_id)
    .bind(source_scope_hash)
    .bind(&claim.run.format_version)
    .bind(recovery_time)
    .bind(&coverage)
    .bind(&source_manifest.sha256)
    .execute(&mut *transaction)
    .await?;
    sqlx::query(
        "INSERT INTO volume_records
            (id, recovery_point_id, cartridge_id, volume_order,
             first_record, last_record, encoded_bytes, finalized, engine_record_id)
         VALUES ($1, $2, $3, 1, $4, $5, $6, true, $7)",
    )
    .bind(volume_record_id)
    .bind(recovery_point_id)
    .bind(claim.run.cartridge_id)
    .bind(&evidence.first_record)
    .bind(&evidence.last_record)
    .bind(i64::try_from(evidence.encoded_bytes).expect("size was checked"))
    .bind(&evidence.engine_record_id)
    .execute(&mut *transaction)
    .await?;

    for (kind, verification_evidence) in [
        ("full_readback", &evidence.full_readback_evidence),
        ("restore_test", &evidence.restore_test_evidence),
    ] {
        sqlx::query(
            "INSERT INTO verification_records
                (id, recovery_point_id, kind, scope, outcome, drive_id, media_ids,
                 evidence, correlation_id, started_at, finished_at)
             VALUES ($1, $2, $3, $4, 'passed', $5, ARRAY[$6]::uuid[],
                     $7, $8, $9, now())",
        )
        .bind(Uuid::now_v7())
        .bind(recovery_point_id)
        .bind(kind)
        .bind(json!({
            "scope": "complete single-volume file recovery exercise",
            "file_count": evidence.file_count,
            "logical_bytes": evidence.logical_bytes,
            "manifest_sha256": source_manifest.sha256
        }))
        .bind(claim.run.drive_id)
        .bind(claim.run.cartridge_id)
        .bind(verification_evidence)
        .bind(claim.run.correlation_id)
        .bind(
            claim
                .run
                .started_at
                .expect("running runs have a start time"),
        )
        .execute(&mut *transaction)
        .await?;
    }

    let mut result = json!({
        "detail": "one exact full-file source snapshot was written through Bacula, read from physical tape, restored into an isolated destination, and compared successfully",
        "production_eligible": false,
        "g0_gate": "still_open",
        "engine_operation_id": evidence.engine_operation_id,
        "engine_volume_name": evidence.engine_volume_name,
        "recovery_point_id": recovery_point_id,
        "volume_record_id": volume_record_id,
        "source_manifest_sha256": source_manifest.sha256,
        "restored_manifest_sha256": restored_manifest.sha256,
        "logical_bytes": evidence.logical_bytes,
        "encoded_bytes": evidence.encoded_bytes,
        "file_count": evidence.file_count,
        "evidence": evidence.result
    });
    preserve_single_tape_transfer_progress(&mut result, &current_result);
    let data_run_updated = sqlx::query(
        "UPDATE single_tape_data_runs
         SET state = 'passed', result = $1, finished_at = now()
         WHERE id = $2 AND state = 'running'",
    )
    .bind(&result)
    .bind(claim.run.id)
    .execute(&mut *transaction)
    .await?;
    if data_run_updated.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(FinalizeSingleTapeDataResult::Rejected(
            "the physical recovery exercise was no longer running at finalization".to_owned(),
        ));
    }
    let job_run_updated = sqlx::query(
        "UPDATE job_runs
         SET state = 'verified', engine_operation_id = $1, finished_at = now()
         WHERE id = $2 AND state = 'comparing'",
    )
    .bind(&evidence.engine_operation_id)
    .bind(claim.run.job_run_id)
    .execute(&mut *transaction)
    .await?;
    if job_run_updated.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(FinalizeSingleTapeDataResult::Rejected(
            "the parent job was no longer in the comparison phase at finalization".to_owned(),
        ));
    }
    sqlx::query(
        "UPDATE cartridges
         SET on_tape_identity = $1, identity_status = 'reconciled',
             health_status = 'written_verified', updated_at = now()
         WHERE id = $2",
    )
    .bind(&evidence.engine_volume_name)
    .bind(claim.run.cartridge_id)
    .execute(&mut *transaction)
    .await?;
    append_job_transition(
        &mut transaction,
        claim.run.job_run_id,
        Some("comparing"),
        "verified",
        "full physical-media readback and isolated restore comparison passed",
        result.clone(),
        claim.run.correlation_id,
    )
    .await?;
    append_single_tape_data_event(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        "passed",
        result,
        "tapescale-worker",
    )
    .await?;
    release_single_tape_data_resources(&mut transaction, &claim.run).await?;
    transaction.commit().await?;
    Ok(FinalizeSingleTapeDataResult::Passed {
        recovery_point_id,
        volume_record_id,
    })
}

async fn native_v2_finalization_blocker(
    transaction: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    archive_id: Uuid,
    source_manifest_sha256: &str,
) -> Result<Option<String>, sqlx::Error> {
    let run = sqlx::query_as::<
        _,
        (
            i16,
            String,
            Option<i64>,
            Option<i64>,
            Option<String>,
            Option<DateTime<Utc>>,
            Option<String>,
            Option<DateTime<Utc>>,
        ),
    >(
        "SELECT native_layout_version, native_producer_state,
                native_produced_pack_count, native_produced_encoded_bytes,
                native_producer_root_sha256, native_producer_completed_at,
                native_archive_seal_sha256, native_archive_sealed_at
           FROM single_tape_data_runs WHERE id = $1 FOR UPDATE",
    )
    .bind(run_id)
    .fetch_one(&mut **transaction)
    .await?;
    if run.0 == 1 {
        return Ok(None);
    }
    if run.0 != 2
        || run.1 != "complete"
        || run.2.is_none()
        || run.3.is_none()
        || run.4.is_none()
        || run.5.is_none()
        || run.6.is_none()
        || run.7.is_none()
    {
        return Ok(Some(
            "Native v2 producer completion and final archive seal are required before finalization"
                .to_owned(),
        ));
    }
    let seal = sqlx::query_as::<_, NativeV2ArchiveSealRecord>(&format!(
        "{NATIVE_V2_ARCHIVE_SEAL_SELECT} WHERE single_tape_data_run_id = $1 FOR SHARE"
    ))
    .bind(run_id)
    .fetch_optional(&mut **transaction)
    .await?;
    let Some(seal) = seal else {
        return Ok(Some(
            "Native v2 append-only archive-set seal is missing".to_owned(),
        ));
    };
    if seal.archive_id != archive_id
        || seal.source_manifest_sha256 != source_manifest_sha256
        || run.6.as_deref() != Some(&seal.archive_set_sha256)
        || run.7 != Some(seal.completed_at)
        || run
            .5
            .is_some_and(|completed_at| completed_at > seal.completed_at)
    {
        return Ok(Some(
            "Native v2 archive-set seal does not match the run or source manifest".to_owned(),
        ));
    }
    let packs = sqlx::query_as::<_, NativeV2PackRecord>(&format!(
        "{NATIVE_V2_PACK_SELECT}
          WHERE single_tape_data_run_id = $1 AND native_layout_version = 2
          ORDER BY segment_order FOR SHARE"
    ))
    .bind(run_id)
    .fetch_all(&mut **transaction)
    .await?;
    if i64::try_from(packs.len()).ok() != Some(seal.pack_count)
        || packs.iter().any(|pack| {
            pack.state != "verified"
                || pack.spool_state != "reclaimed"
                || pack.storage_ref.is_some()
                || pack.volume_order.is_none()
                || pack.first_tape_file_number.is_none()
                || pack.verified_at.is_none()
        })
    {
        return Ok(Some(
            "every Native v2 pack must be verified and reclaimed before finalization".to_owned(),
        ));
    }
    let mut expected_manifest_start = 1_i64;
    let mut encoded_bytes = 0_i64;
    let mut logical_bytes = 0_i64;
    let mut entries = 0_i64;
    for (position, pack) in packs.iter().enumerate() {
        if pack.pack_ordinal != i32::try_from(position + 1).unwrap_or(i32::MAX)
            || pack.manifest_entry_start != expected_manifest_start
        {
            return Ok(Some(
                "Native v2 pack ordinals or manifest ranges are not contiguous".to_owned(),
            ));
        }
        let (Some(next_encoded), Some(next_logical), Some(next_entries), Some(next_manifest)) = (
            encoded_bytes.checked_add(pack.encoded_bytes),
            logical_bytes.checked_add(pack.logical_bytes),
            entries.checked_add(pack.manifest_entry_count),
            expected_manifest_start.checked_add(pack.manifest_entry_count),
        ) else {
            return Ok(Some("Native v2 pack totals overflowed".to_owned()));
        };
        encoded_bytes = next_encoded;
        logical_bytes = next_logical;
        entries = next_entries;
        expected_manifest_start = next_manifest;
    }
    if encoded_bytes != seal.total_encoded_bytes
        || logical_bytes != seal.total_logical_bytes
        || entries != seal.total_entries
        || run.2 != Some(seal.pack_count)
        || run.3 != Some(seal.total_encoded_bytes)
        || native_ordered_digest(packs.iter().map(|pack| pack.content_sha256.as_str())).as_deref()
            != Some(&seal.ordered_pack_sha256)
        || run.4.as_deref() != Some(&seal.ordered_pack_sha256)
        || native_ordered_digest(packs.iter().map(|pack| pack.catalog_sha256.as_str())).as_deref()
            != Some(&seal.pack_catalog_root_sha256)
    {
        return Ok(Some(
            "Native v2 pack totals or digest commitments do not match the final seal".to_owned(),
        ));
    }
    let volumes = sqlx::query_as::<_, NativeV2VolumeRecord>(&format!(
        "{NATIVE_V2_VOLUME_SELECT}
          WHERE single_tape_data_run_id = $1 AND native_layout_version = 2
          ORDER BY volume_order FOR SHARE"
    ))
    .bind(run_id)
    .fetch_all(&mut **transaction)
    .await?;
    if i32::try_from(volumes.len()).ok() != Some(seal.volume_count) || volumes.is_empty() {
        return Ok(Some(
            "Native v2 verified volume count does not match the final seal".to_owned(),
        ));
    }
    let mut previous_volume_id = None;
    let mut previous_index_sha256: Option<String> = None;
    let mut expected_pack_ordinal = 1_i32;
    let mut volume_identities = Vec::with_capacity(volumes.len());
    for (position, volume) in volumes.iter().enumerate() {
        let is_final = position + 1 == volumes.len();
        let (Some(volume_id), Some(index_sha256)) =
            (volume.archive_volume_id, volume.index_sha256.as_deref())
        else {
            return Ok(Some(
                "Native v2 volume identity or index is missing".to_owned(),
            ));
        };
        if volume.volume_order != i32::try_from(position + 1).unwrap_or(i32::MAX)
            || volume.state != "verified"
            || volume.verified_at.is_none()
            || volume.previous_archive_volume_id != previous_volume_id
            || volume.previous_index_sha256 != previous_index_sha256
            || volume.archive_final != is_final
            || (is_final
                && (volume_id != seal.final_archive_volume_id
                    || volume.archive_seal_sha256.as_deref() != Some(&seal.archive_set_sha256)))
            || (!is_final && volume.archive_seal_sha256.is_some())
        {
            return Ok(Some(
                "Native v2 volume chain or final seal binding is invalid".to_owned(),
            ));
        }
        let volume_packs = packs
            .iter()
            .filter(|pack| pack.volume_order == Some(volume.volume_order))
            .collect::<Vec<_>>();
        if volume_packs.is_empty()
            || volume_packs[0].pack_ordinal != expected_pack_ordinal
            || volume_packs
                .iter()
                .try_fold(0_i64, |total, pack| total.checked_add(pack.encoded_bytes))
                != volume.encoded_bytes
        {
            return Ok(Some(
                "Native v2 volume pack membership does not match its verified ledger".to_owned(),
            ));
        }
        let Some(next_pack_ordinal) = expected_pack_ordinal
            .checked_add(i32::try_from(volume_packs.len()).unwrap_or(i32::MAX))
        else {
            return Ok(Some("Native v2 pack ordinal overflowed".to_owned()));
        };
        expected_pack_ordinal = next_pack_ordinal;
        previous_volume_id = Some(volume_id);
        previous_index_sha256 = Some(index_sha256.to_owned());
        volume_identities.push((volume_id, index_sha256));
    }
    if expected_pack_ordinal.checked_sub(1) != i32::try_from(seal.pack_count).ok() {
        return Ok(Some(
            "Native v2 volume chain does not cover every sealed pack".to_owned(),
        ));
    }
    let (Ok(volume_count), Ok(pack_count), Ok(total_encoded), Ok(total_logical), Ok(total_entries)) = (
        u32::try_from(seal.volume_count),
        u32::try_from(seal.pack_count),
        u64::try_from(seal.total_encoded_bytes),
        u64::try_from(seal.total_logical_bytes),
        u64::try_from(seal.total_entries),
    ) else {
        return Ok(Some("Native v2 seal totals are out of range".to_owned()));
    };
    if native_ordered_digest(volume_identities.iter().map(|(_, digest)| *digest)).as_deref()
        != Some(&seal.ordered_volume_index_sha256)
        || native_archive_set_digest(
            archive_id,
            source_manifest_sha256,
            &seal.pack_catalog_root_sha256,
            &seal.ordered_pack_sha256,
            volume_count,
            pack_count,
            total_encoded,
            total_logical,
            total_entries,
            volume_identities.iter().map(|(id, digest)| (*id, *digest)),
        )
        .as_deref()
            != Some(&seal.archive_set_sha256)
    {
        return Ok(Some(
            "Native v2 final archive seal failed digest validation".to_owned(),
        ));
    }
    Ok(None)
}

/// Atomically promote one attended full-file backup into a verified recovery
/// point. Unlike the G0.2 roundtrip finalizer, this intentionally records no
/// restore-test claim: write completion, full media readback, and later restore
/// rehearsals remain independent evidence.
pub async fn finalize_single_tape_backup_pass(
    pool: &PgPool,
    claim: &ClaimedSingleTapeDataRun,
    evidence: &SingleTapePassEvidence,
) -> Result<FinalizeSingleTapeDataResult, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    if !lock_valid_single_tape_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(FinalizeSingleTapeDataResult::FencedOut);
    }
    let (current, media_write_started, cancel_requested, workflow_kind, current_result) =
        sqlx::query_as::<_, (String, bool, bool, String, Value)>(
            "SELECT job.state, data_run.media_write_started,
                    data_run.cancel_requested_at IS NOT NULL,
                    data_run.workflow_kind, data_run.result
             FROM job_runs job
             JOIN single_tape_data_runs data_run ON data_run.job_run_id = job.id
             WHERE job.id = $1 FOR UPDATE OF job, data_run",
        )
        .bind(claim.run.job_run_id)
        .fetch_one(&mut *transaction)
        .await?;
    if workflow_kind != "backup" || current != "verifying" {
        transaction.rollback().await?;
        return Ok(FinalizeSingleTapeDataResult::Rejected(
            "a backup can be finalized only from its physical-readback phase".to_owned(),
        ));
    }
    if cancel_requested {
        transaction.rollback().await?;
        return Ok(FinalizeSingleTapeDataResult::Rejected(
            "operator cancellation was requested before atomic finalization".to_owned(),
        ));
    }
    if !media_write_started {
        transaction.rollback().await?;
        return Ok(FinalizeSingleTapeDataResult::Rejected(
            "the durable pre-label media-write boundary is missing".to_owned(),
        ));
    }

    let artifacts = sqlx::query_as::<_, SingleTapeDataArtifactRecord>(
        "SELECT id, artifact_kind, storage_ref, sha256, size_bytes, metadata, created_at
         FROM single_tape_data_artifacts
         WHERE single_tape_data_run_id = $1 ORDER BY id FOR SHARE",
    )
    .bind(claim.run.id)
    .fetch_all(&mut *transaction)
    .await?;
    let source_manifest = artifacts
        .iter()
        .find(|artifact| artifact.artifact_kind == "source_manifest");
    let engine_write = artifacts
        .iter()
        .find(|artifact| artifact.artifact_kind == "engine_write");
    let (Some(source_manifest), Some(engine_write)) = (source_manifest, engine_write) else {
        transaction.rollback().await?;
        return Ok(FinalizeSingleTapeDataResult::Rejected(
            "source-manifest and finalized engine-write artifacts are required".to_owned(),
        ));
    };
    let manifest_digest = source_manifest
        .metadata
        .get("manifest_digest")
        .and_then(Value::as_str)
        .filter(|value| value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let engine_finalized = engine_write
        .metadata
        .get("finalized")
        .and_then(Value::as_bool)
        == Some(true);
    let physical_readback = evidence
        .full_readback_evidence
        .get("physical_media_readback")
        .and_then(Value::as_bool)
        == Some(true);
    let evidence_strings_valid = [
        evidence.engine_operation_id.as_str(),
        evidence.engine_volume_name.as_str(),
        evidence.engine_record_id.as_str(),
        evidence.first_record.as_str(),
    ]
    .iter()
    .all(|value| !value.is_empty() && !value.chars().any(char::is_control));
    let sizes_fit = i64::try_from(evidence.logical_bytes).is_ok()
        && i64::try_from(evidence.encoded_bytes).is_ok()
        && i64::try_from(evidence.file_count).is_ok();
    if manifest_digest.is_none()
        || !engine_finalized
        || !physical_readback
        || !evidence_strings_valid
        || !sizes_fit
    {
        transaction.rollback().await?;
        return Ok(FinalizeSingleTapeDataResult::Rejected(
            "backup evidence must prove a content-addressed manifest, finalized engine write, and complete physical-media readback"
                .to_owned(),
        ));
    }
    if let Some(reason) = native_v2_finalization_blocker(
        &mut transaction,
        claim.run.id,
        claim.run.archive_id,
        &source_manifest.sha256,
    )
    .await?
    {
        transaction.rollback().await?;
        return Ok(FinalizeSingleTapeDataResult::Rejected(reason));
    }
    let run_volumes = sqlx::query_as::<_, DataRunVolumeRecord>(&format!(
        "{DATA_RUN_VOLUME_SELECT}
         WHERE single_tape_data_run_id = $1 ORDER BY volume_order FOR UPDATE"
    ))
    .bind(claim.run.id)
    .fetch_all(&mut *transaction)
    .await?;
    let finalized_volumes =
        match validated_backup_volume_evidence(&run_volumes, &engine_write.metadata, evidence) {
            Ok(volumes) => volumes,
            Err(reason) => {
                transaction.rollback().await?;
                return Ok(FinalizeSingleTapeDataResult::Rejected(reason));
            }
        };

    let (source_id, source_scope_hash) = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT profile.source_id, source.scope_hash
         FROM single_tape_data_profiles profile
         JOIN sources source ON source.id = profile.source_id
         WHERE profile.id = $1 AND profile.workflow_kind = 'backup'
         FOR SHARE OF profile, source",
    )
    .bind(claim.run.profile_id)
    .fetch_one(&mut *transaction)
    .await?;
    let recovery_point_id = Uuid::now_v7();
    let volume_record_ids = finalized_volumes
        .iter()
        .map(|_| Uuid::now_v7())
        .collect::<Vec<_>>();
    let volume_record_id = volume_record_ids[0];
    let media_ids = finalized_volumes
        .iter()
        .map(|volume| volume.cartridge_id)
        .collect::<Vec<_>>();
    let recovery_time = Utc::now();
    let manifest_digest = manifest_digest.expect("manifest digest was validated");
    let limitations = if finalized_volumes.len() == 1 && !claim.run.spanning_enabled {
        json!([
            "single_volume",
            "full_only",
            "unencrypted",
            "server_verified_read_only_source"
        ])
    } else {
        json!([
            "full_only",
            "unencrypted",
            "server_verified_read_only_source"
        ])
    };
    let coverage = json!({
        "scope": if finalized_volumes.len() > 1 {
            "attended multi-volume full-file backup with complete physical-media readback"
        } else {
            "attended single-volume full-file backup with complete physical-media readback"
        },
        "qualification": "test_slice",
        "production_eligible": false,
        "limitations": limitations,
        "volume_count": finalized_volumes.len(),
        "spanning_enabled": claim.run.spanning_enabled,
        "data_delivery": claim.run.data_delivery,
        "compression": {
            "requested": claim.run.compression_mode,
            "resolved": claim.run.resolved_compression
        },
        "logical_root": claim.run.logical_root,
        "source_snapshot_id": claim.run.source_snapshot_id,
        "file_count": evidence.file_count,
        "logical_bytes": evidence.logical_bytes,
        "encoded_bytes": evidence.encoded_bytes,
        "source_manifest_artifact_id": source_manifest.id,
        "source_manifest_artifact_sha256": source_manifest.sha256,
        "declared_coverage": evidence.coverage
    });
    sqlx::query(
        "INSERT INTO recovery_points
            (id, source_id, run_id, representation, level, source_scope_hash,
             format_version, status, recovery_time, expires_at, indefinite,
             coverage, manifest_digest, archive_id, archive_codec)
         VALUES ($1, $2, $3, 'file', 'full', $4, $5, 'verified', $6,
                 $6 + make_interval(days => $7), false, $8, $9, $10, $11)",
    )
    .bind(recovery_point_id)
    .bind(source_id)
    .bind(claim.run.job_run_id)
    .bind(source_scope_hash)
    .bind(&claim.run.format_version)
    .bind(recovery_time)
    .bind(claim.run.retention_days)
    .bind(&coverage)
    .bind(manifest_digest)
    .bind(claim.run.archive_id)
    .bind(&claim.run.archive_codec)
    .execute(&mut *transaction)
    .await?;
    for (volume, record_id) in finalized_volumes.iter().zip(volume_record_ids.iter()) {
        sqlx::query(
            "INSERT INTO volume_records
                (id, recovery_point_id, cartridge_id, volume_order,
                 first_record, last_record, encoded_bytes, finalized, engine_record_id,
                 archive_volume_id, header_sha256, index_sha256, tape_file_count)
             VALUES ($1, $2, $3, $4, $5, $6, $7, true, $8, $9, $10, $11, $12)",
        )
        .bind(record_id)
        .bind(recovery_point_id)
        .bind(volume.cartridge_id)
        .bind(volume.volume_order)
        .bind(&volume.first_record)
        .bind(&volume.last_record)
        .bind(volume.encoded_bytes)
        .bind(&volume.engine_record_id)
        .bind(volume.archive_volume_id)
        .bind(&volume.header_sha256)
        .bind(&volume.index_sha256)
        .bind(volume.tape_file_count)
        .execute(&mut *transaction)
        .await?;
    }

    let verification_scope = json!({
        "scope": "complete ordered-volume full-file backup",
        "volume_count": finalized_volumes.len(),
        "file_count": evidence.file_count,
        "logical_bytes": evidence.logical_bytes,
        "manifest_digest": manifest_digest
    });
    let ordered_volume_evidence = finalized_volumes
        .iter()
        .map(|volume| {
            json!({
                "volume_order": volume.volume_order,
                "cartridge_id": volume.cartridge_id,
                "engine_volume_name": volume.engine_volume_name,
                "engine_media_id": volume.engine_media_id,
                "first_record": volume.first_record,
                "last_record": volume.last_record,
                "encoded_bytes": volume.encoded_bytes,
                "engine_record_id": volume.engine_record_id
            })
        })
        .collect::<Vec<_>>();
    for (kind, verification_evidence) in [
        (
            "write_complete",
            json!({
                "engine_operation_id": evidence.engine_operation_id,
                "engine_record_id": evidence.engine_record_id,
                "engine_volume_name": evidence.engine_volume_name,
                "artifact_id": engine_write.id,
                "artifact_sha256": engine_write.sha256,
                "volumes": ordered_volume_evidence,
                "finalized": true
            }),
        ),
        ("full_readback", evidence.full_readback_evidence.clone()),
    ] {
        sqlx::query(
            "INSERT INTO verification_records
                (id, recovery_point_id, kind, scope, outcome, drive_id, media_ids,
                 evidence, correlation_id, started_at, finished_at)
             VALUES ($1, $2, $3, $4, 'passed', $5, $6,
                     $7, $8, $9, now())",
        )
        .bind(Uuid::now_v7())
        .bind(recovery_point_id)
        .bind(kind)
        .bind(&verification_scope)
        .bind(claim.run.drive_id)
        .bind(&media_ids)
        .bind(verification_evidence)
        .bind(claim.run.correlation_id)
        .bind(
            claim
                .run
                .started_at
                .expect("running runs have a start time"),
        )
        .execute(&mut *transaction)
        .await?;
    }

    let mut result = json!({
        "detail": if claim.run.archive_codec == "dar" && finalized_volumes.len() > 1 {
            "the packed full-file archive was written across an ordered TapeScale Native tape set and each volume was read back completely"
        } else if claim.run.archive_codec == "dar" {
            "the packed full-file archive was written in TapeScale Native format and read back completely from physical tape"
        } else if finalized_volumes.len() > 1 {
            "the full-file source was written through the legacy engine across an ordered tape set and read back completely from physical media"
        } else {
            "the full-file source was written through the legacy engine and read back completely from physical tape"
        },
        "workflow_kind": "backup",
        "qualification": "test_slice",
        "production_eligible": false,
        "engine_operation_id": evidence.engine_operation_id,
        "engine_volume_name": evidence.engine_volume_name,
        "recovery_point_id": recovery_point_id,
        "volume_record_id": volume_record_id,
        "volume_record_ids": volume_record_ids,
        "volume_count": finalized_volumes.len(),
        "media_ids": media_ids,
        "volumes": ordered_volume_evidence,
        "spanning_enabled": claim.run.spanning_enabled,
        "data_delivery": claim.run.data_delivery,
        "compression": {
            "requested": claim.run.compression_mode,
            "resolved": claim.run.resolved_compression
        },
        "source_manifest_digest": manifest_digest,
        "source_manifest_artifact_sha256": source_manifest.sha256,
        "logical_bytes": evidence.logical_bytes,
        "encoded_bytes": evidence.encoded_bytes,
        "file_count": evidence.file_count,
        "retention_days": claim.run.retention_days,
        "evidence": evidence.result
    });
    preserve_single_tape_transfer_progress(&mut result, &current_result);
    let data_run_updated = sqlx::query(
        "UPDATE single_tape_data_runs
         SET state = 'passed', result = $1, finished_at = now()
         WHERE id = $2 AND state = 'running' AND cancel_requested_at IS NULL",
    )
    .bind(&result)
    .bind(claim.run.id)
    .execute(&mut *transaction)
    .await?;
    if data_run_updated.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(FinalizeSingleTapeDataResult::Rejected(
            "the full backup was no longer eligible for finalization".to_owned(),
        ));
    }
    let job_run_updated = sqlx::query(
        "UPDATE job_runs
         SET state = 'verified', engine_operation_id = $1, finished_at = now()
         WHERE id = $2 AND state = 'verifying' AND finished_at IS NULL",
    )
    .bind(&evidence.engine_operation_id)
    .bind(claim.run.job_run_id)
    .execute(&mut *transaction)
    .await?;
    if job_run_updated.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(FinalizeSingleTapeDataResult::Rejected(
            "the parent job was no longer in physical readback".to_owned(),
        ));
    }
    for volume in &finalized_volumes {
        let cartridge_updated = sqlx::query(
            "UPDATE cartridges
                SET on_tape_identity = $1, identity_status = 'reconciled',
                    health_status = 'written_verified', updated_at = now()
              WHERE id = $2",
        )
        .bind(&volume.engine_volume_name)
        .bind(volume.cartridge_id)
        .execute(&mut *transaction)
        .await?;
        if cartridge_updated.rows_affected() != 1 {
            transaction.rollback().await?;
            return Ok(FinalizeSingleTapeDataResult::Rejected(format!(
                "archive volume {} cartridge disappeared during finalization",
                volume.volume_order
            )));
        }
        let run_volume_updated = sqlx::query(
            "UPDATE single_tape_data_run_volumes
                SET state = 'verified', engine_media_id = $1,
                    written_at = COALESCE(written_at, now()), verified_at = now(),
                    encoded_bytes = $2, first_record = $3, last_record = $4,
                    updated_at = now()
              WHERE id = $5 AND single_tape_data_run_id = $6
                AND cartridge_id = $7 AND engine_volume_name = $8
                AND media_write_started_at IS NOT NULL
                AND state IN ('write_started', 'written', 'verified')",
        )
        .bind(volume.engine_media_id)
        .bind(volume.encoded_bytes)
        .bind(&volume.first_record)
        .bind(&volume.last_record)
        .bind(volume.run_volume_id)
        .bind(claim.run.id)
        .bind(volume.cartridge_id)
        .bind(&volume.engine_volume_name)
        .execute(&mut *transaction)
        .await?;
        if run_volume_updated.rows_affected() != 1 {
            transaction.rollback().await?;
            return Ok(FinalizeSingleTapeDataResult::Rejected(format!(
                "archive volume {} changed during finalization",
                volume.volume_order
            )));
        }
    }
    append_job_transition(
        &mut transaction,
        claim.run.job_run_id,
        Some("verifying"),
        "verified",
        "full physical-media readback passed and a recovery point was committed",
        result.clone(),
        claim.run.correlation_id,
    )
    .await?;
    append_single_tape_data_event(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        "passed",
        result,
        "tapescale-worker",
    )
    .await?;
    release_single_tape_data_resources(&mut transaction, &claim.run).await?;
    transaction.commit().await?;
    Ok(FinalizeSingleTapeDataResult::Passed {
        recovery_point_id,
        volume_record_id,
    })
}

pub async fn block_queued_single_tape_data_runs(
    pool: &PgPool,
    reason: &str,
) -> Result<u64, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let queued = sqlx::query_as::<_, SingleTapeDataRunRecord>(&format!(
        "{SINGLE_TAPE_DATA_RUN_SELECT} WHERE state = 'queued' FOR UPDATE"
    ))
    .fetch_all(&mut *transaction)
    .await?;
    for run in &queued {
        block_single_tape_data_run_in_transaction(&mut transaction, run, reason).await?;
    }
    transaction.commit().await?;
    Ok(queued.len() as u64)
}

pub async fn recover_expired_single_tape_data_runs(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let expired = sqlx::query_as::<_, SingleTapeDataRunRecord>(&format!(
        "{SINGLE_TAPE_DATA_RUN_SELECT}
         WHERE id IN (
             SELECT data_run.id
             FROM single_tape_data_runs data_run
             LEFT JOIN resource_leases drive_lease ON drive_lease.id = data_run.drive_lease_id
             LEFT JOIN resource_leases media_lease ON media_lease.id = data_run.media_lease_id
             WHERE data_run.state = 'running'
               AND (drive_lease.id IS NULL OR drive_lease.released_at IS NOT NULL
                    OR drive_lease.expires_at <= now()
                    OR media_lease.id IS NULL OR media_lease.released_at IS NOT NULL
                    OR media_lease.expires_at <= now()
                    OR EXISTS (
                        SELECT 1
                          FROM single_tape_data_run_volumes volume
                          LEFT JOIN resource_leases extra_media_lease
                            ON extra_media_lease.id = volume.media_lease_id
                         WHERE volume.single_tape_data_run_id = data_run.id
                           AND volume.volume_order > 1
                           AND (extra_media_lease.id IS NULL
                                OR extra_media_lease.released_at IS NOT NULL
                                OR extra_media_lease.expires_at <= now())))
         ) FOR UPDATE"
    ))
    .fetch_all(&mut *transaction)
    .await?;
    for run in &expired {
        let position_uncertain = run.media_write_started;
        let detail = if !position_uncertain {
            if run.workflow_kind == "backup" {
                "a drive or cartridge lease expired before the physical backup entered its durable media-write boundary; no tape-motion or data-write command was dispatched and no verified recovery point was created"
            } else {
                "a drive or cartridge lease expired before the G0.2 recovery exercise entered its durable media-write boundary; no tape-motion or data-write command was dispatched and no verified recovery point was created"
            }
        } else if run.workflow_kind == "backup" {
            "a drive or cartridge lease expired after the physical backup entered its durable media-write boundary; no verified recovery point was created and tape position is uncertain"
        } else {
            "a drive or cartridge lease expired after the G0.2 recovery exercise entered its durable media-write boundary; no verified recovery point was created and tape position is uncertain"
        };
        let mut result = json!({
            "detail": detail,
            "position_uncertain": position_uncertain,
            "media_write_started": run.media_write_started
        });
        preserve_single_tape_transfer_progress(&mut result, &run.result);
        let current =
            sqlx::query_scalar::<_, String>("SELECT state FROM job_runs WHERE id = $1 FOR UPDATE")
                .bind(run.job_run_id)
                .fetch_one(&mut *transaction)
                .await?;
        sqlx::query(
            "UPDATE single_tape_data_runs
             SET state = 'interrupted', result = $1, finished_at = now()
             WHERE id = $2 AND state = 'running'",
        )
        .bind(&result)
        .bind(run.id)
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "UPDATE job_runs
             SET state = 'interrupted', failure_class = $1,
                 failure_detail = $2, finished_at = now()
             WHERE id = $3 AND finished_at IS NULL",
        )
        .bind(format!("{}_lease_expired", run.workflow_kind))
        .bind(&result)
        .bind(run.job_run_id)
        .execute(&mut *transaction)
        .await?;
        append_job_transition(
            &mut transaction,
            run.job_run_id,
            Some(&current),
            "interrupted",
            detail,
            result.clone(),
            run.correlation_id,
        )
        .await?;
        append_single_tape_data_event(
            &mut transaction,
            run.id,
            run.correlation_id,
            "interrupted",
            result,
            "tapescale-worker",
        )
        .await?;
        release_single_tape_data_resources(&mut transaction, run).await?;
        if position_uncertain {
            mark_drive_motion_uncertain(&mut transaction, run.drive_id, detail).await?;
            sqlx::query(
                "UPDATE cartridges cartridge
                    SET on_tape_identity = NULL, identity_status = 'unknown',
                        health_status = 'write_unverified', updated_at = now()
                   FROM single_tape_data_run_volumes volume
                  WHERE volume.single_tape_data_run_id = $1
                    AND volume.cartridge_id = cartridge.id
                    AND volume.media_write_started_at IS NOT NULL",
            )
            .bind(run.id)
            .execute(&mut *transaction)
            .await?;
            sqlx::query(
                "UPDATE single_tape_data_run_volumes
                    SET state = 'write_unverified', updated_at = now()
                  WHERE single_tape_data_run_id = $1
                    AND media_write_started_at IS NOT NULL",
            )
            .bind(run.id)
            .execute(&mut *transaction)
            .await?;
        }
    }
    transaction.commit().await?;
    Ok(expired.len() as u64)
}

fn normalize_single_tape_subpath(input: &str) -> Result<String, String> {
    let trimmed = input.trim();
    if trimmed.is_empty()
        || trimmed.len() > 512
        || trimmed.chars().any(char::is_control)
        || Path::new(trimmed).is_absolute()
    {
        return Err(
            "source and restore selections must be printable relative paths of at most 512 bytes"
                .to_owned(),
        );
    }
    let components = trimmed.split('/').collect::<Vec<_>>();
    if components
        .iter()
        .any(|component| component.is_empty() || *component == "." || *component == "..")
    {
        return Err(
            "source and restore selections must be normalized relative paths without empty, dot, or traversal components"
                .to_owned(),
        );
    }
    Ok(components.join("/"))
}

fn single_tape_path_blocker(path: &str, label: &str) -> Option<String> {
    if path.len() > 4096 || path.chars().any(char::is_control) {
        return Some(format!(
            "the {label} must be a printable absolute path of at most 4096 bytes"
        ));
    }
    let candidate = Path::new(path);
    if !candidate.is_absolute() || path == "/" || path.ends_with('/') || path.contains("//") {
        return Some(format!(
            "the {label} must be a normalized non-root absolute path"
        ));
    }
    let mut saw_root = false;
    for component in candidate.components() {
        match component {
            Component::RootDir if !saw_root => saw_root = true,
            Component::Normal(_) if saw_root => {}
            _ => {
                return Some(format!(
                    "the {label} must not contain dot, traversal, prefix, or relative components"
                ));
            }
        }
    }
    None
}

async fn single_tape_qualification_passed(
    transaction: &mut Transaction<'_, Postgres>,
    drive: &DriveRecord,
    cartridge_id: Uuid,
) -> Result<bool, sqlx::Error> {
    // Read eligibility deliberately accepts the retained qualification that
    // authorized the original archive write. A 256 KiB maximum can read older
    // 64 KiB records, and rerunning destructive qualification on archive media would
    // destroy the data operators are trying to recover.
    Ok(
        single_tape_qualification_passed_id(transaction, drive, cartridge_id)
            .await?
            .is_some(),
    )
}

async fn single_tape_write_qualification_passed(
    transaction: &mut Transaction<'_, Postgres>,
    drive: &DriveRecord,
    cartridge_id: Uuid,
) -> Result<bool, sqlx::Error> {
    // Every new destructive write must prove the current physical block
    // ceiling on this exact drive/media pair.
    Ok(
        single_tape_qualification_passed_id_for(transaction, drive, cartridge_id, true)
            .await?
            .is_some(),
    )
}

async fn single_tape_qualification_passed_id(
    transaction: &mut Transaction<'_, Postgres>,
    drive: &DriveRecord,
    cartridge_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    single_tape_qualification_passed_id_for(transaction, drive, cartridge_id, false).await
}

async fn single_tape_qualification_passed_id_for(
    transaction: &mut Transaction<'_, Postgres>,
    drive: &DriveRecord,
    cartridge_id: Uuid,
    require_current_write_block_size: bool,
) -> Result<Option<Uuid>, sqlx::Error> {
    let result = sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT CASE WHEN qualification.state = 'passed'
                              AND (NOT $10::boolean
                                   OR qualification.result->>'maximum_block_size_bytes' = '262144')
                         THEN qualification.id END
         FROM qualification_runs qualification
         JOIN cartridges cartridge ON cartridge.id = qualification.cartridge_id
         WHERE qualification.drive_id = $1
           AND qualification.cartridge_id = $2
           AND qualification.expected_stable_id = $3
           AND qualification.expected_path = $4
           AND qualification.expected_vendor IS NOT DISTINCT FROM $5
           AND qualification.expected_model IS NOT DISTINCT FROM $6
           AND qualification.expected_serial IS NOT DISTINCT FROM $7
           AND qualification.expected_wwn IS NOT DISTINCT FROM $8
           AND qualification.expected_firmware IS NOT DISTINCT FROM $9
           AND qualification.expected_cartridge_label = cartridge.internal_label
           AND qualification.expected_media_generation IS NOT DISTINCT FROM cartridge.media_generation
           AND qualification.expected_media_format IS NOT DISTINCT FROM cartridge.media_format
           AND qualification.engine_name = 'TapeScale Native'
           AND qualification.engine_version IN ('1', '2')
           AND qualification.test_kind = 'native_tape_test'
           AND qualification.attempt > 0
         ORDER BY qualification.created_at DESC, qualification.id DESC
         LIMIT 1",
    )
    .bind(drive.id)
    .bind(cartridge_id)
    .bind(&drive.stable_id)
    .bind(drive.observed_path.as_deref().unwrap_or(""))
    .bind(&drive.vendor)
    .bind(&drive.model)
    .bind(&drive.serial)
    .bind(&drive.wwn)
    .bind(&drive.firmware)
    .bind(require_current_write_block_size)
    .fetch_optional(&mut **transaction)
    .await?;
    Ok(result.flatten())
}

#[allow(clippy::too_many_arguments)]
async fn append_job_transition(
    transaction: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    from_state: Option<&str>,
    to_state: &str,
    reason: &str,
    evidence: Value,
    correlation_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO job_transitions
            (run_id, from_state, to_state, reason, evidence, correlation_id)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(run_id)
    .bind(from_state)
    .bind(to_state)
    .bind(reason)
    .bind(evidence)
    .bind(correlation_id)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn append_single_tape_data_event(
    transaction: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    correlation_id: Uuid,
    event_type: &str,
    evidence: Value,
    actor_label: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO single_tape_data_events
            (single_tape_data_run_id, event_type, evidence, correlation_id)
         VALUES ($1, $2, $3, $4)",
    )
    .bind(run_id)
    .bind(event_type)
    .bind(&evidence)
    .bind(correlation_id)
    .execute(&mut **transaction)
    .await?;
    let workflow_kind = sqlx::query_scalar::<_, String>(
        "SELECT workflow_kind FROM single_tape_data_runs WHERE id = $1",
    )
    .bind(run_id)
    .fetch_one(&mut **transaction)
    .await?;
    let action_namespace = if workflow_kind == "backup" {
        "backup"
    } else {
        "g0_2"
    };
    sqlx::query(
        "INSERT INTO audit_events
            (id, actor_label, action, object_type, object_id,
             requested, result, correlation_id)
         VALUES ($1, $2, $3, 'single_tape_data_run', $4, $5, $6, $7)",
    )
    .bind(Uuid::now_v7())
    .bind(actor_label)
    .bind(format!("{action_namespace}.data_run.{event_type}"))
    .bind(run_id.to_string())
    .bind(evidence)
    .bind(event_type)
    .bind(correlation_id)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

async fn lock_valid_single_tape_claim(
    transaction: &mut Transaction<'_, Postgres>,
    claim: &ClaimedSingleTapeDataRun,
) -> Result<bool, sqlx::Error> {
    let locked = sqlx::query_scalar::<_, Uuid>(
        "SELECT data_run.id
         FROM single_tape_data_runs data_run
         JOIN resource_leases drive_lease ON drive_lease.id = data_run.drive_lease_id
         JOIN resource_leases media_lease ON media_lease.id = data_run.media_lease_id
         WHERE data_run.id = $1 AND data_run.state = 'running'
           AND data_run.drive_lease_id = $2 AND data_run.drive_fencing_token = $3
           AND data_run.media_lease_id = $4 AND data_run.media_fencing_token = $5
           AND drive_lease.owner_id = $6
           AND drive_lease.fencing_token = $3
           AND drive_lease.released_at IS NULL AND drive_lease.expires_at > now()
           AND media_lease.owner_id = $6
           AND media_lease.fencing_token = $5
           AND media_lease.released_at IS NULL AND media_lease.expires_at > now()
           AND NOT EXISTS (
               SELECT 1
                 FROM single_tape_data_run_volumes volume
                 LEFT JOIN resource_leases extra_media_lease
                   ON extra_media_lease.id = volume.media_lease_id
                WHERE volume.single_tape_data_run_id = data_run.id
                  AND volume.volume_order > 1
                  AND (extra_media_lease.id IS NULL
                       OR extra_media_lease.owner_id <> $6
                       OR extra_media_lease.fencing_token <> volume.media_fencing_token
                       OR extra_media_lease.released_at IS NOT NULL
                       OR extra_media_lease.expires_at <= now()))
         FOR UPDATE OF data_run, drive_lease, media_lease",
    )
    .bind(claim.run.id)
    .bind(claim.drive_lease_id)
    .bind(claim.drive_fencing_token)
    .bind(claim.media_lease_id)
    .bind(claim.media_fencing_token)
    .bind(claim.worker_id)
    .fetch_optional(&mut **transaction)
    .await?;
    Ok(locked.is_some())
}

async fn release_single_tape_data_resources(
    transaction: &mut Transaction<'_, Postgres>,
    run: &SingleTapeDataRunRecord,
) -> Result<(), sqlx::Error> {
    // No terminal run may retain an actionable operator prompt. This also
    // closes a pending request when cancellation arrives while Bacula is
    // paused for a manual tape change.
    sqlx::query(
        "UPDATE single_tape_data_media_requests
            SET state = 'cancelled'
          WHERE single_tape_data_run_id = $1
            AND state IN ('pending', 'authorized', 'loaded')",
    )
    .bind(run.id)
    .execute(&mut **transaction)
    .await?;
    if let Some(drive_lease_id) = run.drive_lease_id {
        sqlx::query(
            "UPDATE resource_leases SET released_at = now()
             WHERE id = $1 AND released_at IS NULL",
        )
        .bind(drive_lease_id)
        .execute(&mut **transaction)
        .await?;
    }
    // The scalar media lease remains the compatibility mirror for volume one.
    // Release every ordered-volume lease as the authoritative operation so a
    // completed or failed spanning backup cannot strand continuation media.
    sqlx::query(
        "UPDATE resource_leases lease SET released_at = now()
           FROM single_tape_data_run_volumes volume
          WHERE volume.single_tape_data_run_id = $1
            AND volume.media_lease_id = lease.id
            AND lease.released_at IS NULL",
    )
    .bind(run.id)
    .execute(&mut **transaction)
    .await?;
    if let Some(media_lease_id) = run.media_lease_id {
        sqlx::query(
            "UPDATE resource_leases SET released_at = now()
             WHERE id = $1 AND released_at IS NULL",
        )
        .bind(media_lease_id)
        .execute(&mut **transaction)
        .await?;
    }
    sqlx::query(
        "UPDATE cartridges cartridge
            SET reserved_by = NULL, updated_at = now()
           FROM single_tape_data_run_volumes volume
          WHERE volume.single_tape_data_run_id = $1
            AND volume.cartridge_id = cartridge.id
            AND cartridge.reserved_by = $2",
    )
    .bind(run.id)
    .bind(format!("single_tape_data:{}", run.id))
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

async fn block_single_tape_data_run_in_transaction(
    transaction: &mut Transaction<'_, Postgres>,
    run: &SingleTapeDataRunRecord,
    reason: &str,
) -> Result<(), sqlx::Error> {
    let result = json!({"detail": reason, "verified_recovery_point_created": false});
    sqlx::query(
        "UPDATE single_tape_data_runs
         SET state = 'blocked', result = $1, started_at = now(), finished_at = now()
         WHERE id = $2 AND state = 'queued'",
    )
    .bind(&result)
    .bind(run.id)
    .execute(&mut **transaction)
    .await?;
    sqlx::query(
        "UPDATE job_runs
         SET state = 'blocked', failure_class = $1,
             failure_detail = $2, started_at = now(), finished_at = now()
         WHERE id = $3 AND state = 'queued'",
    )
    .bind(format!("{}_precondition", run.workflow_kind))
    .bind(&result)
    .bind(run.job_run_id)
    .execute(&mut **transaction)
    .await?;
    append_job_transition(
        transaction,
        run.job_run_id,
        Some("queued"),
        "blocked",
        if run.workflow_kind == "backup" {
            "full backup was blocked before any tape data operation"
        } else {
            "G0.2 physical recovery exercise was blocked before any tape data operation"
        },
        result.clone(),
        run.correlation_id,
    )
    .await?;
    append_single_tape_data_event(
        transaction,
        run.id,
        run.correlation_id,
        "blocked",
        result,
        "tapescale-worker",
    )
    .await?;
    release_single_tape_data_resources(transaction, run).await
}

pub async fn list_slots(pool: &PgPool) -> Result<Vec<SlotRecord>, sqlx::Error> {
    sqlx::query_as(
        "SELECT s.id, s.element_address, s.kind, s.observed_barcode,
                s.observed_at, c.stable_id AS changer_stable_id
         FROM slots s JOIN changers c ON c.id = s.changer_id
         ORDER BY c.stable_id, s.element_address",
    )
    .fetch_all(pool)
    .await
}

pub async fn list_movements(pool: &PgPool) -> Result<Vec<MovementRecord>, sqlx::Error> {
    sqlx::query_as(
        "SELECT mt.id, mt.external_id, mt.kind, mt.required_media_ids,
                mt.state, mt.readiness, mt.due_at, mt.created_at,
                source.name AS source_name, destination.name AS destination_name
         FROM movement_tasks mt
         LEFT JOIN locations source ON source.id = mt.source_location_id
         JOIN locations destination ON destination.id = mt.destination_location_id
         ORDER BY mt.due_at",
    )
    .fetch_all(pool)
    .await
}

pub async fn list_verification(pool: &PgPool) -> Result<Vec<VerificationRecord>, sqlx::Error> {
    sqlx::query_as(
        "SELECT vr.id, vr.kind, vr.scope, vr.outcome, vr.evidence,
                vr.correlation_id, vr.started_at, vr.finished_at,
                rp.id AS recovery_point_id, rp.recovery_time, s.dataset_name,
                d.stable_id AS drive_stable_id,
                COALESCE(array_agg(c.internal_label) FILTER (WHERE c.id IS NOT NULL), '{}'::text[]) AS media_labels
         FROM verification_records vr
         JOIN recovery_points rp ON rp.id = vr.recovery_point_id
         JOIN sources s ON s.id = rp.source_id
         LEFT JOIN drives d ON d.id = vr.drive_id
         LEFT JOIN LATERAL unnest(vr.media_ids) AS media(media_id) ON true
         LEFT JOIN cartridges c ON c.id = media.media_id
         GROUP BY vr.id, rp.id, rp.recovery_time, s.dataset_name, d.stable_id
         ORDER BY vr.started_at DESC",
    )
    .fetch_all(pool)
    .await
}

pub async fn list_recovery_points(pool: &PgPool) -> Result<Vec<RecoveryPointRecord>, sqlx::Error> {
    sqlx::query_as(
        "SELECT rp.id, rp.representation, rp.level, rp.status,
                rp.recovery_time, rp.expires_at, rp.indefinite,
                rp.coverage, rp.manifest_digest, s.dataset_name,
                COALESCE(array_agg(c.internal_label ORDER BY vr.volume_order)
                         FILTER (WHERE c.id IS NOT NULL), '{}'::text[]) AS media_labels
         FROM recovery_points rp
         JOIN sources s ON s.id = rp.source_id
         LEFT JOIN volume_records vr ON vr.recovery_point_id = rp.id
         LEFT JOIN cartridges c ON c.id = vr.cartridge_id
         GROUP BY rp.id, s.dataset_name
         ORDER BY rp.recovery_time DESC",
    )
    .fetch_all(pool)
    .await
}

/// Resolve the content-addressed source manifest retained by the physical run
/// that created a recovery point. Optional artifact fields distinguish an
/// existing point with no browsable manifest from a missing recovery point.
pub async fn recovery_point_manifest_binding(
    pool: &PgPool,
    id: Uuid,
) -> Result<Option<RecoveryPointManifestBinding>, sqlx::Error> {
    sqlx::query_as(
        "SELECT artifact.storage_ref,
                artifact.sha256 AS artifact_sha256,
                artifact.size_bytes AS artifact_size_bytes,
                artifact.metadata->>'manifest_digest' AS manifest_digest
         FROM recovery_points recovery_point
         LEFT JOIN single_tape_data_runs data_run
           ON data_run.job_run_id = recovery_point.run_id
         LEFT JOIN single_tape_data_artifacts artifact
           ON artifact.single_tape_data_run_id = data_run.id
          AND artifact.artifact_kind = 'source_manifest'
          AND recovery_point.coverage->>'source_manifest_artifact_id' = artifact.id::text
         WHERE recovery_point.id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}

pub const RECOVERY_DEPENDENCY_LIMIT: usize = 128;
pub const RECOVERY_VOLUME_LIMIT: usize = 256;
pub const RECOVERY_HOLD_LIMIT: usize = 256;
pub const RECOVERY_VERIFICATION_LIMIT: usize = 64;
pub const RECOVERY_EVENT_LIMIT: usize = 128;
pub const RECOVERY_ARTIFACT_LIMIT: usize = 32;
pub const RECOVERY_JSON_VALUE_LIMIT_BYTES: usize = 8 * 1024;
pub const RESTORE_MANIFEST_ARTIFACT_MAX_BYTES: u64 = 256 * 1024 * 1024;

pub fn restore_manifest_artifact_size_supported(size_bytes: i64) -> bool {
    u64::try_from(size_bytes)
        .is_ok_and(|size| (1..=RESTORE_MANIFEST_ARTIFACT_MAX_BYTES).contains(&size))
}

/// Loads the bounded, operator-facing recovery-point aggregate used for both
/// inspection and restore planning. Artifact payloads remain in their durable
/// storage locations; this aggregate exposes only their content-addressed
/// metadata.
pub async fn get_recovery_point_aggregate(
    pool: &PgPool,
    id: Uuid,
) -> Result<Option<RecoveryPointAggregate>, sqlx::Error> {
    let Some(mut recovery_point) = sqlx::query_as::<_, RecoveryPointDetailRecord>(
        "SELECT rp.id, rp.source_id, rp.run_id, rp.representation, rp.level,
                rp.source_scope_hash, rp.format_version, rp.key_lineage_id,
                rp.status, rp.recovery_time, rp.expires_at, rp.indefinite,
                rp.coverage, rp.manifest_digest, rp.created_at,
                s.dataset_name, s.source_type, s.logical_root
         FROM recovery_points rp
         JOIN sources s ON s.id = rp.source_id
         WHERE rp.id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?
    else {
        return Ok(None);
    };

    let mut dependencies = sqlx::query_as::<_, RecoveryDependencyRecord>(
        "WITH RECURSIVE dependency_walk(id, dependency_kind, depth, path) AS (
             SELECT rd.depends_on_id, rd.dependency_kind, 1::integer,
                    ARRAY[$1, rd.depends_on_id]::uuid[]
             FROM recovery_dependencies rd
             WHERE rd.recovery_point_id = $1
             UNION ALL
             SELECT rd.depends_on_id, rd.dependency_kind, walk.depth + 1,
                    walk.path || rd.depends_on_id
             FROM dependency_walk walk
             JOIN recovery_dependencies rd ON rd.recovery_point_id = walk.id
             WHERE walk.depth < 128 AND NOT rd.depends_on_id = ANY(walk.path)
         ), unique_walk AS (
             SELECT DISTINCT ON (id) id, dependency_kind, depth
             FROM dependency_walk
             ORDER BY id, depth DESC
         )
         SELECT rp.id, rp.representation, rp.level, rp.status,
                rp.recovery_time, rp.expires_at, rp.indefinite,
                rp.format_version, rp.key_lineage_id, rp.manifest_digest,
                walk.dependency_kind, walk.depth
         FROM unique_walk walk
         JOIN recovery_points rp ON rp.id = walk.id
         ORDER BY walk.depth DESC, rp.recovery_time, rp.id
         LIMIT $2",
    )
    .bind(id)
    .bind(i64::try_from(RECOVERY_DEPENDENCY_LIMIT + 1).expect("small fixed limit"))
    .fetch_all(pool)
    .await?;
    let dependencies_truncated = truncate_rows(&mut dependencies, RECOVERY_DEPENDENCY_LIMIT);

    let mut recovery_ids = dependencies
        .iter()
        .map(|dependency| dependency.id)
        .collect::<Vec<_>>();
    recovery_ids.push(id);
    recovery_ids.sort_unstable();
    recovery_ids.dedup();

    let mut volume_rows = sqlx::query_as::<_, RecoveryVolumeRow>(
        "SELECT vr.id, vr.recovery_point_id, vr.volume_order,
                vr.first_record, vr.last_record, vr.encoded_bytes,
                vr.finalized, vr.engine_record_id,
                c.id AS cartridge_id, c.internal_label, c.barcode,
                c.media_generation, c.media_format, c.on_tape_identity,
                c.identity_status, c.health_status, c.worm, c.reserved_by,
                l.id AS location_id, l.name AS location_name, l.kind AS location_kind
         FROM volume_records vr
         JOIN cartridges c ON c.id = vr.cartridge_id
         LEFT JOIN locations l ON l.id = c.confirmed_location_id
         WHERE vr.recovery_point_id = ANY($1::uuid[])
         ORDER BY vr.recovery_point_id, vr.volume_order, vr.id
         LIMIT $2",
    )
    .bind(&recovery_ids)
    .bind(i64::try_from(RECOVERY_VOLUME_LIMIT + 1).expect("small fixed limit"))
    .fetch_all(pool)
    .await?;
    let volumes_truncated = truncate_rows(&mut volume_rows, RECOVERY_VOLUME_LIMIT);

    let drive_rows = sqlx::query_as::<_, RecoveryDriveRow>(
        "SELECT d.id, d.stable_id, d.generation, d.vendor, d.model,
                d.serial, d.wwn, d.firmware, d.observed_path, d.last_observed_at,
                COALESCE(
                    jsonb_agg(DISTINCT jsonb_build_object(
                        'cartridge_id', q.cartridge_id,
                        'generation', q.expected_media_generation,
                        'format', q.expected_media_format
                    )) FILTER (WHERE q.id IS NOT NULL),
                    '[]'::jsonb
                ) AS qualified_media
         FROM drives d
         LEFT JOIN LATERAL (
             SELECT latest.*
             FROM (
                 SELECT DISTINCT ON (
                            candidate.cartridge_id,
                            candidate.expected_media_generation,
                            candidate.expected_media_format
                        )
                        candidate.*
                 FROM qualification_runs candidate
                 JOIN cartridges qualified_cartridge
                   ON qualified_cartridge.id = candidate.cartridge_id
                 WHERE candidate.drive_id = d.id
                   -- A queued request rejected before physical I/O does
                   -- not invalidate the last physical result.  Only terminal
                   -- attempts that could have changed our knowledge of the
                   -- drive/media pair participate in latest-result selection.
                   AND candidate.state IN ('passed', 'failed', 'interrupted')
                   AND candidate.expected_cartridge_label = qualified_cartridge.internal_label
                   AND candidate.expected_media_generation
                       IS NOT DISTINCT FROM qualified_cartridge.media_generation
                   AND candidate.expected_media_format
                       IS NOT DISTINCT FROM qualified_cartridge.media_format
                   AND candidate.engine_name = 'TapeScale Native'
                   AND candidate.engine_version IN ('1', '2')
                   AND candidate.test_kind = 'native_tape_test'
                   AND candidate.attempt > 0
                 ORDER BY candidate.cartridge_id,
                          candidate.expected_media_generation,
                          candidate.expected_media_format,
                          candidate.created_at DESC, candidate.id DESC
             ) latest
             WHERE latest.state = 'passed'
               AND latest.expected_stable_id = d.stable_id
               AND latest.expected_path IS NOT DISTINCT FROM d.observed_path
               AND latest.expected_vendor IS NOT DISTINCT FROM d.vendor
               AND latest.expected_model IS NOT DISTINCT FROM d.model
               AND latest.expected_serial IS NOT DISTINCT FROM d.serial
               AND latest.expected_wwn IS NOT DISTINCT FROM d.wwn
               AND latest.expected_firmware IS NOT DISTINCT FROM d.firmware
         ) q ON true
         WHERE d.reconciled
           AND d.health->>'present' = 'true'
           AND d.health->>'accessible' = 'true'
           AND d.health->>'identity_verified' = 'true'
           AND COALESCE(d.health->>'identity_conflict', 'false') <> 'true'
           AND COALESCE(d.health->>'motion_position_uncertain', 'false') <> 'true'
           AND d.health->>'immediate_mode' = 'false'
           AND d.health->>'in_flight' = '0'
           AND d.last_observed_at >= now() - interval '2 minutes'
         GROUP BY d.id
         ORDER BY d.stable_id",
    )
    .fetch_all(pool)
    .await?;

    let volumes = volume_rows
        .into_iter()
        .map(|volume| recovery_volume_with_drives(volume, &drive_rows))
        .collect::<Vec<_>>();
    let media_ids = volumes
        .iter()
        .map(|volume| volume.cartridge_id)
        .collect::<Vec<_>>();

    let mut holds = sqlx::query_as::<_, RecoveryHoldRecord>(
        "SELECT h.id, h.cartridge_id, h.recovery_point_id, h.kind, h.reason,
                h.expires_at, h.released_at, h.created_at,
                (h.released_at IS NULL AND
                 (h.expires_at IS NULL OR h.expires_at > now())) AS active
         FROM holds h
         WHERE h.recovery_point_id = ANY($1::uuid[])
            OR h.cartridge_id = ANY($2::uuid[])
         ORDER BY active DESC, h.created_at DESC, h.id
         LIMIT $3",
    )
    .bind(&recovery_ids)
    .bind(&media_ids)
    .bind(i64::try_from(RECOVERY_HOLD_LIMIT + 1).expect("small fixed limit"))
    .fetch_all(pool)
    .await?;
    let holds_truncated = truncate_rows(&mut holds, RECOVERY_HOLD_LIMIT);

    let mut verifications = sqlx::query_as::<_, RecoveryVerificationRecord>(
        "SELECT vr.id, vr.recovery_point_id, vr.kind, vr.scope, vr.outcome,
                vr.evidence, vr.correlation_id, vr.started_at, vr.finished_at,
                vr.drive_id, d.stable_id AS drive_stable_id, vr.media_ids,
                COALESCE(ARRAY(
                    SELECT cartridge.internal_label
                    FROM unnest(vr.media_ids) AS media(cartridge_id)
                    JOIN cartridges cartridge ON cartridge.id = media.cartridge_id
                    ORDER BY cartridge.internal_label
                ), '{}'::text[]) AS media_labels
         FROM verification_records vr
         LEFT JOIN drives d ON d.id = vr.drive_id
         WHERE vr.recovery_point_id = ANY($1::uuid[])
         ORDER BY vr.recovery_point_id, vr.started_at, vr.id
         LIMIT $2",
    )
    .bind(&recovery_ids)
    .bind(i64::try_from(RECOVERY_VERIFICATION_LIMIT + 1).expect("small fixed limit"))
    .fetch_all(pool)
    .await?;
    let verifications_truncated = truncate_rows(&mut verifications, RECOVERY_VERIFICATION_LIMIT);

    let mut origin = sqlx::query_as::<_, RecoveryOriginRecord>(
        "SELECT j.id AS job_id, j.external_id AS job_external_id,
                j.kind AS job_kind, jr.id AS run_id, jr.state AS run_state,
                jr.attempt, jr.correlation_id, jr.engine_operation_id,
                jr.created_at AS run_created_at, jr.started_at, jr.finished_at,
                data_run.id AS data_run_id, data_run.workflow_kind,
                profile.name AS profile_name,
                data_run.engine_name, data_run.engine_version,
                data_run.adapter_version, data_run.result AS data_run_result
         FROM job_runs jr
         JOIN jobs j ON j.id = jr.job_id
         LEFT JOIN single_tape_data_runs data_run ON data_run.job_run_id = jr.id
         LEFT JOIN single_tape_data_profiles profile ON profile.id = data_run.profile_id
         WHERE jr.id = $1",
    )
    .bind(recovery_point.run_id)
    .fetch_one(pool)
    .await?;

    let mut events = sqlx::query_as::<_, RecoveryEventRecord>(
        "SELECT event.source, event.event_id, event.event_type, event.detail,
                event.evidence, event.correlation_id, event.occurred_at
         FROM (
             SELECT 'job_transition'::text AS source, jt.id::text AS event_id,
                    jt.to_state AS event_type, jt.reason AS detail,
                    jt.evidence, jt.correlation_id, jt.occurred_at
             FROM job_transitions jt
             WHERE jt.run_id = $1
             UNION ALL
             SELECT 'recovery_exercise'::text AS source, event.id::text AS event_id,
                    event.event_type, ''::text AS detail,
                    event.evidence, event.correlation_id, event.occurred_at
             FROM single_tape_data_events event
             JOIN single_tape_data_runs data_run
               ON data_run.id = event.single_tape_data_run_id
             WHERE data_run.job_run_id = $1
         ) event
         ORDER BY event.occurred_at, event.source, event.event_id
         LIMIT $2",
    )
    .bind(recovery_point.run_id)
    .bind(i64::try_from(RECOVERY_EVENT_LIMIT + 1).expect("small fixed limit"))
    .fetch_all(pool)
    .await?;
    let events_truncated = truncate_rows(&mut events, RECOVERY_EVENT_LIMIT);

    let mut artifacts = sqlx::query_as::<_, RecoveryArtifactRecord>(
        "SELECT artifact.id, artifact.artifact_kind,
                artifact.sha256, artifact.size_bytes, artifact.metadata,
                artifact.created_at
         FROM single_tape_data_artifacts artifact
         JOIN single_tape_data_runs data_run
           ON data_run.id = artifact.single_tape_data_run_id
         WHERE data_run.job_run_id = $1
         ORDER BY artifact.created_at, artifact.id
         LIMIT $2",
    )
    .bind(recovery_point.run_id)
    .bind(i64::try_from(RECOVERY_ARTIFACT_LIMIT + 1).expect("small fixed limit"))
    .fetch_all(pool)
    .await?;
    let artifacts_truncated = truncate_rows(&mut artifacts, RECOVERY_ARTIFACT_LIMIT);

    let mut values_truncated = false;
    bound_value_in_place(&mut recovery_point.coverage, &mut values_truncated);
    for verification in &mut verifications {
        bound_value_in_place(&mut verification.scope, &mut values_truncated);
        bound_value_in_place(&mut verification.evidence, &mut values_truncated);
    }
    if let Some(result) = &mut origin.data_run_result {
        bound_value_in_place(result, &mut values_truncated);
    }
    for event in &mut events {
        bound_value_in_place(&mut event.evidence, &mut values_truncated);
    }
    for artifact in &mut artifacts {
        bound_value_in_place(&mut artifact.metadata, &mut values_truncated);
    }

    Ok(Some(RecoveryPointAggregate {
        recovery_point,
        volumes,
        dependencies,
        holds,
        verifications,
        origin,
        events,
        artifacts,
        caps: RecoveryAggregateCaps {
            dependencies_truncated,
            volumes_truncated,
            holds_truncated,
            verifications_truncated,
            events_truncated,
            artifacts_truncated,
            values_truncated,
        },
    }))
}

pub async fn create_restore_plan(
    pool: &PgPool,
    plan: &NewRestorePlan,
) -> Result<RestorePlanRecord, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let id = Uuid::now_v7();
    let record = sqlx::query_as::<_, RestorePlanRecord>(
        "INSERT INTO restore_plans
            (id, selection, dependency_chain, required_media_ids,
             key_lineage_ids, destination, conflict_policy, blockers,
             estimates, preview_hash, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10,
                 now() + interval '30 minutes')
         RETURNING id, selection, dependency_chain, required_media_ids,
                   key_lineage_ids, destination, conflict_policy, blockers,
                   estimates, preview_hash, created_at, expires_at",
    )
    .bind(id)
    .bind(&plan.selection)
    .bind(&plan.dependency_chain)
    .bind(&plan.required_media_ids)
    .bind(&plan.key_lineage_ids)
    .bind(&plan.destination)
    .bind(&plan.conflict_policy)
    .bind(&plan.blockers)
    .bind(&plan.estimates)
    .bind(&plan.preview_hash)
    .fetch_one(&mut *transaction)
    .await?;
    sqlx::query(
        "INSERT INTO audit_events
            (id, actor_label, action, object_type, object_id,
             requested, result, correlation_id)
         VALUES ($1, 'local-api', 'restore.plan', 'restore_plan', $2,
                 $3, $4, $5)",
    )
    .bind(Uuid::now_v7())
    .bind(id.to_string())
    .bind(json!({
        "selection": plan.selection,
        "destination": plan.destination,
        "conflict_policy": plan.conflict_policy,
        "preview_hash": plan.preview_hash
    }))
    .bind(if plan.blockers.as_array().is_some_and(Vec::is_empty) {
        "ready"
    } else {
        "blocked"
    })
    .bind(Uuid::now_v7())
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(record)
}

const RESTORE_REHEARSAL_RUN_SELECT: &str = "SELECT id, restore_plan_id, job_id, job_run_id,
            recovery_point_id, original_data_run_id, drive_id, cartridge_id,
            expected_stable_id, expected_path, expected_vendor, expected_model,
            expected_serial, expected_wwn, expected_firmware,
            expected_volume_label, expected_media_generation, expected_media_format,
            expected_on_tape_identity, backup_job_id, expected_engine_media_id,
            expected_engine_record_id, source_manifest_artifact_id,
            source_manifest_storage_ref, source_manifest_sha256, source_manifest_digest,
            source_manifest_size_bytes,
            source_mount_path, logical_root, destination_subpath,
            estimated_required_bytes, available_bytes, required_free_reserve_bytes,
            engine_name, engine_version, adapter_version, format_version,
            preview_hash, restore_scope, production_eligible, workflow_kind, volume_count,
            state, phase, requested_by_label,
            correlation_id, cancel_requested_at, cancel_requested_by_label,
            drive_lease_id, drive_fencing_token, media_lease_id, media_fencing_token,
            attempt, result, created_at, started_at, finished_at
     FROM restore_rehearsals";

const RESTORE_REHEARSAL_VOLUME_SELECT: &str = "SELECT id, restore_rehearsal_id,
            volume_order, cartridge_id, expected_cartridge_label,
            expected_media_generation, expected_media_format,
            expected_volume_label, expected_on_tape_identity,
            expected_engine_media_id, expected_engine_record_id,
            expected_first_record, expected_last_record, expected_encoded_bytes,
            state, active, media_lease_id, media_fencing_token,
            loaded_at, completed_at, created_at, updated_at
     FROM restore_rehearsal_volumes";

const RESTORE_REHEARSAL_MEDIA_REQUEST_SELECT: &str = "SELECT id, restore_rehearsal_id,
            request_sequence, volume_order, expected_cartridge_id,
            expected_cartridge_label, expected_engine_volume_name,
            state, authorized_cartridge_id, requested_at, authorized_at,
            loaded_at, completed_at, confirmation_evidence
     FROM restore_rehearsal_media_requests";

#[derive(Clone, Debug, FromRow)]
struct RestoreRehearsalOriginBinding {
    recovery_point_id: Uuid,
    origin_job_run_id: Uuid,
    original_data_run_id: Uuid,
    workflow_kind: String,
    origin_drive_id: Uuid,
    source_snapshot_id: Uuid,
    representation: String,
    level: String,
    recovery_status: String,
    recovery_expires_at: Option<DateTime<Utc>>,
    recovery_indefinite: bool,
    key_lineage_id: Option<String>,
    recovery_format_version: String,
    manifest_digest: Option<String>,
    coverage: Value,
    origin_job_state: String,
    origin_engine_operation_id: Option<String>,
    origin_data_state: String,
    engine_name: String,
    engine_version: String,
    adapter_version: String,
    format_version: String,
    production_eligible: bool,
    encryption_deviation_confirmed: bool,
    source_mount_path: String,
    logical_root: String,
    source_manifest_artifact_id: i64,
    source_manifest_storage_ref: String,
    source_manifest_sha256: String,
    source_manifest_digest: Option<String>,
    source_manifest_size_bytes: i64,
}

#[derive(Clone, Debug, FromRow)]
struct RestoreRehearsalVolumeBinding {
    volume_order: i32,
    cartridge_id: Uuid,
    engine_record_id: String,
    first_record: String,
    last_record: Option<String>,
    encoded_bytes: Option<i64>,
    finalized: bool,
    internal_label: String,
    media_generation: Option<i16>,
    media_format: Option<String>,
    on_tape_identity: Option<String>,
    identity_status: String,
    health_status: String,
    reserved_by: Option<String>,
    confirmed_location_id: Option<Uuid>,
}

#[derive(Clone, Debug, FromRow)]
struct RestoreRehearsalCartridgeBinding {
    id: Uuid,
    internal_label: String,
    media_generation: Option<i16>,
    media_format: Option<String>,
    on_tape_identity: Option<String>,
    identity_status: String,
    health_status: String,
    reserved_by: Option<String>,
    confirmed_location_id: Option<Uuid>,
}

pub async fn list_restore_rehearsals(
    pool: &PgPool,
) -> Result<Vec<RestoreRehearsalRunRecord>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{RESTORE_REHEARSAL_RUN_SELECT}
         WHERE state IN ('queued', 'running')
            OR id IN (SELECT id FROM restore_rehearsals ORDER BY created_at DESC LIMIT 100)
         ORDER BY created_at DESC"
    ))
    .fetch_all(pool)
    .await
}

pub async fn get_restore_rehearsal(
    pool: &PgPool,
    id: Uuid,
) -> Result<Option<RestoreRehearsalRunRecord>, sqlx::Error> {
    sqlx::query_as(&format!("{RESTORE_REHEARSAL_RUN_SELECT} WHERE id = $1"))
        .bind(id)
        .fetch_optional(pool)
        .await
}

pub async fn restore_rehearsal_events(
    pool: &PgPool,
    id: Uuid,
) -> Result<Vec<RestoreRehearsalEventRecord>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, event_type, evidence, correlation_id, occurred_at
         FROM restore_rehearsal_events
         WHERE restore_rehearsal_id = $1 ORDER BY occurred_at, id",
    )
    .bind(id)
    .fetch_all(pool)
    .await
}

pub async fn restore_rehearsal_volumes(
    pool: &PgPool,
    id: Uuid,
) -> Result<Vec<RestoreRehearsalVolumeRecord>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{RESTORE_REHEARSAL_VOLUME_SELECT}
         WHERE restore_rehearsal_id = $1 ORDER BY volume_order"
    ))
    .bind(id)
    .fetch_all(pool)
    .await
}

pub async fn open_restore_rehearsal_media_request(
    pool: &PgPool,
    id: Uuid,
) -> Result<Option<RestoreRehearsalMediaRequestRecord>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{RESTORE_REHEARSAL_MEDIA_REQUEST_SELECT}
         WHERE restore_rehearsal_id = $1
           AND state IN ('pending', 'authorized', 'loaded')
         ORDER BY request_sequence DESC LIMIT 1"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await
}

pub async fn restore_rehearsal_media_requests(
    pool: &PgPool,
    id: Uuid,
) -> Result<Vec<RestoreRehearsalMediaRequestRecord>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{RESTORE_REHEARSAL_MEDIA_REQUEST_SELECT}
         WHERE restore_rehearsal_id = $1 ORDER BY request_sequence"
    ))
    .bind(id)
    .fetch_all(pool)
    .await
}

pub async fn restore_rehearsal_artifacts(
    pool: &PgPool,
    id: Uuid,
) -> Result<Vec<RestoreRehearsalArtifactRecord>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, artifact_kind, storage_ref, sha256, size_bytes, metadata, created_at
         FROM restore_rehearsal_artifacts
         WHERE restore_rehearsal_id = $1 ORDER BY created_at, id",
    )
    .bind(id)
    .fetch_all(pool)
    .await
}

pub async fn running_restore_rehearsal_paths(pool: &PgPool) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT expected_path FROM restore_rehearsals
         WHERE state = 'running' ORDER BY expected_path",
    )
    .fetch_all(pool)
    .await
}

async fn load_restore_rehearsal_origin(
    transaction: &mut Transaction<'_, Postgres>,
    recovery_point_id: Uuid,
) -> Result<Option<RestoreRehearsalOriginBinding>, sqlx::Error> {
    sqlx::query_as(
        "SELECT rp.id AS recovery_point_id, rp.run_id AS origin_job_run_id,
                data_run.id AS original_data_run_id, data_run.workflow_kind,
                data_run.drive_id AS origin_drive_id,
                data_run.source_snapshot_id, rp.representation, rp.level,
                rp.status AS recovery_status, rp.expires_at AS recovery_expires_at,
                rp.indefinite AS recovery_indefinite, rp.key_lineage_id,
                rp.format_version AS recovery_format_version, rp.manifest_digest,
                rp.coverage, job_run.state AS origin_job_state,
                job_run.engine_operation_id AS origin_engine_operation_id,
                data_run.state AS origin_data_state,
                data_run.engine_name, data_run.engine_version,
                data_run.adapter_version, data_run.format_version,
                profile.production_eligible, data_run.encryption_deviation_confirmed,
                data_run.source_mount_path, data_run.logical_root,
                artifact.id AS source_manifest_artifact_id,
                artifact.storage_ref AS source_manifest_storage_ref,
                artifact.sha256 AS source_manifest_sha256,
                artifact.metadata->>'manifest_digest' AS source_manifest_digest,
                artifact.size_bytes AS source_manifest_size_bytes
         FROM recovery_points rp
         JOIN job_runs job_run ON job_run.id = rp.run_id
         JOIN single_tape_data_runs data_run ON data_run.job_run_id = job_run.id
         JOIN single_tape_data_profiles profile ON profile.id = data_run.profile_id
         JOIN single_tape_data_artifacts artifact
           ON artifact.single_tape_data_run_id = data_run.id
          AND artifact.artifact_kind = 'source_manifest'
         WHERE rp.id = $1
         FOR UPDATE OF rp, job_run, data_run, profile, artifact",
    )
    .bind(recovery_point_id)
    .fetch_optional(&mut **transaction)
    .await
}

async fn load_restore_rehearsal_volumes(
    transaction: &mut Transaction<'_, Postgres>,
    recovery_point_id: Uuid,
) -> Result<Vec<RestoreRehearsalVolumeBinding>, sqlx::Error> {
    sqlx::query_as(
        "SELECT volume.volume_order, cartridge.id AS cartridge_id,
                volume.engine_record_id, volume.first_record, volume.last_record,
                volume.encoded_bytes, volume.finalized, cartridge.internal_label,
                cartridge.media_generation, cartridge.media_format,
                cartridge.on_tape_identity, cartridge.identity_status,
                cartridge.health_status, cartridge.reserved_by,
                cartridge.confirmed_location_id
         FROM volume_records volume
         JOIN cartridges cartridge ON cartridge.id = volume.cartridge_id
         WHERE volume.recovery_point_id = $1
         ORDER BY volume.volume_order
         FOR UPDATE OF volume, cartridge",
    )
    .bind(recovery_point_id)
    .fetch_all(&mut **transaction)
    .await
}

async fn restore_rehearsal_full_readback_passed(
    transaction: &mut Transaction<'_, Postgres>,
    recovery_point_id: Uuid,
    drive_id: Uuid,
    cartridge_ids: &[Uuid],
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS(
             SELECT 1 FROM verification_records
             WHERE recovery_point_id = $1 AND kind = 'full_readback'
               AND outcome = 'passed' AND finished_at IS NOT NULL
               AND drive_id = $2 AND media_ids = $3::uuid[]
         )",
    )
    .bind(recovery_point_id)
    .bind(drive_id)
    .bind(cartridge_ids)
    .fetch_one(&mut **transaction)
    .await
}

fn restore_rehearsal_manifest_binding_valid(origin: &RestoreRehearsalOriginBinding) -> bool {
    let Some(source_manifest_digest) = origin.source_manifest_digest.as_deref() else {
        return false;
    };
    if !valid_sha256(&origin.source_manifest_sha256) || !valid_sha256(source_manifest_digest) {
        return false;
    }
    match origin.workflow_kind.as_str() {
        // The legacy recovery exercise used the serialized artifact identity as
        // the recovery-point manifest identity.
        "recovery_exercise" => {
            origin.manifest_digest.as_deref() == Some(origin.source_manifest_sha256.as_str())
        }
        // Operational backups retain the normalized file-manifest digest as
        // the recovery-point identity and the artifact digest independently.
        "backup" => origin.manifest_digest.as_deref() == Some(source_manifest_digest),
        _ => false,
    }
}

fn restore_plan_recovery_point_id(plan: &RestorePlanRecord) -> Option<Uuid> {
    plan.selection
        .get("request")
        .and_then(|request| request.get("recovery_point_id"))
        .and_then(Value::as_str)
        .and_then(|value| Uuid::parse_str(value).ok())
}

fn restore_plan_scope(plan: &RestorePlanRecord) -> Result<Value, String> {
    let scope = plan
        .selection
        .get("request")
        .and_then(|request| request.get("restore_scope"))
        .ok_or_else(|| "the restore plan has no immutable restore scope".to_owned())?;
    validate_restore_scope(scope)?;
    Ok(scope.clone())
}

fn restore_scope_is_selected(scope: &Value) -> bool {
    scope.get("kind").and_then(Value::as_str) == Some("selected_paths")
}

fn validate_restore_scope(scope: &Value) -> Result<(), String> {
    let object = scope
        .as_object()
        .ok_or_else(|| "the restore plan scope is not an object".to_owned())?;
    match object.get("kind").and_then(Value::as_str) {
        Some("complete_point") => {
            if object
                .get("normalized_paths")
                .and_then(Value::as_array)
                .is_some_and(|paths| !paths.is_empty())
            {
                return Err("a complete-point restore scope cannot contain paths".to_owned());
            }
        }
        Some("selected_paths") => {
            let requested_paths = object
                .get("requested_paths")
                .and_then(Value::as_array)
                .ok_or_else(|| "the selected restore scope has no requested paths".to_owned())?;
            if requested_paths.is_empty()
                || requested_paths.len() > crate::data_path::MAX_RESTORE_SELECTION_PATHS
                || requested_paths.iter().any(|path| !path.is_string())
            {
                return Err(format!(
                    "the selected restore scope must contain 1 through {} requested paths",
                    crate::data_path::MAX_RESTORE_SELECTION_PATHS
                ));
            }
            let normalized_paths = object
                .get("normalized_paths")
                .and_then(Value::as_array)
                .ok_or_else(|| "the selected restore scope has no normalized paths".to_owned())?;
            if normalized_paths.is_empty() || normalized_paths.iter().any(|path| !path.is_string())
            {
                return Err("the selected restore scope has invalid normalized paths".to_owned());
            }
            // Hard-link closure can legitimately add more normalized roots
            // than the client request limit. The authenticated resolver and
            // one-megabyte scope bound remain authoritative for that expanded
            // set; the 256-path limit applies only to operator input.
            for field in [
                "manifest_digest",
                "selected_manifest_digest",
                "selection_hash",
            ] {
                if !object
                    .get(field)
                    .and_then(Value::as_str)
                    .is_some_and(valid_sha256)
                {
                    return Err(format!("the selected restore scope has an invalid {field}"));
                }
            }
        }
        _ => return Err("the restore plan scope kind is unsupported".to_owned()),
    }
    if serde_json::to_vec(scope).map_or(true, |bytes| bytes.len() > 1_048_576) {
        return Err("the immutable restore scope exceeds its storage bound".to_owned());
    }
    Ok(())
}

fn restore_rehearsal_destination(plan: &RestorePlanRecord) -> Result<String, String> {
    let path = plan
        .destination
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| "the restore plan has no destination path".to_owned())?;
    let normalized = normalize_single_tape_subpath(path)?;
    let destination_ready = plan.destination.get("approved").and_then(Value::as_bool) == Some(true)
        && plan
            .destination
            .get("is_new_destination")
            .and_then(Value::as_bool)
            == Some(true)
        && plan
            .destination
            .get("conflicts_found")
            .and_then(Value::as_u64)
            == Some(0)
        && plan.conflict_policy == "skip"
        && plan
            .destination
            .get("automatic_publication_requested")
            .and_then(Value::as_bool)
            != Some(true);
    if !destination_ready {
        return Err(
            "recovery rehearsal requires an approved, new, conflict-free, unpublished destination"
                .to_owned(),
        );
    }
    Ok(normalized)
}

fn restore_rehearsal_capacity(plan: &RestorePlanRecord) -> Result<(i64, i64, i64), String> {
    let estimated = plan
        .estimates
        .get("destination_required_bytes")
        .and_then(Value::as_u64)
        .ok_or_else(|| {
            "the restore plan lacks an asserted destination-capacity estimate".to_owned()
        })?;
    let available = plan
        .estimates
        .get("available_bytes")
        .and_then(Value::as_u64)
        .ok_or_else(|| {
            "the restore plan lacks an asserted available destination capacity".to_owned()
        })?;
    let reserve = plan
        .estimates
        .get("required_free_reserve_bytes")
        .and_then(Value::as_u64)
        .ok_or_else(|| "the restore plan lacks a required free-space reserve".to_owned())?;
    let needed = estimated
        .checked_add(reserve)
        .ok_or_else(|| "the restore capacity assertion overflowed".to_owned())?;
    if available < needed {
        return Err(
            "the asserted available destination capacity does not cover the estimate and reserve"
                .to_owned(),
        );
    }
    let estimated = i64::try_from(estimated)
        .map_err(|_| "the destination estimate exceeds the supported range".to_owned())?;
    let available = i64::try_from(available)
        .map_err(|_| "the available capacity exceeds the supported range".to_owned())?;
    let reserve = i64::try_from(reserve)
        .map_err(|_| "the free-space reserve exceeds the supported range".to_owned())?;
    Ok((estimated, available, reserve))
}

fn valid_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn restore_scope_expected_manifest_digest<'a>(
    scope: &'a Value,
    complete_manifest_digest: &'a str,
) -> Option<(&'static str, &'a str)> {
    match scope.get("kind").and_then(Value::as_str)? {
        "complete_point" => Some(("restore_test", complete_manifest_digest)),
        "selected_paths" => scope
            .get("selected_manifest_digest")
            .and_then(Value::as_str)
            .filter(|digest| valid_sha256(digest))
            .map(|digest| ("selective_restore_test", digest)),
        _ => None,
    }
}

fn parse_bacula_job_id(value: Option<&str>) -> Option<i64> {
    value?
        .strip_prefix("bacula-job:")?
        .parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
}

fn parse_bacula_engine_record(value: &str) -> Option<(i64, i64)> {
    let remainder = value.strip_prefix("bacula-media:")?;
    let (media, job) = remainder.split_once(":job:")?;
    let media = media.parse::<i64>().ok().filter(|id| *id > 0)?;
    let job = job.parse::<i64>().ok().filter(|id| *id > 0)?;
    Some((media, job))
}

#[allow(clippy::too_many_lines)]
pub async fn queue_restore_rehearsal(
    pool: &PgPool,
    restore_plan_id: Uuid,
    preview_hash: &str,
    drive_id: Uuid,
    requested_by_label: &str,
    attestations: &RestoreRehearsalAttestations,
) -> Result<QueueRestoreRehearsalResult, sqlx::Error> {
    let requested_by_label = requested_by_label.trim();
    if requested_by_label.is_empty()
        || requested_by_label.len() > 256
        || requested_by_label.chars().any(char::is_control)
        || !valid_sha256(preview_hash)
    {
        return Ok(QueueRestoreRehearsalResult::Blocked(
            "the operator label and exact lowercase preview hash are required".to_owned(),
        ));
    }
    let expected_confirmation = format!("RESTORE PLAN {restore_plan_id} TO ISOLATED DESTINATION");
    if attestations.confirmation != expected_confirmation
        || !attestations.tape_loaded_confirmed
        || !attestations.isolated_destination_confirmed
        || !attestations.attended_confirmed
    {
        return Ok(QueueRestoreRehearsalResult::Blocked(
            "the exact attended restore-plan confirmation and all operator attestations are required"
                .to_owned(),
        ));
    }

    let mut transaction = pool.begin().await?;
    let plan = sqlx::query_as::<_, RestorePlanRecord>(
        "SELECT id, selection, dependency_chain, required_media_ids,
                key_lineage_ids, destination, conflict_policy, blockers,
                estimates, preview_hash, created_at, expires_at
         FROM restore_plans WHERE id = $1 FOR UPDATE",
    )
    .bind(restore_plan_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(plan) = plan else {
        transaction.rollback().await?;
        return Ok(QueueRestoreRehearsalResult::NotFound);
    };
    let restore_scope = match restore_plan_scope(&plan) {
        Ok(scope) => scope,
        Err(reason) => {
            transaction.rollback().await?;
            return Ok(QueueRestoreRehearsalResult::Blocked(reason));
        }
    };
    let existing = sqlx::query_as::<_, RestoreRehearsalRunRecord>(&format!(
        "{RESTORE_REHEARSAL_RUN_SELECT}
         WHERE restore_plan_id = $1 AND state IN ('queued', 'running')
         FOR UPDATE"
    ))
    .bind(restore_plan_id)
    .fetch_optional(&mut *transaction)
    .await?;
    if let Some(existing) = existing {
        if existing.preview_hash == preview_hash && existing.drive_id == drive_id {
            transaction.commit().await?;
            return Ok(QueueRestoreRehearsalResult::Queued(Box::new(existing)));
        }
        transaction.rollback().await?;
        return Ok(QueueRestoreRehearsalResult::Blocked(
            "the restore plan already has active work with a different preview or drive".to_owned(),
        ));
    }
    let Some(recovery_point_id) = restore_plan_recovery_point_id(&plan) else {
        transaction.rollback().await?;
        return Ok(QueueRestoreRehearsalResult::Blocked(
            "the restore plan does not contain one valid recovery-point identity".to_owned(),
        ));
    };
    let destination_subpath = match restore_rehearsal_destination(&plan) {
        Ok(path) => path,
        Err(reason) => {
            transaction.rollback().await?;
            return Ok(QueueRestoreRehearsalResult::Blocked(reason));
        }
    };
    let (estimated_required_bytes, available_bytes, required_free_reserve_bytes) =
        match restore_rehearsal_capacity(&plan) {
            Ok(capacity) => capacity,
            Err(reason) => {
                transaction.rollback().await?;
                return Ok(QueueRestoreRehearsalResult::Blocked(reason));
            }
        };
    let plan_blocker = if plan.preview_hash != preview_hash {
        Some("the restore preview changed or the supplied preview hash is stale".to_owned())
    } else if plan.expires_at <= Utc::now() {
        Some("the restore readiness preview expired; generate and review a new plan".to_owned())
    } else if plan.selection.get("ready").and_then(Value::as_bool) != Some(true)
        || plan
            .selection
            .get("execution_supported")
            .and_then(Value::as_bool)
            != Some(true)
        || !plan.blockers.as_array().is_some_and(Vec::is_empty)
    {
        Some("the restore plan is not ready or still contains blockers".to_owned())
    } else if plan.dependency_chain != vec![recovery_point_id] {
        Some(
            "attended replay supports only one full recovery point without dependencies".to_owned(),
        )
    } else if !plan.key_lineage_ids.is_empty() {
        Some(
            "encrypted or key-dependent recovery points are outside the attended replay gate"
                .to_owned(),
        )
    } else if plan.required_media_ids.is_empty() {
        Some("attended replay requires at least one finalized cartridge".to_owned())
    } else {
        None
    };
    if let Some(reason) = plan_blocker {
        transaction.rollback().await?;
        return Ok(QueueRestoreRehearsalResult::Blocked(reason));
    }

    let origin = load_restore_rehearsal_origin(&mut transaction, recovery_point_id).await?;
    let volumes = load_restore_rehearsal_volumes(&mut transaction, recovery_point_id).await?;
    let drive = sqlx::query_as::<_, DriveRecord>(&format!(
        "{DRIVE_SELECT} WHERE d.id = $1 FOR UPDATE OF d"
    ))
    .bind(drive_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let (Some(origin), Some(volume), Some(drive)) = (origin, volumes.first(), drive) else {
        transaction.rollback().await?;
        return Ok(QueueRestoreRehearsalResult::NotFound);
    };
    let dependency_count = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM recovery_dependencies WHERE recovery_point_id = $1",
    )
    .bind(recovery_point_id)
    .fetch_one(&mut *transaction)
    .await?;
    let backup_job_id = parse_bacula_job_id(origin.origin_engine_operation_id.as_deref());
    let ordered_cartridge_ids = volumes
        .iter()
        .map(|volume| volume.cartridge_id)
        .collect::<Vec<_>>();
    let volume_count = i32::try_from(volumes.len()).unwrap_or(i32::MAX);
    let parsed_engine_records = volumes
        .iter()
        .map(|volume| parse_bacula_engine_record(&volume.engine_record_id))
        .collect::<Vec<_>>();
    let coverage_artifact_id = origin
        .coverage
        .get("source_manifest_artifact_id")
        .and_then(Value::as_i64);
    let mut every_volume_qualified = true;
    let mut every_volume_readable = true;
    for candidate in &volumes {
        every_volume_qualified &=
            single_tape_qualification_passed(&mut transaction, &drive, candidate.cartridge_id)
                .await?;
        every_volume_readable &= drive
            .generation
            .and_then(drive_generation)
            .zip(media_format(
                candidate.media_generation,
                candidate.media_format.as_deref(),
            ))
            .is_some_and(|(drive, media)| can_read(drive, media));
    }
    let full_readback_passed = restore_rehearsal_full_readback_passed(
        &mut transaction,
        recovery_point_id,
        drive.id,
        &ordered_cartridge_ids,
    )
    .await?;
    let volumes_contiguous = volumes
        .iter()
        .enumerate()
        .all(|(index, candidate)| i32::try_from(index + 1) == Ok(candidate.volume_order));
    let volumes_finalized = volumes.iter().all(|candidate| candidate.finalized);
    let volume_bindings_valid =
        volumes
            .iter()
            .zip(&parsed_engine_records)
            .all(|(candidate, record)| {
                candidate
                    .on_tape_identity
                    .as_deref()
                    .is_some_and(|identity| {
                        !identity.is_empty()
                            && identity.len() <= 127
                            && identity.bytes().all(|byte| {
                                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.')
                            })
                    })
                    && !candidate.first_record.is_empty()
                    && !candidate.internal_label.is_empty()
                    && candidate.internal_label.len() <= 128
                    && !candidate.internal_label.chars().any(char::is_control)
                    && record.is_some_and(|(_, job)| Some(job) == backup_job_id)
            });
    let volumes_physically_ready = volumes.iter().all(|candidate| {
        candidate.identity_status == "reconciled"
            && matches!(
                candidate.health_status.as_str(),
                "written_verified" | "healthy" | "verified"
            )
            && candidate.confirmed_location_id.is_some()
            && candidate.reserved_by.is_none()
    });

    let eligibility_blocker = if restore_scope_is_selected(&restore_scope) && volume_count != 1 {
        Some(
            "selected-path restore execution currently requires a single-volume recovery point"
                .to_owned(),
        )
    } else if origin.recovery_point_id != recovery_point_id
        || origin.representation != "file"
        || origin.level != "full"
        || origin.recovery_status != "verified"
        || origin.key_lineage_id.is_some()
    {
        Some("only a verified, unencrypted full file recovery point can be replayed".to_owned())
    } else if !origin.recovery_indefinite
        && origin
            .recovery_expires_at
            .is_none_or(|expires_at| expires_at <= Utc::now())
    {
        Some("the selected recovery point has expired and is not retained indefinitely".to_owned())
    } else if !matches!(
        origin.workflow_kind.as_str(),
        "recovery_exercise" | "backup"
    ) {
        Some(
            "the recovery point did not originate from a supported physical backup workflow"
                .to_owned(),
        )
    } else if origin.recovery_format_version != "bacula-community-15.0.3-lab-v1"
        || origin.format_version != "bacula-community-15.0.3-lab-v1"
        || origin.engine_name != "Bacula Community"
        || origin.engine_version != "15.0.3"
        || origin.adapter_version != "g0.2-lab-v1"
    {
        Some("the recovery point is not bound to the supported pinned Bacula format".to_owned())
    } else if origin.origin_job_state != "verified"
        || origin.origin_data_state != "passed"
        || origin.production_eligible
        || !origin.encryption_deviation_confirmed
    {
        Some("the originating physical backup is not a passed, verified run".to_owned())
    } else if dependency_count != 0 || volumes.is_empty() || !volumes_contiguous {
        Some(
            "the recovery point is not one dependency-free, contiguous ordered media set"
                .to_owned(),
        )
    } else if origin.workflow_kind == "recovery_exercise" && volumes.len() != 1 {
        Some("legacy G0.2 recovery exercises remain restricted to one volume".to_owned())
    } else if plan.required_media_ids != ordered_cartridge_ids {
        Some(
            "the plan's exact ordered cartridge set no longer matches the recovery point"
                .to_owned(),
        )
    } else if !volumes_finalized {
        Some("at least one required recovery-point volume is not finalized".to_owned())
    } else if backup_job_id.is_none() || !volume_bindings_valid {
        Some("a retained Bacula backup JobId or ordered media record binding is invalid".to_owned())
    } else if coverage_artifact_id != Some(origin.source_manifest_artifact_id)
        || !restore_rehearsal_manifest_binding_valid(&origin)
        || origin.source_manifest_size_bytes <= 0
    {
        Some("the retained source-manifest identity is incomplete or inconsistent".to_owned())
    } else if !restore_manifest_artifact_size_supported(origin.source_manifest_size_bytes) {
        Some(format!(
            "the retained source manifest is {} bytes; attended restore supports at most {} bytes",
            origin.source_manifest_size_bytes, RESTORE_MANIFEST_ARTIFACT_MAX_BYTES
        ))
    } else if !full_readback_passed {
        Some(
            "the exact ordered recovery-point media set lacks a completed physical full-readback verification"
                .to_owned(),
        )
    } else if drive.id != origin.origin_drive_id {
        Some(
            "this attended replay requires the exact drive used by the verified physical backup"
                .to_owned(),
        )
    } else if let Some(reason) = drive_motion_blocker(&drive) {
        Some(reason)
    } else if !every_volume_readable || !every_volume_qualified {
        Some("the exact drive and every ordered cartridge lack current read eligibility or passed qualification".to_owned())
    } else if !volumes_physically_ready {
        Some(
            "a cartridge identity, verified health, confirmed custody, or reservation is not ready"
                .to_owned(),
        )
    } else {
        None
    };
    if let Some(reason) = eligibility_blocker {
        transaction.rollback().await?;
        return Ok(QueueRestoreRehearsalResult::Blocked(reason));
    }

    let media_resource_ids = ordered_cartridge_ids
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    let busy = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(
             SELECT 1 FROM drive_operations
             WHERE drive_id = $1 AND state IN ('queued', 'running')
             UNION ALL
             SELECT 1 FROM qualification_runs
             WHERE (drive_id = $1 OR cartridge_id = ANY($2::uuid[]))
               AND state IN ('queued', 'running')
             UNION ALL
             SELECT 1 FROM single_tape_data_runs
             WHERE (drive_id = $1 OR cartridge_id = ANY($2::uuid[]))
               AND state IN ('queued', 'running')
             UNION ALL
             SELECT 1 FROM restore_rehearsals rehearsal
             LEFT JOIN restore_rehearsal_volumes restore_volume
               ON restore_volume.restore_rehearsal_id = rehearsal.id
              AND restore_volume.active
             WHERE (rehearsal.restore_plan_id = $3 OR rehearsal.drive_id = $1
                    OR restore_volume.cartridge_id = ANY($2::uuid[]))
               AND rehearsal.state IN ('queued', 'running')
             UNION ALL
             SELECT 1 FROM resource_leases
             WHERE ((resource_kind = 'drive' AND resource_id = $1::text)
                 OR (resource_kind = 'media' AND resource_id = ANY($4::text[])))
               AND released_at IS NULL AND expires_at > now()
         )",
    )
    .bind(drive_id)
    .bind(&ordered_cartridge_ids)
    .bind(restore_plan_id)
    .bind(&media_resource_ids)
    .fetch_one(&mut *transaction)
    .await?;
    if busy {
        transaction.rollback().await?;
        return Ok(QueueRestoreRehearsalResult::Blocked(
            "the restore plan, exact drive, or cartridge already has queued work or an active controller lease"
                .to_owned(),
        ));
    }

    let id = Uuid::now_v7();
    let job_id = Uuid::now_v7();
    let job_run_id = Uuid::now_v7();
    let correlation_id = Uuid::now_v7();
    let expected_path = drive
        .observed_path
        .as_deref()
        .expect("the drive gate requires an observed path");
    let expected_volume_label = volume
        .on_tape_identity
        .as_deref()
        .expect("the identity gate checked this");
    let backup_job_id = backup_job_id.expect("the backup JobId gate checked this");
    let expected_engine_media_id = parsed_engine_records[0]
        .expect("the engine record gate checked this")
        .0;
    let source_manifest_digest = origin
        .source_manifest_digest
        .as_deref()
        .expect("the manifest digest gate checked this");
    sqlx::query(
        "INSERT INTO jobs (id, external_id, kind, priority)
         VALUES ($1, $2, 'restore', 10)",
    )
    .bind(job_id)
    .bind(format!("restore-rehearsal-{id}"))
    .execute(&mut *transaction)
    .await?;
    sqlx::query(
        "INSERT INTO job_runs
            (id, job_id, attempt, state, correlation_id, source_snapshot_id)
         VALUES ($1, $2, 1, 'queued', $3, $4)",
    )
    .bind(job_run_id)
    .bind(job_id)
    .bind(correlation_id)
    .bind(origin.source_snapshot_id)
    .execute(&mut *transaction)
    .await?;
    sqlx::query(
        "INSERT INTO restore_rehearsals
            (id, restore_plan_id, job_id, job_run_id, recovery_point_id,
             original_data_run_id, drive_id, cartridge_id,
             expected_stable_id, expected_path, expected_vendor, expected_model,
             expected_serial, expected_wwn, expected_firmware,
             expected_volume_label, expected_media_generation, expected_media_format,
             expected_on_tape_identity, backup_job_id, expected_engine_media_id,
             expected_engine_record_id, source_manifest_artifact_id,
             source_manifest_storage_ref, source_manifest_sha256, source_manifest_digest,
             source_manifest_size_bytes, source_mount_path, logical_root,
             destination_subpath, estimated_required_bytes, available_bytes,
             required_free_reserve_bytes, engine_name, engine_version,
             adapter_version, format_version, preview_hash, restore_scope,
             workflow_kind, volume_count,
             requested_by_label, correlation_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10,
                 $11, $12, $13, $14, $15, $16, $17, $18, $19, $20,
                 $21, $22, $23, $24, $25, $26, $27, $28, $29, $30,
                 $31, $32, $33, $34, $35, $36, $37, $38, $39, $40,
                 $41, $42, $43)",
    )
    .bind(id)
    .bind(restore_plan_id)
    .bind(job_id)
    .bind(job_run_id)
    .bind(recovery_point_id)
    .bind(origin.original_data_run_id)
    .bind(drive_id)
    .bind(volume.cartridge_id)
    .bind(&drive.stable_id)
    .bind(expected_path)
    .bind(&drive.vendor)
    .bind(&drive.model)
    .bind(&drive.serial)
    .bind(&drive.wwn)
    .bind(&drive.firmware)
    .bind(expected_volume_label)
    .bind(volume.media_generation)
    .bind(&volume.media_format)
    .bind(expected_volume_label)
    .bind(backup_job_id)
    .bind(expected_engine_media_id)
    .bind(&volume.engine_record_id)
    .bind(origin.source_manifest_artifact_id)
    .bind(&origin.source_manifest_storage_ref)
    .bind(&origin.source_manifest_sha256)
    .bind(source_manifest_digest)
    .bind(origin.source_manifest_size_bytes)
    .bind(&origin.source_mount_path)
    .bind(&origin.logical_root)
    .bind(&destination_subpath)
    .bind(estimated_required_bytes)
    .bind(available_bytes)
    .bind(required_free_reserve_bytes)
    .bind(&origin.engine_name)
    .bind(&origin.engine_version)
    .bind(&origin.adapter_version)
    .bind(&origin.format_version)
    .bind(preview_hash)
    .bind(&restore_scope)
    .bind(&origin.workflow_kind)
    .bind(volume_count)
    .bind(requested_by_label)
    .bind(correlation_id)
    .execute(&mut *transaction)
    .await?;
    for (candidate, engine_record) in volumes.iter().zip(&parsed_engine_records) {
        let expected_on_tape_identity = candidate
            .on_tape_identity
            .as_deref()
            .expect("the identity gate checked this");
        let expected_engine_media_id = engine_record
            .expect("the engine record gate checked this")
            .0;
        sqlx::query(
            "INSERT INTO restore_rehearsal_volumes
                (restore_rehearsal_id, volume_order, cartridge_id,
                 expected_cartridge_label, expected_media_generation,
                 expected_media_format, expected_volume_label,
                 expected_on_tape_identity, expected_engine_media_id,
                 expected_engine_record_id, expected_first_record,
                 expected_last_record, expected_encoded_bytes)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $7, $8, $9, $10, $11, $12)",
        )
        .bind(id)
        .bind(candidate.volume_order)
        .bind(candidate.cartridge_id)
        .bind(&candidate.internal_label)
        .bind(candidate.media_generation)
        .bind(&candidate.media_format)
        .bind(expected_on_tape_identity)
        .bind(expected_engine_media_id)
        .bind(&candidate.engine_record_id)
        .bind(&candidate.first_record)
        .bind(&candidate.last_record)
        .bind(candidate.encoded_bytes)
        .execute(&mut *transaction)
        .await?;
    }
    let reservation = format!("restore_rehearsal:{id}");
    let reserved = sqlx::query(
        "UPDATE cartridges SET reserved_by = $1, updated_at = now()
         WHERE id = ANY($2::uuid[]) AND reserved_by IS NULL",
    )
    .bind(&reservation)
    .bind(&ordered_cartridge_ids)
    .execute(&mut *transaction)
    .await?;
    if reserved.rows_affected() != u64::try_from(volumes.len()).unwrap_or(u64::MAX) {
        transaction.rollback().await?;
        return Ok(QueueRestoreRehearsalResult::Blocked(
            "one or more ordered restore cartridges became reserved while the run was queued"
                .to_owned(),
        ));
    }
    append_job_transition(
        &mut transaction,
        job_run_id,
        None,
        "queued",
        "attended read-only recovery rehearsal queued",
        json!({"restore_rehearsal_id": id, "restore_plan_id": restore_plan_id,
               "recovery_point_id": recovery_point_id, "production_eligible": false}),
        correlation_id,
    )
    .await?;
    append_restore_rehearsal_event_in_transaction(
        &mut transaction,
        id,
        correlation_id,
        "queued",
        json!({
            "job_run_id": job_run_id,
            "origin_job_run_id": origin.origin_job_run_id,
            "restore_plan_id": restore_plan_id,
            "preview_hash": preview_hash,
            "recovery_point_id": recovery_point_id,
            "drive_id": drive_id,
            "stable_id": drive.stable_id,
            "cartridge_id": volume.cartridge_id,
            "cartridge_label": volume.internal_label,
            "ordered_cartridge_ids": ordered_cartridge_ids,
            "volume_count": volume_count,
            "bacula_backup_job_id": backup_job_id,
            "bacula_media_id": expected_engine_media_id,
            "destination_subpath": destination_subpath,
            "estimated_required_bytes": estimated_required_bytes,
            "available_bytes": available_bytes,
            "required_free_reserve_bytes": required_free_reserve_bytes,
            "restore_scope": restore_scope,
            "operator_attestations": {
                "confirmation": attestations.confirmation,
                "tape_loaded_confirmed": attestations.tape_loaded_confirmed,
                "isolated_destination_confirmed": attestations.isolated_destination_confirmed,
                "attended_confirmed": attestations.attended_confirmed,
                "assertion_only": true,
                "safety_authority": false
            },
            "origin_workflow_kind": origin.workflow_kind,
            "scope": "attended ordered-volume manifest-bound recovery replay",
            "production_eligible": false
        }),
        requested_by_label,
    )
    .await?;
    let run = sqlx::query_as(&format!("{RESTORE_REHEARSAL_RUN_SELECT} WHERE id = $1"))
        .bind(id)
        .fetch_one(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(QueueRestoreRehearsalResult::Queued(Box::new(run)))
}

#[allow(clippy::too_many_arguments)]
async fn append_restore_rehearsal_event_in_transaction(
    transaction: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    correlation_id: Uuid,
    event_type: &str,
    evidence: Value,
    actor_label: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO restore_rehearsal_events
            (restore_rehearsal_id, event_type, evidence, correlation_id)
         VALUES ($1, $2, $3, $4)",
    )
    .bind(run_id)
    .bind(event_type)
    .bind(&evidence)
    .bind(correlation_id)
    .execute(&mut **transaction)
    .await?;
    sqlx::query(
        "INSERT INTO audit_events
            (id, actor_label, action, object_type, object_id,
             requested, result, correlation_id)
         VALUES ($1, $2, $3, 'restore_rehearsal', $4, $5, $6, $7)",
    )
    .bind(Uuid::now_v7())
    .bind(actor_label)
    .bind(format!("restore_rehearsal.{event_type}"))
    .bind(run_id.to_string())
    .bind(evidence)
    .bind(event_type)
    .bind(correlation_id)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

async fn lock_valid_restore_rehearsal_claim(
    transaction: &mut Transaction<'_, Postgres>,
    claim: &ClaimedRestoreRehearsalRun,
) -> Result<bool, sqlx::Error> {
    let locked = sqlx::query_scalar::<_, Uuid>(
        "SELECT rehearsal.id
         FROM restore_rehearsals rehearsal
         JOIN resource_leases drive_lease ON drive_lease.id = rehearsal.drive_lease_id
         WHERE rehearsal.id = $1 AND rehearsal.state = 'running'
           AND rehearsal.drive_lease_id = $2 AND rehearsal.drive_fencing_token = $3
           AND drive_lease.owner_id = $4 AND drive_lease.fencing_token = $3
           AND drive_lease.released_at IS NULL AND drive_lease.expires_at > now()
         FOR UPDATE OF rehearsal, drive_lease",
    )
    .bind(claim.run.id)
    .bind(claim.drive_lease_id)
    .bind(claim.drive_fencing_token)
    .bind(claim.worker_id)
    .fetch_optional(&mut **transaction)
    .await?;
    Ok(locked.is_some())
}

async fn restore_rehearsal_cancel_pending_in_transaction(
    transaction: &mut Transaction<'_, Postgres>,
    restore_rehearsal_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT cancel_requested_at IS NOT NULL
         FROM restore_rehearsals WHERE id = $1",
    )
    .bind(restore_rehearsal_id)
    .fetch_one(&mut **transaction)
    .await
}

async fn release_restore_rehearsal_resources(
    transaction: &mut Transaction<'_, Postgres>,
    run: &RestoreRehearsalRunRecord,
) -> Result<(), sqlx::Error> {
    if let Some(lease_id) = run.drive_lease_id {
        sqlx::query(
            "UPDATE resource_leases SET released_at = now()
             WHERE id = $1 AND released_at IS NULL",
        )
        .bind(lease_id)
        .execute(&mut **transaction)
        .await?;
    }
    if let Some(lease_id) = run.media_lease_id {
        sqlx::query(
            "UPDATE resource_leases SET released_at = now()
             WHERE id = $1 AND released_at IS NULL",
        )
        .bind(lease_id)
        .execute(&mut **transaction)
        .await?;
    }
    sqlx::query(
        "UPDATE resource_leases SET released_at = now()
         WHERE id IN (
             SELECT media_lease_id FROM restore_rehearsal_volumes
             WHERE restore_rehearsal_id = $1 AND media_lease_id IS NOT NULL
         ) AND released_at IS NULL",
    )
    .bind(run.id)
    .execute(&mut **transaction)
    .await?;
    sqlx::query(
        "UPDATE cartridges SET reserved_by = NULL, updated_at = now()
         WHERE id IN (
             SELECT cartridge_id FROM restore_rehearsal_volumes
             WHERE restore_rehearsal_id = $1
         ) AND reserved_by = $2",
    )
    .bind(run.id)
    .bind(format!("restore_rehearsal:{}", run.id))
    .execute(&mut **transaction)
    .await?;
    sqlx::query(
        "UPDATE restore_rehearsal_media_requests
         SET state = 'cancelled', completed_at = NULL
         WHERE restore_rehearsal_id = $1
           AND state IN ('pending', 'authorized', 'loaded')",
    )
    .bind(run.id)
    .execute(&mut **transaction)
    .await?;
    sqlx::query(
        "UPDATE restore_rehearsal_volumes
         SET active = false,
             state = CASE WHEN state = 'completed' THEN state ELSE 'cancelled' END,
             updated_at = now()
         WHERE restore_rehearsal_id = $1 AND active",
    )
    .bind(run.id)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

async fn block_restore_rehearsal_in_transaction(
    transaction: &mut Transaction<'_, Postgres>,
    run: &RestoreRehearsalRunRecord,
    reason: &str,
) -> Result<(), sqlx::Error> {
    let result = json!({
        "detail": reason,
        "tape_command_dispatched": false,
        "restore_test_passed": false,
        "production_eligible": false
    });
    let updated = sqlx::query(
        "UPDATE restore_rehearsals
         SET state = 'blocked', phase = 'blocked', result = $1,
             started_at = now(), finished_at = now()
         WHERE id = $2 AND state = 'queued'",
    )
    .bind(&result)
    .bind(run.id)
    .execute(&mut **transaction)
    .await?;
    if updated.rows_affected() != 1 {
        return Ok(());
    }
    sqlx::query(
        "UPDATE job_runs
         SET state = 'blocked', failure_class = 'restore_rehearsal_precondition',
             failure_detail = $1, started_at = now(), finished_at = now()
         WHERE id = $2 AND state = 'queued'",
    )
    .bind(&result)
    .bind(run.job_run_id)
    .execute(&mut **transaction)
    .await?;
    append_job_transition(
        transaction,
        run.job_run_id,
        Some("queued"),
        "blocked",
        "recovery rehearsal was blocked before any tape read",
        result.clone(),
        run.correlation_id,
    )
    .await?;
    append_restore_rehearsal_event_in_transaction(
        transaction,
        run.id,
        run.correlation_id,
        "blocked",
        result,
        "tapescale-worker",
    )
    .await?;
    release_restore_rehearsal_resources(transaction, run).await
}

#[allow(clippy::too_many_lines)]
pub async fn claim_next_restore_rehearsal_run(
    pool: &PgPool,
    worker_id: Uuid,
) -> Result<ClaimRestoreRehearsalRunResult, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let run = sqlx::query_as::<_, RestoreRehearsalRunRecord>(&format!(
        "{RESTORE_REHEARSAL_RUN_SELECT}
         WHERE state = 'queued' ORDER BY created_at
         FOR UPDATE SKIP LOCKED LIMIT 1"
    ))
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(run) = run else {
        transaction.rollback().await?;
        return Ok(ClaimRestoreRehearsalRunResult::Empty);
    };
    let plan = sqlx::query_as::<_, RestorePlanRecord>(
        "SELECT id, selection, dependency_chain, required_media_ids,
                key_lineage_ids, destination, conflict_policy, blockers,
                estimates, preview_hash, created_at, expires_at
         FROM restore_plans WHERE id = $1 FOR UPDATE",
    )
    .bind(run.restore_plan_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let origin = load_restore_rehearsal_origin(&mut transaction, run.recovery_point_id).await?;
    let volumes = load_restore_rehearsal_volumes(&mut transaction, run.recovery_point_id).await?;
    let restore_volumes = sqlx::query_as::<_, RestoreRehearsalVolumeRecord>(&format!(
        "{RESTORE_REHEARSAL_VOLUME_SELECT}
         WHERE restore_rehearsal_id = $1 ORDER BY volume_order FOR UPDATE"
    ))
    .bind(run.id)
    .fetch_all(&mut *transaction)
    .await?;
    let drive = sqlx::query_as::<_, DriveRecord>(&format!(
        "{DRIVE_SELECT} WHERE d.id = $1 FOR UPDATE OF d"
    ))
    .bind(run.drive_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let (Some(plan), Some(origin), Some(volume), Some(restore_volume), Some(drive)) = (
        plan,
        origin,
        volumes.first(),
        restore_volumes.first(),
        drive,
    ) else {
        let reason =
            "a bound restore plan, recovery point, drive, or cartridge no longer exists".to_owned();
        block_restore_rehearsal_in_transaction(&mut transaction, &run, &reason).await?;
        transaction.commit().await?;
        return Ok(ClaimRestoreRehearsalRunResult::Blocked { id: run.id, reason });
    };

    let destination = restore_rehearsal_destination(&plan);
    let capacity = restore_rehearsal_capacity(&plan);
    let backup_job_id = parse_bacula_job_id(origin.origin_engine_operation_id.as_deref());
    let expected_reservation = format!("restore_rehearsal:{}", run.id);
    let ordered_cartridge_ids = volumes
        .iter()
        .map(|volume| volume.cartridge_id)
        .collect::<Vec<_>>();
    let parsed_engine_records = volumes
        .iter()
        .map(|volume| parse_bacula_engine_record(&volume.engine_record_id))
        .collect::<Vec<_>>();
    let mut every_volume_qualified = true;
    let mut every_volume_readable = true;
    for candidate in &volumes {
        every_volume_qualified &=
            single_tape_qualification_passed(&mut transaction, &drive, candidate.cartridge_id)
                .await?;
        every_volume_readable &= drive
            .generation
            .and_then(drive_generation)
            .zip(media_format(
                candidate.media_generation,
                candidate.media_format.as_deref(),
            ))
            .is_some_and(|(drive, media)| can_read(drive, media));
    }
    let full_readback_passed = restore_rehearsal_full_readback_passed(
        &mut transaction,
        run.recovery_point_id,
        run.drive_id,
        &ordered_cartridge_ids,
    )
    .await?;
    let dependency_count = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM recovery_dependencies WHERE recovery_point_id = $1",
    )
    .bind(run.recovery_point_id)
    .fetch_one(&mut *transaction)
    .await?;
    let volume_count = i32::try_from(volumes.len()).unwrap_or(i32::MAX);
    let conflicts = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(
             SELECT 1 FROM drive_operations
             WHERE drive_id = $1 AND state IN ('queued', 'running')
             UNION ALL
             SELECT 1 FROM qualification_runs
             WHERE (drive_id = $1 OR cartridge_id = ANY($2::uuid[]))
               AND state IN ('queued', 'running')
             UNION ALL
             SELECT 1 FROM single_tape_data_runs
             WHERE (drive_id = $1 OR cartridge_id = ANY($2::uuid[]))
               AND state IN ('queued', 'running')
             UNION ALL
             SELECT 1 FROM restore_rehearsals rehearsal
             LEFT JOIN restore_rehearsal_volumes restore_volume
               ON restore_volume.restore_rehearsal_id = rehearsal.id
              AND restore_volume.active
             WHERE rehearsal.id <> $3
               AND (rehearsal.drive_id = $1
                    OR restore_volume.cartridge_id = ANY($2::uuid[]))
               AND rehearsal.state IN ('queued', 'running')
         )",
    )
    .bind(run.drive_id)
    .bind(&ordered_cartridge_ids)
    .bind(run.id)
    .fetch_one(&mut *transaction)
    .await?;
    let coverage_artifact_id = origin
        .coverage
        .get("source_manifest_artifact_id")
        .and_then(Value::as_i64);
    let source_volumes_valid = volumes.iter().enumerate().all(|(index, candidate)| {
        i32::try_from(index + 1) == Ok(candidate.volume_order)
            && candidate.finalized
            && candidate.on_tape_identity.as_deref().is_some_and(|value| {
                !value.is_empty()
                    && value.len() <= 127
                    && value.bytes().all(|byte| {
                        byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.')
                    })
            })
            && !candidate.first_record.is_empty()
            && candidate.identity_status == "reconciled"
            && matches!(
                candidate.health_status.as_str(),
                "written_verified" | "healthy" | "verified"
            )
            && candidate.confirmed_location_id.is_some()
            && candidate.reserved_by.as_deref() == Some(expected_reservation.as_str())
    });
    let current_restore_scope = restore_plan_scope(&plan);
    let ledger_matches_source = restore_volumes.len() == volumes.len()
        && volumes
            .iter()
            .zip(&restore_volumes)
            .zip(&parsed_engine_records)
            .all(|((source, snapshot), record)| {
                snapshot.restore_rehearsal_id == run.id
                    && snapshot.volume_order == source.volume_order
                    && snapshot.cartridge_id == source.cartridge_id
                    && snapshot.expected_cartridge_label == source.internal_label
                    && snapshot.expected_media_generation == source.media_generation
                    && snapshot.expected_media_format == source.media_format
                    && source.on_tape_identity.as_deref()
                        == Some(snapshot.expected_volume_label.as_str())
                    && snapshot.expected_on_tape_identity == snapshot.expected_volume_label
                    && record.is_some_and(|(media, job)| {
                        media == snapshot.expected_engine_media_id && Some(job) == backup_job_id
                    })
                    && snapshot.expected_engine_record_id == source.engine_record_id
                    && snapshot.expected_first_record == source.first_record
                    && snapshot.expected_last_record == source.last_record
                    && snapshot.expected_encoded_bytes == source.encoded_bytes
                    && snapshot.state == "reserved"
                    && snapshot.active
                    && snapshot.media_lease_id.is_none()
                    && snapshot.media_fencing_token.is_none()
            });
    let blocker = if restore_scope_is_selected(&run.restore_scope) && volume_count != 1 {
        Some(
            "selected-path restore execution currently requires a single-volume recovery point"
                .to_owned(),
        )
    } else if run.cancel_requested_at.is_some() {
        Some("the recovery rehearsal was cancelled before worker dispatch".to_owned())
    } else if plan.preview_hash != run.preview_hash
        || plan.expires_at <= Utc::now()
        || plan.selection.get("ready").and_then(Value::as_bool) != Some(true)
        || plan
            .selection
            .get("execution_supported")
            .and_then(Value::as_bool)
            != Some(true)
        || !plan.blockers.as_array().is_some_and(Vec::is_empty)
        || current_restore_scope.as_ref() != Ok(&run.restore_scope)
    {
        Some("the restore plan expired, changed, or is no longer ready".to_owned())
    } else if plan.dependency_chain != vec![run.recovery_point_id]
        || plan.required_media_ids != ordered_cartridge_ids
        || !plan.key_lineage_ids.is_empty()
    {
        Some(
            "the plan no longer describes the exact dependency-free ordered cartridge set"
                .to_owned(),
        )
    } else if destination.as_deref() != Ok(run.destination_subpath.as_str())
        || capacity
            != Ok((
                run.estimated_required_bytes,
                run.available_bytes,
                run.required_free_reserve_bytes,
            ))
    {
        Some("the approved destination or capacity assertions changed after queuing".to_owned())
    } else if origin.original_data_run_id != run.original_data_run_id
        || origin.origin_drive_id != run.drive_id
        || origin.workflow_kind != run.workflow_kind
        || !matches!(
            origin.workflow_kind.as_str(),
            "recovery_exercise" | "backup"
        )
        || origin.representation != "file"
        || origin.level != "full"
        || origin.recovery_status != "verified"
        || origin.key_lineage_id.is_some()
        || origin.origin_job_state != "verified"
        || origin.origin_data_state != "passed"
        || origin.production_eligible
        || !origin.encryption_deviation_confirmed
    {
        Some(
            "the originating full-file physical-backup evidence changed or is no longer valid"
                .to_owned(),
        )
    } else if !origin.recovery_indefinite
        && origin
            .recovery_expires_at
            .is_none_or(|expires_at| expires_at <= Utc::now())
    {
        Some("the selected recovery point expired before worker dispatch".to_owned())
    } else if origin.engine_name != run.engine_name
        || origin.engine_version != run.engine_version
        || origin.adapter_version != run.adapter_version
        || origin.format_version != run.format_version
        || origin.recovery_format_version != run.format_version
        || origin.source_mount_path != run.source_mount_path
        || origin.logical_root != run.logical_root
    {
        Some("the pinned engine, format, or source identity changed after queuing".to_owned())
    } else if coverage_artifact_id != Some(run.source_manifest_artifact_id)
        || origin.source_manifest_artifact_id != run.source_manifest_artifact_id
        || origin.source_manifest_storage_ref != run.source_manifest_storage_ref
        || origin.source_manifest_sha256 != run.source_manifest_sha256
        || origin.source_manifest_digest.as_deref() != Some(run.source_manifest_digest.as_str())
        || origin.source_manifest_size_bytes != run.source_manifest_size_bytes
        || !restore_rehearsal_manifest_binding_valid(&origin)
        || !valid_sha256(&run.source_manifest_sha256)
        || !valid_sha256(&run.source_manifest_digest)
    {
        Some("the retained source-manifest binding changed or is incomplete".to_owned())
    } else if !restore_manifest_artifact_size_supported(run.source_manifest_size_bytes) {
        Some(format!(
            "the retained source manifest is {} bytes; attended restore supports at most {} bytes",
            run.source_manifest_size_bytes, RESTORE_MANIFEST_ARTIFACT_MAX_BYTES
        ))
    } else if dependency_count != 0
        || volume_count != run.volume_count
        || volume_count <= 0
        || (origin.workflow_kind == "recovery_exercise" && volume_count != 1)
        || !full_readback_passed
    {
        Some(
            "the recovery point no longer has its exact dependency-free, fully read-back ordered media set"
                .to_owned(),
        )
    } else if backup_job_id != Some(run.backup_job_id)
        || parsed_engine_records.first().copied().flatten()
            != Some((run.expected_engine_media_id, run.backup_job_id))
        || volume.engine_record_id != run.expected_engine_record_id
    {
        Some("the retained Bacula job, media, or record binding changed".to_owned())
    } else if volume.cartridge_id != run.cartridge_id
        || restore_volume.cartridge_id != run.cartridge_id
        || volume.on_tape_identity.as_deref() != Some(run.expected_volume_label.as_str())
        || !source_volumes_valid
        || !ledger_matches_source
    {
        Some(
            "an ordered cartridge snapshot, identity, health, custody, or reservation changed"
                .to_owned(),
        )
    } else if drive.stable_id != run.expected_stable_id
        || drive.observed_path.as_deref() != Some(run.expected_path.as_str())
        || drive.vendor != run.expected_vendor
        || drive.model != run.expected_model
        || drive.serial != run.expected_serial
        || drive.wwn != run.expected_wwn
        || drive.firmware != run.expected_firmware
    {
        Some("the exact drive identity, path, or firmware changed after queuing".to_owned())
    } else if let Some(reason) = drive_motion_blocker(&drive) {
        Some(reason)
    } else if !every_volume_readable || !every_volume_qualified {
        Some(
            "the exact drive and every ordered cartridge are no longer read-eligible and qualified"
                .to_owned(),
        )
    } else if conflicts {
        Some("another tape operation conflicts with the queued recovery rehearsal".to_owned())
    } else {
        None
    };
    if let Some(reason) = blocker {
        block_restore_rehearsal_in_transaction(&mut transaction, &run, &reason).await?;
        transaction.commit().await?;
        return Ok(ClaimRestoreRehearsalRunResult::Blocked { id: run.id, reason });
    }

    sqlx::query(
        "UPDATE resource_leases SET released_at = now()
         WHERE ((resource_kind = 'drive' AND resource_id = $1::text)
             OR (resource_kind = 'media' AND resource_id = $2::text))
           AND released_at IS NULL AND expires_at <= now()",
    )
    .bind(run.drive_id)
    .bind(run.cartridge_id)
    .execute(&mut *transaction)
    .await?;
    let drive_lease_id = Uuid::now_v7();
    let drive_fencing_token = sqlx::query_scalar::<_, i64>(
        "INSERT INTO resource_leases
            (id, resource_kind, resource_id, owner_id, fencing_token, expires_at)
         VALUES ($1, 'drive', $2::text, $3, nextval('resource_fencing_token_seq'),
                 now() + interval '30 minutes')
         ON CONFLICT DO NOTHING RETURNING fencing_token",
    )
    .bind(drive_lease_id)
    .bind(run.drive_id)
    .bind(worker_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(drive_fencing_token) = drive_fencing_token else {
        transaction.rollback().await?;
        return Ok(ClaimRestoreRehearsalRunResult::Empty);
    };
    let media_lease_id = Uuid::now_v7();
    let media_fencing_token = sqlx::query_scalar::<_, i64>(
        "INSERT INTO resource_leases
            (id, resource_kind, resource_id, owner_id, fencing_token, expires_at)
         VALUES ($1, 'media', $2::text, $3, nextval('resource_fencing_token_seq'),
                 now() + interval '30 minutes')
         ON CONFLICT DO NOTHING RETURNING fencing_token",
    )
    .bind(media_lease_id)
    .bind(run.cartridge_id)
    .bind(worker_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(media_fencing_token) = media_fencing_token else {
        transaction.rollback().await?;
        return Ok(ClaimRestoreRehearsalRunResult::Empty);
    };
    let loaded = sqlx::query(
        "UPDATE restore_rehearsal_volumes
         SET state = 'loaded', media_lease_id = $1, media_fencing_token = $2,
             loaded_at = now(), updated_at = now()
         WHERE id = $3 AND restore_rehearsal_id = $4 AND volume_order = 1
           AND state = 'reserved' AND active
           AND media_lease_id IS NULL AND media_fencing_token IS NULL",
    )
    .bind(media_lease_id)
    .bind(media_fencing_token)
    .bind(restore_volume.id)
    .bind(run.id)
    .execute(&mut *transaction)
    .await?;
    if loaded.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(ClaimRestoreRehearsalRunResult::Empty);
    }
    sqlx::query(
        "UPDATE restore_rehearsals
         SET state = 'running', phase = 'preparing',
             drive_lease_id = $1, drive_fencing_token = $2,
             media_lease_id = $3, media_fencing_token = $4,
             attempt = attempt + 1, started_at = now()
         WHERE id = $5 AND state = 'queued'",
    )
    .bind(drive_lease_id)
    .bind(drive_fencing_token)
    .bind(media_lease_id)
    .bind(media_fencing_token)
    .bind(run.id)
    .execute(&mut *transaction)
    .await?;
    sqlx::query(
        "UPDATE job_runs SET state = 'preparing', started_at = now()
         WHERE id = $1 AND state = 'queued'",
    )
    .bind(run.job_run_id)
    .execute(&mut *transaction)
    .await?;
    let lease_evidence = json!({
        "drive_lease_id": drive_lease_id,
        "drive_fencing_token": drive_fencing_token,
        "media_lease_id": media_lease_id,
        "media_fencing_token": media_fencing_token,
        "volume_order": 1,
        "volume_count": run.volume_count,
        "read_only_rehearsal": true,
        "production_eligible": false
    });
    append_job_transition(
        &mut transaction,
        run.job_run_id,
        Some("queued"),
        "preparing",
        "worker claimed the fenced read-only recovery rehearsal",
        lease_evidence.clone(),
        run.correlation_id,
    )
    .await?;
    append_restore_rehearsal_event_in_transaction(
        &mut transaction,
        run.id,
        run.correlation_id,
        "started",
        lease_evidence,
        "tapescale-worker",
    )
    .await?;
    let run = sqlx::query_as(&format!("{RESTORE_REHEARSAL_RUN_SELECT} WHERE id = $1"))
        .bind(run.id)
        .fetch_one(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(ClaimRestoreRehearsalRunResult::Claimed(Box::new(
        ClaimedRestoreRehearsalRun {
            run,
            drive_lease_id,
            drive_fencing_token,
            media_lease_id,
            media_fencing_token,
            worker_id,
        },
    )))
}

pub async fn renew_restore_rehearsal_run_leases(
    pool: &PgPool,
    claim: &ClaimedRestoreRehearsalRun,
) -> Result<bool, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    if !lock_valid_restore_rehearsal_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let drive = sqlx::query(
        "UPDATE resource_leases SET expires_at = now() + interval '30 minutes'
         WHERE id = $1 AND owner_id = $2 AND fencing_token = $3
           AND released_at IS NULL AND expires_at > now()",
    )
    .bind(claim.drive_lease_id)
    .bind(claim.worker_id)
    .bind(claim.drive_fencing_token)
    .execute(&mut *transaction)
    .await?;
    let loaded_media = sqlx::query_as::<_, (Uuid, i64)>(
        "SELECT media_lease_id, media_fencing_token
         FROM restore_rehearsal_volumes
         WHERE restore_rehearsal_id = $1 AND active AND state = 'loaded'
         ORDER BY volume_order FOR UPDATE",
    )
    .bind(claim.run.id)
    .fetch_all(&mut *transaction)
    .await?;
    if loaded_media.len() > 1 {
        transaction.rollback().await?;
        return Ok(false);
    }
    let media_renewed = if let Some((lease_id, fencing_token)) = loaded_media.first().copied() {
        sqlx::query(
            "UPDATE resource_leases SET expires_at = now() + interval '30 minutes'
             WHERE id = $1 AND owner_id = $2 AND fencing_token = $3
               AND released_at IS NULL AND expires_at > now()",
        )
        .bind(lease_id)
        .bind(claim.worker_id)
        .bind(fencing_token)
        .execute(&mut *transaction)
        .await?
        .rows_affected()
            == 1
    } else {
        true
    };
    if drive.rows_affected() != 1 || !media_renewed {
        transaction.rollback().await?;
        return Ok(false);
    }
    transaction.commit().await?;
    Ok(true)
}

/// Replace the latest live I/O snapshot for an actively fenced Restore run.
///
/// This operational sample is deliberately excluded from the append-only event and audit
/// ledgers. Phase and terminal transitions remove or replace it so a rate is never retained as
/// recovery evidence or displayed outside the engine operation that produced it.
pub async fn record_restore_rehearsal_live_io(
    pool: &PgPool,
    claim: &ClaimedRestoreRehearsalRun,
    sample: &SingleTapeLiveIoSample,
) -> Result<bool, sqlx::Error> {
    if sample.phase != SingleTapeLiveIoPhase::Restore
        || sample.engine_job_id == 0
        || sample.files_total.is_none()
        || !matches!(
            sample.progress_basis,
            "bacula_job_files_over_backup_job_files"
                | "bacula_job_files_over_selected_manifest_entries"
        )
        || sample
            .archive_entries_per_second
            .is_some_and(|rate| !rate.is_finite() || rate < 0.0)
        || !(5..=300).contains(&sample.stale_after_seconds)
        || sample.pipeline_basis != "bacula_job_bytes_delta"
        || sample
            .tape_basis
            .is_some_and(|basis| basis != "linux_scsi_tape_sysfs_counter_delta")
        || sample.tape_counters_available
            != (sample.tape_read_counter_available || sample.tape_write_counter_available)
        || (sample.tape_counters_available != sample.tape_basis.is_some())
        || sample
            .file_daemon_basis
            .is_some_and(|basis| basis != "bacula_file_daemon_read_bytes_delta")
        || sample.file_daemon_basis.is_some() != sample.file_daemon_read_bytes_processed.is_some()
        || sample.file_daemon_read_bytes_per_second.is_some()
            && sample.file_daemon_read_bytes_processed.is_none()
        || sample
            .current_file
            .as_deref()
            .is_some_and(|value| !valid_live_current_file(value))
        || sample.spool_bytes.is_some()
        || sample.spool_capacity_bytes.is_some()
        || sample.spool_target_bytes.is_some()
        || sample.spool_file_count.is_some()
        || sample.spool_fill_bytes_per_second.is_some()
        || sample.spool_drain_bytes_per_second.is_some()
        || sample.spool_basis.is_some()
    {
        return Ok(false);
    }

    let mut transaction = pool.begin().await?;
    if !lock_valid_restore_rehearsal_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let (phase, current_result) = sqlx::query_as::<_, (String, Value)>(
        "SELECT phase, result FROM restore_rehearsals WHERE id = $1 FOR UPDATE",
    )
    .bind(claim.run.id)
    .fetch_one(&mut *transaction)
    .await?;
    if phase != "restoring" {
        transaction.rollback().await?;
        return Ok(false);
    }
    let sample = match monotonic_single_tape_live_sample(&current_result, sample) {
        Some(sample) => sample,
        None => {
            transaction.rollback().await?;
            return Ok(false);
        }
    };
    let progress = SingleTapeTransferProgress::from(&sample);
    let updated = sqlx::query(
        "UPDATE restore_rehearsals
            SET result = jsonb_set(
                jsonb_set(result, '{live_io}', $1::jsonb, true),
                '{transfer_progress}', $2::jsonb, true)
          WHERE id = $3 AND state = 'running' AND phase = 'restoring'",
    )
    .bind(json!(sample))
    .bind(json!(progress))
    .bind(claim.run.id)
    .execute(&mut *transaction)
    .await?;
    if updated.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(false);
    }
    transaction.commit().await?;
    Ok(true)
}

pub async fn ensure_restore_rehearsal_media_request(
    pool: &PgPool,
    claim: &ClaimedRestoreRehearsalRun,
    next_volume_order: i32,
) -> Result<RestoreRehearsalMediaRequestResult, sqlx::Error> {
    if next_volume_order <= 1 || next_volume_order > claim.run.volume_count {
        return Ok(RestoreRehearsalMediaRequestResult::Blocked(
            "the requested restore volume is outside the fenced ordered media set".to_owned(),
        ));
    }
    let mut transaction = pool.begin().await?;
    if !lock_valid_restore_rehearsal_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(RestoreRehearsalMediaRequestResult::FencedOut);
    }
    if restore_rehearsal_cancel_pending_in_transaction(&mut transaction, claim.run.id).await? {
        transaction.rollback().await?;
        return Ok(RestoreRehearsalMediaRequestResult::Blocked(
            "the recovery rehearsal was cancelled before the next media handoff".to_owned(),
        ));
    }
    let existing = sqlx::query_as::<_, RestoreRehearsalMediaRequestRecord>(&format!(
        "{RESTORE_REHEARSAL_MEDIA_REQUEST_SELECT}
         WHERE restore_rehearsal_id = $1
           AND state IN ('pending', 'authorized', 'loaded')
         ORDER BY request_sequence DESC LIMIT 1 FOR UPDATE"
    ))
    .bind(claim.run.id)
    .fetch_optional(&mut *transaction)
    .await?;
    if let Some(existing) = existing {
        transaction.commit().await?;
        return if existing.volume_order == next_volume_order {
            Ok(RestoreRehearsalMediaRequestResult::Ready(Box::new(
                existing,
            )))
        } else {
            Ok(RestoreRehearsalMediaRequestResult::Blocked(
                "a different restore media handoff is already open".to_owned(),
            ))
        };
    }
    let job_state =
        sqlx::query_scalar::<_, String>("SELECT state FROM job_runs WHERE id = $1 FOR UPDATE")
            .bind(claim.run.job_run_id)
            .fetch_one(&mut *transaction)
            .await?;
    if job_state != "restoring" {
        transaction.rollback().await?;
        return Ok(RestoreRehearsalMediaRequestResult::Blocked(format!(
            "the recovery run is in {job_state}, not restoring"
        )));
    }
    let prior_incomplete = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(
             SELECT 1 FROM restore_rehearsal_volumes
             WHERE restore_rehearsal_id = $1 AND volume_order < $2
               AND (NOT active OR state <> 'completed'))",
    )
    .bind(claim.run.id)
    .bind(next_volume_order)
    .fetch_one(&mut *transaction)
    .await?;
    let volume = sqlx::query_as::<_, RestoreRehearsalVolumeRecord>(&format!(
        "{RESTORE_REHEARSAL_VOLUME_SELECT}
         WHERE restore_rehearsal_id = $1 AND volume_order = $2 FOR UPDATE"
    ))
    .bind(claim.run.id)
    .bind(next_volume_order)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(volume) = volume else {
        transaction.rollback().await?;
        return Ok(RestoreRehearsalMediaRequestResult::Blocked(
            "the next ordered restore volume is missing from the fenced ledger".to_owned(),
        ));
    };
    if prior_incomplete
        || !volume.active
        || volume.state != "reserved"
        || volume.media_lease_id.is_some()
        || volume.media_fencing_token.is_some()
    {
        transaction.rollback().await?;
        return Ok(RestoreRehearsalMediaRequestResult::Blocked(
            "the prior volume is not durably complete or the next volume is not untouched"
                .to_owned(),
        ));
    }
    let request_sequence = sqlx::query_scalar::<_, i32>(
        "SELECT COALESCE(max(request_sequence), 0) + 1
         FROM restore_rehearsal_media_requests WHERE restore_rehearsal_id = $1",
    )
    .bind(claim.run.id)
    .fetch_one(&mut *transaction)
    .await?;
    let request_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO restore_rehearsal_media_requests
            (id, restore_rehearsal_id, request_sequence, volume_order,
             expected_cartridge_id, expected_cartridge_label,
             expected_engine_volume_name)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(request_id)
    .bind(claim.run.id)
    .bind(request_sequence)
    .bind(next_volume_order)
    .bind(volume.cartridge_id)
    .bind(&volume.expected_cartridge_label)
    .bind(&volume.expected_volume_label)
    .execute(&mut *transaction)
    .await?;
    let rehearsal_updated = sqlx::query(
        "UPDATE restore_rehearsals
         SET phase = 'waiting_for_media', result = result - 'live_io'
         WHERE id = $1 AND state = 'running' AND phase = 'restoring'",
    )
    .bind(claim.run.id)
    .execute(&mut *transaction)
    .await?;
    let job_updated = sqlx::query(
        "UPDATE job_runs SET state = 'waiting_for_media'
         WHERE id = $1 AND state = 'restoring' AND finished_at IS NULL",
    )
    .bind(claim.run.job_run_id)
    .execute(&mut *transaction)
    .await?;
    if rehearsal_updated.rows_affected() != 1 || job_updated.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(RestoreRehearsalMediaRequestResult::Blocked(
            "the restore phase changed while the media request was published".to_owned(),
        ));
    }
    let transition_evidence = json!({
        "media_request_id": request_id,
        "volume_order": next_volume_order,
        "volume_count": claim.run.volume_count,
        "expected_cartridge_id": volume.cartridge_id,
        "expected_cartridge_label": volume.expected_cartridge_label,
        "expected_engine_volume_name": volume.expected_volume_label,
        "read_only": true
    });
    append_job_transition(
        &mut transaction,
        claim.run.job_run_id,
        Some("restoring"),
        "waiting_for_media",
        "Bacula requires the next exact ordered restore cartridge",
        transition_evidence.clone(),
        claim.run.correlation_id,
    )
    .await?;
    append_restore_rehearsal_event_in_transaction(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        "media_required",
        transition_evidence,
        "tapescale-worker",
    )
    .await?;
    let request = sqlx::query_as::<_, RestoreRehearsalMediaRequestRecord>(&format!(
        "{RESTORE_REHEARSAL_MEDIA_REQUEST_SELECT} WHERE id = $1"
    ))
    .bind(request_id)
    .fetch_one(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(RestoreRehearsalMediaRequestResult::Ready(Box::new(request)))
}

pub async fn authorized_restore_rehearsal_media_request(
    pool: &PgPool,
    claim: &ClaimedRestoreRehearsalRun,
) -> Result<AuthorizedRestoreRehearsalMediaRequestResult, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    if !lock_valid_restore_rehearsal_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(AuthorizedRestoreRehearsalMediaRequestResult::FencedOut);
    }
    if restore_rehearsal_cancel_pending_in_transaction(&mut transaction, claim.run.id).await? {
        transaction.rollback().await?;
        return Ok(AuthorizedRestoreRehearsalMediaRequestResult::Blocked(
            "the recovery rehearsal was cancelled before media authorization could be consumed"
                .to_owned(),
        ));
    }
    let request = sqlx::query_as::<_, RestoreRehearsalMediaRequestRecord>(&format!(
        "{RESTORE_REHEARSAL_MEDIA_REQUEST_SELECT}
         WHERE restore_rehearsal_id = $1
           AND state IN ('pending', 'authorized', 'loaded')
         ORDER BY request_sequence DESC LIMIT 1 FOR UPDATE"
    ))
    .bind(claim.run.id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(request) = request else {
        transaction.commit().await?;
        return Ok(AuthorizedRestoreRehearsalMediaRequestResult::Waiting);
    };
    let volume = sqlx::query_as::<_, RestoreRehearsalVolumeRecord>(&format!(
        "{RESTORE_REHEARSAL_VOLUME_SELECT}
         WHERE restore_rehearsal_id = $1 AND volume_order = $2 FOR UPDATE"
    ))
    .bind(claim.run.id)
    .bind(request.volume_order)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(volume) = volume else {
        transaction.rollback().await?;
        return Ok(AuthorizedRestoreRehearsalMediaRequestResult::Blocked(
            "the open handoff has no matching ordered restore volume".to_owned(),
        ));
    };
    let exact = volume.active
        && volume.cartridge_id == request.expected_cartridge_id
        && volume.expected_cartridge_label == request.expected_cartridge_label
        && volume.expected_volume_label == request.expected_engine_volume_name;
    if !exact {
        transaction.rollback().await?;
        return Ok(AuthorizedRestoreRehearsalMediaRequestResult::Blocked(
            "the open handoff no longer matches the fenced ordered volume".to_owned(),
        ));
    }
    let result = match request.state.as_str() {
        "pending" => AuthorizedRestoreRehearsalMediaRequestResult::Waiting,
        "authorized" => AuthorizedRestoreRehearsalMediaRequestResult::Authorized {
            request: Box::new(request),
            volume: Box::new(volume),
        },
        "loaded" => AuthorizedRestoreRehearsalMediaRequestResult::LoadedAfterRestart {
            request: Box::new(request),
            volume: Box::new(volume),
        },
        _ => AuthorizedRestoreRehearsalMediaRequestResult::Blocked(
            "the restore handoff is not open".to_owned(),
        ),
    };
    transaction.commit().await?;
    Ok(result)
}

pub async fn authorize_restore_rehearsal_media(
    pool: &PgPool,
    run_id: Uuid,
    authorization: &RestoreRehearsalMediaAuthorization,
) -> Result<AuthorizeRestoreRehearsalMediaResult, sqlx::Error> {
    let actor_label = authorization.actor_label.trim();
    let expected_confirmation = format!(
        "LOAD {} FOR RESTORE {} VOLUME {}",
        authorization.typed_cartridge_label, run_id, authorization.volume_order
    );
    if !authorization.loaded_media_confirmed
        || !authorization.attended_confirmed
        || authorization.confirmation != expected_confirmation
        || actor_label.is_empty()
        || actor_label.len() > 256
        || actor_label.chars().any(char::is_control)
    {
        return Ok(AuthorizeRestoreRehearsalMediaResult::Blocked(
            "the exact attended read-only media confirmation is required".to_owned(),
        ));
    }
    let mut transaction = pool.begin().await?;
    let run = sqlx::query_as::<_, RestoreRehearsalRunRecord>(&format!(
        "{RESTORE_REHEARSAL_RUN_SELECT} WHERE id = $1 FOR UPDATE"
    ))
    .bind(run_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(run) = run else {
        transaction.rollback().await?;
        return Ok(AuthorizeRestoreRehearsalMediaResult::NotFound);
    };
    if run.cancel_requested_at.is_some() {
        transaction.rollback().await?;
        return Ok(AuthorizeRestoreRehearsalMediaResult::Blocked(
            "the recovery rehearsal was cancelled before media authorization".to_owned(),
        ));
    }
    let request = sqlx::query_as::<_, RestoreRehearsalMediaRequestRecord>(&format!(
        "{RESTORE_REHEARSAL_MEDIA_REQUEST_SELECT}
         WHERE id = $1 AND restore_rehearsal_id = $2 FOR UPDATE"
    ))
    .bind(authorization.request_id)
    .bind(run.id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(request) = request else {
        transaction.rollback().await?;
        return Ok(AuthorizeRestoreRehearsalMediaResult::NotFound);
    };
    let volume = sqlx::query_as::<_, RestoreRehearsalVolumeRecord>(&format!(
        "{RESTORE_REHEARSAL_VOLUME_SELECT}
         WHERE restore_rehearsal_id = $1 AND volume_order = $2 FOR UPDATE"
    ))
    .bind(run.id)
    .bind(request.volume_order)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(volume) = volume else {
        transaction.rollback().await?;
        return Ok(AuthorizeRestoreRehearsalMediaResult::Blocked(
            "the requested ordered restore volume no longer exists".to_owned(),
        ));
    };
    let evidence = json!({
        "confirmation": authorization.confirmation,
        "loaded_media_confirmed": authorization.loaded_media_confirmed,
        "attended_confirmed": authorization.attended_confirmed,
        "typed_cartridge_label": authorization.typed_cartridge_label,
        "drive_id": authorization.drive_id,
        "expected_stable_id": authorization.expected_stable_id,
        "volume_order": authorization.volume_order,
        "read_only": true
    });
    if request.state != "pending" {
        let idempotent = request.state == "authorized"
            && request.authorized_cartridge_id == Some(authorization.cartridge_id)
            && request.confirmation_evidence == evidence;
        if idempotent {
            transaction.commit().await?;
            return Ok(AuthorizeRestoreRehearsalMediaResult::Authorized {
                request: Box::new(request),
                volume: Box::new(volume),
                idempotent_replay: true,
            });
        }
        transaction.rollback().await?;
        return Ok(AuthorizeRestoreRehearsalMediaResult::Blocked(
            "the restore media request was already answered differently".to_owned(),
        ));
    }
    let expected_reservation = format!("restore_rehearsal:{}", run.id);
    let drive = sqlx::query_as::<_, DriveRecord>(&format!(
        "{DRIVE_SELECT} WHERE d.id = $1 FOR UPDATE OF d"
    ))
    .bind(authorization.drive_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let cartridge = sqlx::query_as::<_, RestoreRehearsalCartridgeBinding>(
        "SELECT id, internal_label, media_generation, media_format,
                on_tape_identity, identity_status, health_status, reserved_by,
                confirmed_location_id
         FROM cartridges WHERE id = $1 FOR UPDATE",
    )
    .bind(authorization.cartridge_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let (Some(drive), Some(cartridge)) = (drive, cartridge) else {
        transaction.rollback().await?;
        return Ok(AuthorizeRestoreRehearsalMediaResult::NotFound);
    };
    let job_state =
        sqlx::query_scalar::<_, String>("SELECT state FROM job_runs WHERE id = $1 FOR UPDATE")
            .bind(run.job_run_id)
            .fetch_one(&mut *transaction)
            .await?;
    let exact = run.state == "running"
        && run.phase == "waiting_for_media"
        && job_state == "waiting_for_media"
        && authorization.drive_id == run.drive_id
        && authorization.expected_stable_id == run.expected_stable_id
        && drive.stable_id == run.expected_stable_id
        && drive.observed_path.as_deref() == Some(run.expected_path.as_str())
        && drive.vendor == run.expected_vendor
        && drive.model == run.expected_model
        && drive.serial == run.expected_serial
        && drive.wwn == run.expected_wwn
        && drive.firmware == run.expected_firmware
        && authorization.volume_order == request.volume_order
        && authorization.cartridge_id == request.expected_cartridge_id
        && cartridge.id == volume.cartridge_id
        && cartridge.internal_label == authorization.typed_cartridge_label
        && cartridge.internal_label == volume.expected_cartridge_label
        && cartridge.media_generation == volume.expected_media_generation
        && cartridge.media_format == volume.expected_media_format
        && cartridge.on_tape_identity.as_deref() == Some(volume.expected_on_tape_identity.as_str())
        && request.expected_engine_volume_name == volume.expected_volume_label
        && cartridge.identity_status == "reconciled"
        && matches!(
            cartridge.health_status.as_str(),
            "written_verified" | "healthy" | "verified"
        )
        && cartridge.confirmed_location_id.is_some()
        && cartridge.reserved_by.as_deref() == Some(expected_reservation.as_str())
        && volume.active
        && volume.state == "reserved"
        && volume.media_lease_id.is_none()
        && volume.media_fencing_token.is_none();
    if !exact {
        transaction.rollback().await?;
        return Ok(AuthorizeRestoreRehearsalMediaResult::Blocked(
            "the drive, exact cartridge, ordered volume, custody, or retained identity changed"
                .to_owned(),
        ));
    }
    if let Some(reason) = drive_motion_blocker(&drive) {
        transaction.rollback().await?;
        return Ok(AuthorizeRestoreRehearsalMediaResult::Blocked(reason));
    }
    let readable = drive
        .generation
        .and_then(drive_generation)
        .zip(media_format(
            cartridge.media_generation,
            cartridge.media_format.as_deref(),
        ))
        .is_some_and(|(drive, media)| can_read(drive, media));
    if !readable
        || !single_tape_qualification_passed(&mut transaction, &drive, cartridge.id).await?
    {
        transaction.rollback().await?;
        return Ok(AuthorizeRestoreRehearsalMediaResult::Blocked(
            "the exact drive/cartridge pair is no longer read-eligible and qualified".to_owned(),
        ));
    }
    let prior_complete = sqlx::query_scalar::<_, bool>(
        "SELECT NOT EXISTS(
             SELECT 1 FROM restore_rehearsal_volumes
             WHERE restore_rehearsal_id = $1 AND volume_order < $2
               AND (NOT active OR state <> 'completed'))",
    )
    .bind(run.id)
    .bind(volume.volume_order)
    .fetch_one(&mut *transaction)
    .await?;
    let live_drive_owner = sqlx::query_scalar::<_, Uuid>(
        "SELECT owner_id FROM resource_leases
         WHERE id = $1 AND resource_kind = 'drive' AND resource_id = $2::text
           AND fencing_token = $3 AND released_at IS NULL AND expires_at > now()",
    )
    .bind(run.drive_lease_id)
    .bind(run.drive_id)
    .bind(run.drive_fencing_token)
    .fetch_optional(&mut *transaction)
    .await?;
    let media_conflict = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(
             SELECT 1 FROM resource_leases
             WHERE resource_kind = 'media' AND resource_id = $1::text
               AND released_at IS NULL AND expires_at > now())",
    )
    .bind(cartridge.id)
    .fetch_one(&mut *transaction)
    .await?;
    if !prior_complete || live_drive_owner.is_none() || media_conflict {
        transaction.rollback().await?;
        return Ok(AuthorizeRestoreRehearsalMediaResult::Blocked(
            "the prior volume is incomplete, the drive fence expired, or the requested tape is leased"
                .to_owned(),
        ));
    }
    sqlx::query(
        "UPDATE restore_rehearsal_media_requests
         SET state = 'authorized', authorized_cartridge_id = $1,
             authorized_at = now(), confirmation_evidence = $2
         WHERE id = $3 AND state = 'pending'",
    )
    .bind(cartridge.id)
    .bind(&evidence)
    .bind(request.id)
    .execute(&mut *transaction)
    .await?;
    append_restore_rehearsal_event_in_transaction(
        &mut transaction,
        run.id,
        run.correlation_id,
        "media_authorized",
        json!({
            "media_request_id": request.id,
            "volume_order": request.volume_order,
            "cartridge_id": cartridge.id,
            "cartridge_label": cartridge.internal_label,
            "loaded_media_identity_basis": "attended_operator_attestation_and_inventory_binding",
            "machine_verified_loaded_cartridge": false,
            "read_only": true
        }),
        actor_label,
    )
    .await?;
    let request = sqlx::query_as::<_, RestoreRehearsalMediaRequestRecord>(&format!(
        "{RESTORE_REHEARSAL_MEDIA_REQUEST_SELECT} WHERE id = $1"
    ))
    .bind(request.id)
    .fetch_one(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(AuthorizeRestoreRehearsalMediaResult::Authorized {
        request: Box::new(request),
        volume: Box::new(volume),
        idempotent_replay: false,
    })
}

pub async fn load_authorized_restore_rehearsal_media(
    pool: &PgPool,
    claim: &ClaimedRestoreRehearsalRun,
    request_id: Uuid,
) -> Result<LoadRestoreRehearsalMediaResult, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    if !lock_valid_restore_rehearsal_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(LoadRestoreRehearsalMediaResult::FencedOut);
    }
    if restore_rehearsal_cancel_pending_in_transaction(&mut transaction, claim.run.id).await? {
        transaction.rollback().await?;
        return Ok(LoadRestoreRehearsalMediaResult::Blocked(
            "the recovery rehearsal was cancelled before the authorized cartridge could be leased"
                .to_owned(),
        ));
    }
    let request = sqlx::query_as::<_, RestoreRehearsalMediaRequestRecord>(&format!(
        "{RESTORE_REHEARSAL_MEDIA_REQUEST_SELECT}
         WHERE id = $1 AND restore_rehearsal_id = $2 FOR UPDATE"
    ))
    .bind(request_id)
    .bind(claim.run.id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(request) = request else {
        transaction.rollback().await?;
        return Ok(LoadRestoreRehearsalMediaResult::Blocked(
            "the authorized restore media request no longer exists".to_owned(),
        ));
    };
    if request.state != "authorized"
        || request.authorized_cartridge_id != Some(request.expected_cartridge_id)
    {
        transaction.rollback().await?;
        return Ok(LoadRestoreRehearsalMediaResult::Blocked(
            "the restore media request is not exactly authorized".to_owned(),
        ));
    }
    let (run_phase, job_state) = sqlx::query_as::<_, (String, String)>(
        "SELECT rehearsal.phase, job_run.state
         FROM restore_rehearsals rehearsal
         JOIN job_runs job_run ON job_run.id = rehearsal.job_run_id
         WHERE rehearsal.id = $1
         FOR UPDATE OF rehearsal, job_run",
    )
    .bind(claim.run.id)
    .fetch_one(&mut *transaction)
    .await?;
    if run_phase != "waiting_for_media" || job_state != "waiting_for_media" {
        transaction.rollback().await?;
        return Ok(LoadRestoreRehearsalMediaResult::Blocked(
            "the restore is no longer durably waiting for this cartridge".to_owned(),
        ));
    }
    let volume = sqlx::query_as::<_, RestoreRehearsalVolumeRecord>(&format!(
        "{RESTORE_REHEARSAL_VOLUME_SELECT}
         WHERE restore_rehearsal_id = $1 AND volume_order = $2 FOR UPDATE"
    ))
    .bind(claim.run.id)
    .bind(request.volume_order)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(volume) = volume else {
        transaction.rollback().await?;
        return Ok(LoadRestoreRehearsalMediaResult::Blocked(
            "the authorized ordered restore volume is missing".to_owned(),
        ));
    };
    let drive = sqlx::query_as::<_, DriveRecord>(&format!(
        "{DRIVE_SELECT} WHERE d.id = $1 FOR UPDATE OF d"
    ))
    .bind(claim.run.drive_id)
    .fetch_one(&mut *transaction)
    .await?;
    let cartridge = sqlx::query_as::<_, RestoreRehearsalCartridgeBinding>(
        "SELECT id, internal_label, media_generation, media_format,
                on_tape_identity, identity_status, health_status, reserved_by,
                confirmed_location_id
         FROM cartridges WHERE id = $1 FOR UPDATE",
    )
    .bind(volume.cartridge_id)
    .fetch_one(&mut *transaction)
    .await?;
    let expected_reservation = format!("restore_rehearsal:{}", claim.run.id);
    let prior_complete = sqlx::query_scalar::<_, bool>(
        "SELECT NOT EXISTS(
             SELECT 1 FROM restore_rehearsal_volumes
             WHERE restore_rehearsal_id = $1 AND volume_order < $2
               AND (NOT active OR state <> 'completed'))",
    )
    .bind(claim.run.id)
    .bind(volume.volume_order)
    .fetch_one(&mut *transaction)
    .await?;
    let exact = prior_complete
        && drive.stable_id == claim.run.expected_stable_id
        && drive.observed_path.as_deref() == Some(claim.run.expected_path.as_str())
        && drive.vendor == claim.run.expected_vendor
        && drive.model == claim.run.expected_model
        && drive.serial == claim.run.expected_serial
        && drive.wwn == claim.run.expected_wwn
        && drive.firmware == claim.run.expected_firmware
        && volume.active
        && volume.state == "reserved"
        && volume.cartridge_id == request.expected_cartridge_id
        && volume.expected_cartridge_label == request.expected_cartridge_label
        && volume.expected_volume_label == request.expected_engine_volume_name
        && cartridge.internal_label == volume.expected_cartridge_label
        && cartridge.media_generation == volume.expected_media_generation
        && cartridge.media_format == volume.expected_media_format
        && cartridge.on_tape_identity.as_deref() == Some(volume.expected_on_tape_identity.as_str())
        && cartridge.identity_status == "reconciled"
        && matches!(
            cartridge.health_status.as_str(),
            "written_verified" | "healthy" | "verified"
        )
        && cartridge.confirmed_location_id.is_some()
        && cartridge.reserved_by.as_deref() == Some(expected_reservation.as_str());
    if !exact {
        transaction.rollback().await?;
        return Ok(LoadRestoreRehearsalMediaResult::Blocked(
            "the authorized restore cartridge changed before worker revalidation".to_owned(),
        ));
    }
    if let Some(reason) = drive_motion_blocker(&drive) {
        transaction.rollback().await?;
        return Ok(LoadRestoreRehearsalMediaResult::Blocked(reason));
    }
    let readable = drive
        .generation
        .and_then(drive_generation)
        .zip(media_format(
            cartridge.media_generation,
            cartridge.media_format.as_deref(),
        ))
        .is_some_and(|(drive, media)| can_read(drive, media));
    if !readable
        || !single_tape_qualification_passed(&mut transaction, &drive, cartridge.id).await?
    {
        transaction.rollback().await?;
        return Ok(LoadRestoreRehearsalMediaResult::Blocked(
            "the authorized drive/cartridge pair failed worker-side read revalidation".to_owned(),
        ));
    }
    sqlx::query(
        "UPDATE resource_leases SET released_at = now()
         WHERE resource_kind = 'media' AND resource_id = $1::text
           AND released_at IS NULL AND expires_at <= now()",
    )
    .bind(cartridge.id)
    .execute(&mut *transaction)
    .await?;
    let media_lease_id = Uuid::now_v7();
    let media_fencing_token = sqlx::query_scalar::<_, i64>(
        "INSERT INTO resource_leases
            (id, resource_kind, resource_id, owner_id, fencing_token, expires_at)
         VALUES ($1, 'media', $2::text, $3, nextval('resource_fencing_token_seq'),
                 now() + interval '30 minutes')
         ON CONFLICT DO NOTHING RETURNING fencing_token",
    )
    .bind(media_lease_id)
    .bind(cartridge.id)
    .bind(claim.worker_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(media_fencing_token) = media_fencing_token else {
        transaction.rollback().await?;
        return Ok(LoadRestoreRehearsalMediaResult::Blocked(
            "the authorized restore cartridge is leased by another operation".to_owned(),
        ));
    };
    let volume_updated = sqlx::query(
        "UPDATE restore_rehearsal_volumes
         SET state = 'loaded', media_lease_id = $1, media_fencing_token = $2,
             loaded_at = now(), updated_at = now()
         WHERE id = $3 AND state = 'reserved' AND active",
    )
    .bind(media_lease_id)
    .bind(media_fencing_token)
    .bind(volume.id)
    .execute(&mut *transaction)
    .await?;
    let request_updated = sqlx::query(
        "UPDATE restore_rehearsal_media_requests
         SET state = 'loaded', loaded_at = now()
         WHERE id = $1 AND state = 'authorized'",
    )
    .bind(request.id)
    .execute(&mut *transaction)
    .await?;
    if volume_updated.rows_affected() != 1 || request_updated.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(LoadRestoreRehearsalMediaResult::Blocked(
            "the restore media handoff changed while the worker acquired its lease".to_owned(),
        ));
    }
    let rehearsal_updated = sqlx::query(
        "UPDATE restore_rehearsals SET phase = 'restoring'
         WHERE id = $1 AND state = 'running' AND phase = 'waiting_for_media'",
    )
    .bind(claim.run.id)
    .execute(&mut *transaction)
    .await?;
    let job_updated = sqlx::query(
        "UPDATE job_runs SET state = 'restoring'
         WHERE id = $1 AND state = 'waiting_for_media' AND finished_at IS NULL",
    )
    .bind(claim.run.job_run_id)
    .execute(&mut *transaction)
    .await?;
    if rehearsal_updated.rows_affected() != 1 || job_updated.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(LoadRestoreRehearsalMediaResult::Blocked(
            "the restore phase changed while the cartridge lease was acquired".to_owned(),
        ));
    }
    let transition_evidence = json!({
        "media_request_id": request.id,
        "volume_order": request.volume_order,
        "cartridge_id": cartridge.id,
        "media_lease_id": media_lease_id,
        "media_fencing_token": media_fencing_token,
        "drive_lease_id": claim.drive_lease_id,
        "drive_fencing_token": claim.drive_fencing_token,
        "read_only": true
    });
    append_job_transition(
        &mut transaction,
        claim.run.job_run_id,
        Some("waiting_for_media"),
        "restoring",
        "worker revalidated and leased the exact next restore cartridge",
        transition_evidence.clone(),
        claim.run.correlation_id,
    )
    .await?;
    append_restore_rehearsal_event_in_transaction(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        "media_loaded",
        transition_evidence,
        "tapescale-worker",
    )
    .await?;
    let request = sqlx::query_as::<_, RestoreRehearsalMediaRequestRecord>(&format!(
        "{RESTORE_REHEARSAL_MEDIA_REQUEST_SELECT} WHERE id = $1"
    ))
    .bind(request.id)
    .fetch_one(&mut *transaction)
    .await?;
    let volume = sqlx::query_as::<_, RestoreRehearsalVolumeRecord>(&format!(
        "{RESTORE_REHEARSAL_VOLUME_SELECT} WHERE id = $1"
    ))
    .bind(volume.id)
    .fetch_one(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(LoadRestoreRehearsalMediaResult::Loaded(Box::new(
        LoadedRestoreRehearsalMedia {
            request,
            volume,
            media_lease_id,
            media_fencing_token,
        },
    )))
}

pub async fn complete_restore_rehearsal_volume(
    pool: &PgPool,
    claim: &ClaimedRestoreRehearsalRun,
    volume_order: i32,
) -> Result<bool, sqlx::Error> {
    if volume_order <= 0 || volume_order > claim.run.volume_count {
        return Ok(false);
    }
    let mut transaction = pool.begin().await?;
    if !lock_valid_restore_rehearsal_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let volume = sqlx::query_as::<_, RestoreRehearsalVolumeRecord>(&format!(
        "{RESTORE_REHEARSAL_VOLUME_SELECT}
         WHERE restore_rehearsal_id = $1 AND volume_order = $2 FOR UPDATE"
    ))
    .bind(claim.run.id)
    .bind(volume_order)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(volume) = volume else {
        transaction.rollback().await?;
        return Ok(false);
    };
    if volume.state == "completed" && volume.active {
        transaction.commit().await?;
        return Ok(true);
    }
    let (Some(media_lease_id), Some(media_fencing_token)) =
        (volume.media_lease_id, volume.media_fencing_token)
    else {
        transaction.rollback().await?;
        return Ok(false);
    };
    if !volume.active || volume.state != "loaded" {
        transaction.rollback().await?;
        return Ok(false);
    }
    let lease = sqlx::query(
        "UPDATE resource_leases SET released_at = now()
         WHERE id = $1 AND resource_kind = 'media' AND resource_id = $2::text
           AND owner_id = $3 AND fencing_token = $4
           AND released_at IS NULL AND expires_at > now()",
    )
    .bind(media_lease_id)
    .bind(volume.cartridge_id)
    .bind(claim.worker_id)
    .bind(media_fencing_token)
    .execute(&mut *transaction)
    .await?;
    if lease.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(false);
    }
    let prior_complete = sqlx::query_scalar::<_, bool>(
        "SELECT NOT EXISTS(
             SELECT 1 FROM restore_rehearsal_volumes
             WHERE restore_rehearsal_id = $1 AND volume_order < $2
               AND (NOT active OR state <> 'completed'))",
    )
    .bind(claim.run.id)
    .bind(volume_order)
    .fetch_one(&mut *transaction)
    .await?;
    if !prior_complete {
        transaction.rollback().await?;
        return Ok(false);
    }
    sqlx::query(
        "UPDATE restore_rehearsal_volumes
         SET state = 'completed', completed_at = now(), updated_at = now()
         WHERE id = $1 AND state = 'loaded' AND active",
    )
    .bind(volume.id)
    .execute(&mut *transaction)
    .await?;
    let request = sqlx::query_as::<_, RestoreRehearsalMediaRequestRecord>(&format!(
        "{RESTORE_REHEARSAL_MEDIA_REQUEST_SELECT}
         WHERE restore_rehearsal_id = $1 AND volume_order = $2 FOR UPDATE"
    ))
    .bind(claim.run.id)
    .bind(volume_order)
    .fetch_optional(&mut *transaction)
    .await?;
    if let Some(request) = &request {
        if request.state != "loaded" || request.authorized_cartridge_id != Some(volume.cartridge_id)
        {
            transaction.rollback().await?;
            return Ok(false);
        }
        sqlx::query(
            "UPDATE restore_rehearsal_media_requests
             SET state = 'completed', completed_at = now()
             WHERE id = $1 AND state = 'loaded'",
        )
        .bind(request.id)
        .execute(&mut *transaction)
        .await?;
    } else if volume_order != 1 {
        transaction.rollback().await?;
        return Ok(false);
    }
    append_restore_rehearsal_event_in_transaction(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        "media_read",
        json!({
            "media_request_id": request.as_ref().map(|request| request.id),
            "volume_order": volume_order,
            "volume_count": claim.run.volume_count,
            "cartridge_id": volume.cartridge_id,
            "media_lease_id": media_lease_id,
            "media_fencing_token": media_fencing_token,
            "read_only": true
        }),
        "tapescale-worker",
    )
    .await?;
    transaction.commit().await?;
    Ok(true)
}

pub async fn complete_restore_rehearsal_media_request(
    pool: &PgPool,
    claim: &ClaimedRestoreRehearsalRun,
    request_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let request = sqlx::query_as::<_, RestoreRehearsalMediaRequestRecord>(&format!(
        "{RESTORE_REHEARSAL_MEDIA_REQUEST_SELECT}
         WHERE id = $1 AND restore_rehearsal_id = $2"
    ))
    .bind(request_id)
    .bind(claim.run.id)
    .fetch_optional(pool)
    .await?;
    let Some(request) = request else {
        return Ok(false);
    };
    if request.state == "completed" {
        return Ok(true);
    }
    if request.state != "loaded" {
        return Ok(false);
    }
    complete_restore_rehearsal_volume(pool, claim, request.volume_order).await
}

pub async fn restore_rehearsal_cancellation_requested(
    pool: &PgPool,
    claim: &ClaimedRestoreRehearsalRun,
) -> Result<bool, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    if !lock_valid_restore_rehearsal_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(true);
    }
    let requested = sqlx::query_scalar::<_, bool>(
        "SELECT cancel_requested_at IS NOT NULL
         FROM restore_rehearsals WHERE id = $1",
    )
    .bind(claim.run.id)
    .fetch_one(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(requested)
}

pub async fn transition_restore_rehearsal_phase(
    pool: &PgPool,
    claim: &ClaimedRestoreRehearsalRun,
    phase: RestoreRehearsalPhase,
    evidence: Value,
) -> Result<bool, sqlx::Error> {
    if !evidence.is_object() {
        return Ok(false);
    }
    let mut transaction = pool.begin().await?;
    if !lock_valid_restore_rehearsal_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let current =
        sqlx::query_scalar::<_, String>("SELECT state FROM job_runs WHERE id = $1 FOR UPDATE")
            .bind(claim.run.job_run_id)
            .fetch_one(&mut *transaction)
            .await?;
    if !phase.allowed_previous().contains(&current.as_str()) {
        transaction.rollback().await?;
        return Ok(false);
    }
    sqlx::query(
        "UPDATE restore_rehearsals SET phase = $1, result = result - 'live_io'
         WHERE id = $2 AND state = 'running'",
    )
    .bind(phase.as_str())
    .bind(claim.run.id)
    .execute(&mut *transaction)
    .await?;
    sqlx::query("UPDATE job_runs SET state = $1 WHERE id = $2")
        .bind(phase.as_str())
        .bind(claim.run.job_run_id)
        .execute(&mut *transaction)
        .await?;
    append_job_transition(
        &mut transaction,
        claim.run.job_run_id,
        Some(&current),
        phase.as_str(),
        "read-only recovery rehearsal advanced",
        evidence.clone(),
        claim.run.correlation_id,
    )
    .await?;
    append_restore_rehearsal_event_in_transaction(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        phase.as_str(),
        evidence,
        "tapescale-worker",
    )
    .await?;
    transaction.commit().await?;
    Ok(true)
}

pub async fn append_restore_rehearsal_event(
    pool: &PgPool,
    claim: &ClaimedRestoreRehearsalRun,
    event_type: &str,
    evidence: Value,
) -> Result<bool, sqlx::Error> {
    if !matches!(
        event_type,
        "media_observed" | "engine_dispatched" | "engine_completed"
    ) || !evidence.is_object()
    {
        return Ok(false);
    }
    let mut transaction = pool.begin().await?;
    if !lock_valid_restore_rehearsal_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    append_restore_rehearsal_event_in_transaction(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        event_type,
        evidence,
        "tapescale-worker",
    )
    .await?;
    transaction.commit().await?;
    Ok(true)
}

#[allow(clippy::too_many_arguments)]
pub async fn append_restore_rehearsal_artifact(
    pool: &PgPool,
    claim: &ClaimedRestoreRehearsalRun,
    artifact_kind: &str,
    storage_ref: &str,
    sha256: &str,
    size_bytes: u64,
    metadata: Value,
) -> Result<bool, sqlx::Error> {
    if !matches!(
        artifact_kind,
        "engine_restore" | "restored_manifest" | "comparison" | "evidence_report"
    ) || storage_ref.is_empty()
        || storage_ref.chars().any(char::is_control)
        || !valid_sha256(sha256)
        || i64::try_from(size_bytes).is_err()
        || !metadata.is_object()
    {
        return Ok(false);
    }
    let mut transaction = pool.begin().await?;
    if !lock_valid_restore_rehearsal_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let inserted = sqlx::query(
        "INSERT INTO restore_rehearsal_artifacts
            (restore_rehearsal_id, artifact_kind, storage_ref, sha256, size_bytes, metadata)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (restore_rehearsal_id, artifact_kind) DO NOTHING",
    )
    .bind(claim.run.id)
    .bind(artifact_kind)
    .bind(storage_ref)
    .bind(sha256)
    .bind(i64::try_from(size_bytes).expect("size was checked"))
    .bind(metadata)
    .execute(&mut *transaction)
    .await?;
    if inserted.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(false);
    }
    transaction.commit().await?;
    Ok(true)
}

pub async fn request_restore_rehearsal_cancel(
    pool: &PgPool,
    id: Uuid,
    actor_label: &str,
) -> Result<CancelRestoreRehearsalResult, sqlx::Error> {
    let actor_label = actor_label.trim();
    if actor_label.is_empty()
        || actor_label.len() > 256
        || actor_label.chars().any(char::is_control)
    {
        return Ok(CancelRestoreRehearsalResult::Blocked(
            "a printable operator label of at most 256 bytes is required".to_owned(),
        ));
    }
    let mut transaction = pool.begin().await?;
    let run = sqlx::query_as::<_, RestoreRehearsalRunRecord>(&format!(
        "{RESTORE_REHEARSAL_RUN_SELECT} WHERE id = $1 FOR UPDATE"
    ))
    .bind(id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(run) = run else {
        transaction.rollback().await?;
        return Ok(CancelRestoreRehearsalResult::NotFound);
    };
    if !matches!(run.state.as_str(), "queued" | "running") {
        transaction.commit().await?;
        return Ok(CancelRestoreRehearsalResult::AlreadyTerminal(Box::new(run)));
    }
    if run.state == "queued" {
        let result = json!({
            "detail": "operator cancelled the recovery rehearsal before worker dispatch",
            "tape_command_dispatched": false,
            "position_uncertain": false,
            "restore_test_passed": false
        });
        sqlx::query(
            "UPDATE restore_rehearsals
             SET state = 'cancelled', phase = 'cancelled', result = $1,
                 cancel_requested_at = now(), cancel_requested_by_label = $2,
                 started_at = now(), finished_at = now()
             WHERE id = $3 AND state = 'queued'",
        )
        .bind(&result)
        .bind(actor_label)
        .bind(run.id)
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "UPDATE job_runs
             SET state = 'cancelled', failure_class = 'operator_cancelled',
                 failure_detail = $1, started_at = now(), finished_at = now()
             WHERE id = $2 AND state = 'queued'",
        )
        .bind(&result)
        .bind(run.job_run_id)
        .execute(&mut *transaction)
        .await?;
        append_job_transition(
            &mut transaction,
            run.job_run_id,
            Some("queued"),
            "cancelled",
            "operator cancelled the rehearsal before tape dispatch",
            result.clone(),
            run.correlation_id,
        )
        .await?;
        append_restore_rehearsal_event_in_transaction(
            &mut transaction,
            run.id,
            run.correlation_id,
            "cancelled",
            result,
            actor_label,
        )
        .await?;
        release_restore_rehearsal_resources(&mut transaction, &run).await?;
        let run = sqlx::query_as(&format!("{RESTORE_REHEARSAL_RUN_SELECT} WHERE id = $1"))
            .bind(id)
            .fetch_one(&mut *transaction)
            .await?;
        transaction.commit().await?;
        return Ok(CancelRestoreRehearsalResult::Cancelled(Box::new(run)));
    }
    if run.cancel_requested_at.is_none() {
        sqlx::query(
            "UPDATE restore_rehearsals
             SET cancel_requested_at = now(), cancel_requested_by_label = $1
             WHERE id = $2 AND state = 'running' AND cancel_requested_at IS NULL",
        )
        .bind(actor_label)
        .bind(run.id)
        .execute(&mut *transaction)
        .await?;
        append_restore_rehearsal_event_in_transaction(
            &mut transaction,
            run.id,
            run.correlation_id,
            "cancel_requested",
            json!({
                "detail": "operator requested cancellation; the worker must stop at a safe boundary",
                "phase": run.phase,
                "position_may_require_reconciliation": true
            }),
            actor_label,
        )
        .await?;
    }
    let run = sqlx::query_as(&format!("{RESTORE_REHEARSAL_RUN_SELECT} WHERE id = $1"))
        .bind(id)
        .fetch_one(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(CancelRestoreRehearsalResult::Requested(Box::new(run)))
}

pub async fn request_cancel_restore_rehearsal(
    pool: &PgPool,
    id: Uuid,
    actor_label: &str,
) -> Result<CancelRestoreRehearsalResult, sqlx::Error> {
    request_restore_rehearsal_cancel(pool, id, actor_label).await
}

pub async fn finish_restore_rehearsal_run(
    pool: &PgPool,
    claim: &ClaimedRestoreRehearsalRun,
    state: RestoreRehearsalTerminalState,
    mut result: Value,
) -> Result<bool, sqlx::Error> {
    if !result.is_object() {
        return Ok(false);
    }
    let mut transaction = pool.begin().await?;
    if !lock_valid_restore_rehearsal_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(false);
    }
    let current_result = sqlx::query_scalar::<_, Value>(
        "SELECT result FROM restore_rehearsals WHERE id = $1 FOR UPDATE",
    )
    .bind(claim.run.id)
    .fetch_one(&mut *transaction)
    .await?;
    preserve_single_tape_transfer_progress(&mut result, &current_result);
    let current =
        sqlx::query_scalar::<_, String>("SELECT state FROM job_runs WHERE id = $1 FOR UPDATE")
            .bind(claim.run.job_run_id)
            .fetch_one(&mut *transaction)
            .await?;
    let updated = sqlx::query(
        "UPDATE restore_rehearsals
         SET state = $1, phase = $1, result = $2, finished_at = now()
         WHERE id = $3 AND state = 'running'",
    )
    .bind(state.as_str())
    .bind(&result)
    .bind(claim.run.id)
    .execute(&mut *transaction)
    .await?;
    if updated.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(false);
    }
    sqlx::query(
        "UPDATE job_runs
         SET state = $1, failure_class = $2, failure_detail = $3,
             finished_at = now()
         WHERE id = $4 AND finished_at IS NULL",
    )
    .bind(state.as_str())
    .bind(format!("restore_rehearsal_{}", state.as_str()))
    .bind(&result)
    .bind(claim.run.job_run_id)
    .execute(&mut *transaction)
    .await?;
    append_job_transition(
        &mut transaction,
        claim.run.job_run_id,
        Some(&current),
        state.as_str(),
        "read-only recovery rehearsal ended without a passed restore test",
        result.clone(),
        claim.run.correlation_id,
    )
    .await?;
    append_restore_rehearsal_event_in_transaction(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        state.as_str(),
        result.clone(),
        "tapescale-worker",
    )
    .await?;
    let position_uncertain = result
        .get("position_uncertain")
        .and_then(Value::as_bool)
        .unwrap_or(matches!(
            state,
            RestoreRehearsalTerminalState::Failed | RestoreRehearsalTerminalState::Interrupted
        ));
    if position_uncertain {
        let detail = result
            .get("detail")
            .and_then(Value::as_str)
            .unwrap_or("the interrupted tape read left drive position uncertain");
        mark_drive_motion_uncertain(&mut transaction, claim.run.drive_id, detail).await?;
    }
    release_restore_rehearsal_resources(&mut transaction, &claim.run).await?;
    transaction.commit().await?;
    Ok(true)
}

pub async fn finalize_restore_rehearsal_pass(
    pool: &PgPool,
    claim: &ClaimedRestoreRehearsalRun,
    result: Value,
) -> Result<FinalizeRestoreRehearsalResult, sqlx::Error> {
    let source_backup_job_id = result.get("source_backup_job_id").and_then(Value::as_u64);
    let reported_restore_job_id = result.get("restore_job_id").and_then(Value::as_u64);
    let restore_job_id = result
        .get("restore_job")
        .and_then(|job| job.get("job_id"))
        .and_then(Value::as_u64);
    let catalog_source_job_id = result
        .get("restore_catalog")
        .and_then(|catalog| catalog.get("source_backup_job_id"))
        .and_then(Value::as_u64);
    let catalog_restore_job_id = result
        .get("restore_catalog")
        .and_then(|catalog| catalog.get("job"))
        .and_then(|job| job.get("job_id"))
        .and_then(Value::as_u64);
    let restored_manifest_sha256 = result
        .get("restored_manifest_sha256")
        .and_then(Value::as_str)
        .filter(|value| valid_sha256(value));
    let source_manifest_digest = result
        .get("source_manifest_digest")
        .and_then(Value::as_str)
        .filter(|value| valid_sha256(value));
    let retained_manifest_digest = result
        .get("retained_manifest_digest")
        .and_then(Value::as_str)
        .filter(|value| valid_sha256(value));
    let restored_manifest_digest = result
        .get("restored_manifest_digest")
        .and_then(Value::as_str)
        .filter(|value| valid_sha256(value));
    let raw_restored_manifest_digest = result
        .get("raw_restored_manifest_digest")
        .and_then(Value::as_str)
        .filter(|value| valid_sha256(value));
    let report_comparison = result.get("comparison");
    let (
        Some(source_backup_job_id),
        Some(reported_restore_job_id),
        Some(restore_job_id),
        Some(catalog_source_job_id),
        Some(catalog_restore_job_id),
        Some(restored_manifest_sha256),
        Some(source_manifest_digest),
        Some(restored_manifest_digest),
        Some(raw_restored_manifest_digest),
        Some(retained_manifest_digest),
        Some(report_comparison),
    ) = (
        source_backup_job_id,
        reported_restore_job_id,
        restore_job_id,
        catalog_source_job_id,
        catalog_restore_job_id,
        restored_manifest_sha256,
        source_manifest_digest,
        restored_manifest_digest,
        raw_restored_manifest_digest,
        retained_manifest_digest,
        report_comparison,
    )
    else {
        return Ok(FinalizeRestoreRehearsalResult::Rejected(
            "pass report requires correlated source, restore, catalog, manifest, and comparison evidence"
                .to_owned(),
        ));
    };
    let Some((verification_kind, expected_comparison_digest)) =
        restore_scope_expected_manifest_digest(
            &claim.run.restore_scope,
            &claim.run.source_manifest_digest,
        )
    else {
        return Ok(FinalizeRestoreRehearsalResult::Rejected(
            "the queued restore scope has no valid expected manifest digest".to_owned(),
        ));
    };
    let selective = verification_kind == "selective_restore_test";
    let Ok(restore_job_id_i64) = i64::try_from(restore_job_id) else {
        return Ok(FinalizeRestoreRehearsalResult::Rejected(
            "restore JobId exceeds the supported catalog range".to_owned(),
        ));
    };
    if restore_job_id_i64 <= 0 {
        return Ok(FinalizeRestoreRehearsalResult::Rejected(
            "restore JobId must be positive".to_owned(),
        ));
    }
    let expected_engine_operation_id = format!("bacula-job:{restore_job_id_i64}");
    let expected_destination = Path::new("/restore")
        .join(&claim.run.destination_subpath)
        .join(claim.run.id.to_string());
    if source_backup_job_id != u64::try_from(claim.run.backup_job_id).unwrap_or_default()
        || reported_restore_job_id != restore_job_id
        || catalog_source_job_id != source_backup_job_id
        || catalog_restore_job_id != restore_job_id
        || result.get("engine_operation_id").and_then(Value::as_str)
            != Some(expected_engine_operation_id.as_str())
        || result.get("production_eligible").and_then(Value::as_bool) != Some(false)
        || result.get("media_operation").and_then(Value::as_str) != Some("read_only")
        || result
            .get("media_mutation_commands_dispatched")
            .and_then(Value::as_bool)
            != Some(false)
        || result
            .get("restore_destination")
            .and_then(Value::as_str)
            .is_none_or(|destination| Path::new(destination) != expected_destination)
        || retained_manifest_digest != claim.run.source_manifest_digest
        || source_manifest_digest != expected_comparison_digest
        || restored_manifest_digest != expected_comparison_digest
        || report_comparison.get("matched").and_then(Value::as_bool) != Some(true)
        || report_comparison
            .get("expected_digest")
            .and_then(Value::as_str)
            != Some(expected_comparison_digest)
        || report_comparison
            .get("actual_digest")
            .and_then(Value::as_str)
            != Some(expected_comparison_digest)
    {
        return Ok(FinalizeRestoreRehearsalResult::Rejected(
            "pass report does not match the retained backup job and source manifest".to_owned(),
        ));
    }

    let mut transaction = pool.begin().await?;
    if !lock_valid_restore_rehearsal_claim(&mut transaction, claim).await? {
        transaction.rollback().await?;
        return Ok(FinalizeRestoreRehearsalResult::FencedOut);
    }
    let cancellation_requested = sqlx::query_scalar::<_, bool>(
        "SELECT cancel_requested_at IS NOT NULL
         FROM restore_rehearsals WHERE id = $1",
    )
    .bind(claim.run.id)
    .fetch_one(&mut *transaction)
    .await?;
    if cancellation_requested {
        transaction.rollback().await?;
        return Ok(FinalizeRestoreRehearsalResult::Rejected(
            "the operator requested cancellation before pass finalization".to_owned(),
        ));
    }
    let current =
        sqlx::query_scalar::<_, String>("SELECT state FROM job_runs WHERE id = $1 FOR UPDATE")
            .bind(claim.run.job_run_id)
            .fetch_one(&mut *transaction)
            .await?;
    if current != "comparing" {
        transaction.rollback().await?;
        return Ok(FinalizeRestoreRehearsalResult::Rejected(
            "a rehearsal can pass only after physical restore and comparison".to_owned(),
        ));
    }
    let volumes = sqlx::query_as::<_, RestoreRehearsalVolumeRecord>(&format!(
        "{RESTORE_REHEARSAL_VOLUME_SELECT}
         WHERE restore_rehearsal_id = $1 ORDER BY volume_order FOR UPDATE"
    ))
    .bind(claim.run.id)
    .fetch_all(&mut *transaction)
    .await?;
    let open_media_request = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(
             SELECT 1 FROM restore_rehearsal_media_requests
             WHERE restore_rehearsal_id = $1
               AND state IN ('pending', 'authorized', 'loaded'))",
    )
    .bind(claim.run.id)
    .fetch_one(&mut *transaction)
    .await?;
    let complete_ordered_set = !volumes.is_empty()
        && i32::try_from(volumes.len()) == Ok(claim.run.volume_count)
        && volumes.iter().enumerate().all(|(index, volume)| {
            i32::try_from(index + 1) == Ok(volume.volume_order)
                && volume.restore_rehearsal_id == claim.run.id
                && volume.active
                && volume.state == "completed"
                && volume.completed_at.is_some()
        });
    if !complete_ordered_set || open_media_request {
        transaction.rollback().await?;
        return Ok(FinalizeRestoreRehearsalResult::Rejected(
            "every ordered restore volume must be durably read and no media handoff may remain open"
                .to_owned(),
        ));
    }
    let ordered_media_ids = volumes
        .iter()
        .map(|volume| volume.cartridge_id)
        .collect::<Vec<_>>();
    let ordered_volume_evidence = Value::Array(
        volumes
            .iter()
            .map(|volume| {
                json!({
                    "volume_order": volume.volume_order,
                    "cartridge_label": volume.expected_cartridge_label,
                    "volume_label": volume.expected_volume_label,
                    "engine_media_id": volume.expected_engine_media_id
                })
            })
            .collect(),
    );
    let report_volume_set_valid = result.get("volume_count").and_then(Value::as_u64)
        == u64::try_from(volumes.len()).ok()
        && result.get("volumes") == Some(&ordered_volume_evidence);
    if !report_volume_set_valid {
        transaction.rollback().await?;
        return Ok(FinalizeRestoreRehearsalResult::Rejected(
            "the pass report does not contain the exact complete ordered restore-volume evidence"
                .to_owned(),
        ));
    }
    let artifacts = sqlx::query_as::<_, RestoreRehearsalArtifactRecord>(
        "SELECT id, artifact_kind, storage_ref, sha256, size_bytes, metadata, created_at
         FROM restore_rehearsal_artifacts
         WHERE restore_rehearsal_id = $1 ORDER BY id FOR SHARE",
    )
    .bind(claim.run.id)
    .fetch_all(&mut *transaction)
    .await?;
    let engine = artifacts
        .iter()
        .find(|artifact| artifact.artifact_kind == "engine_restore");
    let restored = artifacts
        .iter()
        .find(|artifact| artifact.artifact_kind == "restored_manifest");
    let comparison = artifacts
        .iter()
        .find(|artifact| artifact.artifact_kind == "comparison");
    let report = artifacts
        .iter()
        .find(|artifact| artifact.artifact_kind == "evidence_report");
    let (Some(engine), Some(restored), Some(comparison), Some(report)) =
        (engine, restored, comparison, report)
    else {
        transaction.rollback().await?;
        return Ok(FinalizeRestoreRehearsalResult::Rejected(
            "engine restore, restored manifest, comparison, and evidence-report artifacts are required"
                .to_owned(),
        ));
    };
    let engine_valid = engine.metadata.get("completed").and_then(Value::as_bool) == Some(true)
        && engine
            .metadata
            .get("read_only_media_operation")
            .and_then(Value::as_bool)
            == Some(true)
        && engine.metadata.get("backup_job_id").and_then(Value::as_i64)
            == Some(claim.run.backup_job_id)
        && engine
            .metadata
            .get("engine_media_id")
            .and_then(Value::as_i64)
            == Some(claim.run.expected_engine_media_id)
        && engine
            .metadata
            .get("restore_job_id")
            .and_then(Value::as_i64)
            == Some(restore_job_id_i64)
        && engine.metadata.get("volume").and_then(Value::as_str)
            == Some(claim.run.expected_volume_label.as_str())
        && engine.metadata.get("volume_count").and_then(Value::as_u64)
            == u64::try_from(volumes.len()).ok()
        && engine.metadata.get("volumes") == Some(&ordered_volume_evidence)
        && engine.metadata.get("restore_scope") == Some(&claim.run.restore_scope)
        && engine
            .metadata
            .get("destination")
            .and_then(Value::as_str)
            .is_some_and(|destination| Path::new(destination) == expected_destination);
    let restored_valid = restored
        .metadata
        .get("manifest_digest")
        .and_then(Value::as_str)
        == Some(raw_restored_manifest_digest)
        && restored.sha256 == restored_manifest_sha256;
    let comparison_valid = comparison.metadata.get("matched").and_then(Value::as_bool)
        == Some(true)
        && comparison.metadata.get("restore_scope") == Some(&claim.run.restore_scope)
        && comparison
            .metadata
            .get("expected_digest")
            .and_then(Value::as_str)
            == Some(expected_comparison_digest)
        && comparison
            .metadata
            .get("actual_digest")
            .and_then(Value::as_str)
            == Some(expected_comparison_digest);
    let report_valid = report.metadata.get("complete").and_then(Value::as_bool) == Some(true)
        && report.metadata.get("matched").and_then(Value::as_bool) == Some(true)
        && report.metadata.get("restore_scope") == Some(&claim.run.restore_scope)
        && report
            .metadata
            .get("read_only_media_operation")
            .and_then(Value::as_bool)
            == Some(true)
        && report
            .metadata
            .get("source_manifest_digest")
            .and_then(Value::as_str)
            == Some(expected_comparison_digest)
        && report
            .metadata
            .get("restored_manifest_digest")
            .and_then(Value::as_str)
            == Some(expected_comparison_digest)
        && report
            .metadata
            .get("raw_restored_manifest_digest")
            .and_then(Value::as_str)
            == Some(raw_restored_manifest_digest)
        && report.metadata.get("volume_count").and_then(Value::as_u64)
            == u64::try_from(volumes.len()).ok()
        && report.metadata.get("volumes") == Some(&ordered_volume_evidence);
    if !engine_valid || !restored_valid || !comparison_valid || !report_valid {
        transaction.rollback().await?;
        return Ok(FinalizeRestoreRehearsalResult::Rejected(
            "pass evidence does not prove the exact physical restore and retained-manifest match"
                .to_owned(),
        ));
    }

    let verification_record_id = Uuid::now_v7();
    let started_at = claim
        .run
        .started_at
        .expect("a claimed rehearsal has a start time");
    let verification_evidence = json!({
        "restore_rehearsal_id": claim.run.id,
        "restore_plan_id": claim.run.restore_plan_id,
        "preview_hash": claim.run.preview_hash,
        "source_manifest_artifact_id": claim.run.source_manifest_artifact_id,
        "source_manifest_sha256": claim.run.source_manifest_sha256,
        "retained_manifest_digest": claim.run.source_manifest_digest,
        "source_manifest_digest": expected_comparison_digest,
        "restore_scope": claim.run.restore_scope,
        "restored_manifest_artifact_id": restored.id,
        "restored_manifest_sha256": restored.sha256,
        "comparison_artifact_id": comparison.id,
        "engine_restore_artifact_id": engine.id,
        "bacula_backup_job_id": claim.run.backup_job_id,
        "bacula_restore_job_id": restore_job_id_i64,
        "bacula_media_id": claim.run.expected_engine_media_id,
        "ordered_media_ids": ordered_media_ids,
        "volume_count": claim.run.volume_count,
        "volumes": ordered_volume_evidence,
        "engine_operation_id": expected_engine_operation_id,
        "physical_media_readback": true,
        "matched": true,
        "production_eligible": false,
        "result": result
    });
    sqlx::query(
        "INSERT INTO verification_records
            (id, recovery_point_id, kind, scope, outcome, drive_id, media_ids,
             evidence, correlation_id, started_at, finished_at)
         VALUES ($1, $2, $3, $4, 'passed', $5, $6::uuid[],
                 $7, $8, $9, now())",
    )
    .bind(verification_record_id)
    .bind(claim.run.recovery_point_id)
    .bind(verification_kind)
    .bind(json!({
        "kind": claim.run.restore_scope.get("kind"),
        "restore_scope": claim.run.restore_scope,
        "volume_count": claim.run.volume_count,
        "ordered_media_ids": ordered_media_ids,
        "retained_manifest_digest": claim.run.source_manifest_digest,
        "source_manifest_digest": expected_comparison_digest,
        "destination_subpath": claim.run.destination_subpath
    }))
    .bind(claim.run.drive_id)
    .bind(&ordered_media_ids)
    .bind(&verification_evidence)
    .bind(claim.run.correlation_id)
    .bind(started_at)
    .execute(&mut *transaction)
    .await?;
    let mut pass_result = json!({
        "detail": if selective {
            "selected paths were restored from physical tape into isolation and matched their authenticated manifest scope"
        } else {
            "physical tape was restored again into isolation and matched the retained source manifest"
        },
        "verification_record_id": verification_record_id,
        "restore_test_passed": !selective,
        "selective_restore_test_passed": selective,
        "restore_scope": claim.run.restore_scope,
        "engine_operation_id": expected_engine_operation_id,
        "restore_job_id": restore_job_id_i64,
        "retained_manifest_digest": claim.run.source_manifest_digest,
        "source_manifest_digest": expected_comparison_digest,
        "production_eligible": false,
        "execution_scope": if selective {
            "attended_ordered_volume_selected_path_restore"
        } else {
            "attended_ordered_volume_file_restore"
        },
        "volume_count": claim.run.volume_count,
        "ordered_media_ids": ordered_media_ids,
        "evidence": result
    });
    let current_result = sqlx::query_scalar::<_, Value>(
        "SELECT result FROM restore_rehearsals WHERE id = $1 FOR UPDATE",
    )
    .bind(claim.run.id)
    .fetch_one(&mut *transaction)
    .await?;
    preserve_single_tape_transfer_progress(&mut pass_result, &current_result);
    let updated = sqlx::query(
        "UPDATE restore_rehearsals
         SET state = 'passed', phase = 'passed', result = $1, finished_at = now()
         WHERE id = $2 AND state = 'running' AND phase = 'comparing'",
    )
    .bind(&pass_result)
    .bind(claim.run.id)
    .execute(&mut *transaction)
    .await?;
    if updated.rows_affected() != 1 {
        transaction.rollback().await?;
        return Ok(FinalizeRestoreRehearsalResult::FencedOut);
    }
    sqlx::query(
        "UPDATE job_runs
         SET state = 'completed', engine_operation_id = $1, finished_at = now()
         WHERE id = $2 AND state = 'comparing'",
    )
    .bind(&expected_engine_operation_id)
    .bind(claim.run.job_run_id)
    .execute(&mut *transaction)
    .await?;
    append_job_transition(
        &mut transaction,
        claim.run.job_run_id,
        Some("comparing"),
        "completed",
        "physical recovery replay and retained-manifest comparison passed",
        pass_result.clone(),
        claim.run.correlation_id,
    )
    .await?;
    append_restore_rehearsal_event_in_transaction(
        &mut transaction,
        claim.run.id,
        claim.run.correlation_id,
        "passed",
        pass_result,
        "tapescale-worker",
    )
    .await?;
    release_restore_rehearsal_resources(&mut transaction, &claim.run).await?;
    transaction.commit().await?;
    Ok(FinalizeRestoreRehearsalResult::Passed {
        verification_record_id,
    })
}

pub async fn block_queued_restore_rehearsal_runs(
    pool: &PgPool,
    reason: &str,
) -> Result<u64, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let queued = sqlx::query_as::<_, RestoreRehearsalRunRecord>(&format!(
        "{RESTORE_REHEARSAL_RUN_SELECT} WHERE state = 'queued' FOR UPDATE"
    ))
    .fetch_all(&mut *transaction)
    .await?;
    for run in &queued {
        block_restore_rehearsal_in_transaction(&mut transaction, run, reason).await?;
    }
    transaction.commit().await?;
    Ok(queued.len() as u64)
}

pub async fn recover_expired_restore_rehearsal_runs(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let expired = sqlx::query_as::<_, RestoreRehearsalRunRecord>(&format!(
        "{RESTORE_REHEARSAL_RUN_SELECT}
         WHERE id IN (
             SELECT rehearsal.id
             FROM restore_rehearsals rehearsal
             LEFT JOIN resource_leases drive_lease
               ON drive_lease.id = rehearsal.drive_lease_id
             WHERE rehearsal.state = 'running'
               AND (drive_lease.id IS NULL OR drive_lease.released_at IS NOT NULL
                    OR drive_lease.expires_at <= now()
                    OR EXISTS(
                        SELECT 1
                        FROM restore_rehearsal_volumes volume
                        LEFT JOIN resource_leases media_lease
                          ON media_lease.id = volume.media_lease_id
                        WHERE volume.restore_rehearsal_id = rehearsal.id
                          AND volume.active AND volume.state = 'loaded'
                          AND (media_lease.id IS NULL
                               OR media_lease.released_at IS NOT NULL
                               OR media_lease.expires_at <= now())
                    ))
         ) FOR UPDATE"
    ))
    .fetch_all(&mut *transaction)
    .await?;
    for run in &expired {
        let detail = "a drive or cartridge lease expired during the physical tape read; the rehearsal is interrupted and drive position requires reconciliation";
        let mut result = json!({
            "detail": detail,
            "position_uncertain": true,
            "restore_test_passed": false,
            "reconciliation_required": true
        });
        preserve_single_tape_transfer_progress(&mut result, &run.result);
        let current =
            sqlx::query_scalar::<_, String>("SELECT state FROM job_runs WHERE id = $1 FOR UPDATE")
                .bind(run.job_run_id)
                .fetch_one(&mut *transaction)
                .await?;
        sqlx::query(
            "UPDATE restore_rehearsals
             SET state = 'interrupted', phase = 'interrupted', result = $1,
                 finished_at = now()
             WHERE id = $2 AND state = 'running'",
        )
        .bind(&result)
        .bind(run.id)
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "UPDATE job_runs
             SET state = 'interrupted', failure_class = 'restore_rehearsal_lease_expired',
                 failure_detail = $1, finished_at = now()
             WHERE id = $2 AND finished_at IS NULL",
        )
        .bind(&result)
        .bind(run.job_run_id)
        .execute(&mut *transaction)
        .await?;
        append_job_transition(
            &mut transaction,
            run.job_run_id,
            Some(&current),
            "interrupted",
            detail,
            result.clone(),
            run.correlation_id,
        )
        .await?;
        append_restore_rehearsal_event_in_transaction(
            &mut transaction,
            run.id,
            run.correlation_id,
            "interrupted",
            result,
            "tapescale-worker",
        )
        .await?;
        release_restore_rehearsal_resources(&mut transaction, run).await?;
        mark_drive_motion_uncertain(&mut transaction, run.drive_id, detail).await?;
    }
    transaction.commit().await?;
    Ok(expired.len() as u64)
}

pub async fn quarantine_fenced_restore_rehearsal_run(
    pool: &PgPool,
    claim: &ClaimedRestoreRehearsalRun,
    detail: &str,
) -> Result<bool, sqlx::Error> {
    if detail.is_empty() || detail.len() > 4096 || detail.chars().any(char::is_control) {
        return Ok(false);
    }
    let mut transaction = pool.begin().await?;
    let record = sqlx::query_as::<_, (String, Uuid, Uuid, Uuid)>(
        "SELECT state, drive_id, cartridge_id, correlation_id
         FROM restore_rehearsals WHERE id = $1 FOR UPDATE",
    )
    .bind(claim.run.id)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some((state, drive_id, cartridge_id, correlation_id)) = record else {
        transaction.rollback().await?;
        return Ok(false);
    };
    if state == "passed"
        || drive_id != claim.run.drive_id
        || cartridge_id != claim.run.cartridge_id
        || correlation_id != claim.run.correlation_id
    {
        transaction.rollback().await?;
        return Ok(false);
    }
    mark_drive_motion_uncertain(&mut transaction, drive_id, detail).await?;
    let event_exists = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(
             SELECT 1 FROM restore_rehearsal_events
             WHERE restore_rehearsal_id = $1 AND event_type = 'fenced_out')",
    )
    .bind(claim.run.id)
    .fetch_one(&mut *transaction)
    .await?;
    if !event_exists {
        append_restore_rehearsal_event_in_transaction(
            &mut transaction,
            claim.run.id,
            correlation_id,
            "fenced_out",
            json!({
                "detail": detail,
                "position_uncertain": true,
                "reconciliation_required": true,
                "read_only_media_operation": true
            }),
            "tapescale-worker",
        )
        .await?;
    }
    transaction.commit().await?;
    Ok(true)
}

fn truncate_rows<T>(rows: &mut Vec<T>, limit: usize) -> bool {
    let truncated = rows.len() > limit;
    rows.truncate(limit);
    truncated
}

fn recovery_volume_with_drives(
    volume: RecoveryVolumeRow,
    drives: &[RecoveryDriveRow],
) -> RecoveryVolumeRecord {
    let compatible_qualified_drives = drives
        .iter()
        .filter_map(|drive| compatible_recovery_drive(drive, &volume))
        .collect();
    let available = volume.finalized
        && volume.identity_status == "reconciled"
        && matches!(
            volume.health_status.as_str(),
            "written_verified" | "healthy" | "verified"
        )
        && volume.reserved_by.is_none();
    RecoveryVolumeRecord {
        id: volume.id,
        recovery_point_id: volume.recovery_point_id,
        volume_order: volume.volume_order,
        first_record: volume.first_record,
        last_record: volume.last_record,
        encoded_bytes: volume.encoded_bytes,
        finalized: volume.finalized,
        engine_record_id: volume.engine_record_id,
        cartridge_id: volume.cartridge_id,
        internal_label: volume.internal_label,
        barcode: volume.barcode,
        media_generation: volume.media_generation,
        media_format: volume.media_format,
        on_tape_identity: volume.on_tape_identity,
        identity_status: volume.identity_status,
        health_status: volume.health_status,
        worm: volume.worm,
        reserved_by: volume.reserved_by,
        location_id: volume.location_id,
        location_name: volume.location_name,
        location_kind: volume.location_kind,
        available,
        compatible_qualified_drives,
    }
}

fn compatible_recovery_drive(
    drive: &RecoveryDriveRow,
    volume: &RecoveryVolumeRow,
) -> Option<RecoveryDrivePrerequisite> {
    let matrix_compatible = drive
        .generation
        .and_then(drive_generation)
        .zip(media_format(
            volume.media_generation,
            volume.media_format.as_deref(),
        ))
        .is_some_and(|(drive, media)| can_read(drive, media));
    let physically_qualified_for_media =
        drive.qualified_media.as_array().is_some_and(|qualified| {
            qualified.iter().any(|entry| {
                let cartridge_id = entry
                    .get("cartridge_id")
                    .and_then(Value::as_str)
                    .and_then(|value| Uuid::parse_str(value).ok());
                let generation = entry.get("generation").and_then(Value::as_i64);
                let format = entry.get("format").and_then(Value::as_str);
                cartridge_id == Some(volume.cartridge_id)
                    && generation == volume.media_generation.map(i64::from)
                    && formats_equivalent(format, volume.media_format.as_deref())
            })
        });
    if !physically_qualified_for_media {
        return None;
    }
    let mut compatibility_basis = Vec::new();
    if matrix_compatible {
        compatibility_basis.push("explicit_lto_read_matrix".to_owned());
    }
    if physically_qualified_for_media {
        compatibility_basis.push("exact_g0_1_pair".to_owned());
    }
    Some(RecoveryDrivePrerequisite {
        id: drive.id,
        stable_id: drive.stable_id.clone(),
        generation: drive.generation,
        vendor: drive.vendor.clone(),
        model: drive.model.clone(),
        serial: drive.serial.clone(),
        wwn: drive.wwn.clone(),
        firmware: drive.firmware.clone(),
        observed_path: drive.observed_path.clone(),
        last_observed_at: drive.last_observed_at,
        compatibility_basis,
    })
}

fn formats_equivalent(left: Option<&str>, right: Option<&str>) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => normalize_media_format(left) == normalize_media_format(right),
        (None, None) => true,
        _ => false,
    }
}

fn normalize_media_format(value: &str) -> String {
    value
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .flat_map(char::to_uppercase)
        .collect()
}

const fn drive_generation(generation: i16) -> Option<DriveGeneration> {
    match generation {
        1 => Some(DriveGeneration::Lto1),
        2 => Some(DriveGeneration::Lto2),
        3 => Some(DriveGeneration::Lto3),
        4 => Some(DriveGeneration::Lto4),
        5 => Some(DriveGeneration::Lto5),
        6 => Some(DriveGeneration::Lto6),
        7 => Some(DriveGeneration::Lto7),
        8 => Some(DriveGeneration::Lto8),
        9 => Some(DriveGeneration::Lto9),
        10 => Some(DriveGeneration::Lto10),
        _ => None,
    }
}

fn media_format(generation: Option<i16>, format: Option<&str>) -> Option<MediaFormat> {
    if format.is_some_and(|value| {
        matches!(
            normalize_media_format(value).as_str(),
            "LTO7TYPEM" | "LTO7M" | "M8"
        )
    }) {
        return Some(MediaFormat::Lto7TypeM);
    }
    match generation {
        Some(1) => Some(MediaFormat::Lto1),
        Some(2) => Some(MediaFormat::Lto2),
        Some(3) => Some(MediaFormat::Lto3),
        Some(4) => Some(MediaFormat::Lto4),
        Some(5) => Some(MediaFormat::Lto5),
        Some(6) => Some(MediaFormat::Lto6),
        Some(7) => Some(MediaFormat::Lto7),
        Some(8) => Some(MediaFormat::Lto8),
        Some(9) => Some(MediaFormat::Lto9),
        Some(10) => Some(MediaFormat::Lto10),
        _ => None,
    }
}

fn bound_value_in_place(value: &mut Value, truncated: &mut bool) {
    let original = std::mem::take(value);
    let original_bytes = serde_json::to_vec(&original).expect("a JSON value always serializes");
    let original_sha256 = format!("{:x}", Sha256::digest(&original_bytes));
    let bounded = bounded_json_value(original, 0, truncated);
    let bounded_size = serde_json::to_vec(&bounded)
        .expect("a JSON value always serializes")
        .len();
    if bounded_size > RECOVERY_JSON_VALUE_LIMIT_BYTES {
        *truncated = true;
        *value = json!({
            "_tapescale_truncated": "value exceeded the evidence export bound",
            "original_size_bytes": original_bytes.len(),
            "original_sha256": original_sha256
        });
    } else {
        *value = bounded;
    }
}

fn bounded_json_value(value: Value, depth: usize, truncated: &mut bool) -> Value {
    const MAX_DEPTH: usize = 8;
    const MAX_MEMBERS: usize = 64;
    const MAX_STRING_CHARS: usize = 4 * 1024;

    if depth >= MAX_DEPTH {
        *truncated = true;
        return json!({"_tapescale_truncated": "maximum JSON depth reached"});
    }
    match value {
        Value::String(value) if value.chars().count() > MAX_STRING_CHARS => {
            *truncated = true;
            let mut bounded = value.chars().take(MAX_STRING_CHARS).collect::<String>();
            bounded.push_str("…[truncated]");
            Value::String(bounded)
        }
        Value::Array(values) => {
            let original_len = values.len();
            let mut bounded = values
                .into_iter()
                .take(MAX_MEMBERS)
                .map(|value| bounded_json_value(value, depth + 1, truncated))
                .collect::<Vec<_>>();
            if original_len > MAX_MEMBERS {
                *truncated = true;
                bounded.push(json!({
                    "_tapescale_truncated_items": original_len - MAX_MEMBERS
                }));
            }
            Value::Array(bounded)
        }
        Value::Object(values) => {
            let original_len = values.len();
            let mut bounded = serde_json::Map::new();
            for (key, value) in values.into_iter().take(MAX_MEMBERS) {
                bounded.insert(key, bounded_json_value(value, depth + 1, truncated));
            }
            if original_len > MAX_MEMBERS {
                *truncated = true;
                bounded.insert(
                    "_tapescale_truncated_members".to_owned(),
                    Value::from(original_len - MAX_MEMBERS),
                );
            }
            Value::Object(bounded)
        }
        value => value,
    }
}

pub async fn inventory_counts(pool: &PgPool) -> Result<InventoryCounts, sqlx::Error> {
    sqlx::query_as(
        "SELECT
            (SELECT count(*) FROM installations) AS installations,
            (SELECT count(*) FROM truenas_instances) AS truenas_instances,
            (SELECT count(*) FROM drives) AS drives,
            (SELECT count(*) FROM drives
             WHERE health->>'present' = 'true'
               AND health->>'accessible' = 'true'
               AND last_observed_at >= now() - interval '2 minutes') AS accessible_drives,
            (SELECT count(*) FROM drives
             WHERE reconciled
               AND health->>'present' = 'true'
               AND health->>'accessible' = 'true'
               AND health->>'identity_verified' = 'true'
               AND COALESCE(health->>'identity_conflict', 'false') <> 'true'
               AND last_observed_at >= now() - interval '2 minutes') AS reconciled_drives,
            (SELECT count(*) FROM drives
             WHERE qualification_status = 'physically_qualified') AS qualified_drives,
            (SELECT count(*) FROM cartridges) AS cartridges",
    )
    .fetch_one(pool)
    .await
}

#[cfg(test)]
mod recovery_vault_tests {
    use super::*;

    fn run_volume(run_id: Uuid, order: i32, name: &str) -> DataRunVolumeRecord {
        let now = Utc::now();
        DataRunVolumeRecord {
            id: Uuid::now_v7(),
            single_tape_data_run_id: run_id,
            volume_order: order,
            cartridge_id: Uuid::now_v7(),
            expected_cartridge_label: format!("TAPE-{order}"),
            expected_media_generation: Some(9),
            expected_media_format: Some("LTO-9".to_owned()),
            engine_volume_name: Some(name.to_owned()),
            engine_media_id: None,
            state: "written".to_owned(),
            media_lease_id: Some(Uuid::now_v7()),
            media_fencing_token: Some(i64::from(order)),
            media_write_started_at: Some(now),
            written_at: Some(now),
            verified_at: None,
            encoded_bytes: None,
            first_record: None,
            last_record: None,
            archive_volume_id: None,
            header_sha256: None,
            index_sha256: None,
            tape_file_count: None,
            created_at: now,
            updated_at: now,
        }
    }

    fn volume(cartridge_id: Uuid) -> RecoveryVolumeRow {
        RecoveryVolumeRow {
            id: Uuid::now_v7(),
            recovery_point_id: Uuid::now_v7(),
            volume_order: 1,
            first_record: "file=0:block=0".to_owned(),
            last_record: Some("file=1:block=1".to_owned()),
            encoded_bytes: Some(1024),
            finalized: true,
            engine_record_id: "media-1".to_owned(),
            cartridge_id,
            internal_label: "TS-L9-001".to_owned(),
            barcode: None,
            media_generation: Some(9),
            media_format: Some("LTO-9".to_owned()),
            on_tape_identity: Some("TS-L9-001".to_owned()),
            identity_status: "reconciled".to_owned(),
            health_status: "written_verified".to_owned(),
            worm: false,
            reserved_by: None,
            location_id: None,
            location_name: None,
            location_kind: None,
        }
    }

    fn drive(qualified_media: Value) -> RecoveryDriveRow {
        RecoveryDriveRow {
            id: Uuid::now_v7(),
            stable_id: "scsi:naa.5001".to_owned(),
            generation: Some(9),
            vendor: Some("IBM".to_owned()),
            model: Some("ULTRIUM-HH9".to_owned()),
            serial: Some("DRIVE-001".to_owned()),
            wwn: Some("naa.5001".to_owned()),
            firmware: Some("A1".to_owned()),
            observed_path: Some("/dev/nst0".to_owned()),
            last_observed_at: Some(Utc::now()),
            qualified_media,
        }
    }

    #[test]
    fn missing_readback_setup_evidence_never_offers_destructive_preparation() {
        let blocker = missing_readback_qualification_blocker(Uuid::now_v7(), Uuid::now_v7());
        assert_eq!(blocker.code, "readback_setup_evidence_missing");
        assert_eq!(blocker.action, "open_backup");
        assert_ne!(blocker.action, "prepare_tape");
        assert!(blocker.message.contains("do not run a destructive"));
    }

    #[test]
    fn readback_rejects_known_identity_conflicts_but_allows_post_write_unknown() {
        assert!(readback_identity_status_blocker("foreign").is_some());
        assert!(readback_identity_status_blocker("mismatch").is_some());
        assert!(readback_identity_status_blocker("unknown").is_none());
        assert!(readback_identity_status_blocker("reconciled").is_none());
    }

    #[test]
    fn lto_matrix_never_substitutes_for_exact_physical_pair() {
        let volume = volume(Uuid::now_v7());
        assert!(compatible_recovery_drive(&drive(json!([])), &volume).is_none());
    }

    #[test]
    fn exact_physical_pair_is_exposed_with_an_explicit_basis() {
        let cartridge_id = Uuid::now_v7();
        let volume = volume(cartridge_id);
        let compatible = compatible_recovery_drive(
            &drive(json!([{
                "cartridge_id": cartridge_id,
                "generation": 9,
                "format": "LTO-9"
            }])),
            &volume,
        )
        .expect("the exact passed G0.1 pair should be eligible");
        assert!(compatible
            .compatibility_basis
            .contains(&"exact_g0_1_pair".to_owned()));
    }

    #[test]
    fn evidence_json_values_are_bounded_and_marked() {
        let mut truncated = false;
        let bounded = bounded_json_value(Value::String("x".repeat(20_000)), 0, &mut truncated);
        assert!(truncated);
        assert!(bounded
            .as_str()
            .is_some_and(|value| value.ends_with("…[truncated]")));
    }

    #[test]
    fn restore_manifest_artifact_limit_matches_the_worker_read_bound() {
        assert!(!restore_manifest_artifact_size_supported(0));
        assert!(restore_manifest_artifact_size_supported(
            i64::try_from(RESTORE_MANIFEST_ARTIFACT_MAX_BYTES).expect("fixed limit fits i64")
        ));
        assert!(!restore_manifest_artifact_size_supported(
            i64::try_from(RESTORE_MANIFEST_ARTIFACT_MAX_BYTES + 1)
                .expect("fixed limit plus one fits i64")
        ));
    }

    #[test]
    fn selective_restore_proof_cannot_satisfy_complete_restore_evidence() {
        let complete_digest = "a".repeat(64);
        let selected_digest = "b".repeat(64);
        let complete_scope = json!({
            "kind": "complete_point",
            "selected_manifest_digest": selected_digest
        });
        let selected_scope = json!({
            "kind": "selected_paths",
            "selected_manifest_digest": selected_digest
        });

        assert_eq!(
            restore_scope_expected_manifest_digest(&complete_scope, &complete_digest),
            Some(("restore_test", complete_digest.as_str()))
        );
        assert_eq!(
            restore_scope_expected_manifest_digest(&selected_scope, &complete_digest),
            Some(("selective_restore_test", selected_digest.as_str()))
        );
        assert_eq!(
            restore_scope_expected_manifest_digest(
                &json!({
                    "kind": "selected_paths",
                    "selected_manifest_digest": "not-a-digest"
                }),
                &complete_digest
            ),
            None
        );
    }

    #[test]
    fn restore_scope_limits_operator_requests_but_allows_hard_link_expansion() {
        let expanded_paths = (0..300)
            .map(|index| format!("hard-links/peer-{index:03}"))
            .collect::<Vec<_>>();
        let scope = json!({
            "kind": "selected_paths",
            "requested_paths": ["hard-links/original"],
            "normalized_paths": expanded_paths,
            "manifest_digest": "a".repeat(64),
            "selected_manifest_digest": "b".repeat(64),
            "selection_hash": "c".repeat(64)
        });
        validate_restore_scope(&scope)
            .expect("server-added hard-link peers are not client path requests");

        let too_many_requests = json!({
            "kind": "selected_paths",
            "requested_paths": (0..=crate::data_path::MAX_RESTORE_SELECTION_PATHS)
                .map(|index| format!("requested-{index}"))
                .collect::<Vec<_>>(),
            "normalized_paths": ["requested-0"],
            "manifest_digest": "a".repeat(64),
            "selected_manifest_digest": "b".repeat(64),
            "selection_hash": "c".repeat(64)
        });
        assert!(validate_restore_scope(&too_many_requests).is_err());

        let missing_selected_digest = json!({
            "kind": "selected_paths",
            "requested_paths": ["one"],
            "normalized_paths": ["one"],
            "manifest_digest": "a".repeat(64),
            "selection_hash": "c".repeat(64)
        });
        assert!(validate_restore_scope(&missing_selected_digest).is_err());
    }

    #[test]
    fn selected_restore_scope_is_detected_for_single_volume_execution_gate() {
        assert!(restore_scope_is_selected(
            &json!({"kind": "selected_paths"})
        ));
        assert!(!restore_scope_is_selected(
            &json!({"kind": "complete_point"})
        ));
        assert!(!restore_scope_is_selected(&json!({})));
    }

    #[test]
    fn ordered_bacula_evidence_maps_every_authorized_archive_volume() {
        let run_id = Uuid::now_v7();
        let run_volumes = vec![
            run_volume(run_id, 1, "ARCHIVE-V0001"),
            run_volume(run_id, 2, "ARCHIVE-V0002"),
        ];
        let metadata = json!({
            "volumes": [
                {"media_id": 11, "volume_name": "ARCHIVE-V0001", "volume_bytes": 100},
                {"media_id": 12, "volume_name": "ARCHIVE-V0002", "volume_bytes": 200}
            ],
            "segments": [
                {"volume_name":"ARCHIVE-V0001", "start_file":0, "start_block":0,
                 "end_file":1, "end_block":10},
                {"volume_name":"ARCHIVE-V0002", "start_file":0, "start_block":0,
                 "end_file":2, "end_block":20}
            ]
        });
        let evidence = SingleTapePassEvidence {
            engine_operation_id: "bacula-job:44".to_owned(),
            engine_volume_name: "ARCHIVE-V0001".to_owned(),
            engine_record_id: "bacula-media:11:job:44".to_owned(),
            first_record: "file=0:block=0".to_owned(),
            last_record: Some("file=2:block=20".to_owned()),
            logical_bytes: 250,
            encoded_bytes: 300,
            file_count: 2,
            coverage: json!({"complete":true}),
            full_readback_evidence: json!({"physical_media_readback":true}),
            restore_test_evidence: json!({"outcome":"not_run"}),
            result: json!({}),
        };

        let finalized = validated_backup_volume_evidence(&run_volumes, &metadata, &evidence)
            .expect("ordered multi-volume catalog proof should validate");
        assert_eq!(finalized.len(), 2);
        assert_eq!(finalized[1].engine_media_id, Some(12));
        assert_eq!(finalized[1].engine_record_id, "bacula-media:12:job:44");
        assert_eq!(finalized[1].last_record.as_deref(), Some("file=2:block=20"));
    }

    #[test]
    fn ordered_bacula_evidence_rejects_a_swapped_cartridge_chain() {
        let run_id = Uuid::now_v7();
        let run_volumes = vec![
            run_volume(run_id, 1, "ARCHIVE-V0001"),
            run_volume(run_id, 2, "ARCHIVE-V0002"),
        ];
        let metadata = json!({
            "volumes": [
                {"media_id": 12, "volume_name": "ARCHIVE-V0002", "volume_bytes": 200},
                {"media_id": 11, "volume_name": "ARCHIVE-V0001", "volume_bytes": 100}
            ],
            "segments": [
                {"volume_name":"ARCHIVE-V0002", "start_file":0, "start_block":0,
                 "end_file":1, "end_block":1},
                {"volume_name":"ARCHIVE-V0001", "start_file":0, "start_block":0,
                 "end_file":1, "end_block":1}
            ]
        });
        let evidence = SingleTapePassEvidence {
            engine_operation_id: "bacula-job:44".to_owned(),
            engine_volume_name: "ARCHIVE-V0001".to_owned(),
            engine_record_id: "bacula-media:11:job:44".to_owned(),
            first_record: "file=0:block=0".to_owned(),
            last_record: Some("file=1:block=1".to_owned()),
            logical_bytes: 250,
            encoded_bytes: 300,
            file_count: 2,
            coverage: json!({"complete":true}),
            full_readback_evidence: json!({"physical_media_readback":true}),
            restore_test_evidence: json!({"outcome":"not_run"}),
            result: json!({}),
        };

        assert!(validated_backup_volume_evidence(&run_volumes, &metadata, &evidence).is_err());
    }

    #[test]
    fn completed_catalog_proof_promotes_the_initial_and_continuation_volumes() {
        let run_id = Uuid::now_v7();
        let mut first = run_volume(run_id, 1, "ARCHIVE-V0001");
        first.state = "write_started".to_owned();
        first.written_at = None;
        let volumes = vec![first, run_volume(run_id, 2, "ARCHIVE-V0002")];
        let catalog = vec!["ARCHIVE-V0001".to_owned(), "ARCHIVE-V0002".to_owned()];

        validate_catalog_written_volume_chain(&volumes, &catalog)
            .expect("strict catalog order should prove both written tapes");
    }

    #[test]
    fn completed_catalog_proof_rejects_missing_or_swapped_tapes() {
        let run_id = Uuid::now_v7();
        let volumes = vec![
            run_volume(run_id, 1, "ARCHIVE-V0001"),
            run_volume(run_id, 2, "ARCHIVE-V0002"),
        ];
        assert!(validate_catalog_written_volume_chain(
            &volumes,
            &["ARCHIVE-V0002".to_owned(), "ARCHIVE-V0001".to_owned()]
        )
        .is_err());
        assert!(
            validate_catalog_written_volume_chain(&volumes, &["ARCHIVE-V0001".to_owned()]).is_err()
        );
    }

    #[test]
    fn native_v2_live_samples_accept_pack_pipeline_and_rolling_spool_telemetry() {
        let sample = SingleTapeLiveIoSample {
            phase: SingleTapeLiveIoPhase::BackupWrite,
            sampled_at: Utc::now(),
            sample_window_ms: Some(5_000),
            stale_after_seconds: 20,
            engine_job_id: 42,
            files_processed: 3,
            files_total: Some(10),
            progress_basis: "native_v2_complete_packs",
            archive_entries_per_second: Some(12.5),
            pipeline_bytes_processed: 512,
            pipeline_bytes_total: Some(1_024),
            pipeline_bytes_per_second: Some(128),
            file_daemon_read_bytes_processed: None,
            file_daemon_read_bytes_per_second: None,
            current_file: Some("directory/current-file.bin".to_owned()),
            file_daemon_basis: None,
            tape_read_bytes_per_second: None,
            tape_write_bytes_per_second: Some(100),
            tape_read_counter_available: false,
            tape_write_counter_available: false,
            tape_counters_available: false,
            pipeline_basis: "native_v2_pack_bytes",
            tape_basis: None,
            engine_state: Some("packing_pack"),
            activity: Some(SingleTapeLiveActivity::Buffering),
            progress_idle_ms: Some(0),
            no_progress_timeout_ms: Some(1_800_000),
            spool_bytes: Some(256),
            spool_capacity_bytes: Some(1_024),
            spool_target_bytes: Some(768),
            spool_high_water_bytes: Some(768),
            spool_low_water_bytes: Some(256),
            spool_pack_count: Some(2),
            spool_reclaimed_bytes: Some(2_048),
            spool_file_count: Some(4),
            spool_fill_bytes_per_second: Some(64),
            spool_drain_bytes_per_second: None,
            spool_basis: Some("run_scoped_native_v2_regular_file_bytes"),
        };

        for state in [
            "packing",
            "validating",
            "writing_native_volume",
            "reading_native_volume",
            "refilling_spool",
            "packing_pack",
            "hashing_pack",
            "validating_pack",
            "writing_native_pack",
            "writing_native_volume_header",
            "closing_native_volume",
            "reading_native_pack",
        ] {
            let mut state_sample = sample.clone();
            state_sample.engine_state = Some(state);
            assert!(
                valid_single_tape_live_io_sample(&state_sample),
                "native-v2 live telemetry state {state} should be accepted"
            );
        }
    }

    #[test]
    fn native_v2_ordered_digest_hashes_raw_commitments() {
        let zero_digest = "00".repeat(32);
        assert_eq!(
            native_ordered_digest([zero_digest.as_str()]).as_deref(),
            Some("66687aadf862bd776c8fc18b8e9f8e20089714856ee233b3902a591d0d5f2925")
        );
        assert!(!native_digest_valid(&"AA".repeat(32)));
        assert_eq!(native_ordered_digest(["not-a-digest"]), None);
        assert_eq!(native_ordered_digest(std::iter::empty()), None);
    }

    #[test]
    fn native_v2_store_seal_digest_matches_the_wire_format() {
        use crate::native_format::{NativeArchiveSetSeal, NativeSealedVolume};

        let archive_id = Uuid::now_v7();
        let first_volume_id = Uuid::now_v7();
        let final_volume_id = Uuid::now_v7();
        let source = "11".repeat(32);
        let catalog_root = "22".repeat(32);
        let pack_root = "33".repeat(32);
        let first_index = "44".repeat(32);
        let final_index = "55".repeat(32);
        let completed_at = Utc::now();
        let volumes = vec![
            NativeSealedVolume {
                volume_ordinal: 1,
                archive_volume_id: first_volume_id,
                previous_archive_volume_id: None,
                previous_volume_index_sha256: None,
                index_sha256: first_index.clone(),
                first_pack_ordinal: 1,
                pack_count: 1,
                encoded_bytes: 10,
                logical_bytes: 20,
                entry_count: 2,
            },
            NativeSealedVolume {
                volume_ordinal: 2,
                archive_volume_id: final_volume_id,
                previous_archive_volume_id: Some(first_volume_id),
                previous_volume_index_sha256: Some(first_index.clone()),
                index_sha256: final_index.clone(),
                first_pack_ordinal: 2,
                pack_count: 2,
                encoded_bytes: 30,
                logical_bytes: 50,
                entry_count: 5,
            },
        ];
        let wire_seal = NativeArchiveSetSeal::new(
            archive_id,
            source.clone(),
            catalog_root.clone(),
            pack_root.clone(),
            40,
            70,
            7,
            volumes,
            completed_at,
        )
        .expect("valid wire-format seal");
        let store_digest = native_archive_set_digest(
            archive_id,
            &source,
            &catalog_root,
            &pack_root,
            2,
            3,
            40,
            70,
            7,
            [
                (first_volume_id, first_index.as_str()),
                (final_volume_id, final_index.as_str()),
            ],
        );
        assert_eq!(
            store_digest.as_deref(),
            Some(wire_seal.archive_set_sha256.as_str())
        );

        let changed = native_archive_set_digest(
            archive_id,
            &source,
            &catalog_root,
            &pack_root,
            2,
            3,
            41,
            70,
            7,
            [
                (first_volume_id, first_index.as_str()),
                (final_volume_id, final_index.as_str()),
            ],
        );
        assert_ne!(changed, store_digest);
    }
}
