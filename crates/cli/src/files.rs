//! Bound local reads, preflight all destinations, and replace each output with
//! a complete file. A failed guest or invalid option cannot truncate a source.
use crate::Result;
use engine::session::{Guest, MAX_ELF, MAX_REPLAY, MAX_SOURCE, Program, Session};
use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process,
};

fn read(path: &str, max: usize) -> Result<Vec<u8>> {
    if !fs::metadata(path)
        .map_err(|e| format!("{path}: {e}"))?
        .is_file()
    {
        return Err(format!("Expected a regular file at {path}"));
    }
    let file = File::open(path).map_err(|e| format!("{path}: {e}"))?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err(format!("Expected a regular file at {path}"));
    }
    if meta.len() > max as u64 {
        return Err(format!("File exceeds {max} bytes"));
    }
    let mut buf = Vec::new();
    file.take(max as u64 + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("{path}: {e}"))?;
    if buf.len() > max {
        return Err(format!("File exceeds {max} bytes"));
    }
    Ok(buf)
}

pub fn program(arg: &str) -> Result<Program> {
    Ok(match arg.to_ascii_lowercase().as_str() {
        "eclipse" => Program::bundled(Guest::Eclipse),
        "orbit" => Program::bundled(Guest::Orbit),
        "signal" => Program::bundled(Guest::Signal),
        _ => {
            let bytes = read(arg, MAX_ELF)?;
            if bytes.starts_with(b"\x7fELF") {
                Program::elf(bytes)
            } else {
                if bytes.len() > MAX_SOURCE {
                    return Err(format!("Source exceeds {MAX_SOURCE} bytes"));
                }
                Program::assembly(
                    String::from_utf8(bytes).map_err(|_| "Expected UTF-8 assembly or ELF32")?,
                )
            }
        }
    })
}

pub fn replay(arg: &str) -> Result<Session> {
    let bytes = read(arg, MAX_REPLAY)?;
    Session::import(std::str::from_utf8(&bytes).map_err(|_| "Invalid UTF-8 replay")?)
}

fn destination(path: &str) -> Result<PathBuf> {
    let p = Path::new(path);
    if path.ends_with(std::path::is_separator) {
        return Err(format!("Expected output filename at {path}"));
    }
    if let Ok(meta) = p.symlink_metadata() {
        if !meta.is_file() {
            return Err(format!("Expected a regular output file at {path}"));
        }
        return p.canonicalize().map_err(|e| format!("{path}: {e}"));
    }
    let name = p
        .file_name()
        .ok_or_else(|| format!("Expected output filename at {path}"))?;
    let parent = p
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let parent = parent.canonicalize().map_err(|e| format!("{path}: {e}"))?;
    if !parent.is_dir() {
        return Err(format!("Expected an output directory for {path}"));
    }
    Ok(parent.join(name))
}

// Keep the requested basename inside a staging directory on the destination
// volume. Exclusive creation uses the filesystem's case and normalization
// rules even for outputs which do not yet exist.
#[derive(Default)]
struct StagingDirs(BTreeSet<PathBuf>);
impl Drop for StagingDirs {
    fn drop(&mut self) {
        for dir in &self.0 {
            let _ = fs::remove_dir(dir);
        }
    }
}

struct StagedFile {
    temp: PathBuf,
    dest: PathBuf,
}
impl Drop for StagedFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.temp);
    }
}

pub fn write_all(input: &str, files: Vec<(String, Vec<u8>)>) -> Result<()> {
    if files.is_empty() {
        return Ok(());
    }
    let mut seen = BTreeSet::new();
    if let Ok(src) = fs::canonicalize(input) {
        seen.insert(src);
    }
    let mut dirs = StagingDirs::default();
    let mut staged = Vec::new();
    for (path, bytes) in files {
        let dest = destination(&path)?;
        if !seen.insert(dest.clone()) {
            return Err(format!(
                "Output {path} would overwrite an input or another output"
            ));
        }
        let dir = dest.with_file_name(format!(".afterimage-{}.tmp", process::id()));
        if !dirs.0.contains(&dir) {
            fs::create_dir(&dir).map_err(|e| format!("Cannot stage {path}: {e}"))?;
            dirs.0.insert(dir.clone());
        }
        if dest.is_dir() {
            return Err("Reserved staging filename".into());
        }
        let temp = dir.join(dest.file_name().ok_or("Expected output filename")?);
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    format!("Output {path} would overwrite another output on this volume")
                } else {
                    format!("Cannot stage {path}: {e}")
                }
            })?;
        staged.push(StagedFile { temp, dest });
        f.write_all(&bytes)
            .map_err(|e| format!("Cannot write {path}: {e}"))?;
        f.flush().map_err(|e| format!("Cannot flush {path}: {e}"))?;
    }
    // Each rename is atomic on the destination filesystem. A group of renames
    // cannot be transactional when its destinations are in different directories.
    for file in staged {
        fs::rename(&file.temp, &file.dest).map_err(|e| format!("{}: {e}", file.dest.display()))?;
    }
    Ok(())
}
