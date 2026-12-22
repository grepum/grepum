//! On-disk cache, laid out inside git's own directories:
//!
//! ```text
//! <git-common-dir>/grepum/<version>/blobs/ab/<oid>.<lang>   per-file facts (shared by all worktrees)
//! <git-common-dir>/grepum/<version>/trees/<tree-oid>.graph  resolved graph of a commit tree (shared)
//! <git-dir>/grepum/<version>/overlay.graph                 this worktree's uncommitted state (private)
//! ```
//!
//! Every write is tmp-file + rename, so concurrent worktrees can never observe
//! a torn file. Two writers racing on the same key write identical bytes.

use crate::facts::{FileFacts, Lang};
use crate::git::Repo;
use anyhow::Result;
use serde::{de::DeserializeOwned, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Bump whenever extraction or resolution output changes meaning.
pub const SCHEMA: u32 = 12;

/// Tree graphs kept per repository.
const KEEP_TREES: usize = 50;
/// How long the cache of another grepum version may go unused.
const STALE_VERSION: Duration = Duration::from_secs(14 * 24 * 3600);

pub struct Store {
    pub shared: PathBuf,
    pub local: PathBuf,
}

fn version_dir() -> String {
    format!("v{}-s{}", env!("CARGO_PKG_VERSION"), SCHEMA)
}

impl Store {
    pub fn open(repo: &Repo) -> Store {
        Store {
            shared: repo.common_dir.join("grepum").join(version_dir()),
            local: repo.git_dir.join("grepum").join(version_dir()),
        }
    }

    fn blob_path(&self, oid: &str, lang: Lang) -> PathBuf {
        let (a, b) = oid.split_at(2);
        self.shared.join("blobs").join(a).join(format!("{b}.{lang:?}"))
    }

    pub fn tree_path(&self, tree: &str) -> PathBuf {
        self.shared.join("trees").join(format!("{tree}.graph"))
    }

    /// Symbol changes a commit made relative to its first parent (immutable, so shared).
    pub fn commit_path(&self, commit: &str) -> PathBuf {
        let (a, b) = commit.split_at(2);
        self.shared.join("commits").join(a).join(format!("{b}.delta"))
    }

    pub fn overlay_path(&self) -> PathBuf {
        self.local.join("overlay.graph")
    }

    pub fn load_facts(&self, oid: &str, lang: Lang) -> Option<FileFacts> {
        load(&self.blob_path(oid, lang))
    }

    pub fn save_facts(&self, oid: &str, lang: Lang, facts: &FileFacts) -> Result<()> {
        save(&self.blob_path(oid, lang), facts)
    }

    // [impl->req~grepum.cache.clear~1]
    /// Delete every cache of the repository: shared, and each worktree's own.
    pub fn clear(&self) -> Result<()> {
        let common = self.shared.parent().and_then(Path::parent).unwrap_or(&self.shared);
        let mut dirs: Vec<PathBuf> = [&self.shared, &self.local].iter().filter_map(|d| d.parent().map(Path::to_path_buf)).collect();
        dirs.extend(subdirs(&common.join("worktrees")).into_iter().map(|w| w.join("grepum")));
        for dir in dirs {
            if dir.exists() {
                std::fs::remove_dir_all(dir)?;
            }
        }
        Ok(())
    }

    // [impl->req~grepum.cache.bounded~1]
    /// Save a tree's graph, then drop what's unlikely to be asked for again:
    /// all but the `KEEP_TREES` most recently used graphs, and caches of
    /// other grepum versions that have been idle for `STALE_VERSION`. Graphs
    /// are relinked from the per-file facts, which stay, so a dropped one
    /// costs milliseconds.
    pub fn save_tree<T: Serialize>(&self, tree: &str, graph: &T) -> Result<()> {
        save(&self.tree_path(tree), graph)?;
        let mut trees: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(self.shared.join("trees"))?
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "graph"))
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .collect();
        if trees.len() > KEEP_TREES {
            trees.sort_by(|a, b| b.0.cmp(&a.0));
            for (_, p) in &trees[KEEP_TREES..] {
                let _ = std::fs::remove_file(p); // another process may have been faster
            }
        }
        for own in [&self.shared, &self.local] {
            for dir in own.parent().map(subdirs).unwrap_or_default() {
                // A version in use keeps adding graphs, which touches this directory.
                let last = [dir.join("trees"), dir.clone()].iter().filter_map(|d| d.metadata().ok()?.modified().ok()).max();
                let idle = last.and_then(|t| t.elapsed().ok()).is_some_and(|d| d > STALE_VERSION);
                if dir != *own && idle {
                    let _ = std::fs::remove_dir_all(dir);
                }
            }
        }
        Ok(())
    }

    /// Mark a cached graph as used, so `save_tree` keeps it.
    pub fn touch_tree(&self, tree: &str) {
        if let Ok(f) = std::fs::File::options().append(true).open(self.tree_path(tree)) {
            let _ = f.set_modified(SystemTime::now());
        }
    }

    pub fn disk_usage(&self) -> (u64, u64) {
        (dir_size(&self.shared), dir_size(&self.local))
    }
}

pub fn load<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let bytes = std::fs::read(path).ok()?;
    postcard::from_bytes(&bytes).ok()
}

pub fn save<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let bytes = postcard::to_stdvec(value)?;
    let dir = path.parent().unwrap();
    std::fs::create_dir_all(dir)?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = dir.join(format!(".tmp-{}-{:?}-{nonce}", std::process::id(), std::thread::current().id()));
    let done = std::fs::write(&tmp, bytes).and_then(|_| replace(&tmp, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(done?)
}

/// Rename `tmp` over `path`. Windows refuses while another process (a second
/// agent, a virus scanner) has either file open, which is over in a moment.
fn replace(tmp: &Path, path: &Path) -> std::io::Result<()> {
    let mut wait = Duration::from_millis(1);
    loop {
        match std::fs::rename(tmp, path) {
            // 5: access denied, 32: sharing violation
            Err(e) if cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32)) && wait < Duration::from_millis(200) => {
                std::thread::sleep(wait);
                wait *= 2;
            }
            done => return done,
        }
    }
}

fn subdirs(p: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(p).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default()
}

fn dir_size(p: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(p) else { return 0 };
    rd.flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => dir_size(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}
