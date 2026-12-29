use std::path::{Path, PathBuf};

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

    let logical = absolute_path(path).ok_or(AccessDenied)?;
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
/// Directory-suffixed paths are resolved first because the OS lookup follows
/// the final symlink when the path ends in a separator or `/.`.
pub(crate) fn authorize_lookup(
    policy: &AccessPolicy,
    class: FileClass,
    operation: FileOperation,
    path: &Path,
) -> Result<(), AccessDenied> {
    if policy.is_permissive() {
        return Ok(());
    }
    let logical = absolute_path(path).ok_or(AccessDenied)?;
    if policy.decide(class, operation, &logical) == AccessDecision::Denied
        || policy.decide(class, FileOperation::ResolveSymlink, &logical) == AccessDecision::Denied
    {
        return Err(AccessDenied);
    }

    let effective = if has_directory_suffix(&logical) {
        logical.canonicalize().map_err(|_| AccessDenied)?
    } else if let Some(name) = logical.file_name() {
        let parent = logical.parent().ok_or(AccessDenied)?;
        if policy.decide(class, FileOperation::ResolveSymlink, parent) == AccessDecision::Allowed {
            parent.canonicalize().map_err(|_| AccessDenied)?.join(name)
        } else if policy.decide(class, FileOperation::ResolveSymlink, &logical)
            == AccessDecision::Allowed
        {
            // An explicitly authorized root may have an unauthorized parent.
            logical.canonicalize().map_err(|_| AccessDenied)?
        } else {
            return Err(AccessDenied);
        }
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

fn has_directory_suffix(path: &Path) -> bool {
    let bytes = path.as_os_str().as_encoded_bytes();
    #[cfg(unix)]
    {
        bytes.ends_with(b"/") || bytes.ends_with(b"/.")
    }
    #[cfg(windows)]
    {
        bytes.ends_with(b"/")
            || bytes.ends_with(b"\\")
            || bytes.ends_with(b"/.")
            || bytes.ends_with(b"\\.")
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = bytes;
        false
    }
}

fn absolute_path(path: &Path) -> Option<PathBuf> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(path)
    };
    absolute.is_absolute().then_some(absolute)
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct AccessDenied;

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use ashe_package::{AccessGrant, AccessPolicy, FileClass, FileOperation};

    use super::{AccessDenied, authorize_lookup};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    #[cfg(unix)]
    #[test]
    fn parent_navigation_is_denied_before_following_a_symlinked_parent() {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let scratch = std::env::temp_dir().join(format!(
            "ashe-loader-parent-symlink-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&scratch);
        let allowed = scratch.join("allowed");
        let outside = scratch.join("outside");
        fs::create_dir_all(allowed.join("unused")).expect("create allowed root");
        fs::create_dir_all(outside.join("victim")).expect("create outside target");
        fs::write(
            outside.join("victim/Package.ashe"),
            "package \"Secret\" { version \"0.1.0\" }\n",
        )
        .expect("write outside manifest");
        let allowed = allowed.canonicalize().expect("canonical allowed root");
        std::os::unix::fs::symlink(outside.join("unused"), allowed.join("link"))
            .expect("link outside directory");
        let path = allowed.join("link/../victim/Package.ashe");
        let policy = AccessPolicy::restrictive(
            [allowed],
            [
                AccessGrant::new(FileClass::Manifest, FileOperation::QueryMetadata),
                AccessGrant::new(FileClass::Manifest, FileOperation::ResolveSymlink),
            ],
        )
        .expect("valid policy roots");

        assert!(matches!(
            authorize_lookup(
                &policy,
                FileClass::Manifest,
                FileOperation::QueryMetadata,
                &path
            ),
            Err(AccessDenied)
        ));
        let _ = fs::remove_dir_all(scratch);
    }

    #[cfg(unix)]
    #[test]
    fn directory_suffix_cannot_hide_an_external_symlink_target() {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let scratch = std::env::temp_dir().join(format!(
            "ashe-loader-symlink-suffix-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&scratch);
        let allowed = scratch.join("allowed");
        let outside = scratch.join("outside/dir");
        fs::create_dir_all(&allowed).expect("create allowed root");
        fs::create_dir_all(&outside).expect("create outside target");
        let allowed = allowed.canonicalize().expect("canonical allowed root");
        std::os::unix::fs::symlink(&outside, allowed.join("link")).expect("link outside root");
        let policy = AccessPolicy::restrictive(
            [allowed.clone()],
            [
                AccessGrant::new(FileClass::Metadata, FileOperation::QueryMetadata),
                AccessGrant::new(FileClass::Metadata, FileOperation::ResolveSymlink),
            ],
        )
        .expect("valid policy roots");

        for path in [allowed.join("link/"), allowed.join("link/.")] {
            assert!(matches!(
                authorize_lookup(
                    &policy,
                    FileClass::Metadata,
                    FileOperation::QueryMetadata,
                    &path
                ),
                Err(AccessDenied)
            ));
        }
        let _ = fs::remove_dir_all(scratch);
    }
}
