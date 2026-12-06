//! Path handling policy.
//!
//! All paths stored inside a project file are **relative to the project root**
//! and must be *contained* within it. This module is the single chokepoint that
//! enforces that policy; every consumer (loader, builder, editor) goes through
//! [`contained_join`] instead of touching the filesystem directly.

use std::path::{Component, Path, PathBuf};

/// Errors that can occur while resolving a stored project path.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PathError {
    /// The path is absolute; project-relative paths are required.
    #[error("path '{0}' is absolute; project paths must be relative")]
    Absolute(String),
    /// The path attempts to escape the project root.
    #[error("path '{0}' escapes the project root")]
    Traversal(String),
    /// The path is syntactically meaningless (empty, root-only, ...).
    #[error("path '{0}' is not a valid relative path")]
    Invalid(String),
}

/// Validate that `candidate` is a safe, project-relative path.
///
/// Rules:
/// * must not be absolute (on any platform, including Windows prefixes),
/// * must not contain `..` components,
/// * must contain at least one normal component,
/// * must not reference a `.`-only path.
pub fn validate_relative(candidate: &Path) -> Result<(), PathError> {
    let raw = candidate.to_string_lossy().into_owned();
    if candidate.as_os_str().is_empty() {
        return Err(PathError::Invalid(raw));
    }
    if candidate.is_absolute() || candidate.has_root() {
        return Err(PathError::Absolute(raw));
    }
    let mut normals = 0usize;
    for component in candidate.components() {
        match component {
            Component::Normal(_) => normals += 1,
            Component::CurDir => {}
            Component::ParentDir => return Err(PathError::Traversal(raw)),
            Component::RootDir | Component::Prefix(_) => return Err(PathError::Absolute(raw)),
        }
    }
    if normals == 0 {
        return Err(PathError::Invalid(raw));
    }
    Ok(())
}

/// Join a validated relative path onto `root`.
///
/// This is the only sanctioned way to turn a stored project path into a
/// filesystem path. It refuses absolute and traversing inputs.
pub fn contained_join(root: &Path, relative: &Path) -> Result<PathBuf, PathError> {
    validate_relative(relative)?;
    Ok(root.join(relative))
}

/// Normalize a path for display and comparison, removing `.` components.
pub fn normalize_relative(relative: &Path) -> Result<PathBuf, PathError> {
    validate_relative(relative)?;
    let mut out = PathBuf::new();
    for component in relative.components() {
        if let Component::Normal(part) = component {
            out.push(part);
        }
    }
    Ok(out)
}

/// Convert a path to the canonical forward-slash form used in project files.
///
/// Keeping one canonical separator makes project files byte-identical across
/// operating systems, which in turn keeps releases reproducible.
pub fn to_project_string(relative: &Path) -> Result<String, PathError> {
    let normalized = normalize_relative(relative)?;
    let mut parts = Vec::new();
    for component in normalized.components() {
        if let Component::Normal(part) = component {
            parts.push(part.to_string_lossy().into_owned());
        }
    }
    Ok(parts.join("/"))
}

/// Parse the forward-slash form stored in a project file back into a [`PathBuf`].
pub fn from_project_string(value: &str) -> Result<PathBuf, PathError> {
    if value.trim().is_empty() {
        return Err(PathError::Invalid(value.to_string()));
    }
    let path = PathBuf::from(value.replace('\\', "/"));
    normalize_relative(&path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_nested_relative_paths() {
        assert!(validate_relative(Path::new("src/main.c")).is_ok());
        assert!(validate_relative(Path::new("./src/lib/../main.c")).is_err());
        assert!(validate_relative(Path::new("main.c")).is_ok());
    }

    #[test]
    fn rejects_absolute_paths() {
        assert_eq!(
            validate_relative(Path::new("/etc/passwd")),
            Err(PathError::Absolute("/etc/passwd".into()))
        );
    }

    #[test]
    fn rejects_traversal() {
        assert_eq!(
            validate_relative(Path::new("../../.ssh/id_rsa")),
            Err(PathError::Traversal("../../.ssh/id_rsa".into()))
        );
        assert_eq!(
            validate_relative(Path::new("src/../../escape.c")),
            Err(PathError::Traversal("src/../../escape.c".into()))
        );
    }

    #[test]
    fn rejects_empty_and_dot_paths() {
        assert!(validate_relative(Path::new("")).is_err());
        assert!(validate_relative(Path::new(".")).is_err());
    }

    #[test]
    fn contained_join_stays_inside_root() {
        let joined = contained_join(Path::new("/proj"), Path::new("src/main.c")).unwrap();
        assert_eq!(joined, PathBuf::from("/proj/src/main.c"));
        assert!(contained_join(Path::new("/proj"), Path::new("../x")).is_err());
    }

    #[test]
    fn project_string_round_trip() {
        let s = to_project_string(Path::new("./src/inner/main.c")).unwrap();
        assert_eq!(s, "src/inner/main.c");
        assert_eq!(from_project_string(&s).unwrap(), PathBuf::from("src/inner/main.c"));
        assert!(from_project_string("").is_err());
        assert!(from_project_string("../x").is_err());
    }
}
