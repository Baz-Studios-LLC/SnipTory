//! Resolve only the selected Explorer window's displayed filesystem view.
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Foundation::HWND,
        System::{Com::*, Variant::VARIANT},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::Interface,
};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}
struct ShellAllocation(*mut std::ffi::c_void);
impl Drop for ShellAllocation {
    fn drop(&mut self) {
        unsafe {
            CoTaskMemFree(Some(self.0));
        }
    }
}

pub fn target_folder(target: isize) -> Result<Option<PathBuf>> {
    let hwnd = HWND(target as *mut _);
    // SAFETY: window handles are observed, never owned; COM objects stay on this
    // serialized storage thread and are released before its apartment guard.
    unsafe {
        let mut class = [0u16; 128];
        let length = GetClassNameW(hwnd, &mut class);
        if String::from_utf16_lossy(&class[..length.max(0) as usize]) != "CabinetWClass" {
            return Ok(None);
        }
        ensure!(
            IsWindow(Some(hwnd)).as_bool(),
            "The target Explorer window has closed"
        );
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .context("Could not connect to File Explorer")?;
        let _apartment = Apartment;
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let mut destinations = Vec::new();
        for index in 0..windows.Count()? {
            let Ok(dispatch) = windows.Item(&VARIANT::from(index)) else {
                continue;
            };
            let Ok(browser) = dispatch.cast::<IWebBrowser2>() else {
                continue;
            };
            if browser.HWND().map(|value| value.0).unwrap_or_default() != target {
                continue;
            }
            let provider: IServiceProvider = dispatch.cast()?;
            let shell: IShellBrowser = provider.QueryService(&SID_STopLevelBrowser)?;
            let view = shell.QueryActiveShellView()?;
            let view_hwnd = view.GetWindow()?;
            // Windows 11 can expose multiple tabs under one top-level HWND.
            // Use only the visible view, and refuse an ambiguous destination.
            if !IsWindowVisible(view_hwnd).as_bool() || GetAncestor(view_hwnd, GA_ROOT) != hwnd {
                continue;
            }
            let folder_view: IFolderView = view.cast()?;
            let folder: IPersistFolder2 = folder_view.GetFolder()?;
            let pidl = folder.GetCurFolder()?;
            let _pidl = ShellAllocation(pidl.cast());
            let name = SHGetNameFromIDList(pidl, SIGDN_FILESYSPATH)
                .context("Open a regular folder in File Explorer before saving a capture; this view has no filesystem destination")?;
            let _name = ShellAllocation(name.0.cast());
            let path = PathBuf::from(name.to_string()?);
            if !destinations.contains(&path) {
                destinations.push(path);
            }
        }
        ensure!(
            destinations.len() == 1,
            "Could not identify the open Explorer folder. Select a regular folder and try again"
        );
        Ok(destinations.pop())
    }
}

/// Create a distinct copy; never replace an existing file, including on repeat
/// clicks or when the destination is the capture's own History folder.
pub fn save_copy(source: &Path, folder: &Path) -> Result<PathBuf> {
    ensure!(
        folder.is_dir(),
        "The Explorer destination folder is unavailable"
    );
    let extension = source.extension().and_then(|s| s.to_str()).unwrap_or("");
    ensure!(
        extension.eq_ignore_ascii_case("png") || extension.eq_ignore_ascii_case("gif"),
        "This capture is not a PNG or GIF"
    );
    let stem = source
        .file_stem()
        .context("Capture has no filename")?
        .to_string_lossy();
    let mut input = fs::File::open(source).context("The original capture is unavailable")?;
    for number in 0..10_000 {
        let suffix = if number == 0 {
            String::new()
        } else {
            format!(" ({number})")
        };
        let destination = folder.join(format!("SnipTory-{stem}{suffix}.{extension}"));
        let mut output = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&destination)
        {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error).context("Could not save to the open Explorer folder"),
        };
        let result = io::copy(&mut input, &mut output).and_then(|_| output.sync_all());
        drop(output);
        if let Err(error) = result {
            let _ = fs::remove_file(&destination);
            return Err(error).context("Could not finish saving the capture");
        }
        return Ok(destination);
    }
    bail!("Too many copies of this capture already exist in the destination folder")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exports_preserve_original_bytes_and_never_replace_existing_copies() -> Result<()> {
        let root = std::env::temp_dir().join(format!(
            "sniptory-export-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir_all(&root)?;
        for extension in ["png", "gif"] {
            let source = root.join(format!("original.{extension}"));
            let bytes = if extension == "gif" {
                b"GIF89a animated original".as_slice()
            } else {
                b"PNG original".as_slice()
            };
            fs::write(&source, bytes)?;
            let first = save_copy(&source, &root)?;
            let second = save_copy(&source, &root)?;
            assert_ne!(first, second);
            for file in [&source, &first, &second] {
                assert_eq!(fs::read(file)?, bytes);
            }
            assert!(save_copy(&source, &root.join("missing")).is_err());
        }
        assert!(target_folder(0)?.is_none());
        assert!(root.starts_with(std::env::temp_dir()));
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
