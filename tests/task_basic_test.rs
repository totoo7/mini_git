use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use solution::*;

#[derive(Debug, PartialEq, Eq)]
enum FileState {
    Existing(Vec<u8>),
    Deleted,
    Modified(Vec<u8>),
}

struct MockFs {
    files: BTreeMap<PathBuf, FileState>,
}

impl FileSystem for MockFs {
    fn open_read<'a>(&'a self, path: &Path) -> Result<Box<dyn std::io::Read + 'a>, std::io::Error> {
        match self.files.get(path) {
            None | Some(FileState::Deleted) => {
                return Err(std::io::Error::from(std::io::ErrorKind::NotFound));
            }
            Some(FileState::Existing(bytes)) | Some(FileState::Modified(bytes)) => {
                // `Box<&'a [u8]>`
                // `&[u8]` implements `io::Read`
                return Ok(Box::new(bytes.as_slice()))
            }
        }
    }

    fn open_write<'a>(&'a mut self, path: &Path) -> Result<Box<dyn std::io::Write + 'a>, std::io::Error> {
        let entry = self.files.entry(path.to_owned())
            .insert_entry(FileState::Modified(Vec::new()));

        let buffer = match entry.into_mut() {
            FileState::Modified(buffer) => buffer,
            _ => unreachable!(),
        };

        // `Box<&'a mut Vec<u8>>`
        // `&mut Vec<u8>` implements `io::Write`
        Ok(Box::new(buffer))
    }

    fn unlink(&mut self, path: &Path) -> Result<(), std::io::Error> {
        self.files.insert(path.to_owned(), FileState::Deleted);
        Ok(())
    }
}

#[test]
fn test_basic_init() {
    let repo = Repository::init("main");

    assert_eq!(repo.current_branch().name, BranchName("main".to_string()));

    let Some(main_branch) = repo.branch("main") else {
        panic!("expected `Some(_)`")
    };
    assert_eq!(main_branch.name, repo.current_branch().name);
    assert_eq!(main_branch.head, repo.current_branch().head);
}

#[test]
fn test_basic_commit() {
    let mut repo = Repository::init("main");

    let Err(_) = repo.commit("commit file 0") else {
        panic!("commit with empty file list should fail");
    };

    let fs = MockFs {
        files: [
            (PathBuf::from("file1.txt"), FileState::Existing(Vec::from(b"111 line1\n111 line2\n"))),
        ].into(),
    };

    assert!(repo.stage_change(&Path::new("file1.txt"), &fs).is_ok());
    assert!(repo.commit("first commit").is_ok());
}

#[test]
fn test_basic_checkout() {
    let mut repo = Repository::init("main");
    let main_branch = repo.current_branch().name;

    let fs = MockFs {
        files: [
            (PathBuf::from("file1.txt"), FileState::Existing(Vec::from(b"111 line1\n111 line2\n"))),
            (PathBuf::from("file2.txt"), FileState::Existing(Vec::from(b"222 line1\n222 line2\n"))),
        ].into(),
    };

    // Създава нов commit с първоначалното състояние на двата файла.
    assert!(repo.stage_change(&Path::new("file1.txt"), &fs).is_ok());
    assert!(repo.stage_change(&Path::new("file2.txt"), &fs).is_ok());
    assert!(repo.commit("first commit").is_ok());

    // Създава нов клон в историята.
    // Текущия продължава да бъде "main".
    let new_branch = repo.new_branch("new_branch").expect("`new_branch` should succeed");

    let fs = MockFs {
        files: [
            (PathBuf::from("file2.txt"), FileState::Existing(Vec::from(b"222 line1\n222 line2\n"))),
            (PathBuf::from("file3.txt"), FileState::Existing(Vec::from(b"a new file\n"))),
        ].into(),
    };

    // Добавя изтриването на "file1.txt" и създаването на "file3.txt" като предстоящи промени
    // за следващия commit и създава такъв. "file2.txt" не е добавен в списъка с промени,
    // така че програмата трябва да предположи, че състоянието му не се е променило от последния
    // commit (без да проверява съдържанието върху файловата система).
    assert!(repo.stage_change(&Path::new("file3.txt"), &fs).is_ok());
    assert!(repo.stage_change(&Path::new("file1.txt"), &fs).is_ok());
    assert!(repo.commit("replace file1 with file3").is_ok());

    let mut fs = MockFs {
        files: [
            (PathBuf::from("file2.txt"), FileState::Existing(vec![])),
            (PathBuf::from("file3.txt"), FileState::Existing(vec![])),
        ].into()
    };

    // branch "main" съдържа commit 1 и 2
    // branch "new_branch" съдържа commit 1
    // `checkout("new_branch")` трябва да върне до състоянитето в commit 1
    assert!(repo.checkout(&new_branch, &mut fs).is_ok());

    assert_eq!(fs.files, BTreeMap::from([
        (PathBuf::from("file1.txt"), FileState::Modified(Vec::from(b"111 line1\n111 line2\n"))),
        (PathBuf::from("file2.txt"), FileState::Existing(vec![])),
        (PathBuf::from("file3.txt"), FileState::Deleted),
    ]));

    let mut fs = MockFs {
        files: [
            (PathBuf::from("file2.txt"), FileState::Existing(vec![])),
            (PathBuf::from("file3.txt"), FileState::Existing(vec![])),
        ].into()
    };

    // `checkout("main")` трябва да върне до състоянитето в commit 2
    assert!(repo.checkout(&main_branch, &mut fs).is_ok());

    assert_eq!(fs.files, BTreeMap::from([
        (PathBuf::from("file1.txt"), FileState::Deleted),
        (PathBuf::from("file2.txt"), FileState::Existing(vec![])),
        (PathBuf::from("file3.txt"), FileState::Modified(Vec::from(b"a new file\n"))),
    ]));
}

#[test]
fn test_diff() {
    let mut repo = Repository::init("main");

    let text1 = concat!(
        "This line is unchanged.\n",
        "This line was removed.\n",
        "Another unchanged line.\n",
    );

    let fs = MockFs {
        files: [
            (PathBuf::from("file1.txt"), FileState::Existing(Vec::from(text1.as_bytes()))),
        ].into(),
    };

    assert!(repo.stage_change(Path::new("file1.txt"), &fs).is_ok());

    let Ok(commit1) = repo.commit("first commit") else {
        panic!("expected first `commit()` to succeed");
    };

    let text2 = concat!(
        "This line is unchanged.\n",
        "This line was added.\n",
        "Another unchanged line.\n",
    );

    let fs = MockFs {
        files: [
            (PathBuf::from("file1.txt"), FileState::Existing(Vec::from(text2.as_bytes()))),
            (PathBuf::from("file2.txt"), FileState::Existing(Vec::from(b"a brand new file\n"))),
        ].into(),
    };

    assert!(repo.stage_change(Path::new("file1.txt"), &fs).is_ok());
    assert!(repo.stage_change(Path::new("file2.txt"), &fs).is_ok());

    let Ok(commit2) = repo.commit("second commit") else {
        panic!("expected second `commit()` to succeed");
    };

    let mut diff = repo.diff(commit1, commit2).unwrap();
    diff.sort_by(|left, right| left.path.cmp(&right.path));

    assert_eq!(
        diff,
        vec![
            DiffEntry {
                path: PathBuf::from("file1.txt"),
                kind: DiffKind::FileModified,
                lines: vec![
                    DiffLine::Unchanged("This line is unchanged.\n"),
                    DiffLine::Removed("This line was removed.\n"),
                    DiffLine::Added("This line was added.\n"),
                    DiffLine::Unchanged("Another unchanged line.\n"),
                ],
            },
            DiffEntry {
                path: PathBuf::from("file2.txt"),
                kind: DiffKind::FileAdded,
                lines: vec![
                    DiffLine::Added("a brand new file\n"),
                ],
            },
        ],
    );
}