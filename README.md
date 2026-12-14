# TapeScale

[![CI](https://github.com/lilrags16/TapeScale/actions/workflows/ci.yml/badge.svg)](https://github.com/lilrags16/TapeScale/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

TapeScale is a safety-first LTO backup control plane for TrueNAS. It manages standalone SAS tape drives, cartridges, bounded rolling file archives, physical verification evidence, recovery metadata, retention, holds, and custody through a graphical console.

> [!IMPORTANT]
> Version `0.2.0-alpha.12` is an attended evaluation build, not production protection. New backups use **TapeScale Native v2**, a bounded rolling-spool format; existing Native v1 captures remain readable. Multi-tape writing, immediate physical readback, and database-independent full-archive capture/restore are implemented. The Restore page can recover all files or selected paths from a verified Native v2 set. Do not make this alpha the only copy of any data.

## What changed in 0.2

New backups no longer use Bacula. TapeScale now owns the media format and physical workflow while invoking [DAR](https://dar.sourceforge.io/) as a separate archive-codec executable.

The Native v2 path uses independently finalized packs in a bounded spool window:

1. Inventory and SHA-256 hash the selected immutable snapshot.
2. Deterministically group manifest entries into independently recoverable DAR packs, keeping hard links together.
3. Prefill a validated batch of up to 128 GiB (or finish producing a smaller archive) before the first tape motion.
4. Stream only complete packs to tape with uncontested sequential spool reads, reclaim each pack after its tape files close durably, and build the next batch only while parked at a clean filemark.
5. Read the loaded tape's preparation UUID and reject the wrong cartridge.
6. Write a TapeScale volume header, source manifest, typed pack descriptors, isolated catalogs, payload slices, volume index, and trailer.
7. Chain continuation-volume indexes and place a final archive-set seal on the last cartridge.
8. Rewind and immediately read every tape file back, validating its digest and identity bindings.
9. Retain a recovery point only after every volume, pack, chain link, and final seal passes physical readback.

Small files are packaged into large sequential files before they reach tape. A 30 TB archive therefore does not need a 30 TB staging disk: only the configured rolling window is retained. On a rotational spool, production and drain run as separate batches so concurrent seeks do not collapse throughput. If production cannot keep up, TapeScale waits at a complete tape-file boundary instead of starving a partially written tape file.

See [TapeScale Native v2 format](docs/NATIVE_FORMAT.md) for the media contract and current recovery limitations.

## Current functionality

- Rust API, scheduler, privileged worker boundary, PostgreSQL state, and responsive web console
- SAS drive discovery with stable SCSI identity and exact `/dev/nstN` allowlisting
- Guided destructive tape preparation with a machine-readable cartridge UUID at beginning of tape
- Native destructive qualification using deterministic records, two tape files, filemarks, rewind, and full hash readback
- Graphical source browser restricted to named ZFS snapshot directories beneath the read-only source mount
- Bounded-memory source inventory and retained-manifest browsing without an artificial total file-count or logical-byte ceiling
- DAR Full archives with automatic fast Zstandard, fast LZ4, balanced GZIP, or no compression
- Bounded rolling-disk staging with 64 GiB normal packs, a 128 GiB ready batch, and safe filemark refill boundaries
- Ordered attended multi-cartridge continuation at complete pack boundaries without whole-archive staging
- Versioned self-identifying headers, typed pack records, chained indexes, final archive-set seal, per-file checksums, and per-pack database records
- Immediate physical full readback of every written native volume
- Live inventory, packing, staged-byte, current-file, tape-write, tape-read, and attended-handoff status
- Media pools, retention, holds, overwrite evaluation, reservations, custody movements, audit history, and evidence artifacts

## Deploy on TrueNAS

Create two datasets before installing the app:

- `/mnt/tapescale-spool`: a fast Generic/POSIX dataset used as the bounded rolling-pack window. The release defaults are 512 GiB high-water, 128 GiB ready, 32 GiB low-water, and 8 GiB reserved free space; the worker reduces its batch size on smaller filesystems.
- `/mnt/tapescale-restores`: an isolated Generic/POSIX dataset for captures and recovered files. Do not share it over SMB or NFS.

The spool does not need to match the source size. The worker checks space before inventory. With default settings it requires at least 12 GiB free, including an 8 GiB reserve. Larger files need a larger window. With at least 520 GiB free, tape starts or resumes with 128 GiB of validated ready packs unless the producer has already finished a smaller archive. One unusually large file or hard-link allocation group may grow to the separate 384 GiB maximum and must still fit a usable cartridge payload.

In TrueNAS SCALE:

1. Open **Apps → Discover Apps → ⋮ → Install via YAML**.
2. Paste the complete [`compose.truenas.yaml`](compose.truenas.yaml).
3. Edit only the top `x-tapescale-host-settings` block. Set the read-only source root, rolling spool dataset, restore dataset, and same-name non-rewinding tape mapping. The defaults use `/mnt`, `/mnt/tapescale-spool`, `/mnt/tapescale-restores`, and `/dev/nst0`.
4. Install the app and open `http://TRUENAS-IP:18080`.

The alpha Compose file intentionally uses a disposable embedded database password for an isolated test environment. It maps host `/mnt` read-only as `/source`, maps only the spool and restore datasets writable to the worker, exposes one named non-rewinding tape device, and does not mount the Docker socket or host root.

The TrueNAS Compose tracks the GitHub `main` branch and uses `pull_policy: build`. Every explicit install or redeploy therefore resolves and builds the newest `main` commit; a running app does not poll GitHub or replace itself in the background. For code-only updates, redeploy the app. When the Compose structure itself changes, replace the installed YAML with the latest [`compose.truenas.yaml`](https://raw.githubusercontent.com/lilrags16/TapeScale/main/compose.truenas.yaml), reapply the one settings block, and save.

## Prepare a tape

> [!CAUTION]
> **Prepare tape destroys everything on the loaded cartridge.** Use only a blank or expendable scratch tape. Never prepare retained, foreign, WORM, production, or irreplaceable media.

1. Load one blank or expendable tape and wait for the drive to report ready.
2. Open **Prepare tape** from the drive or tape view.
3. Register or select its human-readable inventory label. TapeScale reads the physical LTO generation from the loaded medium and will not accept a guessed capacity.
4. Review the detected drive and cartridge, then choose **Prepare tape** once.
5. Leave the worker and drive running until qualification and identity readback complete.

Qualification writes deterministic 256 KiB records across two tape files, rewinds, verifies every record and filemark, then writes a `TapeScale Native Preparation` header containing the durable cartridge UUID. Later discovery and destructive boundaries read that UUID from tape; the operator does not need to repeatedly type or attest the loaded identity.

A qualification pass applies only to the exact recorded drive, firmware, physically observed media generation, and test. Preparing an eligible empty tape automatically corrects an older catalog generation mismatch. It is not backup or restore proof.

## Run a native backup

The current backup path protects one existing immutable snapshot with a manually started Full archive:

1. In **Backups**, choose a directory inside `.zfs/snapshot/<snapshot-name>` with the graphical browser and save the selection.
2. Choose compression, retention, media policy, and an optional prepared-media pool.
3. Review the server-selected drive and the cartridge identity read directly from tape.
4. Choose the destructive start action. TapeScale repeats eligibility, reservation, lease, source, identity, hold, and overwrite checks under lock and at the physical boundary.
5. Follow the run page through inventory, packing, validation, each tape write, and immediate readback.
6. After the worker unloads the verified volume, insert the next prepared cartridge and confirm it on the run page. TapeScale verifies its preparation UUID before accepting or writing it.
7. After every volume passes, browse the retained source manifest and inspect the recorded volume and evidence set.

Automatic compression selects fast Zstandard. Compression occurs while building each disk pack, not while feeding that pack to tape. Packs contain fixed-size DAR slices and are assigned whole to volumes; an archive can span as many eligible prepared cartridges as its plan requires without staging the complete set.

Cancellation before physical writing leaves the selected tape unchanged. Once a media write starts, cancellation is cooperative and cannot stop kernel tape I/O instantaneously. An interrupted or failed write leaves that cartridge uncertain and no recovery point is created from it. Alpha.12 does not resume a partially written member; retry creates and restages a new archive set.

Terminal jobs can be removed from **Backup Center** with **Delete job**. This is a history-management action: it does not erase tape data, delete recovery points, release protected cartridges, remove manifests, or mutate append-only audit evidence. Active work must be cancelled and reach a terminal state before deletion becomes available.

Use **Choose newer snapshot** when a saved snapshot has expired. Review the proposed timestamp and folder before saving. Keep the snapshot available through readback.

On a failed write, **Release spool space** queues removal of that run’s recorded temporary packs. Check whether you need them for investigation first. This action keeps tapes, backup evidence and job history intact.

## Understanding progress

The running-job page separates counters that mean different things:

- **Inventory** reports source entries and logical bytes discovered.
- **Packing** reports the active pack, bounded spool occupancy, high/low watermarks, reclaimed bytes, and the source path currently reported by DAR.
- **Tape write** and **Tape read** use physical counters for the exact drive.
- **Volume position** reports the current archive volume and completed native tape files.
- **Waiting for tape** names the required continuation and does not consume the active-transfer timeout.

Source logical bytes, compressed archive bytes, and physical device bytes are deliberately not treated as interchangeable. Sparse files, hard links, metadata, compression, padding, headers, and readback make a single synthetic byte percentage misleading.

## Format transition

`tapescale-native-v2` is the default for new operational backups. It is incompatible with Native v1 at the write-layout level, but `tapescale-recovery` retains explicit v1 and v2 readers. Both native formats are incompatible with prior Bacula-written experiments. During upgrade:

- Saved backup profiles migrate to Native v2.
- Untouched queued Native v1 backup requests migrate to v2. The separate G0.2 restore-comparison exercise remains v1 until that workflow has a v2 executor.
- Running, terminal, or media-touched Native v1 rows keep their original format and remain readable as v1 history.
- Failed or media-touched Bacula attempts remain audit history only and are not presented as recoverable archives.
- Scratch media must pass native preparation before its next write.

Do not run preparation on any older cartridge whose contents must be recovered. The main runtime no longer supplies a Bacula recovery path.

## Alpha limitations

- Web restore needs a verified, retained Native v2 full backup, its original drive and room for the entire capture plus the selected output on the restore dataset. See [Restore files](docs/RECOVERY.md#restore-files-in-the-console).
- Clean-host recovery is an attended CLI workflow: capture every ordered tape with `tapescale-recovery capture-native-volume`, then run `restore-native-archive` into an empty isolated destination. It is not yet physically qualified across the supported hardware matrix.
- Immediate readback proves that the exact bytes written to each volume can be read and authenticated; it does not prove that a restored filesystem matches the source.
- Only attended, manually started Full file archives on a standalone drive are operational.
- Tape libraries/changers, automatic snapshot creation, incrementals, encryption/key recovery, and native ZFS send streams are unavailable.
- A single file or hard-link allocation group larger than the configured pack maximum or usable cartridge payload is rejected before tape write; native file-chunk records are not implemented yet.
- Real hardware qualification remains required for supported drive generations, compression modes, spanning, wrong-media handling, interruptions, ACLs, xattrs, sparse files, hard links, and unusual filenames.
- The web alpha has no application authentication or TLS termination. Run it only on an isolated trusted network.

## Local development

The generic Compose stack runs without a physical tape mapping and is suitable for UI/API development:

```sh
cp .env.example .env
./scripts/init-secrets.sh
mkdir -p restore
docker compose up --build
```

Open `http://localhost:8080`. A fresh database contains no fake operational records.

Run source validation with:

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
cargo build --release --locked
node --check web/app.js
```

## Runtime boundaries

| Component | Responsibility | Privilege boundary |
|---|---|---|
| `tapescale-api` | Web/API, graphical browsing, media and operator workflows | Read-only source view; no tape device or Docker socket |
| `tapescale-scheduler` | Durable scheduling, reconciliation, and waiting work | No source, restore, or device access |
| `tapescale-worker` | Source inventory, DAR staging/testing, SAS operations, native tape writing/readback | Exact tape node, read-only source, writable dedicated spool and restore roots, narrowly scoped filesystem capabilities |
| `tapescale-recovery` | `capture-native-volume` verifies and stages each tape; `restore-native-archive` validates the complete set, extracts with pinned DAR, and compares the restored tree with the authenticated manifest | Runs independently of PostgreSQL; requires an attended clean host, every ordered cartridge, an empty destination, and physical qualification |
| PostgreSQL 16 | Product state, leases, identities, evidence, audit and outbox | Private Compose network and persistent volume |
| DAR 2.8.6 | Separately executed file-archive codec | Receives closed literal arguments and operates inside the worker's source/spool boundary; it does not own cartridge identity or tape motion |

## Documentation

- [TapeScale Native v2 format](docs/NATIVE_FORMAT.md)
- [Architecture and authority boundaries](docs/ARCHITECTURE.md)
- [Tape engine decision record](docs/ENGINE-EVALUATION.md)
- [Security and destructive-action gates](docs/SECURITY.md)
- [Qualification ledger](docs/QUALIFICATION.md)
- [Independent recovery runbook](docs/RECOVERY.md)
- [TrueNAS deployment](docs/TRUENAS-DEPLOYMENT.md)
- [Operator workflows](docs/OPERATIONS.md)
- [Product design system](docs/design-system.md)

The qualification ledger and engine decision record describe the active Native v2 architecture and keep physical evidence distinct from implemented software behavior.

## Contributing and security

Contributions are welcome. Start with [CONTRIBUTING.md](CONTRIBUTING.md) and follow the evidence and safety requirements. Report vulnerabilities through the private process in [SECURITY.md](SECURITY.md), not a public issue.

## License

TapeScale is licensed under the [Apache License 2.0](LICENSE). The runtime invokes unmodified DAR and supporting libraries under their own licenses as separate programs; see [third-party runtime notices](THIRD_PARTY_NOTICES.md).
