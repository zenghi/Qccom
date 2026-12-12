//! Directory copies stage each file separately. A missing-only retry keeps completed files.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FolderMode {
    New,
    Preview,
    Missing,
}

#[derive(Default)]
pub struct FolderReport {
    pub files: usize,
    pub directories: usize,
    pub skipped: usize,
    pub sample: Vec<String>,
}

impl FolderReport {
    fn missing(&mut self, path: &Path, is_directory: bool, mode: FolderMode) {
        if is_directory {
            self.directories += 1;
        } else {
            self.files += 1;
        }
        if mode == FolderMode::Preview && self.sample.len() < 12 {
            self.sample.push(path.display().to_string());
        }
    }
}

async fn remote_kind(session: &SftpSession, path: &str) -> Result<Option<FileType>> {
    match session.symlink_metadata(path).await {
        Ok(meta) => Ok(Some(meta.file_type())),
        Err(russh_sftp::client::error::Error::Status(status)) if status.status_code == russh_sftp::protocol::StatusCode::NoSuchFile => Ok(None),
        Err(error) => Err(error.into()),
    }
}

async fn local_kind(path: &Path) -> Result<Option<FileType>> {
    match tokio::fs::symlink_metadata(path).await {
        Ok(meta) => Ok(Some(if local_link(&meta) {
            FileType::Symlink
        } else if meta.is_dir() {
            FileType::Dir
        } else if meta.is_file() {
            FileType::File
        } else {
            FileType::Other
        })),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn exists(kind: Option<FileType>, expected: FileType, mode: FolderMode, path: &str) -> Result<bool> {
    if let Some(kind) = kind {
        ensure!(mode != FolderMode::New && kind == expected, "Destination already exists or type conflicts: {path}");
        return Ok(true);
    }
    Ok(false)
}

fn local_link(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.is_symlink()
    }
}

fn portable_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || ["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix)
                .is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit() || matches!(n, "¹" | "²" | "³"))
        });
    valid_name(name) && !reserved && !name.ends_with(['.', ' ']) && !name.chars().any(|c| c.is_control() || r#"\:*?"<>|"#.contains(c))
}

async fn checked_local(path: &Path, root: &Path) -> Result<std::fs::Metadata> {
    let metadata = tokio::fs::symlink_metadata(path).await?;
    ensure!(
        !local_link(&metadata) && path.starts_with(root) && tokio::fs::canonicalize(path).await? == path,
        "Unsafe local path: {}",
        path.display()
    );
    Ok(metadata)
}

async fn checked_remote(session: &SftpSession, path: &str, kind: FileType) -> Result<()> {
    ensure!(
        session.symlink_metadata(path).await?.file_type() == kind && session.canonicalize(path).await? == path,
        "Unsafe remote path: {path}"
    );
    Ok(())
}

pub(super) async fn upload_directory(session: &SftpSession, local: &Path, directory: String, mode: FolderMode, cancel: &mut watch::Receiver<()>, events: &Events) -> Outcome<FileEvent> {
    let mut staged = None;
    let result = interrupt(cancel, async {
        let name = local.file_name().and_then(|s| s.to_str()).filter(|n| valid_name(n)).context("Invalid folder name")?;
        let metadata = tokio::fs::symlink_metadata(local).await?;
        ensure!(metadata.is_dir() && !local_link(&metadata), "Expected a local directory");
        let root = tokio::fs::canonicalize(local).await?;
        let parent = absolute_path(session, directory).await?;
        let dest = remote_join(&parent, name);
        let mut report = FolderReport::default();
        let mut pending = vec![(root.clone(), dest)];
        while let Some((source, dest)) = pending.pop() {
            checked_local(&source, &root).await?;
            let directory_exists = exists(remote_kind(session, &dest).await?, FileType::Dir, mode, &dest)?;
            if !directory_exists {
                report.missing(source.strip_prefix(root.parent().context("Missing source parent")?)?, true, mode);
                if mode != FolderMode::Preview {
                    let parent = dest.rsplit_once('/').context("Missing destination parent")?.0;
                    checked_remote(session, if parent.is_empty() { "/" } else { parent }, FileType::Dir).await?;
                    session.create_dir(&dest).await.with_context(|| format!("Cannot create folder: {dest}"))?;
                }
            }
            let accessible = directory_exists || mode != FolderMode::Preview;
            if accessible {
                checked_remote(session, &dest, FileType::Dir).await?;
            }
            let mut entries = tokio::fs::read_dir(source).await?;
            while let Some(entry) = entries.next_entry().await? {
                let path = entry.path();
                let name = path.file_name().and_then(|s| s.to_str()).filter(|n| valid_name(n)).context("Invalid filename")?;
                let metadata = checked_local(&path, &root).await?;
                if accessible {
                    checked_remote(session, &dest, FileType::Dir).await?;
                }
                if metadata.is_dir() {
                    let child = remote_join(&dest, name);
                    pending.push((path, child));
                } else {
                    ensure!(metadata.is_file(), "Unsupported file: {}", path.display());
                    let child = remote_join(&dest, name);
                    if exists(remote_kind(session, &child).await?, FileType::File, mode, &child)? {
                        report.skipped += 1;
                        continue;
                    }
                    report.missing(path.strip_prefix(root.parent().context("Missing source parent")?)?, false, mode);
                    if mode == FolderMode::Preview {
                        continue;
                    }
                    let temp = remote_join(&dest, &format!(".qccom-upload-{}.part", uuid::Uuid::new_v4().simple()));
                    staged = Some(temp.clone());
                    let target = upload_stage(session, &path, &dest, &temp, events).await?;
                    checked_remote(session, &dest, FileType::Dir).await?;
                    session.rename(&temp, target).await?;
                    staged = None;
                }
            }
        }
        Ok(FileEvent::FolderReport(report))
    })
    .await;
    if let Some(temp) = staged {
        let _ = timeout(Duration::from_secs(2), session.remove_file(temp)).await;
    }
    result
}

pub(super) async fn download_directory(session: &SftpSession, remote: &str, directory: &Path, mode: FolderMode, events: &Events) -> Result<FileEvent> {
    let name = remote.rsplit('/').next().filter(|s| portable_name(s)).context("Invalid local folder name")?;
    checked_remote(session, remote, FileType::Dir).await?;
    let meta = tokio::fs::symlink_metadata(directory).await?;
    ensure!(meta.is_dir() && !local_link(&meta), "Expected a local directory");
    let parent = tokio::fs::canonicalize(directory).await?;
    let root = parent.join(name);
    let mut report = FolderReport::default();
    let mut pending = vec![(remote.to_owned(), root.clone())];
    while let Some((source, dest)) = pending.pop() {
        checked_remote(session, &source, FileType::Dir).await?;
        let directory_exists = exists(local_kind(&dest).await?, FileType::Dir, mode, &dest.display().to_string())?;
        if !directory_exists {
            report.missing(dest.strip_prefix(&parent)?, true, mode);
            if mode != FolderMode::Preview {
                checked_local(dest.parent().context("Missing destination parent")?, &parent).await?;
                tokio::fs::create_dir(&dest).await?;
            }
        }
        let accessible = directory_exists || mode != FolderMode::Preview;
        if accessible {
            checked_local(&dest, &root).await?;
        }
        for entry in session.read_dir(&source).await? {
            let name = entry.file_name();
            ensure!(portable_name(&name), "Invalid local filename: {name:?}");
            let child = remote_join(&source, &name);
            let target = dest.join(&name);
            if accessible {
                checked_local(&dest, &root).await?;
            }
            match entry.file_type() {
                FileType::Dir => {
                    checked_remote(session, &child, FileType::Dir).await?;

                    pending.push((child, target));
                }
                FileType::File => {
                    checked_remote(session, &child, FileType::File).await?;
                    if exists(local_kind(&target).await?, FileType::File, mode, &target.display().to_string())? {
                        report.skipped += 1;
                        continue;
                    }
                    report.missing(target.strip_prefix(&parent)?, false, mode);
                    if mode == FolderMode::Preview {
                        continue;
                    }
                    download(session, &child, &target, events).await?;
                }
                _ => anyhow::bail!("Unsupported remote file: {child}"),
            }
        }
    }
    Ok(FileEvent::FolderReport(report))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unsafe_local_names() {
        for name in ["..", "../a", "A/B", "a\\b", "D:file", "CON.txt", "lPt¹.dat", "NUL .bin", "aux.", "data ", "a\0b"] {
            assert!(!portable_name(name), "{name:?}");
        }
        for name in ["固件 v2.bin", ".config", "computer.txt"] {
            assert!(portable_name(name));
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn sftp_directory_roundtrip() -> Result<()> {
        use std::{fs, os::unix::fs::symlink};
        let Some(server) = ["/usr/lib/openssh/sftp-server", "/usr/libexec/openssh/sftp-server", "/usr/libexec/sftp-server"]
            .into_iter()
            .find(|bin| Path::new(bin).is_file())
        else {
            eprintln!("sftp-server is unavailable");
            return Ok(());
        };
        let mut child = Command::new(server).stdin(Stdio::piped()).stdout(Stdio::piped()).kill_on_drop(true).spawn()?;
        let session = SftpSession::new(io::join(child.stdout.take().unwrap(), child.stdin.take().unwrap())).await?;
        let ws = tempfile::tempdir()?;
        let source = ws.path().join("固件");
        fs::create_dir_all(source.join("nested/empty"))?;
        fs::write(source.join("nested/test.bin"), vec![7; IO_CHUNK + 13])?;
        let remote = ws.path().join("remote");
        let local = ws.path().join("local");
        fs::create_dir(&remote)?;
        fs::create_dir(&local)?;
        let (tx, rx) = mpsc::channel();
        let events = Events(tx, egui::Context::default());
        let (signal, mut cancel) = watch::channel(());
        let remote_parent = remote.to_str().unwrap().to_owned();
        let target = remote.join("固件");
        let upload = |mode| FileCommand::UploadDirectory {
            mode,
            local: source.clone(),
            directory: remote_parent.clone(),
        };
        let download = |mode| FileCommand::DownloadDirectory {
            mode,
            remote: target.to_str().unwrap().into(),
            directory: local.clone(),
        };
        for cmd in [upload(FolderMode::New), download(FolderMode::New)] {
            match execute(&session, cmd, &mut cancel, &events).await {
                Outcome::Complete(result) => assert!(matches!(result?, FileEvent::FolderReport(_))),
                _ => anyhow::bail!("unexpected interruption"),
            }
        }
        assert!(local.join("固件/nested/empty").is_dir());
        assert_eq!(fs::read(local.join("固件/nested/test.bin"))?, vec![7; IO_CHUNK + 13]);
        for cmd in [upload(FolderMode::New), download(FolderMode::New)] {
            assert!(matches!(execute(&session, cmd, &mut cancel, &events).await, Outcome::Complete(Err(_))));
        }
        // Links at the destination, including dangling ones, reserve their names.
        fs::remove_dir_all(&target)?;
        symlink(ws.path().join("absent"), &target)?;
        assert!(matches!(execute(&session, upload(FolderMode::New), &mut cancel, &events).await, Outcome::Complete(Err(_))));
        fs::remove_file(&target)?;
        symlink(ws.path(), source.join("linked"))?;
        assert!(matches!(execute(&session, upload(FolderMode::New), &mut cancel, &events).await, Outcome::Complete(Err(_))));
        fs::remove_file(source.join("linked"))?;
        fs::remove_dir_all(&target)?;
        fs::create_dir(&target)?;
        symlink(ws.path(), target.join("linked"))?;
        fs::remove_dir_all(local.join("固件"))?;
        assert!(matches!(execute(&session, download(FolderMode::New), &mut cancel, &events).await, Outcome::Complete(Err(_))));
        assert!(!local.join("固件/linked").exists());
        // Cancel once a file is open and the first progress event has been sent.
        fs::remove_dir_all(&target)?;
        fs::remove_dir_all(source.join("nested"))?;
        fs::File::create(source.join("big"))?.set_len(32 * 1024 * 1024)?;
        while rx.try_recv().is_ok() {}
        let trigger = std::thread::spawn(move || {
            while let Ok(event) = rx.recv_timeout(Duration::from_secs(10)) {
                if matches!(event, FileEvent::Progress { .. }) {
                    signal.send(()).unwrap();
                    break;
                }
            }
            signal
        });
        assert!(matches!(execute(&session, upload(FolderMode::New), &mut cancel, &events).await, Outcome::Cancelled));
        let _signal = trigger.join().unwrap();
        assert_eq!(fs::read_dir(&target)?.count(), 0);
        // Retry against the partially populated root. Existing content, even if different, is preserved.
        fs::write(source.join("big"), b"resumed")?;
        fs::write(source.join("keep"), b"source version")?;
        fs::write(target.join("keep"), b"existing destination version")?;
        fs::write(target.join("only remote"), b"extra")?;
        fs::create_dir(source.join("new empty"))?;
        for mode in [FolderMode::Preview, FolderMode::Missing] {
            let Outcome::Complete(Ok(FileEvent::FolderReport(report))) = execute(&session, upload(mode), &mut cancel, &events).await else {
                anyhow::bail!("missing-only upload failed");
            };
            assert_eq!((report.files, report.directories, report.skipped), (1, 1, 1));
            assert_eq!(target.join("big").exists(), mode == FolderMode::Missing);
            assert_eq!(target.join("new empty").is_dir(), mode == FolderMode::Missing);
        }
        assert_eq!(fs::read(target.join("keep"))?, b"existing destination version");
        assert_eq!(fs::read(target.join("only remote"))?, b"extra");
        fs::write(local.join("固件/keep"), b"existing local version")?;
        for mode in [FolderMode::Preview, FolderMode::Missing] {
            let Outcome::Complete(Ok(FileEvent::FolderReport(report))) = execute(&session, download(mode), &mut cancel, &events).await else {
                anyhow::bail!("missing-only download failed");
            };
            assert_eq!((report.files, report.directories, report.skipped), (2, 1, 1));
            assert_eq!(local.join("固件/big").exists(), mode == FolderMode::Missing);
        }
        assert_eq!(fs::read(local.join("固件/keep"))?, b"existing local version");
        fs::remove_dir(target.join("new empty"))?;
        symlink(ws.path(), target.join("new empty"))?;
        assert!(matches!(execute(&session, upload(FolderMode::Missing), &mut cancel, &events).await, Outcome::Complete(Err(_))));
        fs::remove_file(target.join("new empty"))?;
        fs::remove_file(local.join("固件/keep"))?;
        symlink(ws.path().join("absent"), local.join("固件/keep"))?;
        assert!(matches!(execute(&session, download(FolderMode::Missing), &mut cancel, &events).await, Outcome::Complete(Err(_))));
        assert!(!ws.path().join("absent").exists());
        fs::remove_file(local.join("固件/keep"))?;
        fs::write(local.join("固件/keep"), b"kept")?;
        fs::File::create(target.join("large download"))?.set_len(32 * 1024 * 1024)?;
        let (tx, rx) = mpsc::channel();
        let events = Events(tx, egui::Context::default());
        let signal = _signal;
        let trigger = std::thread::spawn(move || {
            while let Ok(event) = rx.recv_timeout(Duration::from_secs(10)) {
                if matches!(event, FileEvent::Progress { .. }) {
                    signal.send(()).unwrap();
                    break;
                }
            }
            signal
        });
        let before = fs::read_dir(local.join("固件"))?.count();
        assert!(matches!(execute(&session, download(FolderMode::Missing), &mut cancel, &events).await, Outcome::Cancelled));
        let _signal = trigger.join().unwrap();
        assert_eq!(fs::read_dir(local.join("固件"))?.count(), before);
        assert_eq!(fs::read(local.join("固件/keep"))?, b"kept");
        session.close().await?;
        Ok(())
    }
}
