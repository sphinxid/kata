use std::path::PathBuf;
use std::process::Command;

/// Launches the native OS file open dialog without pulling in C/GTK compile-time dependencies.
/// Supports Linux (`zenity` / `kdialog`), macOS (`osascript`), and Windows (PowerShell).
pub fn pick_open_file(title: &str, filter_exts: &[&str]) -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        let glob_list = filter_exts
            .iter()
            .map(|e| format!("*.{e}"))
            .collect::<Vec<_>>()
            .join(" ");
        if let Ok(out) = Command::new("zenity")
            .args([
                "--file-selection",
                "--title",
                title,
                "--file-filter",
                &format!("Documents | {glob_list}"),
                "--file-filter",
                "All files | *",
            ])
            .output()
            && out.status.success()
        {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(PathBuf::from(s));
            }
        }
        if let Ok(out) = Command::new("kdialog")
            .args(["--getopenfilename", ".", &glob_list, "--title", title])
            .output()
            && out.status.success()
        {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(PathBuf::from(s));
            }
        }
        None
    }

    #[cfg(target_os = "macos")]
    {
        let _ = filter_exts;
        let script = format!(
            "POSIX path of (choose file with prompt \"{}\")",
            title.replace('"', "'")
        );
        let out = Command::new("osascript")
            .args(["-e", &script])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if s.is_empty() {
            None
        } else {
            Some(PathBuf::from(s))
        }
    }

    #[cfg(target_os = "windows")]
    {
        let _ = filter_exts;
        let ps = format!(
            "Add-Type -AssemblyName System.Windows.Forms; \
             $f = New-Object System.Windows.Forms.OpenFileDialog; \
             $f.Title = '{}'; \
             if ($f.ShowDialog() -eq 'OK') {{ Write-Output $f.FileName }}",
            title.replace('\'', "''")
        );
        let out = Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if s.is_empty() {
            None
        } else {
            Some(PathBuf::from(s))
        }
    }
}

/// Launches the native OS file save dialog without C/GTK compile-time dependencies.
pub fn pick_save_file(title: &str, default_name: &str) -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        if let Ok(out) = Command::new("zenity")
            .args([
                "--file-selection",
                "--save",
                "--confirm-overwrite",
                "--title",
                title,
                "--filename",
                default_name,
            ])
            .output()
            && out.status.success()
        {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(PathBuf::from(s));
            }
        }
        if let Ok(out) = Command::new("kdialog")
            .args(["--getsavefilename", default_name, "--title", title])
            .output()
            && out.status.success()
        {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(PathBuf::from(s));
            }
        }
        None
    }

    #[cfg(target_os = "macos")]
    {
        let script = format!(
            "POSIX path of (choose file name with prompt \"{}\" default name \"{}\")",
            title.replace('"', "'"),
            default_name.replace('"', "'")
        );
        let out = Command::new("osascript")
            .args(["-e", &script])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if s.is_empty() {
            None
        } else {
            Some(PathBuf::from(s))
        }
    }

    #[cfg(target_os = "windows")]
    {
        let ps = format!(
            "Add-Type -AssemblyName System.Windows.Forms; \
             $f = New-Object System.Windows.Forms.SaveFileDialog; \
             $f.Title = '{}'; $f.FileName = '{}'; \
             if ($f.ShowDialog() -eq 'OK') {{ Write-Output $f.FileName }}",
            title.replace('\'', "''"),
            default_name.replace('\'', "''")
        );
        let out = Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if s.is_empty() {
            None
        } else {
            Some(PathBuf::from(s))
        }
    }
}
