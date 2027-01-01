//! How Nozomi calls Git. The repository can be somebody else's, and its `.git` can name programs
//! that Git starts beside its own work.

use std::process::Command;

/// Git, without the monitor and the hooks that the repository around the folder names.
pub fn git() -> Command {
    let mut git = Command::new("git");
    git.args(["-c", "core.fsmonitor=false", "-c", "core.hooksPath=/dev/null"]);
    git
}

/// The same for a question that the repository on this disk can answer. If it lacks a file, Git
/// would fetch that, with a program that the repository can name too.
///
/// `git status` still starts a `filter` from `.git/config`, which no option turns off. So a command
/// that runs no code of a project can't ask for it.
pub fn git_here() -> Command {
    let mut git = git();
    // An older Git doesn't know the first one.
    git.env("GIT_NO_LAZY_FETCH", "1").env("GIT_ALLOW_PROTOCOL", "none");
    git
}
