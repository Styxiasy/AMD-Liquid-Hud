//! A hand-run tool for removing a folder tree without following links.
//!
//! Nothing in the installer, the uninstaller or the app calls this. It runs only
//! when a person starts the program from a command line with the switch:
//!
//! ```text
//! amd-liquid-hud.exe --remove-folder "C:\Users\me\AppData\Local\AMD Liquid HUD"
//! ```
//!
//! It exists for a person who wants the old per-user 3.1.0 folder gone after an
//! upgrade. Three rules keep it from being the original problem again:
//!
//! 1. It refuses to run elevated. The installer deleted user folders with
//!    administrator rights, over a tree the user can change while it runs, and
//!    that is what 3.1.3 removed. Here the delete runs with the rights of
//!    whoever typed the command, so it can destroy nothing they could not
//!    already destroy.
//! 2. The folder to remove is the one on the command line. It is never built
//!    from an environment variable, the registry or anything else inherited.
//! 3. A junction or directory symlink inside the tree is removed as a link and
//!    never entered.

use std::path::{Path, PathBuf};

/// Command line switch followed by the folder to remove. Exits without a window.
pub const FLAG: &str = "--remove-folder";

/// Exit codes.
pub const REMOVED: i32 = 0;
pub const FAILED: i32 = 2;
pub const BAD_ARGUMENTS: i32 = 3;
pub const REFUSED_ELEVATED: i32 = 4;

#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

/// True when this process holds an elevated (administrator) token. When the
/// answer cannot be found out it is true: refusing is the safe mistake.
pub fn is_elevated() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        use windows::Win32::Security::{
            GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
        };
        use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
        unsafe {
            let mut token = HANDLE::default();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
                return true;
            }
            let mut elevation = TOKEN_ELEVATION::default();
            let mut returned = 0u32;
            let result = GetTokenInformation(
                token,
                TokenElevation,
                Some(&mut elevation as *mut TOKEN_ELEVATION as *mut core::ffi::c_void),
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut returned,
            );
            let _ = CloseHandle(token);
            result.is_err() || elevation.TokenIsElevated != 0
        }
    }
    #[cfg(not(windows))]
    {
        false
    }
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

/// The folder named on the command line, or why there is none.
fn target(arguments: &[String]) -> Result<PathBuf, String> {
    let position = arguments
        .iter()
        .position(|value| value == FLAG)
        .ok_or_else(|| "no folder was named".to_string())?;
    let given = arguments
        .get(position + 1)
        .filter(|value| !value.starts_with("--"))
        .ok_or_else(|| format!("{FLAG} needs the folder to remove after it"))?;
    let path = PathBuf::from(given);
    if !path.is_absolute() {
        return Err(format!("{given} is not a full path"));
    }
    // A drive or a share root has no name of its own. Removing one is never what
    // was meant, and the cost of a typo there is the whole disk.
    if path.file_name().is_none() {
        return Err(format!("{given} is a root, not a folder inside one"));
    }
    Ok(path)
}

/// Runs the removal for the command line. `elevated` is passed in so that the
/// refusal can be tested on a runner that is itself elevated.
pub fn run_as(arguments: &[String], elevated: bool) -> i32 {
    // Before anything else, including reading the folder.
    if elevated {
        write_log("refused: this switch does not run elevated");
        return REFUSED_ELEVATED;
    }
    let path = match target(arguments) {
        Ok(path) => path,
        Err(error) => {
            write_log(&format!("not run: {error}"));
            return BAD_ARGUMENTS;
        }
    };
    match remove_tree(&path) {
        Ok(()) => {
            write_log(&format!("removed {}", path.display()));
            REMOVED
        }
        Err(error) => {
            write_log(&format!("not removed: {error}"));
            FAILED
        }
    }
}

/// Runs the removal the command line asked for with this process's own rights.
pub fn run(arguments: &[String]) -> i32 {
    run_as(arguments, is_elevated())
}

/// True when the command line carries the switch.
pub fn requested(arguments: &[String]) -> bool {
    arguments.iter().any(|value| value == FLAG)
}

/// One line in the app's log folder, so a failure is readable afterwards rather
/// than only visible as an exit code. Best effort: a log that cannot be written
/// never changes the outcome.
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

    #[test]
    fn it_refuses_to_run_elevated_and_deletes_nothing() {
        let root = temp_dir("elevated");
        std::fs::write(root.join("keep.txt"), b"x").unwrap();
        let arguments = vec![FLAG.to_string(), root.to_string_lossy().to_string()];
        assert_eq!(run_as(&arguments, true), REFUSED_ELEVATED);
        assert!(root.join("keep.txt").exists(), "an elevated run must delete nothing");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn it_removes_the_folder_it_was_given_when_not_elevated() {
        let root = temp_dir("given");
        std::fs::write(root.join("file.txt"), b"x").unwrap();
        let arguments = vec![FLAG.to_string(), root.to_string_lossy().to_string()];
        assert_eq!(run_as(&arguments, false), REMOVED);
        assert!(!root.exists());
    }

    #[test]
    fn it_needs_a_full_path_and_refuses_a_root() {
        let none = vec![FLAG.to_string()];
        assert_eq!(run_as(&none, false), BAD_ARGUMENTS);
        let relative = vec![FLAG.to_string(), "relative\\folder".to_string()];
        assert_eq!(run_as(&relative, false), BAD_ARGUMENTS);
        let root = vec![FLAG.to_string(), "C:\\".to_string()];
        assert_eq!(run_as(&root, false), BAD_ARGUMENTS);
        let another_switch = vec![FLAG.to_string(), "--autostart".to_string()];
        assert_eq!(run_as(&another_switch, false), BAD_ARGUMENTS);
    }
}
