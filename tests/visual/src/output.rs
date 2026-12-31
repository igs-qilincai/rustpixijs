//! The directory a run writes to.

use std::path::{Path, PathBuf};
use std::{fs, io};

/// Marks directories that this tool may empty.
const MARKER: &str = ".rpixi-visual";

#[derive(Debug, thiserror::Error)]
pub enum OutputError {
    #[error("{}: {error}", path.display())]
    Io { path: PathBuf, error: io::Error },
    #[error("{}: is not empty and does not come from an earlier run, so nothing was written", .0.display())]
    Foreign(PathBuf),
}

/// Prepares a directory for the files of a run. Refuses one that already holds something else.
pub fn claim(directory: &Path) -> Result<(), OutputError> {
    let marker = directory.join(MARKER);
    if marker.exists() {
        return Ok(());
    }
    fs::create_dir_all(directory).map_err(|error| failure(directory, error))?;
    if !contents(directory)?.is_empty() {
        return Err(OutputError::Foreign(directory.to_owned()));
    }
    fs::write(&marker, "").map_err(|error| failure(&marker, error))
}

/// Claims a directory and removes what an earlier run left behind.
pub fn clear(directory: &Path) -> Result<(), OutputError> {
    claim(directory)?;
    for path in contents(directory)? {
        if path.ends_with(MARKER) {
            continue;
        }
        let removed = if path.is_dir() && !path.is_symlink() {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        };
        removed.map_err(|error| failure(&path, error))?;
    }
    Ok(())
}

fn contents(directory: &Path) -> Result<Vec<PathBuf>, OutputError> {
    fs::read_dir(directory)
        .and_then(|entries| entries.map(|entry| Ok(entry?.path())).collect())
        .map_err(|error| failure(directory, error))
}

fn failure(path: &Path, error: io::Error) -> OutputError {
    OutputError::Io {
        path: path.to_owned(),
        error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_empties_directories_of_its_own() {
        let root = std::env::temp_dir().join(format!("rpixi-output-{}", std::process::id()));
        let own = root.join("own");
        clear(&own).unwrap();
        fs::create_dir(own.join("report")).unwrap();
        fs::write(own.join("report/summary.md"), "old").unwrap();
        claim(&own).unwrap();
        assert!(own.join("report/summary.md").exists());
        clear(&own).unwrap();
        assert_eq!(contents(&own).unwrap(), [own.join(MARKER)]);

        let foreign = root.join("foreign");
        fs::create_dir_all(&foreign).unwrap();
        fs::write(foreign.join("thesis.txt"), "").unwrap();
        for prepare in [claim, clear] {
            let error = prepare(&foreign).unwrap_err();
            assert!(matches!(error, OutputError::Foreign(_)), "{error}");
        }
        assert_eq!(contents(&foreign).unwrap(), [foreign.join("thesis.txt")]);
        fs::remove_dir_all(&root).unwrap();
    }
}
