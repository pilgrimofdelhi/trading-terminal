//! `{data}/trade/`: the files, read at start and written by one task in the
//! order the service asked (so an older `state.json` never lands over a newer
//! one), each write off the async threads. Every file is the owner's alone:
//! 0600 in 0700 folders, replaced whole through a temporary file; journal
//! lines are appended.

use std::io::Write;
use std::path::{Path, PathBuf};

use tokio::sync::{mpsc, oneshot};
use tradoor_brokers::IstDate;

/// `YYYYMMDD` of an IST date.
pub fn ymd(date: IstDate) -> String {
    let (y, m, d) = date.ymd();
    format!("{y:04}{m:02}{d:02}")
}

#[derive(Clone)]
pub struct Store {
    dir: PathBuf,
    tx: mpsc::UnboundedSender<Write_>,
}

/// One write, done in the order sent.
enum Write_ {
    Whole(PathBuf, Vec<u8>),
    Append(PathBuf, String),
    /// A folder made readable by this user only (0700).
    Dir(PathBuf),
    /// A file removed, if it is there.
    Remove(PathBuf),
    Barrier(oneshot::Sender<()>),
}

impl Store {
    /// The store of `{data_dir}/trade`, its writer task started.
    pub fn new(data_dir: &Path) -> Self {
        let dir = data_dir.join("trade");
        let (tx, mut rx) = mpsc::unbounded_channel::<Write_>();
        tokio::spawn(async move {
            while let Some(w) = rx.recv().await {
                let done = tokio::task::spawn_blocking(move || match w {
                    Write_::Whole(path, bytes) => tradoor_brokers::config::write_private(&path, &bytes).map_err(|e| ("a file", e)),
                    Write_::Append(path, text) => append_private(&path, &text).map_err(|e| ("the journal", e)),
                    Write_::Dir(path) => tradoor_brokers::config::private_dir(&path).map_err(|e| ("a folder", e)),
                    Write_::Remove(path) => match std::fs::remove_file(&path) {
                        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(("an old file", e)),
                        _ => Ok(()),
                    },
                    Write_::Barrier(tx) => {
                        let _ = tx.send(());
                        Ok(())
                    }
                })
                .await;
                match done {
                    Ok(Err((what, e))) => tracing::warn!(error = %e, what, "trade: a write failed"),
                    Err(e) => tracing::warn!(error = %e, "trade: a write failed"),
                    Ok(Ok(())) => {}
                }
            }
        });
        Self { dir, tx }
    }

    #[cfg(test)]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn settings_path(&self) -> PathBuf {
        self.dir.join("settings.json")
    }

    pub fn plan_path(&self, date: IstDate) -> PathBuf {
        self.dir.join("plan").join(format!("{}.json", ymd(date)))
    }

    /// The state and the paper account together, of one moment:
    /// `{generation, state, paper}`, replaced whole on each write.
    pub fn book_path(&self) -> PathBuf {
        self.dir.join("book.json")
    }

    /// The state alone, as it was kept before `book.json` (read once, then removed).
    pub fn state_path(&self) -> PathBuf {
        self.dir.join("state.json")
    }

    /// The paper account alone, as it was kept before `book.json` (read once, then removed).
    pub fn paper_path(&self) -> PathBuf {
        self.dir.join("paper.json")
    }

    pub fn journal_path(&self, date: IstDate) -> PathBuf {
        self.dir.join("journal").join(format!("{}.jsonl", ymd(date)))
    }

    /// `archive/{stamp}/`: where a paper reset keeps the account it replaced.
    pub fn archive_dir(&self, stamp: &str) -> PathBuf {
        self.dir.join("archive").join(stamp)
    }

    /// A file's bytes, if it is there (blocking).
    pub fn read(path: &Path) -> Option<Vec<u8>> {
        std::fs::read(path).ok()
    }

    pub fn write(&self, path: PathBuf, bytes: Vec<u8>) {
        let _ = self.tx.send(Write_::Whole(path, bytes));
    }

    pub fn append(&self, path: PathBuf, text: String) {
        if !text.is_empty() {
            let _ = self.tx.send(Write_::Append(path, text));
        }
    }

    pub fn remove(&self, path: PathBuf) {
        let _ = self.tx.send(Write_::Remove(path));
    }

    /// Makes a folder and its parent `archive/` (or whatever it is) 0700, in order with the writes.
    pub fn private_dir(&self, path: PathBuf) {
        if let Some(parent) = path.parent() {
            let _ = self.tx.send(Write_::Dir(parent.to_path_buf()));
        }
        let _ = self.tx.send(Write_::Dir(path));
    }

    /// Waits for every write asked before it.
    pub async fn flush(&self) {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(Write_::Barrier(tx)).is_ok() {
            let _ = rx.await;
        }
    }
}

/// Appends to `path`, made readable by this user only.
fn append_private(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        tradoor_brokers::config::private_dir(dir)?;
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)?.write_all(text.as_bytes())
}
