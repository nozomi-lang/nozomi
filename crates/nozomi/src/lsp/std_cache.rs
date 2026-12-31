//! Materializes embedded standard library `.nz`/`.nzi` files read-only in a
//! versioned cache folder so editors can open them on go-to-definition.

use nozomi_compiler::disk::{use_now, Store};
use nozomi_compiler::link::embedded_std_files;
use nozomi_syntax::table::{HashMap, New};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

pub struct StdCache {
    root: PathBuf,
    files: HashMap<String, &'static str>,
}

impl StdCache {
    pub fn init() -> Self {
        let entries = embedded_std_files();
        let mut hasher = DefaultHasher::new();
        env!("CARGO_PKG_VERSION").hash(&mut hasher);

        for (rel, content) in &entries {
            rel.hash(&mut hasher);
            content.hash(&mut hasher);
        }

        let tag = format!("{}-{:016x}", env!("CARGO_PKG_VERSION"), hasher.finish());
        let base = std::env::var_os("NOZOMI_STD_CACHE")
            .map(PathBuf::from)
            .unwrap_or_else(|| nozomi_compiler::rust_crates::cache().join("std"));
        let root = base.join(tag);
        let mut files = HashMap::new();

        for (rel, content) in entries {
            let dest = root.join(&rel);

            if !dest.exists() {
                if let Err(err) = write_readonly(&dest, content) {
                    eprintln!("nozomi lsp: could not write std file {}: {err}", dest.display());
                }
            }

            files.insert(rel, content);
        }

        use_now(&root);
        Store::shared().tidy();
        StdCache { root, files }
    }

    /// Map a compiler `Sources` path (`"std/core/vector.nz"`, or a workspace
    /// file path) to a real filesystem path an editor can open.
    pub fn resolve_path(&self, compiler_path: &str) -> PathBuf {
        let Some(content) = self.files.get(compiler_path).filter(|_| compiler_path.starts_with("std/")) else {
            return PathBuf::from(compiler_path);
        };
        let file = self.root.join(compiler_path);

        // An editor may be open for days, and others need space too.
        if !file.exists() {
            let _ = write_readonly(&file, content);
        }

        file
    }

    /// Return the embedded `std/...` relative key if `path` points into our std cache.
    pub fn std_key(&self, path: &Path) -> Option<String> {
        let rel = path.strip_prefix(&self.root).ok()?;
        let key = rel.to_string_lossy().replace('\\', "/");
        self.files.contains_key(&key).then_some(key)
    }

    pub fn has(&self, compiler_path: &str) -> bool {
        self.files.contains_key(compiler_path)
    }

    pub fn is_std_compiler_path(compiler_path: &str) -> bool {
        compiler_path.starts_with("std/")
    }
}

fn write_readonly(dest: &Path, content: &str) -> std::io::Result<()> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let tmp = dest.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&tmp, content)?;
    let mut perms = std::fs::metadata(&tmp)?.permissions();
    perms.set_readonly(true);
    let _ = std::fs::set_permissions(&tmp, perms);

    match std::fs::rename(&tmp, dest) {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = std::fs::remove_file(&tmp);

            if dest.exists() {
                Ok(())
            } else {
                Err(err)
            }
        }
    }
}
