//! A filemark is one zero-length read. This test replaces only the drive.
//! The DAR executable, tape format, capture, receipts and restore are real.
use super::*;
use crate::{
    native_archive::{DarCompression, DarPackCreateInvocation, StagedDarPack},
    native_format::{NativeSealedVolume, DEFAULT_TAPE_BLOCK_BYTES, NATIVE_ROLLING_FORMAT_VERSION},
};
use std::{
    collections::VecDeque,
    io::{self, Cursor},
};

struct VirtualTape(VecDeque<Cursor<Vec<u8>>>);

impl Read for VirtualTape {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let file = self.0.front_mut().ok_or(io::ErrorKind::UnexpectedEof)?;
        let n = file.read(buf)?;
        if n == 0 {
            self.0.pop_front();
        }
        Ok(n)
    }
}

#[test]
#[ignore = "requires the packaged DAR 2.8.6 executable (run in container CI)"]
fn three_volume_dar_capture_restore_and_corruption() -> Result<()> {
    let dar = PathBuf::from(std::env::var("TAPESCALE_TEST_DAR")?);
    let work = tempfile::tempdir()?;
    let source = work.path().join("source");
    let capture = work.path().join("capture");
    fs::create_dir(&source)?;
    fs::create_dir(&capture)?;
    for n in 1..=3 {
        fs::write(
            source.join(format!("video {n}.mov")),
            vec![n as u8; 131_073],
        )?;
    }
    let manifest = build_manifest_unbounded(&source)?;
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
    let source_sha = sha256_bytes(&manifest_bytes);
    let archive_id = Uuid::new_v4();
    let codec = DarCompression::ZstdFast;
    let mut volumes: Vec<NativeSealedVolume> = Vec::new();
    let mut catalogs = Vec::new();
    let mut digests = Vec::new();
    let mut offset = 0;
    let mut seal_digest = String::new();
    for n in 1..=3 {
        let stage = work.path().join(format!("stage-{n}"));
        fs::create_dir(&stage)?;
        let list = stage.join("include.paths");
        write_dar_pack_inclusion_list(&list, &[format!("video {n}.mov")])?;
        let cmd =
            DarPackCreateInvocation::new(&dar, &source, &stage, &list, n, 64 << 20, codec, 2)?;
        run_dar(&dar, &cmd.args, "create pack")?;
        let pack = StagedDarPack::discover(&stage, &list, n, codec)?;
        assert_eq!(pack.slices.len(), 1);
        let header = NativeV2VolumeHeader {
            format_version: NATIVE_ROLLING_FORMAT_VERSION,
            archive_id,
            cartridge_id: Uuid::new_v4(),
            archive_volume_id: Uuid::new_v4(),
            volume_ordinal: n,
            previous_archive_volume_id: volumes.last().map(|v| v.archive_volume_id),
            previous_volume_index_sha256: volumes.last().map(|v| v.index_sha256.clone()),
            declared_pack_count: None,
            representation: NativeArchiveRepresentation::FileDar,
            compression: codec.native_codec(),
            tape_block_bytes: DEFAULT_TAPE_BLOCK_BYTES,
            source_manifest_sha256: source_sha.clone(),
            created_at: Utc::now(),
        };
        let descriptor = NativePackDescriptor {
            pack_id: Uuid::new_v4(),
            pack_ordinal: n,
            kind: NativePackKind::DarArchive,
            first_tape_file_number: 2,
            tape_file_count: 3,
            archive_offset_bytes: offset,
            encoded_bytes: pack.encoded_bytes,
            logical_bytes: 131_073,
            entry_count: if n == 1 { manifest.entry_count - 2 } else { 1 },
            content_sha256: pack.pack_sha256.clone(),
            catalog_sha256: Some(pack.catalog_sha256.clone()),
        };
        let index = NativeV2VolumeIndex {
            format_version: header.format_version,
            archive_id,
            cartridge_id: header.cartridge_id,
            archive_volume_id: header.archive_volume_id,
            volume_ordinal: n,
            previous_archive_volume_id: header.previous_archive_volume_id,
            previous_volume_index_sha256: header.previous_volume_index_sha256.clone(),
            source_manifest_sha256: source_sha.clone(),
            total_encoded_bytes: pack.encoded_bytes,
            total_logical_bytes: descriptor.logical_bytes,
            total_entries: descriptor.entry_count,
            packs: vec![descriptor.clone()],
        };
        volumes.push(NativeSealedVolume {
            volume_ordinal: n,
            archive_volume_id: header.archive_volume_id,
            previous_archive_volume_id: header.previous_archive_volume_id,
            previous_volume_index_sha256: header.previous_volume_index_sha256.clone(),
            index_sha256: index.payload_sha256()?,
            first_pack_ordinal: n,
            pack_count: 1,
            encoded_bytes: pack.encoded_bytes,
            logical_bytes: descriptor.logical_bytes,
            entry_count: descriptor.entry_count,
        });
        offset += pack.encoded_bytes;
        catalogs.push(pack.catalog_sha256);
        digests.push(pack.pack_sha256);
        let mut files = vec![
            manifest_bytes.clone(),
            descriptor.encode()?,
            fs::read(pack.catalog_path)?,
            fs::read(&pack.slices[0].path)?,
            index.encode()?,
        ];
        let trailer = if n == 3 {
            let seal = NativeArchiveSetSeal::new(
                archive_id,
                source_sha.clone(),
                ordered_sha256_digest(catalogs.iter().map(String::as_str))?,
                ordered_sha256_digest(digests.iter().map(String::as_str))?,
                offset,
                manifest.logical_bytes,
                manifest.entry_count,
                volumes.clone(),
                Utc::now(),
            )?;
            seal_digest.clone_from(&seal.archive_set_sha256);
            files.push(seal.encode()?);
            NativeV2VolumeTrailer::from_index_with_archive_set_seal(&index, &seal, Utc::now())?
        } else {
            NativeV2VolumeTrailer::from_index(&index, Utc::now())?
        };
        files.push(trailer.encode()?);
        let control = CaptureControl {
            header_sha256: sha256_bytes(&header.encode()?),
            index_sha256: index.payload_sha256()?,
            bytes: AtomicU64::new(0),
            cancellation: CancellationToken::new(),
        };
        let read = |files: Vec<Vec<u8>>, path: &Path| {
            let tape = VirtualTape(files.into_iter().map(Cursor::new).collect());
            capture_native_v2_volume_inner(
                tape,
                path,
                header.encode()?,
                header.clone(),
                Some(&control),
            )
        };
        let temp = work.path().join("receiving");
        fs::create_dir(&temp)?;
        if n == 2 {
            let mut corrupt = files.clone();
            corrupt[3][0] ^= 1;
            let bad = tempfile::tempdir()?;
            assert!(read(corrupt, bad.path()).is_err());
        }
        let prepared = read(files, &temp)?;
        validate_new_v2_capture(&capture, &prepared.receipt)?;
        commit_v2_capture(&capture, &temp, prepared)?;
        if n < 3 {
            assert!(validate_v2_capture_set(&load_v2_capture_receipts(&capture)?, true).is_err());
        }
    }
    fs::rename(&source, work.path().join("unavailable"))?;
    let full = work.path().join("full");
    fs::create_dir(&full)?;
    restore_native_archive(&capture, &full, &dar, 2)?;
    let selected = work.path().join("selected");
    fs::create_dir(&selected)?;
    let selection = ManifestSelectionRequest::SelectedPaths {
        paths: vec!["video 2.mov".to_owned()],
    };
    let control = RestoreControl {
        archive_set_sha256: seal_digest,
        selection_hash: resolve_manifest_selection(&manifest, &selection)?.selection_hash,
        selection,
        cancellation: CancellationToken::new(),
        progress: tokio::sync::watch::channel(("restoring", String::new())).0,
    };
    restore_selected(&capture, &selected, &dar, 2, &control)?;
    assert_eq!(fs::read_dir(&selected)?.count(), 1);
    assert_eq!(fs::read(selected.join("video 2.mov"))?, vec![2; 131_073]);
    Ok(())
}
