use std::{fs, path::PathBuf};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tapescale::recovery::{capture_native_volume, restore_native_archive};

const MAX_BUNDLE_MANIFEST_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Parser)]
#[command(
    name = "tapescale-recovery",
    version,
    about = "Independent TapeScale recovery and evidence utility",
    long_about = "Independently inspects recovery bundles, captures and validates TapeScale Native tape volumes, and restores a complete captured DAR archive without the TapeScale database."
)]
struct Arguments {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Inspect and validate the non-secret manifest of a portable recovery bundle.
    InspectBundle { path: PathBuf },
    /// Print the independent clean-host recovery sequence.
    Runbook,
    /// Print the honest hardware/format qualification boundary.
    Qualification,
    /// Rewind, stream, and independently verify one TapeScale Native volume.
    CaptureNativeVolume {
        /// Exact non-rewinding Linux tape device (for example /dev/nst0).
        #[arg(long)]
        device: PathBuf,
        /// Existing real directory that will hold all volumes of one archive.
        #[arg(long)]
        archive_dir: PathBuf,
        /// Exact mt-st executable used only for rewind.
        #[arg(long, default_value = "/usr/bin/mt-st")]
        mt: PathBuf,
    },
    /// Validate a complete captured native archive and extract it with DAR.
    RestoreNativeArchive {
        /// Existing directory populated by CaptureNativeVolume.
        #[arg(long)]
        archive_dir: PathBuf,
        /// Existing, empty, real directory that will receive restored files.
        #[arg(long)]
        destination: PathBuf,
        /// Exact DAR executable.
        #[arg(long, default_value = "/usr/local/bin/dar")]
        dar: PathBuf,
        /// DAR decompression worker count.
        #[arg(long, default_value_t = 4, value_parser = clap::value_parser!(u16).range(1..=64))]
        threads: u16,
    },
}

#[derive(Debug, Deserialize, Serialize)]
struct RecoveryBundleManifest {
    format: String,
    format_version: u32,
    created_at: String,
    installation_id: String,
    catalog_export: Artifact,
    media_map: Artifact,
    key_package_reference: String,
    required_software: Vec<SoftwareRequirement>,
}

#[derive(Debug, Deserialize, Serialize)]
struct Artifact {
    file: String,
    sha256: String,
}

#[derive(Debug, Deserialize, Serialize)]
struct SoftwareRequirement {
    component: String,
    version: String,
}

fn main() -> Result<()> {
    match Arguments::parse().command {
        Command::InspectBundle { path } => inspect_bundle(&path),
        Command::Runbook => {
            println!(
                "1. Start from a clean qualified Linux host.\n\
                 2. Verify this CLI and engine packages against independently stored digests.\n\
                 3. Inspect the bundle; keep the key package separate until requested.\n\
                 4. For each ordered TapeScale Native volume, run capture-native-volume; the CLI reads its identity, payload hashes, index, and trailer directly from tape.\n\
                 5. After every required volume is present, run restore-native-archive into an empty isolated destination.\n\
                 6. Review the retained source manifest and restored tree before any explicit cutover.\n\n\
                 See docs/RECOVERY.md. This path is implemented but still requires qualification on the exact drive, media generation, metadata, and failure matrix."
            );
            Ok(())
        }
        Command::Qualification => {
            println!(
                "{}",
                serde_json::to_string_pretty(&tapescale::qualification::report())?
            );
            Ok(())
        }
        Command::CaptureNativeVolume {
            device,
            archive_dir,
            mt,
        } => capture_native_volume(&device, &archive_dir, &mt),
        Command::RestoreNativeArchive {
            archive_dir,
            destination,
            dar,
            threads,
        } => restore_native_archive(&archive_dir, &destination, &dar, threads),
    }
}

fn inspect_bundle(path: &PathBuf) -> Result<()> {
    let metadata = fs::metadata(path).with_context(|| format!("cannot stat {}", path.display()))?;
    anyhow::ensure!(metadata.is_file(), "bundle manifest must be a regular file");
    anyhow::ensure!(
        metadata.len() <= MAX_BUNDLE_MANIFEST_BYTES,
        "bundle manifest exceeds the 16 MiB safety limit"
    );
    let bytes = fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    let manifest: RecoveryBundleManifest =
        serde_json::from_slice(&bytes).context("invalid recovery bundle manifest")?;
    anyhow::ensure!(
        manifest.format == "tapescale-recovery-bundle",
        "unknown bundle format"
    );
    anyhow::ensure!(
        manifest.format_version == 1,
        "unsupported bundle format version"
    );
    validate_artifact(&manifest.catalog_export)?;
    validate_artifact(&manifest.media_map)?;
    anyhow::ensure!(
        !manifest.key_package_reference.trim().is_empty(),
        "key package reference is missing"
    );

    let digest = Sha256::digest(&bytes);
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "valid": true,
            "manifest_sha256": format!("{digest:x}"),
            "format_version": manifest.format_version,
            "created_at": manifest.created_at,
            "installation_id": manifest.installation_id,
            "catalog_export": manifest.catalog_export,
            "media_map": manifest.media_map,
            "key_package_reference": manifest.key_package_reference,
            "required_software": manifest.required_software,
            "notice": "Manifest inspection does not constitute a physical restore test."
        }))?
    );
    Ok(())
}

fn validate_artifact(artifact: &Artifact) -> Result<()> {
    anyhow::ensure!(!artifact.file.is_empty(), "artifact filename is empty");
    anyhow::ensure!(
        !artifact.file.starts_with('/') && !artifact.file.split('/').any(|part| part == ".."),
        "artifact filename escapes the recovery bundle"
    );
    anyhow::ensure!(
        artifact.sha256.len() == 64 && artifact.sha256.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "artifact SHA-256 must contain exactly 64 hexadecimal characters"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artifact_paths_cannot_escape_bundle() {
        let artifact = Artifact {
            file: "../catalog.sql".to_owned(),
            sha256: "0".repeat(64),
        };
        assert!(validate_artifact(&artifact).is_err());
    }
}
