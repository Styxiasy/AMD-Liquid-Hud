//! Removing the folder an earlier per-user build installed into.
//!
//! Everything up to 3.1.0 installed into %LOCALAPPDATA%\AMD Liquid HUD, which is
//! a folder any process running as the user can write to. The installer that
//! upgrades over it runs as administrator, so a recursive delete written in the
//! installer would follow a directory junction planted inside that folder and
//! delete through it with administrator rights: not code execution, but files
//! destroyed with no way back.
//!
//! So the installer does not delete the folder itself. It runs this program,
//! from Program Files, with --remove-old-install, and the walk below removes
//! every reparse point as a link and never descends through one.
//!
//! Only this one path is ever touched, and it is built from %LOCALAPPDATA% and a
//! literal, never read from the registry.

use std::path::{Path, PathBuf};

/// Command line switch that removes the folder an earlier per-user build
/// installed into, and exits without a window.
pub const FLAG: &str = "--remove-old-install";

/// Command line switch that removes the app's own data and log folder, for an
/// uninstall that was asked to delete the user's data.
pub const DATA_FLAG: &str = "--remove-data-folder";

const FOLDER_NAME: &str = "AMD Liquid HUD";
const DATA_FOLDER_NAME: &str = "AMDLiquidHUD";
/// The bundle id folders the installer framework would otherwise remove with
/// a recursive delete of its own, one under each of the two data roots.
const BUNDLE_ID: &str = "com.mohammedsabry.amdliquidhud";

#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

/// "%LOCALAPPDATA%\<name>" for one of the two literal names above, and
/// nothing else: the name is never read from outside this file.
fn local_folder(name: &str) -> Result<PathBuf, String> {
    under("LOCALAPPDATA", name)
}

fn under(variable: &str, name: &str) -> Result<PathBuf, String> {
    let base = std::env::var_os(variable)
        .ok_or_else(|| format!("{variable} is not set, so there is no folder to remove"))?;
    let folder = PathBuf::from(base).join(name);
    if folder.file_name().and_then(|value| value.to_str()) != Some(name) {
        return Err(format!("{} is not the expected folder", folder.display()));
    }
    Ok(folder)
}

/// A reparse point: a junction or a directory symlink. Both look like ordinary
/// directories to everything that does not ask, which is exactly the problem.
fn is_reparse_point(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

/// True for an entry that is a directory as far as removal goes: a real
/// directory, or a junction or directory symlink. Rust reports the second kind
/// as a symlink and not as a directory, so asking `is_dir` alone sends a
/// junction down the file path, where DeleteFile refuses it.
fn is_directory_entry(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x10 != 0
    }
    #[cfg(not(windows))]
    {
        meta.is_dir()
    }
}

/// Removes a directory tree without ever following a reparse point.
///
/// A missing path is success: there is nothing to remove.
pub fn remove_tree(path: &Path) -> Result<(), String> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("could not read {}: {error}", path.display())),
    };

    if is_directory_entry(&meta) {
        if is_reparse_point(&meta) {
            // The folder itself is a link. Removing the link removes the link.
            return remove_directory(path);
        }
        remove_contents(path)?;
        remove_directory(path)
    } else {
        remove_file(path)
    }
}

fn remove_contents(path: &Path) -> Result<(), String> {
    let entries =
        std::fs::read_dir(path).map_err(|error| format!("could not list {}: {error}", path.display()))?;
    for entry in entries {
        let entry =
            entry.map_err(|error| format!("could not read an entry in {}: {error}", path.display()))?;
        let child = entry.path();
        let meta = std::fs::symlink_metadata(&child)
            .map_err(|error| format!("could not read {}: {error}", child.display()))?;

        if is_directory_entry(&meta) && !is_reparse_point(&meta) {
            remove_contents(&child)?;
            remove_directory(&child)?;
        } else if is_directory_entry(&meta) {
            // A junction or a directory symlink. Removed as a link: the target
            // and everything under it is left exactly as it was.
            remove_directory(&child)?;
        } else {
            remove_file(&child)?;
        }
    }
    Ok(())
}

fn remove_directory(path: &Path) -> Result<(), String> {
    clear_read_only(path);
    std::fs::remove_dir(path).map_err(|error| format!("could not remove {}: {error}", path.display()))
}

fn remove_file(path: &Path) -> Result<(), String> {
    clear_read_only(path);
    std::fs::remove_file(path).map_err(|error| format!("could not remove {}: {error}", path.display()))
}

fn clear_read_only(path: &Path) {
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if meta.permissions().readonly() {
            let mut permissions = meta.permissions();
            permissions.set_readonly(false);
            let _ = std::fs::set_permissions(path, permissions);
        }
    }
}

/// Runs the removal the command line asked for and returns the exit code:
/// 0 when the folder is gone, 2 when it could not be removed (the installer
/// stops and says so), 3 when the command line names nothing this file removes.
pub fn run(arguments: &[String]) -> i32 {
    if arguments.iter().any(|value| value == FLAG) {
        let result = local_folder(FOLDER_NAME).and_then(|folder| remove_tree(&folder));
        let line = match &result {
            Ok(()) => "old per-user folder removed".to_string(),
            Err(error) => format!("old per-user folder not removed: {error}"),
        };
        write_log(&line);
        return if result.is_ok() { 0 } else { 2 };
    }
    if arguments.iter().any(|value| value == DATA_FLAG) {
        // Not logged: the log lives in the folders being removed. Every one is
        // attempted, and the first failure decides the exit code.
        let targets = [
            local_folder(DATA_FOLDER_NAME),
            under("LOCALAPPDATA", BUNDLE_ID),
            under("APPDATA", BUNDLE_ID),
        ];
        let mut code = 0;
        for target in targets {
            if target.and_then(|folder| remove_tree(&folder)).is_err() {
                code = 2;
            }
        }
        return code;
    }
    3
}

/// True when the command line is one of the two removal switches.
pub fn requested(arguments: &[String]) -> bool {
    arguments.iter().any(|value| value == FLAG || value == DATA_FLAG)
}

/// One line in the app's log folder, next to the readings log, so a failure is
/// readable afterwards rather than only visible as an exit code.
fn write_log(line: &str) {
    let Some(base) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let mut path = PathBuf::from(base);
    path.push("AMDLiquidHUD");
    path.push("install.log");
    if std::fs::create_dir_all(path.parent().unwrap_or(&path)).is_err() {
        return;
    }
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "{line}");
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!("hud-oldinstall-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a temporary folder");
        path
    }

    fn junction(link: &Path, target: &Path) {
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .status()
            .expect("cmd to run");
        assert!(status.success(), "could not create the junction");
    }

    #[test]
    fn a_tree_is_removed_with_its_files_and_folders() {
        let root = temp_dir("tree");
        std::fs::create_dir_all(root.join("nested")).unwrap();
        std::fs::write(root.join("nested").join("file.txt"), b"x").unwrap();
        std::fs::write(root.join("top.txt"), b"x").unwrap();
        remove_tree(&root).expect("the tree to be removed");
        assert!(!root.exists());
    }

    #[test]
    fn a_junction_inside_the_tree_is_removed_as_a_link_and_its_target_is_untouched() {
        let root = temp_dir("link-root");
        let target = temp_dir("link-target");
        std::fs::write(target.join("sentinel.txt"), b"keep me").unwrap();
        std::fs::create_dir_all(root.join("nested")).unwrap();
        junction(&root.join("nested").join("link"), &target);

        remove_tree(&root).expect("the tree to be removed");

        assert!(!root.exists(), "the tree should be gone");
        assert!(
            target.join("sentinel.txt").exists(),
            "the target of a junction must not be touched"
        );
        let _ = std::fs::remove_dir_all(&target);
    }

    #[test]
    fn a_root_that_is_a_junction_is_removed_as_a_link_only() {
        let holder = temp_dir("root-link");
        let target = temp_dir("root-target");
        std::fs::write(target.join("sentinel.txt"), b"keep me").unwrap();
        let link = holder.join("link");
        junction(&link, &target);

        remove_tree(&link).expect("the link to be removed");

        assert!(!link.exists(), "the link should be gone");
        assert!(target.join("sentinel.txt").exists(), "the target must not be touched");
        let _ = std::fs::remove_dir_all(&target);
        let _ = std::fs::remove_dir_all(&holder);
    }

    #[test]
    fn a_missing_folder_is_not_an_error() {
        let mut path = std::env::temp_dir();
        path.push(format!("hud-oldinstall-missing-{}", std::process::id()));
        remove_tree(&path).expect("nothing to remove is not a failure");
    }
}
