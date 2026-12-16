use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub struct CommitId(pub u64);

#[derive(Debug, Clone, Eq, PartialEq, Hash)]
pub struct BranchName(pub String);

impl Borrow<str> for BranchName {
    fn borrow(&self) -> &str {
        &self.0
    }
}

pub struct Repository {
    commits: HashMap<CommitId, Commit>,
    branches: HashMap<BranchName, CommitId>,
    current_branch: BranchName,
    next_commit_id: u64,
    staged: HashMap<PathBuf, Option<String>>,
}

#[derive(Debug, Clone)]
struct Commit {
    parent: Option<CommitId>,
    message: String,
    files: HashMap<PathBuf, String>,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Branch {
    pub name: BranchName,
    pub head: CommitId,
}

#[derive(Debug, Eq, PartialEq)]
pub struct DiffEntry<'a> {
    pub path: PathBuf,
    pub kind: DiffKind,
    pub lines: Vec<DiffLine<'a>>,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum DiffKind {
    FileAdded,
    FileDeleted,
    FileModified,
}

#[derive(Debug, PartialEq, Eq)]
pub enum DiffLine<'a> {
    Added(&'a str),
    Removed(&'a str),
    Unchanged(&'a str),
}


pub trait FileSystem {
    fn open_read<'a>(
        &'a self,
        path: &Path,
    ) -> Result<Box<dyn io::Read + 'a>, io::Error>;

    fn open_write<'a>(
        &'a mut self,
        path: &Path,
    ) -> Result<Box<dyn io::Write + 'a>, io::Error>;

    fn unlink(&mut self, path: &Path) -> Result<(), io::Error>;
}

#[derive(Debug, PartialEq, Eq)]
pub struct DuplicateBranchError;

#[derive(Debug, PartialEq, Eq)]
pub enum StageError {
    IoError(io::ErrorKind),
    InvalidUtf8,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CommitError {
    EmptyMessage,
    NoChanges,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CheckoutError {
    BranchNotFound,
    UncommittedChanges,
    IoError(io::ErrorKind),
}

#[derive(Debug, PartialEq, Eq)]
pub struct InvalidCommit;

impl Repository {
    pub fn init(main_branch: &str) -> Self {
        let init_commit_id: CommitId = CommitId(0);

        let init_commit: Commit = Commit {
            parent: None,
            message: String::new(),
            files: HashMap::new(),
        };

        let mut commits: HashMap<CommitId, Commit> = HashMap::new();
        commits.insert(init_commit_id, init_commit);

        let main_branch_name: BranchName = BranchName(main_branch.to_string());
        let mut branches: HashMap<BranchName, CommitId> = HashMap::new();
        branches.insert(main_branch_name.clone(), init_commit_id);

        Repository { commits, branches, current_branch: main_branch_name, next_commit_id: 1, staged: HashMap::new() }
    }
    pub fn new_branch(&mut self, branch_name: &str) -> Result<BranchName, DuplicateBranchError> {
        let name: BranchName = BranchName(branch_name.to_string());
        if self.branches.contains_key(branch_name) {
            return Err(DuplicateBranchError);
        }
        
        let current_head: CommitId = self.current_branch().head;
        self.branches.insert(name.clone(), current_head);
        Ok(name)
    }
    pub fn branch(&self, name: &str) -> Option<Branch> {
        self.branches.get(name).map(|head: &CommitId| {
            Branch {
                name: BranchName(name.to_string()),
                head: *head,
            }
        })
    }
    pub fn current_branch(&self) -> Branch {
        let head: CommitId = self.branches.get(&self.current_branch).copied().expect("Current branch must exist");

        Branch { name: self.current_branch.clone(), head }
    }
    pub fn stage_change(&mut self, path: &Path, fs: &dyn FileSystem) -> Result<(), StageError> {
        let staged_value: Option<String> = match fs.open_read(path) {
            Ok(mut file) => {
                let mut content: String = String::new();
                match file.read_to_string(&mut content) {
                    Ok(_) => Some(content),
                    Err(error) => {
                        if error.kind() == io::ErrorKind::InvalidData {
                            return Err(StageError::InvalidUtf8);
                        } else {
                            return Err(StageError::IoError(error.kind()));
                        }
                    }
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(StageError::IoError(error.kind())),
        };

        self.staged.insert(path.to_path_buf(), staged_value);
        Ok(())
    }
    pub fn commit(&mut self, message: &str) -> Result<CommitId, CommitError> {
        if message.is_empty() {
            return Err(CommitError::EmptyMessage);
        }

        if self.staged.is_empty() {
            return Err(CommitError::NoChanges);
        }

        let parent_id: CommitId = self.current_branch().head;
        let mut files: HashMap<PathBuf, String> = self.commits.get(&parent_id).unwrap().files.clone();

        for (path, content) in &self.staged {
            match content {
                Some(content) => {
                    files.insert(path.clone(), content.clone());
                }
                None => {
                    files.remove(path);
                }
            }
        }

        let commit_id: CommitId = CommitId(self.next_commit_id);
        let new_commit: Commit = Commit { parent: Some(parent_id), message: message.to_string(), files };
        self.commits.insert(commit_id, new_commit);

        self.branches.insert(self.current_branch.clone(), commit_id);
        self.next_commit_id += 1;
        self.staged.clear();

        Ok(commit_id)
    }
    pub fn checkout(&mut self, branch_name: &BranchName, fs: &mut dyn FileSystem) -> Result<(), CheckoutError> {
        if !self.staged.is_empty() {
            return Err(CheckoutError::UncommittedChanges);
        }

        let target_head: CommitId = match self.branches.get(branch_name) {
            Some(head) => *head,
            None => return Err(CheckoutError::BranchNotFound),
        };
        let current_head = self.current_branch().head;
        let current_files: &HashMap<PathBuf, String> = &self.commits.get(&current_head).unwrap().files;
        let target_files: &HashMap<PathBuf, String> = &self.commits.get(&target_head).unwrap().files;

        for path in current_files.keys() {
            if !target_files.contains_key(path) {
                if let Err(error) = fs.unlink(path) {
                    return Err(CheckoutError::IoError(error.kind()));
                }
            }
        }

        for (path, content) in target_files {
            if current_files.get(path) != Some(content) {
                let mut file = match fs.open_write(path) {
                    Ok(file) => file,
                    Err(error) => return Err(CheckoutError::IoError(error.kind())),
                };

                if let Err(error) = file.write_all(content.as_bytes()) {
                    return Err(CheckoutError::IoError(error.kind()));
                }
            }
        }

        self.current_branch = branch_name.clone();
        Ok(())
    }
    pub fn diff(&self, left_id: CommitId, right_id: CommitId) -> Result<Vec<DiffEntry<'_>>, InvalidCommit> {
        todo!()
    }
}

fn longest_common_subsequence(seq_a: &[u64], seq_b: &[u64]) -> Vec<(usize, usize)> {
    todo!()
}