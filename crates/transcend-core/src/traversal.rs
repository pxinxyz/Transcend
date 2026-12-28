use std::path::Path;

use ignore::overrides::{Override, OverrideBuilder};
use ignore::{DirEntry, WalkBuilder};

use crate::{CoreError, CoreResult};

pub(crate) fn walker(root: &Path, include_hidden: bool, respect_gitignore: bool) -> WalkBuilder {
    let mut builder = WalkBuilder::new(root);
    builder
        .hidden(!include_hidden)
        .git_ignore(respect_gitignore)
        .git_global(respect_gitignore)
        .git_exclude(respect_gitignore)
        .parents(respect_gitignore);
    builder
}

pub(crate) struct FileFilter(Override);

impl FileFilter {
    pub(crate) fn new(root: &Path, pattern: Option<&str>) -> CoreResult<Self> {
        let Some(pattern) = pattern else {
            return Ok(Self(Override::empty()));
        };
        let base = if root.is_file() {
            root.parent().unwrap_or(root)
        } else {
            root
        };
        OverrideBuilder::new(base)
            .add(pattern)
            .and_then(|builder| builder.build())
            .map(Self)
            .map_err(|err| CoreError::InvalidPattern(err.to_string()))
    }

    pub(crate) fn excludes(&self, entry: &DirEntry) -> bool {
        let is_dir = entry.file_type().is_some_and(|kind| kind.is_dir());
        !(is_dir && entry.depth() == 0) && self.0.matched(entry.path(), is_dir).is_ignore()
    }
}

pub(crate) fn relative_path(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    let name = if relative.as_os_str().is_empty() {
        path.file_name().unwrap_or(path.as_os_str())
    } else {
        relative.as_os_str()
    };
    name.to_string_lossy().replace('\\', "/")
}

pub(crate) fn parent_directory(relative_path: &str) -> &str {
    relative_path.rsplit_once('/').map_or(".", |(dir, _)| dir)
}
