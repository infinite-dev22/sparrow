//! Commit a single saved editor change with a private index.
use super::selected_commit::{git, git_output, head, output_error};
use std::{
    ffi::OsStr,
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn run_index(
    root: &Path,
    index: &Path,
    args: &[&OsStr],
    input: Option<&[u8]>,
) -> Result<String, String> {
    let mut command = Command::new("git");
    command
        .current_dir(root)
        .env("GIT_INDEX_FILE", index)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    if let Some(input) = input {
        let result = child
            .stdin
            .take()
            .ok_or("Git input is unavailable.")?
            .write_all(input);
        if let Err(error) = result {
            let _ = child.wait();
            return Err(error.to_string());
        }
    }
    let output = child
        .wait_with_output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(output_error(&output));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

struct IndexLock(Option<std::path::PathBuf>);
impl Drop for IndexLock {
    fn drop(&mut self) {
        if let Some(path) = &self.0 {
            let _ = fs::remove_file(path);
        }
    }
}

#[derive(Clone, Copy)]
pub enum HunkCommitMode<'a> {
    Commit,
    Amend { expected_tip: &'a str },
}

/// Commit the new file content assembled from HEAD and one selected hunk.
/// The working tree stays intact. The index entry for this file is advanced
/// to the new HEAD while all other entries are preserved.
pub fn commit_hunk(
    path: &Path,
    expected_head: &str,
    expected_worktree: &str,
    content: &str,
    message: &str,
    mode: HunkCommitMode<'_>,
) -> Result<String, String> {
    let message = message.trim();
    if matches!(mode, HunkCommitMode::Commit) && message.is_empty() {
        return Err("Enter a commit message.".into());
    }
    let repo = git2::Repository::discover(
        path.parent().ok_or("File has no parent directory.")?,
    )
    .map_err(|error| error.message().to_owned())?;
    if repo.state() != git2::RepositoryState::Clean {
        return Err(
            "Finish the current Git operation before committing this change.".into(),
        );
    }
    let root = repo
        .workdir()
        .ok_or("Open a Git working directory first.")?;
    let relative = path
        .strip_prefix(root)
        .map_err(|_| "File is outside the Git working directory.")?;
    let parent = head(root)?;
    if let HunkCommitMode::Amend { expected_tip } = mode
        && parent != expected_tip
    {
        return Err(
            "HEAD changed. Reopen the change preview before amending.".into()
        );
    }
    let commit = repo
        .revparse_single(&parent)
        .and_then(|object| object.peel_to_commit())
        .map_err(|error| error.message().to_owned())?;
    let entry = commit
        .tree()
        .and_then(|tree| tree.get_path(relative))
        .map_err(|_| "The file must already be tracked in HEAD.")?;
    let file_mode = entry.filemode();
    if !matches!(file_mode, 0o100644 | 0o100755)
        || !fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file())
    {
        return Err(
            "Only regular tracked files can be committed from the gutter.".into(),
        );
    }
    let blob = repo
        .find_blob(entry.id())
        .map_err(|error| error.message().to_owned())?;
    if blob.content() != expected_head.as_bytes()
        || fs::read(path).map_err(|error| error.to_string())?
            != expected_worktree.as_bytes()
    {
        return Err(
            "The file or HEAD changed. Reopen the change preview and try again."
                .into(),
        );
    }
    if content == expected_head {
        return Err("There is no change to commit.".into());
    }

    let index_path = repo
        .index()
        .map_err(|error| error.message().to_owned())?
        .path()
        .ok_or("The repository index is unavailable.")?
        .to_owned();
    let mut lock_path = index_path.as_os_str().to_owned();
    lock_path.push(".lock");
    let lock_path = std::path::PathBuf::from(lock_path);
    let lock_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lock_path)
        .map_err(|error| format!("Could not lock the Git index. {error}"))?;
    let mut lock = IndexLock(Some(lock_path.clone()));
    let staged = git_output(
        root,
        &[
            OsStr::new("--literal-pathspecs"),
            OsStr::new("diff"),
            OsStr::new("--cached"),
            OsStr::new("--quiet"),
            OsStr::new(&parent),
            OsStr::new("--"),
            relative.as_os_str(),
        ],
    )?;
    if !staged.status.success() {
        return Err(if staged.status.code() == Some(1) {
            "This file already has staged changes. Commit or unstage them first."
                .into()
        } else {
            output_error(&staged)
        });
    }

    let scratch = tempfile::tempdir().map_err(|error| error.to_string())?;
    let commit_index = scratch.path().join("commit-index");
    let real_index = scratch.path().join("updated-index");
    fs::copy(&index_path, &real_index).map_err(|error| error.to_string())?;
    let file_mode = format!("{file_mode:o}");
    run_index(
        root,
        &commit_index,
        &[OsStr::new("read-tree"), OsStr::new(&parent)],
        None,
    )?;
    let new_blob = run_index(
        root,
        &commit_index,
        &[
            OsStr::new("hash-object"),
            OsStr::new("-w"),
            OsStr::new("--stdin"),
        ],
        Some(content.as_bytes()),
    )?;
    for index in [&commit_index, &real_index] {
        run_index(
            root,
            index,
            &[
                OsStr::new("update-index"),
                OsStr::new("--cacheinfo"),
                OsStr::new(&file_mode),
                OsStr::new(&new_blob),
                relative.as_os_str(),
            ],
            None,
        )?;
    }
    let tree = run_index(root, &commit_index, &[OsStr::new("write-tree")], None)?;
    let (next, reflog_message) = match mode {
        HunkCommitMode::Commit => (
            run_index(
                root,
                &commit_index,
                &[
                    OsStr::new("commit-tree"),
                    OsStr::new(&tree),
                    OsStr::new("-p"),
                    OsStr::new(&parent),
                    OsStr::new("-F"),
                    OsStr::new("-"),
                ],
                Some(message.as_bytes()),
            )?,
            "commit: Sparrow gutter change",
        ),
        HunkCommitMode::Amend { .. } => {
            let next = (|| {
                let tree = repo.find_tree(tree.parse()?)?;
                let committer = repo.committer_from_env()?;
                // Write the replacement object only. Publish it below with the
                // same expected HEAD and index lock used for a regular commit.
                commit.amend(
                    None,
                    None,
                    Some(&committer),
                    if message.is_empty() {
                        None
                    } else {
                        Some("UTF-8")
                    },
                    (!message.is_empty()).then_some(message),
                    Some(&tree),
                )
            })()
            .map_err(|error: git2::Error| error.message().to_owned())?;
            (next.to_string(), "commit (amend): Sparrow gutter change")
        }
    };

    // Prepare the index before updating HEAD, then publish it under the lock.
    let mut lock_file = lock_file;
    lock_file
        .write_all(&fs::read(&real_index).map_err(|error| error.to_string())?)
        .and_then(|_| lock_file.sync_all())
        .map_err(|error| error.to_string())?;
    drop(lock_file);
    git(
        root,
        &["update-ref", "-m", reflog_message, "HEAD", &next, &parent],
    )?;
    if let Err(error) = fs::rename(&lock_path, &index_path) {
        let _ = git(
            root,
            &[
                "update-ref",
                "-m",
                "rollback: Sparrow gutter index update",
                "HEAD",
                &parent,
                &next,
            ],
        );
        return Err(format!("Could not update the Git index. {error}"));
    }
    lock.0 = None;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commits_one_change_and_preserves_the_worktree_and_unrelated_index_entries() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init", "-q"]).unwrap();
        git(root, &["config", "user.name", "Test"]).unwrap();
        git(root, &["config", "user.email", "test@example.invalid"]).unwrap();
        let file = root.join("change.txt");
        let other = root.join("other.txt");
        let base = "first\nsecond\nthird\n";
        let working = "FIRST\nsecond\nTHIRD\n";
        fs::write(&file, base).unwrap();
        fs::write(&other, "initial\n").unwrap();
        git(root, &["add", "--", "change.txt", "other.txt"]).unwrap();
        git(root, &["commit", "-qm", "initial"]).unwrap();
        fs::write(&file, working).unwrap();
        fs::write(&other, "staged\n").unwrap();
        git(root, &["add", "--", "other.txt"]).unwrap();

        let selected = "FIRST\nsecond\nthird\n";
        let tip = commit_hunk(
            &file,
            base,
            working,
            selected,
            "Change first line",
            HunkCommitMode::Commit,
        )
        .unwrap();
        assert_eq!(head(root).unwrap(), tip);
        assert_eq!(
            git(root, &["show", "HEAD:change.txt"]).unwrap(),
            selected.trim()
        );
        assert_eq!(
            git(root, &["log", "-1", "--format=%s"]).unwrap(),
            "Change first line"
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), working);
        assert_eq!(
            git(root, &["diff", "--cached", "--name-only"]).unwrap(),
            "other.txt"
        );
        assert_eq!(git(root, &["diff", "--name-only"]).unwrap(), "change.txt");
        assert!(
            commit_hunk(
                &file,
                base,
                working,
                selected,
                "Stale",
                HunkCommitMode::Commit
            )
            .is_err()
        );

        git(root, &["add", "--", "change.txt"]).unwrap();
        assert!(
            commit_hunk(
                &file,
                selected,
                working,
                working,
                "Staged",
                HunkCommitMode::Commit
            )
            .is_err()
        );
        assert_eq!(head(root).unwrap(), tip);
    }

    #[test]
    fn amends_only_the_selected_change_at_the_expected_tip() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init", "-q"]).unwrap();
        git(root, &["config", "user.name", "Committer"]).unwrap();
        git(root, &["config", "user.email", "committer@example.invalid"]).unwrap();
        let file = root.join("change.txt");
        let base = "first\nsecond\nthird\n";
        let selected = "FIRST\nsecond\nthird\n";
        let working = "FIRST\nsecond\nTHIRD\n";
        fs::write(&file, base).unwrap();
        git(root, &["add", "change.txt"]).unwrap();
        git(root, &["commit", "-qm", "Root"]).unwrap();
        let parent = head(root).unwrap();
        fs::write(root.join("committed.txt"), "previous commit\n").unwrap();
        git(root, &["add", "committed.txt"]).unwrap();
        git(
            root,
            &[
                "commit",
                "--author",
                "Original <original@example.invalid>",
                "-qm",
                "Previous message",
                "-m",
                "Previous body",
            ],
        )
        .unwrap();
        let tip = head(root).unwrap();
        let author = git(root, &["log", "-1", "--format=%an <%ae> %at"]).unwrap();
        fs::write(&file, working).unwrap();
        fs::write(root.join("staged.txt"), "index entry\n").unwrap();
        git(root, &["add", "staged.txt"]).unwrap();
        fs::write(root.join("staged.txt"), "later edit\n").unwrap();
        let cached = git(root, &["diff", "--cached"]).unwrap();
        let mode = HunkCommitMode::Amend { expected_tip: &tip };
        let amended = commit_hunk(&file, base, working, selected, "", mode).unwrap();
        assert_ne!(amended, tip);
        assert_eq!(head(root).unwrap(), amended);
        assert_eq!(git(root, &["rev-parse", "HEAD^"]).unwrap(), parent);
        assert_eq!(
            git(root, &["log", "-1", "--format=%B"]).unwrap(),
            "Previous message\n\nPrevious body"
        );
        assert_eq!(
            git(root, &["log", "-1", "--format=%an <%ae> %at"]).unwrap(),
            author
        );
        assert_eq!(
            git(root, &["diff", "--name-only", &tip, "HEAD"]).unwrap(),
            "change.txt"
        );
        assert_eq!(
            git(root, &["show", "HEAD:change.txt"]).unwrap(),
            selected.trim()
        );
        assert_eq!(git(root, &["diff", "--cached"]).unwrap(), cached);
        assert_eq!(fs::read_to_string(&file).unwrap(), working);
        assert_eq!(
            fs::read_to_string(root.join("staged.txt")).unwrap(),
            "later edit\n"
        );
        let stale = commit_hunk(&file, selected, working, working, "Stale", mode)
            .unwrap_err();
        assert!(stale.contains("HEAD changed"));
        assert_eq!(head(root).unwrap(), amended);
        let next_mode = HunkCommitMode::Amend {
            expected_tip: &amended,
        };
        commit_hunk(
            &file,
            selected,
            working,
            working,
            "Replace the message",
            next_mode,
        )
        .unwrap();
        assert_eq!(git(root, &["rev-parse", "HEAD^"]).unwrap(), parent);
        assert_eq!(
            git(root, &["log", "-1", "--format=%s"]).unwrap(),
            "Replace the message"
        );
        assert_eq!(git(root, &["diff", "--cached"]).unwrap(), cached);
    }
}
