use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    ffi::OsStr,
    fs::{self, File},
    io::{ErrorKind, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use walkdir::WalkDir;

const MACOS_SYSTEM_ENTRIES: &[&str] = &[
    ".Spotlight-V100",
    ".fseventsd",
    ".Trashes",
    ".TemporaryItems",
    ".DocumentRevisions-V100",
    ".apdisk",
    ".metadata_never_index",
    ".com.apple.timemachine.donotpresent",
    ".com.apple.timemachine.supported",
];

#[derive(clap::Subcommand)]
pub enum Action {
    /// Record app versions and hashes, check hbmenu and snapshot exported saves
    Snapshot {
        card: PathBuf,
        archive: PathBuf,
        /// Refresh app versions and integrity without copying saves again
        #[arg(long)]
        no_saves: bool,
    },
    /// Resume one file, verify SHA-256 and refuse to replace different content
    Copy {
        source: PathBuf,
        destination: PathBuf,
    },
    /// Remove macOS metadata and AppleDouble junk from an offline SD card
    Clean { card: PathBuf },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CopyOutcome {
    Copied,
    Resumed,
    AlreadyVerified,
}

impl CopyOutcome {
    fn as_str(self) -> &'static str {
        match self {
            Self::Copied => "copied",
            Self::Resumed => "resumed",
            Self::AlreadyVerified => "already_verified",
        }
    }
}

fn print_json(value: &Value) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

/// A path below the card, written the same on every system ("switch/app.nro").
fn on_card(rel: &Path) -> String {
    let text = rel.to_string_lossy();
    if cfg!(windows) { text.replace('\\', "/") } else { text.into_owned() }
}

fn path_exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// Everything that is left to read goes into the checksum.
fn feed(mut from: impl Read, sha: &mut Sha256) -> std::io::Result<()> {
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        match from.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => sha.update(&buf[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

fn hash(path: &Path) -> Result<String> {
    let mut sha = Sha256::new();
    feed(File::open(path)?, &mut sha)?;
    Ok(sha.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn copy(src: &Path, dst: &Path) -> Result<CopyOutcome> {
    ensure!(src.is_file(), "Missing source {}", src.display());
    let parent = dst.parent().context("Destination has no parent folder")?;
    ensure!(
        parent.is_dir(),
        "Destination folder does not exist: {}",
        parent.display()
    );

    if path_exists(dst)? {
        let meta = fs::symlink_metadata(dst)?;
        ensure!(
            meta.is_file(),
            "Destination is not a regular file: {}",
            dst.display()
        );
        ensure!(
            hash(src)? == hash(dst)?,
            "Destination differs: {}",
            dst.display()
        );
        return Ok(CopyOutcome::AlreadyVerified);
    }

    let mut name = dst.as_os_str().to_os_string();
    name.push(".ns2bench-part");
    let part = PathBuf::from(name);
    if path_exists(&part)? {
        let meta = fs::symlink_metadata(&part)?;
        ensure!(meta.is_file(), "Invalid partial file: {}", part.display());
    }

    let mut input = File::open(src)?;
    let source_len = input.metadata()?.len();
    let mut output = File::options()
        .read(true)
        .append(true)
        .create(true)
        .open(&part)?;
    let resumed_len = output.metadata()?.len();
    ensure!(
        resumed_len <= source_len,
        "Oversized partial file: {}",
        part.display()
    );

    let mut source_prefix = Sha256::new();
    let mut partial_hash = Sha256::new();
    feed((&mut input).take(resumed_len), &mut source_prefix)?;
    feed(&mut output, &mut partial_hash)?;
    ensure!(
        source_prefix.finalize() == partial_hash.finalize(),
        "Partial file differs: {}",
        part.display()
    );

    std::io::copy(&mut input, &mut output)?;
    output.sync_all()?;
    drop(output);
    ensure!(hash(src)? == hash(&part)?, "Copy verification failed");
    ensure!(!path_exists(dst)?, "Destination appeared during copy");
    fs::rename(&part, dst)?;
    Ok(if resumed_len > 0 {
        CopyOutcome::Resumed
    } else {
        CopyOutcome::Copied
    })
}

fn version(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut buf = [0u8; 56];
    file.read_exact(&mut buf[..28]).ok()?;
    if &buf[16..20] != b"NRO0" {
        return None;
    }
    // NRO0 header offset 0x18 points at the appended asset header.
    let asset_base = u32::from_le_bytes(buf[24..28].try_into().ok()?) as u64;
    file.seek(SeekFrom::Start(asset_base)).ok()?;
    file.read_exact(&mut buf[..48]).ok()?;
    if &buf[..4] != b"ASET" {
        return None;
    }
    // ASET header: NACP offset at 0x18 and NACP size at 0x20.
    let nacp_offset = u64::from_le_bytes(buf[24..32].try_into().ok()?);
    let nacp_size = u64::from_le_bytes(buf[32..40].try_into().ok()?);
    if nacp_size < 0x3070 {
        return None;
    }
    let display_version = asset_base.checked_add(nacp_offset)?.checked_add(0x3060)?;
    file.seek(SeekFrom::Start(display_version)).ok()?;
    file.read_exact(&mut buf[..16]).ok()?;
    let end = buf[..16].iter().position(|byte| *byte == 0).unwrap_or(16);
    let value = std::str::from_utf8(&buf[..end]).ok()?.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn is_macos_system_entry(name: &str) -> bool {
    MACOS_SYSTEM_ENTRIES.contains(&name)
}

fn is_macos_junk_name(name: &OsStr) -> bool {
    let name = name.to_string_lossy();
    let name = name.as_ref();
    name == ".DS_Store" || name.starts_with("._") || is_macos_system_entry(name)
}

fn is_apple_double(path: &Path) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut head = [0u8; 4];
    file.read_exact(&mut head).is_ok() && head == [0x00, 0x05, 0x16, 0x07]
}

fn clean(card: &Path) -> Result<Value> {
    let card = card.canonicalize().with_context(|| card.display().to_string())?;
    ensure!(card.join("switch").is_dir(), "Expected a Switch SD root");
    // (a project or a home folder can have a folder called "switch" too)
    ensure!(!card.join(".git").exists() && !ns2bench_core::config::home().starts_with(&card), "{} is not an SD card", card.display());
    let mut removed = 0usize;
    let mut skipped = Vec::new();
    let mut failed = Vec::new();

    // Handle the usual top-level macOS folders first so large Trash or Spotlight
    // trees are not walked entry by entry just to delete them.
    for name in MACOS_SYSTEM_ENTRIES {
        let path = card.join(name);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() => match fs::remove_dir_all(&path) {
                Ok(()) => removed += 1,
                Err(error) => failed.push(json!({
                    "path": path.display().to_string(),
                    "error": error.to_string(),
                })),
            },
            Ok(_) => match fs::remove_file(&path) {
                Ok(()) => removed += 1,
                Err(error) => failed.push(json!({
                    "path": path.display().to_string(),
                    "error": error.to_string(),
                })),
            },
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => failed.push(json!({
                "path": path.display().to_string(),
                "error": error.to_string(),
            })),
        }
    }

    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for item in WalkDir::new(&card)
        .follow_links(false)
        .min_depth(1)
        .into_iter()
        .filter_entry(|entry| {
            !(entry.depth() == 1 && is_macos_system_entry(&entry.file_name().to_string_lossy()))
        })
    {
        let entry = match item {
            Ok(entry) => entry,
            Err(error) => {
                failed.push(json!({
                    "path": error.path().map(|path| path.display().to_string()).unwrap_or_default(),
                    "error": error.to_string(),
                }));
                continue;
            }
        };
        let name = entry.file_name().to_string_lossy();
        let name = name.as_ref();
        if entry.file_type().is_dir() {
            if name == ".DS_Store" || is_macos_system_entry(name) {
                dirs.push((entry.path().to_path_buf(), entry.depth()));
            }
            continue;
        }
        if name == ".DS_Store" || is_macos_system_entry(name) {
            files.push(entry.into_path());
        } else if name.starts_with("._") {
            if entry.file_type().is_file() && is_apple_double(entry.path()) {
                files.push(entry.into_path());
            } else {
                let relative = entry.path().strip_prefix(&card).unwrap_or(entry.path());
                skipped.push(on_card(relative));
            }
        }
    }

    dirs.sort_by_key(|(_, depth)| std::cmp::Reverse(*depth));
    for (dir, _) in dirs {
        match fs::remove_dir_all(&dir) {
            Ok(()) => removed += 1,
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => failed.push(json!({
                "path": dir.display().to_string(),
                "error": error.to_string(),
            })),
        }
    }
    for file in files {
        match fs::remove_file(&file) {
            Ok(()) => removed += 1,
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) if error.kind() == ErrorKind::IsADirectory => {
                match fs::remove_dir_all(&file) {
                    Ok(()) => removed += 1,
                    Err(error) => failed.push(json!({
                        "path": file.display().to_string(),
                        "error": error.to_string(),
                    })),
                }
            }
            Err(error) => failed.push(json!({
                "path": file.display().to_string(),
                "error": error.to_string(),
            })),
        }
    }

    Ok(json!({
        "card": card,
        "removed": removed,
        "skipped": skipped,
        "failed": failed,
    }))
}

fn hbmenu_ok(card: &Path) -> Result<bool> {
    let path = card.join("hbmenu.nro");
    if !path.is_file() {
        return Ok(false);
    }
    let len = path.metadata()?.len();
    let mut head = [0u8; 28];
    if File::open(&path)?.read_exact(&mut head).is_err() || &head[16..20] != b"NRO0" {
        return Ok(false);
    }
    let asset_base = u32::from_le_bytes(head[24..28].try_into()?) as u64;
    Ok(asset_base <= len)
}

fn snapshot(card: &Path, archive: &Path, copy_saves: bool) -> Result<Value> {
    let card = card.canonicalize()?;
    ensure!(card.join("switch").is_dir(), "Expected a Switch SD root");
    fs::create_dir_all(archive)?;
    let archive = archive.canonicalize()?;
    ensure!(
        !archive.starts_with(&card),
        "Store backups outside the card"
    );

    let now = SystemTime::now().duration_since(UNIX_EPOCH)?;
    let id = format!("{}-{}", ns2bench_core::logs::stamp(), now.as_nanos());
    let dir = archive.join(&id);
    fs::create_dir(&dir)?;

    let mut apps = serde_json::Map::new();
    let mut saves = 0usize;
    for sub in [
        "switch",
        "JKSV",
        "nx2-flow",
        "nx2-relink",
        "retroarch/saves",
        "retroarch/states",
        "Civ-Autoloader-S2",
        "hbmenu.nro",
    ] {
        let root = card.join(sub);
        if !root.try_exists()? {
            continue;
        }
        let tree = WalkDir::new(root)
            .follow_root_links(false)
            .into_iter()
            .filter_entry(|entry| {
                if is_macos_junk_name(entry.file_name()) {
                    return false;
                }
                let Ok(rel) = entry.path().strip_prefix(&card) else {
                    return false;
                };
                let rel = on_card(rel);
                if !entry.file_type().is_dir() {
                    return true;
                }
                match sub {
                    "switch" => {
                        entry.depth() <= 1
                            || rel.starts_with("switch/Checkpoint/")
                            || rel.starts_with("switch/hozon/backups")
                            || rel.starts_with("switch/JKSV/")
                    }
                    "nx2-flow" | "nx2-relink" => {
                        if sub == "nx2-relink" && rel.starts_with("nx2-relink/.donor-saves") {
                            return true;
                        }
                        if entry.depth() == 1 {
                            sub == "nx2-relink"
                                || (entry.file_name().len() == 16
                                    && entry
                                        .file_name()
                                        .to_string_lossy()
                                        .chars()
                                        .all(|c| c.is_ascii_hexdigit()))
                        } else {
                            entry.depth() != 2
                                || matches!(
                                    entry.file_name().to_str(),
                                    Some(
                                        "save"
                                            | "saves"
                                            | "lfs-save"
                                            | "lfs-saves"
                                            | "save.archive"
                                    )
                                )
                        }
                    }
                    _ => true,
                }
            });
        for item in tree {
            let entry = item?;
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let rel = path.strip_prefix(&card)?;
            let key = on_card(rel);
            if ((sub == "switch" && entry.depth() <= 2) || sub == "hbmenu.nro")
                && key.to_ascii_lowercase().ends_with(".nro")
            {
                apps.insert(
                    key.to_string(),
                    json!({"version": version(path), "sha256": hash(path)?}),
                );
                continue;
            }
            let export = match sub {
                "switch" => [
                    "switch/Checkpoint/saves/",
                    "switch/Checkpoint/device/",
                    "switch/JKSV/",
                    "switch/hozon/backups/",
                ]
                .iter()
                .any(|prefix| key.starts_with(prefix)),
                "nx2-flow" | "nx2-relink" => entry.depth() >= 3,
                "hbmenu.nro" => false,
                _ => true,
            };
            if export && copy_saves {
                let dst = dir.join(rel);
                fs::create_dir_all(dst.parent().unwrap())?;
                copy(path, &dst).with_context(|| key.to_string())?;
                saves += 1;
            }
        }
    }

    let valid = hbmenu_ok(&card)?;
    let last = archive.join("latest.json");
    let previous: Option<Value> = if last.try_exists()? {
        Some(serde_json::from_slice(&fs::read(&last)?)?)
    } else {
        None
    };
    let mut changed = BTreeSet::new();
    match previous.as_ref().and_then(|value| value.get("apps")) {
        Some(Value::Object(old_apps)) => {
            for key in old_apps.keys().chain(apps.keys()) {
                if old_apps.get(key) != apps.get(key) {
                    changed.insert(key.clone());
                }
            }
        }
        _ => changed.extend(apps.keys().cloned()),
    }

    let report = json!({
        "snapshot": dir,
        "hbmenu_header_ok": valid,
        "apps": apps,
        "new_or_changed": changed,
        "exported_files": saves,
        "save_snapshot": copy_saves,
    });
    let data = serde_json::to_vec_pretty(&report)?;
    fs::write(dir.join("inventory.json"), &data)?;
    fs::write(dir.join("latest.tmp"), data)?;
    fs::rename(dir.join("latest.tmp"), last)?;
    ensure!(
        valid,
        "Snapshot saved to {}, but hbmenu.nro is missing or invalid",
        dir.display()
    );
    Ok(report)
}

pub fn run(action: Action, raw: bool) -> Result<()> {
    match action {
        Action::Copy {
            source,
            destination,
        } => {
            let outcome = copy(&source, &destination).with_context(|| format!("Could not copy {} to {}", source.display(), destination.display()))?;
            let report = json!({
                "source": source,
                "destination": destination,
                "result": outcome.as_str(),
                "sha256": hash(&destination)?,
            });
            if raw {
                print_json(&report)?;
            } else {
                println!(
                    "{}: {} -> {}",
                    outcome.as_str(),
                    source.display(),
                    destination.display()
                );
            }
        }
        Action::Snapshot {
            card,
            archive,
            no_saves,
        } => {
            let report = snapshot(&card, &archive, !no_saves)?;
            if raw {
                print_json(&report)?;
            } else {
                let apps = report["apps"].as_object().map_or(0, |map| map.len());
                let changed = report["new_or_changed"]
                    .as_array()
                    .map_or(0, |items| items.len());
                println!("snapshot: {}", report["snapshot"].as_str().unwrap_or("?"));
                println!(
                    "hbmenu: ok; apps: {apps}; exported saves: {}",
                    report["exported_files"]
                );
                println!("new or changed: {changed}");
            }
        }
        Action::Clean { card } => {
            let report = clean(&card)?;
            let failed = report["failed"].as_array().map_or(0, |items| items.len());
            if raw {
                print_json(&report)?;
            } else {
                println!(
                    "removed {} macOS metadata entries from {}",
                    report["removed"],
                    report["card"].as_str().unwrap_or("?")
                );
                if let Some(skipped) = report["skipped"].as_array() {
                    if !skipped.is_empty() {
                        println!("kept {} non-AppleDouble ._ entries", skipped.len());
                    }
                }
                if failed > 0 {
                    println!("left {failed} protected macOS metadata entries");
                }
            }
            ensure!(
                failed == 0,
                "{failed} macOS metadata entries could not be removed"
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_TEMP: AtomicUsize = AtomicUsize::new(1);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "ns2bench-sd-{}-{}-{}",
                std::process::id(),
                label,
                NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write(path: &Path, data: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, data).unwrap();
    }

    fn fake_nro(path: &Path, display_version: &str) {
        let asset_base = 0x1000usize;
        let nacp_offset = 0x80usize;
        let mut data = vec![0u8; asset_base + nacp_offset + 0x3070];
        data[16..20].copy_from_slice(b"NRO0");
        data[24..28].copy_from_slice(&(asset_base as u32).to_le_bytes());
        data[asset_base..asset_base + 4].copy_from_slice(b"ASET");
        data[asset_base + 24..asset_base + 32].copy_from_slice(&(nacp_offset as u64).to_le_bytes());
        data[asset_base + 32..asset_base + 40].copy_from_slice(&0x4000u64.to_le_bytes());
        let version_at = asset_base + nacp_offset + 0x3060;
        data[version_at..version_at + display_version.len()]
            .copy_from_slice(display_version.as_bytes());
        write(path, &data);
    }

    #[test]
    fn reads_nro_display_version() {
        let temp = TempDir::new("version");
        let valid = temp.path().join("app.nro");
        fake_nro(&valid, "2.4.1");
        assert_eq!(version(&valid).as_deref(), Some("2.4.1"));

        let invalid = temp.path().join("bad.nro");
        write(&invalid, b"not an NRO");
        assert_eq!(version(&invalid), None);
    }

    #[test]
    fn checksums_are_sha256_in_hex() {
        let temp = TempDir::new("hash");
        write(&temp.path().join("abc"), b"abc");
        assert_eq!(hash(&temp.path().join("abc")).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn copy_resumes_only_a_matching_prefix_and_rejects_conflicts() {
        let temp = TempDir::new("copy");
        let source = temp.path().join("source.bin");
        write(&source, b"abcdefghij");
        let destination = temp.path().join("out/copy.bin");
        fs::create_dir_all(destination.parent().unwrap()).unwrap();
        let partial = temp.path().join("out/copy.bin.ns2bench-part");
        write(&partial, b"abcde");

        assert_eq!(copy(&source, &destination).unwrap(), CopyOutcome::Resumed);
        assert_eq!(fs::read(&destination).unwrap(), b"abcdefghij");
        assert!(!partial.exists());
        assert_eq!(
            copy(&source, &destination).unwrap(),
            CopyOutcome::AlreadyVerified
        );

        let conflict_source = temp.path().join("conflict.bin");
        write(&conflict_source, b"abcdefghij");
        let conflict_destination = temp.path().join("conflict/copy.bin");
        fs::create_dir_all(conflict_destination.parent().unwrap()).unwrap();
        let conflict_partial = temp.path().join("conflict/copy.bin.ns2bench-part");
        write(&conflict_partial, b"xxxxx");
        assert!(copy(&conflict_source, &conflict_destination).is_err());
        assert_eq!(fs::read(&conflict_partial).unwrap(), b"xxxxx");
        assert!(!conflict_destination.exists());

        let different = temp.path().join("different.bin");
        write(&different, b"abcdefghik");
        assert!(copy(&different, &destination).is_err());
    }

    #[test]
    fn snapshot_tracks_versions_saves_changes_and_skips_macos_junk() {
        let temp = TempDir::new("snapshot");
        let card = temp.path().join("card");
        let archive = temp.path().join("archive");
        fs::create_dir_all(card.join("switch")).unwrap();
        fake_nro(&card.join("hbmenu.nro"), "hb-1");
        fake_nro(&card.join("switch/hozon/hozon.nro"), "1.0.0");
        fake_nro(&card.join("switch/sw2transfer/sw2transfer.nro"), "2.2.2");
        fake_nro(&card.join("switch/kaihen-updater.nro"), "1.0.0");
        fake_nro(&card.join("switch/sdbench.nro"), "1.0.0");
        write(
            &card.join("switch/Checkpoint/saves/0100/title/20261216/save.bin"),
            b"checkpoint",
        );
        write(
            &card.join("switch/hozon/backups/native/0100/20261216/save.bin"),
            b"hozon",
        );
        write(
            &card.join("nx2-flow/0123456789abcdef/lfs-save/save.bin"),
            b"flow",
        );
        write(&card.join("nx2-relink/port/save/slot.bin"), b"relink");
        write(
            &card.join("nx2-relink/.donor-saves/0100/save.bin"),
            b"donor",
        );
        write(&card.join("JKSV/title/export.bin"), b"jksv");
        write(&card.join("retroarch/saves/game.srm"), b"retroarch");
        write(&card.join("switch/Checkpoint/._save.bin"), b"junk");
        write(&card.join("switch/hozon/.DS_Store"), b"junk");

        let first = snapshot(&card, &archive, true).unwrap();
        assert_eq!(first["hbmenu_header_ok"], true);
        assert_eq!(first["apps"]["switch/hozon/hozon.nro"]["version"], "1.0.0");
        assert_eq!(
            first["apps"]["switch/sw2transfer/sw2transfer.nro"]["version"],
            "2.2.2"
        );
        assert_eq!(first["exported_files"], 7);
        let first_dir = PathBuf::from(first["snapshot"].as_str().unwrap());
        assert!(first_dir
            .join("nx2-relink/.donor-saves/0100/save.bin")
            .is_file());
        assert!(!first_dir.join("switch/Checkpoint/._save.bin").exists());
        assert!(!first_dir.join("switch/hozon/.DS_Store").exists());

        let second = snapshot(&card, &archive, false).unwrap();
        assert_eq!(second["exported_files"], 0);
        assert_eq!(second["new_or_changed"].as_array().unwrap().len(), 0);

        fake_nro(&card.join("switch/sdbench.nro"), "2.0.0");
        fs::remove_file(card.join("switch/kaihen-updater.nro")).unwrap();
        let third = snapshot(&card, &archive, true).unwrap();
        let changed: Vec<_> = third["new_or_changed"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(changed.contains(&"switch/sdbench.nro"));
        assert!(changed.contains(&"switch/kaihen-updater.nro"));

        fs::remove_file(card.join("hbmenu.nro")).unwrap();
        assert!(snapshot(&card, &archive, true).is_err());
        let latest: Value =
            serde_json::from_slice(&fs::read(archive.join("latest.json")).unwrap()).unwrap();
        assert_eq!(latest["hbmenu_header_ok"], false);
    }

    #[test]
    fn clean_removes_macos_metadata_without_touching_switch_files() {
        let temp = TempDir::new("clean");
        let card = temp.path().join("card");
        write(&card.join("switch/app.nro"), b"real app");
        write(
            &card.join("switch/._app.nro"),
            b"\x00\x05\x16\x07apple-double",
        );
        write(&card.join("switch/._keep.txt"), b"ordinary hidden file");
        write(&card.join("switch/.DS_Store"), b"ds store");
        write(&card.join(".metadata_never_index"), b"");
        write(&card.join(".Spotlight-V100/Store-V2/index"), b"spotlight");
        write(&card.join(".fseventsd/000001"), b"fsevents");
        write(&card.join(".Trashes/501/deleted.bin"), b"trash");

        let report = clean(&card).unwrap();
        assert!(report["removed"].as_u64().unwrap() >= 6);
        assert_eq!(report["failed"], json!([]));
        assert_eq!(report["skipped"], json!(["switch/._keep.txt"]));
        assert!(card.join("switch/app.nro").is_file());
        assert!(card.join("switch/._keep.txt").is_file());
        assert!(!card.join("switch/._app.nro").exists());
        assert!(!card.join("switch/.DS_Store").exists());
        assert!(!card.join(".metadata_never_index").exists());
        assert!(!card.join(".Spotlight-V100").exists());
        assert!(!card.join(".fseventsd").exists());
        assert!(!card.join(".Trashes").exists());
    }
}
