//! Operator-requested cleanup runs only on the worker, between jobs. The API
//! accepts a backup request ID and never accepts a filesystem path.
use std::{io, path::Path};

use anyhow::{ensure, Result};
use rustix::fs::{open, openat, statat, unlinkat, AtFlags, Dir, FileType, Mode, OFlags};
use sqlx::PgPool;
use uuid::Uuid;

const DIRECTORY: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

fn remove_packs(root: &Path, id: Uuid, retained: &str, ledger: &[(i32, String)]) -> Result<()> {
    let run = id.to_string();
    let expected = root.join(&run);
    ensure!(
        expected == Path::new(retained),
        "Worker spool path differs from this run's original spool"
    );
    let spool = open(root, DIRECTORY, Mode::empty())?;
    let directory = match openat(&spool, run.as_str(), DIRECTORY, Mode::empty()) {
        Err(rustix::io::Errno::NOENT) => return Ok(()),
        other => other?,
    };
    // Check every entry before releasing anything. Work relative to open
    // directories so even a concurrent symlink substitution cannot redirect
    // deletion to a source, evidence or restore tree.
    let mut packs = Vec::new();
    for entry in Dir::read_from(&directory)? {
        let entry = entry?;
        let name = entry.file_name().to_str()?;
        if matches!(name, "." | "..") {
            continue;
        }
        ensure!(
            ledger.iter().any(|(n, path)| *n > 0
                && name == format!("pack-{n:08}")
                && Path::new(path) == expected.join(name)),
            "Unrecognized pack in this spool. Check the contents manually"
        );
        let pack = openat(&directory, name, DIRECTORY, Mode::empty())?;
        let mut files = Vec::new();
        for child in Dir::read_from(&pack)? {
            let child = child?;
            let file = child.file_name().to_str()?;
            if matches!(file, "." | "..") {
                continue;
            }
            let stat = statat(&pack, file, AtFlags::SYMLINK_NOFOLLOW)?;
            let known = file == "include.paths"
                || file
                    .strip_suffix(".dar")
                    .and_then(|s| s.split_once('.'))
                    .is_some_and(|(base, part)| {
                        matches!(base, "archive" | "catalog")
                            && !part.is_empty()
                            && part.bytes().all(|b| b.is_ascii_digit())
                    });
            ensure!(
                known
                    && FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile
                    && stat.st_nlink == 1,
                "Unrecognized file or link in this spool. Check the contents manually"
            );
            files.push(file.to_owned());
        }
        packs.push((name.to_owned(), pack, files));
    }
    for (name, pack, files) in packs {
        for file in files {
            unlinkat(&pack, file.as_str(), AtFlags::empty()).map_err(io::Error::from)?;
        }
        unlinkat(&directory, name.as_str(), AtFlags::REMOVEDIR)?;
    }
    unlinkat(&spool, run.as_str(), AtFlags::REMOVEDIR)?;
    Ok(())
}

pub(super) async fn process(pool: &PgPool, root: &Path) -> Result<()> {
    let mut tx = pool.begin().await?;
    let next = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT q.run_id, s.directory FROM native_spool_releases q
           JOIN retained_native_spools s ON s.run_id = q.run_id
          WHERE q.state = 'queued' ORDER BY q.requested_at LIMIT 1 FOR UPDATE OF q SKIP LOCKED",
    )
    .fetch_optional(&mut *tx)
    .await?;
    let Some((id, retained)) = next else {
        return Ok(());
    };
    let ledger = sqlx::query_as::<_, (i32, String)>(
        "SELECT segment_order, storage_ref FROM single_tape_data_run_segments
          WHERE single_tape_data_run_id = $1 AND segment_kind = 'dar_pack'
            AND native_layout_version = 2 AND spool_state = 'present' AND storage_ref IS NOT NULL
          FOR UPDATE",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    let root = root.to_path_buf();
    let outcome =
        tokio::task::spawn_blocking(move || remove_packs(&root, id, &retained, &ledger)).await?;
    let (state, detail) = match outcome {
        Ok(()) => {
            sqlx::query("UPDATE single_tape_data_run_segments SET spool_state = 'reclaimed',
                  storage_ref = NULL, spool_reclaimed_at = now(), updated_at = now()
                WHERE single_tape_data_run_id = $1 AND segment_kind = 'dar_pack'
                  AND native_layout_version = 2 AND spool_state = 'present' AND storage_ref IS NOT NULL")
                .bind(id).execute(&mut *tx).await?;
            ("released", "Temporary packs released".to_owned())
        }
        Err(e) => ("blocked", e.to_string()),
    };
    sqlx::query("UPDATE native_spool_releases SET state = $2, detail = $3, finished_at = now() WHERE run_id = $1")
        .bind(id).bind(state).bind(detail).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn release_only_known_failed_packs_is_scoped_and_replayable() {
        let root = tempfile::tempdir().unwrap();
        let id = Uuid::new_v4();
        let dir = root.path().join(id.to_string());
        let retained = dir.to_str().unwrap();
        let pack = dir.join("pack-00000006");
        let ledger = [(6, pack.display().to_string())];
        fs::create_dir_all(&pack).unwrap();
        let data = pack.join("archive.000001.dar");
        fs::write(&data, b"data").unwrap();
        let other = root.path().join("evidence");
        fs::write(&other, b"keep").unwrap();
        symlink(&other, pack.join("catalog.1.dar")).unwrap();
        let release = || remove_packs(root.path(), id, retained, &ledger);
        assert!(release().is_err());
        assert!(data.exists());
        fs::remove_file(pack.join("catalog.1.dar")).unwrap();
        assert!(remove_packs(root.path(), id, retained, &[]).is_err());
        assert!(remove_packs(root.path(), id, "/another/root", &ledger).is_err());
        release().unwrap();
        assert!(!dir.exists());
        assert_eq!(fs::read(other).unwrap(), b"keep");
        release().unwrap();
    }
}
