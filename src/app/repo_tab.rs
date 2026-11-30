//! One open repository (a tab): its loaded data, selection, commit message being written,
//! undo history and view settings.

use super::jobs::Undoable;
use crate::git::{self, CommitDetails, DiffSource, FileDiff, FileEntry, RepoData};
use crate::graph::{self, Graph};
use crate::ui::graph::Hit;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::SystemTime;

/// Commits loaded at once ("Load more commits..." loads this many more).
pub const PAGE_COMMITS: usize = 2000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    None,
    Wip,
    Commit(String),
    Stash(String),
}

/// Modification times of a few files in `.git`, to notice changes made outside the app.
#[derive(Default, Clone, PartialEq)]
struct Stamp(Vec<Option<SystemTime>>);

pub struct RepoTab {
    pub id: u64,
    /// Id of the workspace this tab belongs to.
    pub workspace: u64,
    pub path: PathBuf,
    pub name: String,
    pub data: Option<Rc<RepoData>>,
    pub graph: Graph,
    pub error: Option<String>,
    pub selection: Selection,
    pub details: Option<CommitDetails>,
    pub stash_files: Vec<FileEntry>,
    pub diff: Option<(FileDiff, DiffSource)>,
    pub summary: String,
    pub body: String,
    pub amend: bool,
    pub search: String,
    pub search_open: bool,
    pub search_focus: bool,
    pub busy: Option<String>,
    pub max_commits: usize,
    pub scroll_to_row: Option<usize>,
    pub scroll_offset: f32,
    pub view_height: f32,
    pub collapsed: HashSet<String>,
    pub sidebar_filter: String,
    pub undo: Vec<Undoable>,
    pub redo: Vec<Undoable>,
    pub col_refs: f32,
    pub col_graph: Option<f32>,
    pub col_author: f32,
    pub col_date: f32,
    pub ctx_target: Option<Hit>,
    /// Commits picked with Ctrl+click or Shift+click (two or more: a multiple selection).
    pub picked: Vec<String>,
    /// Horizontal scroll of the graph table, when the window is too narrow for its columns.
    pub hscroll: f32,
    /// Read from disk at least once. Tabs are read when first shown, not at launch, so the
    /// app starts fast even with many tabs open.
    pub loaded: bool,
    stamp: Stamp,
}

impl RepoTab {
    pub fn new(id: u64, workspace: u64, path: PathBuf) -> RepoTab {
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        let mut tab = RepoTab {
            id,
            workspace,
            path,
            name,
            data: None,
            graph: Graph::default(),
            error: None,
            selection: Selection::None,
            details: None,
            stash_files: Vec::new(),
            diff: None,
            summary: String::new(),
            body: String::new(),
            amend: false,
            search: String::new(),
            search_open: false,
            search_focus: false,
            busy: None,
            max_commits: PAGE_COMMITS,
            scroll_to_row: None,
            scroll_offset: 0.0,
            view_height: 600.0,
            collapsed: HashSet::new(),
            sidebar_filter: String::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            col_refs: 170.0,
            col_graph: None,
            col_author: 130.0,
            col_date: 130.0,
            ctx_target: None,
            hscroll: 0.0,
            picked: Vec::new(),
            loaded: false,
            stamp: Stamp::default(),
        };
        tab.collapsed.insert("section:tags".into());
        tab
    }

    /// Read the repository if it has not been read yet (the first time the tab is shown).
    pub fn ensure_loaded(&mut self) {
        if !self.loaded {
            self.reload();
        }
    }

    pub fn head_label(&self) -> String {
        match &self.data {
            Some(d) => match &d.head_branch {
                Some(b) => b.clone(),
                None => match &d.head_hash {
                    Some(h) => tr!("tab.detached_head", hash = &h[..7.min(h.len())]),
                    None => tr!("tab.no_commit").into(),
                },
            },
            None => String::new(),
        }
    }

    pub fn reload(&mut self) {
        let first = !self.loaded;
        self.loaded = true;
        match git::load(&self.path, self.max_commits) {
            Ok(d) => {
                self.graph = graph::layout(&d.commits);
                self.data = Some(Rc::new(d));
                self.error = None;
            }
            Err(e) => {
                self.error = Some(e);
                self.data = None;
                self.graph = Graph::default();
            }
        }
        self.stamp = self.read_stamp();
        if first {
            // First look at this repository: show the work in progress, else the last commit.
            if let Some(d) = &self.data {
                self.selection = if !d.status.is_clean() {
                    Selection::Wip
                } else if let Some(h) = &d.head_hash {
                    Selection::Commit(h.clone())
                } else {
                    Selection::None
                };
                self.scroll_to_row = Some(0);
            }
            self.load_selection();
        }
        // Keep what was selected when it still exists.
        if let Some(d) = &self.data {
            let keep = match &self.selection {
                Selection::Wip => !d.status.is_clean(),
                Selection::Commit(h) => d.commits.iter().any(|c| &c.hash == h),
                Selection::Stash(h) => d.stashes.iter().any(|s| &s.hash == h),
                Selection::None => true,
            };
            if !keep {
                self.selection = match (&self.selection, &d.head_hash) {
                    (Selection::Wip, Some(h)) => Selection::Commit(h.clone()),
                    _ => Selection::None,
                };
                self.load_selection();
            }
        }
        self.refresh_diff();
    }

    fn read_stamp(&self) -> Stamp {
        let gd = self.path.join(".git");
        let files = [
            "HEAD",
            "index",
            "logs/HEAD",
            "FETCH_HEAD",
            "packed-refs",
            "refs/stash",
            "MERGE_HEAD",
        ];
        Stamp(
            files
                .iter()
                .map(|f| {
                    std::fs::metadata(gd.join(f))
                        .and_then(|m| m.modified())
                        .ok()
                })
                .collect(),
        )
    }

    pub fn changed_on_disk(&self) -> bool {
        self.read_stamp() != self.stamp
    }

    pub fn load_selection(&mut self) {
        self.details = None;
        self.stash_files.clear();
        match self.selection.clone() {
            Selection::Commit(h) => self.details = git::commit_details(&self.path, &h),
            Selection::Stash(h) => {
                if let Some(s) = self
                    .data
                    .as_ref()
                    .and_then(|d| d.stashes.iter().find(|s| s.hash == h))
                {
                    self.stash_files = git::stash_files(&self.path, &s.name);
                }
            }
            _ => {}
        }
    }

    /// Re-read the open diff of a work-in-progress file after staging or editing.
    fn refresh_diff(&mut self) {
        let Some((diff, source)) = &self.diff else {
            return;
        };
        let path = diff.path.clone();
        let source = source.clone();
        let status = self
            .data
            .as_ref()
            .map(|d| d.status.clone())
            .unwrap_or_default();
        let in_list = |l: &Vec<FileEntry>| l.iter().any(|f| f.path == path);
        let new_source = match source {
            DiffSource::Unstaged | DiffSource::Untracked => {
                if let Some(f) = status.unstaged.iter().find(|f| f.path == path) {
                    Some(if f.code == '?' {
                        DiffSource::Untracked
                    } else {
                        DiffSource::Unstaged
                    })
                } else if in_list(&status.staged) {
                    Some(DiffSource::Staged)
                } else {
                    None
                }
            }
            DiffSource::Staged => {
                if in_list(&status.staged) {
                    Some(DiffSource::Staged)
                } else if let Some(f) = status.unstaged.iter().find(|f| f.path == path) {
                    Some(if f.code == '?' {
                        DiffSource::Untracked
                    } else {
                        DiffSource::Unstaged
                    })
                } else {
                    None
                }
            }
            other => Some(other),
        };
        self.diff = new_source.map(|s| (git::file_diff(&self.path, &s, &path), s));
    }

    /// Index of a commit in the graph rows (the WIP row is not counted).
    pub fn commit_index(&self, hash: &str) -> Option<usize> {
        self.data
            .as_ref()?
            .commits
            .iter()
            .position(|c| c.hash == hash)
    }

    /// Whether `hash` is HEAD or one of its ancestors among the loaded commits: a commit of
    /// the current branch, whose message can be changed.
    pub fn is_head_ancestor(&self, hash: &str) -> bool {
        let head = self.data.as_ref().and_then(|d| d.head_hash.clone());
        head.is_some_and(|h| self.is_ancestor(hash, &h))
    }

    /// Ctrl+click on a commit: add it to the multiple selection, or take it out.
    pub fn toggle_pick(&mut self, hash: &str) {
        if self.picked.is_empty() {
            if let Selection::Commit(h) = &self.selection {
                self.picked.push(h.clone());
            }
        }
        if let Some(i) = self.picked.iter().position(|h| h == hash) {
            self.picked.remove(i);
        } else {
            self.picked.push(hash.to_string());
        }
        // The details panel shows the last commit clicked (or the one left).
        if let Some(last) = self.picked.last().cloned() {
            if self.selection != Selection::Commit(last.clone()) {
                self.selection = Selection::Commit(last);
                self.load_selection();
                self.diff = None;
            }
        }
        if self.picked.len() < 2 {
            self.picked.clear();
        }
    }

    /// Shift+click on a commit: pick every commit (in graph order) between the selected
    /// commit and this one.
    pub fn pick_range(&mut self, hash: &str) {
        let anchor = match &self.selection {
            Selection::Commit(h) => h.clone(),
            _ => {
                self.toggle_pick(hash);
                return;
            }
        };
        let (Some(a), Some(b)) = (self.commit_index(&anchor), self.commit_index(hash)) else {
            return;
        };
        let Some(d) = self.data.as_ref() else { return };
        let (lo, hi) = (a.min(b), a.max(b));
        self.picked = d.commits[lo..=hi].iter().map(|c| c.hash.clone()).collect();
        if self.picked.len() < 2 {
            self.picked.clear();
        }
    }

    /// Two or more commits picked: the graph shows a multiple selection.
    pub fn multi(&self) -> bool {
        self.picked.len() > 1
    }

    /// The picked commits as a squashable run, newest first: a straight line of commits of the
    /// current branch (every commit but the oldest has a single parent, its predecessor).
    /// `Err` holds why they cannot be squashed.
    pub fn squash_run(&self) -> Result<Vec<String>, &'static str> {
        let Some(d) = self.data.as_ref() else {
            return Err(tr!("squash.not_loaded"));
        };
        if self.picked.len() < 2 {
            return Err(tr!("squash.pick_two"));
        }
        if !self.picked.iter().all(|h| self.is_head_ancestor(h)) {
            return Err(tr!("squash.not_on_branch"));
        }
        let commit = |h: &str| d.commits.iter().find(|c| c.hash == h);
        // The newest is the one that is no other picked commit's parent.
        let parents: Vec<&str> = self
            .picked
            .iter()
            .filter_map(|h| commit(h))
            .flat_map(|c| c.parents.iter().map(String::as_str))
            .collect();
        let newest: Vec<&String> = self
            .picked
            .iter()
            .filter(|h| !parents.contains(&h.as_str()))
            .collect();
        let [newest] = newest.as_slice() else {
            return Err(tr!("squash.not_a_line"));
        };
        let mut run = vec![newest.to_string()];
        while run.len() < self.picked.len() {
            let c = commit(run.last().map(String::as_str).unwrap_or_default());
            match c.map(|c| c.parents.as_slice()) {
                Some([p]) if self.picked.contains(p) => run.push(p.clone()),
                Some([_]) => return Err(tr!("squash.not_a_line")),
                _ => return Err(tr!("squash.has_merge")),
            }
        }
        Ok(run)
    }

    /// Whether HEAD can move forward to `hash` without merging: `hash` is a different commit
    /// that already contains HEAD.
    pub fn can_fast_forward_to(&self, hash: &str) -> bool {
        let head = self.data.as_ref().and_then(|d| d.head_hash.clone());
        head.is_some_and(|h| h != hash && self.is_ancestor(&h, hash))
    }

    /// Whether `ancestor` is `descendant` or one of its ancestors, among the loaded commits.
    pub fn is_ancestor(&self, ancestor: &str, descendant: &str) -> bool {
        let Some(d) = self.data.as_ref() else {
            return false;
        };
        let (hash, head) = (ancestor, descendant);
        let by_hash: std::collections::HashMap<&str, &[String]> = d
            .commits
            .iter()
            .map(|c| (c.hash.as_str(), c.parents.as_slice()))
            .collect();
        let mut seen = std::collections::HashSet::new();
        let mut todo = vec![head];
        while let Some(h) = todo.pop() {
            if h == hash {
                return true;
            }
            if seen.insert(h) {
                if let Some(parents) = by_hash.get(h) {
                    todo.extend(parents.iter().map(String::as_str));
                }
            }
        }
        false
    }

    pub fn has_wip_row(&self) -> bool {
        self.data
            .as_ref()
            .map(|d| !d.status.is_clean())
            .unwrap_or(false)
    }
}
