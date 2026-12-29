use std::path::{Component, Path, PathBuf};

use ashe_package::{AccessDecision, AccessPolicy, FileClass, FileOperation};

/// Authorizes an effective filesystem operation without putting its path in
/// the error. Restrictive callers must check the logical spelling before
/// resolution, then use this check again for the effective destination.
pub(crate) fn authorize(
    policy: &AccessPolicy,
    class: FileClass,
    operation: FileOperation,
    path: &Path,
) -> Result<(), AccessDenied> {
    if policy.is_permissive() {
        return Ok(());
    }

    let logical = absolute_lexical(path).ok_or(AccessDenied)?;
    if policy.decide(class, operation, &logical) == AccessDecision::Denied
        || policy.decide(class, FileOperation::ResolveSymlink, &logical) == AccessDecision::Denied
    {
        return Err(AccessDenied);
    }

    let effective = path.canonicalize().map_err(|_| AccessDenied)?;
    if policy.decide(class, operation, &effective) == AccessDecision::Denied
        || policy.decide(class, FileOperation::ResolveSymlink, &effective) == AccessDecision::Denied
    {
        return Err(AccessDenied);
    }
    Ok(())
}

/// Checks a non-following lookup such as `symlink_metadata` before it occurs.
pub(crate) fn authorize_lookup(
    policy: &AccessPolicy,
    class: FileClass,
    operation: FileOperation,
    path: &Path,
) -> Result<(), AccessDenied> {
    if policy.is_permissive() {
        return Ok(());
    }
    let logical = absolute_lexical(path).ok_or(AccessDenied)?;
    if policy.decide(class, operation, &logical) == AccessDecision::Denied {
        Err(AccessDenied)
    } else {
        let effective = if let Some(name) = logical.file_name() {
            let parent = logical.parent().ok_or(AccessDenied)?;
            if policy.decide(class, FileOperation::ResolveSymlink, parent) == AccessDecision::Denied
            {
                return Err(AccessDenied);
            }
            parent.canonicalize().map_err(|_| AccessDenied)?.join(name)
        } else {
            logical.canonicalize().map_err(|_| AccessDenied)?
        };
        if policy.decide(class, operation, &effective) == AccessDecision::Allowed
            && policy.decide(class, FileOperation::ResolveSymlink, &effective)
                == AccessDecision::Allowed
        {
            Ok(())
        } else {
            Err(AccessDenied)
        }
    }
}

fn absolute_lexical(path: &Path) -> Option<PathBuf> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(path)
    };
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            part => normalized.push(part.as_os_str()),
        }
    }
    normalized.is_absolute().then_some(normalized)
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct AccessDenied;
