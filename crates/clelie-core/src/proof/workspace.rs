//! Workspace file tools use one directory descriptor per step. The caller
//! chooses the root. All names below it are single, non-symlink components.
use rustix::fs::{mkdirat, openat, readlinkat, statat, AtFlags, Dir, FileType, Mode, OFlags, CWD};
use rustix::io::Errno;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::{ffi::OsStrExt, fs::MetadataExt};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct WorkspaceRoot(Arc<File>);

/// Retain the root handle and validated component names, never an absolute
/// pathname that a caller could inadvertently reopen with ambient authority.
#[derive(Clone, Debug)]
pub struct VerifiedWorkspacePath {
    root: WorkspaceRoot,
    relative: PathBuf,
}

fn directory_flags() -> OFlags {
    OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC
}

impl WorkspaceRoot {
    pub fn open(root: &Path) -> io::Result<Self> {
        let fd = openat(CWD, root, directory_flags(), Mode::empty())?;
        Ok(Self(Arc::new(fd.into())))
    }

    pub fn prove(&self, rel: &str) -> Result<VerifiedWorkspacePath, String> {
        let mut relative = PathBuf::new();
        for component in Path::new(rel.trim()).components() {
            match component {
                Component::CurDir => {}
                Component::Normal(name) => relative.push(name),
                _ => return Err(format!("expected a relative path without parent traversal: {rel}")),
            }
        }
        let mut resolved = PathBuf::new();
        // Match the usual Unix symlink hop budget and bound recursive resolution.
        const MAX_LINK_HOPS: usize = 40;
        let mut remaining = MAX_LINK_HOPS;
        self.resolve(&mut resolved, &relative, false, &mut remaining)
            .map_err(|e| format!("invalid workspace path '{rel}': {e}"))?;
        Ok(VerifiedWorkspacePath { root: self.clone(), relative: resolved })
    }

    // Read links as data. Only link targets can contain "..", and a parent
    // component pops a validated name without ever opening ".." on the host.
    fn resolve(&self, resolved: &mut PathBuf, path: &Path, link: bool, hops: &mut usize) -> io::Result<()> {
        let invalid = || io::Error::new(ErrorKind::InvalidInput, "invalid or escaping workspace link");
        let mut parts = path.components().peekable();
        let mut parent = self.directory(resolved, false)?;
        while let Some(part) = parts.next() {
            let name = match part {
                Component::CurDir => continue,
                Component::ParentDir if link && resolved.pop() => {
                    parent = self.directory(resolved, false)?;
                    continue;
                }
                Component::Normal(name) => name,
                _ => return Err(invalid()),
            };
            let stat = match statat(&parent, name, AtFlags::SYMLINK_NOFOLLOW) {
                Ok(stat) => stat,
                Err(Errno::NOENT) if !link => {
                    // The entire request was lexically checked before this walk.
                    resolved.push(name);
                    resolved.extend(parts);
                    return Ok(());
                }
                Err(e) => return Err(e.into()),
            };
            if FileType::from_raw_mode(stat.st_mode) == FileType::Symlink {
                *hops = hops.checked_sub(1).ok_or_else(invalid)?;
                let target = readlinkat(&parent, name, Vec::new())?;
                self.resolve(resolved, Path::new(OsStr::from_bytes(target.as_bytes())), true, hops)?;
                if parts.peek().is_some() {
                    parent = self.directory(resolved, false)?;
                }
            } else {
                if parts.peek().is_some() {
                    parent = Self::child_dir(&parent, name, false)?;
                }
                resolved.push(name);
            }
        }
        Ok(())
    }

    fn directory(&self, path: &Path, create: bool) -> io::Result<File> {
        path.iter().try_fold(self.0.try_clone()?, |dir, name| Self::child_dir(&dir, name, create))
    }

    fn child_dir(dir: &File, name: &OsStr, create: bool) -> io::Result<File> {
        let open = || openat(dir, name, directory_flags(), Mode::empty());
        let fd = match open() {
            Err(Errno::NOENT) if create => {
                match mkdirat(dir, name, Mode::RWXU) {
                    Ok(()) | Err(Errno::EXIST) => {}
                    Err(e) => return Err(e.into()),
                }
                open()?
            }
            result => result?,
        };
        Ok(fd.into())
    }
}

impl VerifiedWorkspacePath {
    pub fn prove(root: &Path, rel: &str) -> Result<Self, String> {
        WorkspaceRoot::open(root).map_err(|e| format!("workspace root error: {e}"))?.prove(rel)
    }

    fn parent(&self, create: bool) -> io::Result<(File, &OsStr)> {
        let name = self.relative.file_name()
            .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "expected a file below the root"))?;
        Ok((self.root.directory(self.relative.parent().unwrap_or(Path::new("")), create)?, name))
    }

    fn regular(&self, write: bool) -> io::Result<(File, fs::Metadata)> {
        let (parent, name) = self.parent(write)?;
        let access = if write { OFlags::WRONLY | OFlags::CREATE } else { OFlags::RDONLY };
        let flags = access | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY;
        let mode = if write { Mode::RUSR | Mode::WUSR } else { Mode::empty() };
        let file = File::from(openat(&parent, name, flags, mode)?);
        let meta = file.metadata()?;
        if !meta.is_file() || meta.nlink() != 1 {
            return Err(io::Error::new(ErrorKind::InvalidInput, "target must be a single-link regular file"));
        }
        Ok((file, meta))
    }

    pub fn open_regular_file(&self) -> io::Result<(File, fs::Metadata)> {
        self.regular(false)
    }

    pub fn write_regular_file(&self, content: &[u8]) -> io::Result<()> {
        // Never truncate before inspecting the actual descriptor.
        let (mut file, _) = self.regular(true)?;
        file.set_len(0)?;
        file.write_all(content)
    }

    pub fn list_names(&self) -> io::Result<Vec<String>> {
        let directory = self.root.directory(&self.relative, false)?;
        // A fresh file description avoids sharing the root directory offset.
        let mut names = Vec::new();
        for item in Dir::read_from(directory)? {
            let entry = item?;
            let name = entry.file_name();
            if !matches!(name.to_bytes(), b"." | b"..") {
                names.push(name.to_string_lossy().into_owned());
            }
        }
        names.sort();
        Ok(names)
    }

    /// Reads a verified regular workspace file as UTF-8 text with a strict `max_bytes` bound.
    pub fn read_regular_to_string_bounded(&self, max_bytes: u64) -> io::Result<String> {
        let (file, meta) = self.open_regular_file()?;
        if meta.len() > max_bytes {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                format!(
                    "file is {} bytes (> {max_bytes} byte maximum regular file limit)",
                    meta.len()
                ),
            ));
        }
        let mut buf = String::with_capacity(meta.len() as usize);
        file.take(max_bytes.saturating_add(1)).read_to_string(&mut buf)?;
        if buf.len() as u64 > max_bytes {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                format!("file grew past {max_bytes} byte limit while reading"),
            ));
        }
        Ok(buf)
    }
}
