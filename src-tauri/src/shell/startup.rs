//! Things an installed app needs: one instance at a time, and "start with Windows".
//! std only. Autostart is the per-user Run key (no admin rights), written through `reg.exe`.

use std::net::TcpListener;

/// Loopback port held for the lifetime of the process as a single-instance lock.
const LOCK_PORT: u16 = 47_931;

/// One line in `startup.log`: did Windows start Lemma, and from where.
pub fn log(line: &str) {
    crate::shell::log::write(crate::shell::log::Log::Startup, line);
}

/// Try to become the only running instance. Keep the returned listener alive until exit.
/// `None` means another Lemma already holds the lock.
pub fn single_instance() -> Option<TcpListener> {
    TcpListener::bind(("127.0.0.1", LOCK_PORT)).ok()
}

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "Lemma";

/// Added to the Run value so Lemma knows Windows started it at login (it then waits for the taskbar).
pub const AUTOSTART_FLAG: &str = "--autostart";

/// The value stored in the Run key: the exe path, quoted so spaces are safe, and the flag.
fn run_value(exe: &std::path::Path) -> String {
    format!("\"{}\" {AUTOSTART_FLAG}", exe.display())
}

/// Was this run started by the Run key?
pub fn started_at_login(args: impl IntoIterator<Item = String>) -> bool {
    args.into_iter().any(|a| a == AUTOSTART_FLAG)
}

/// Windows remembers a "disabled" flag for startup apps (Task Manager > Startup apps, or after a cleanup)
/// under this key, and it beats the Run entry; enabling clears Lemma's flag.
const APPROVED_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

#[cfg(windows)]
fn reg(args: &[&str]) -> Option<std::process::Output> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("reg")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()
}

#[cfg(windows)]
pub fn autostart_enabled() -> bool {
    reg(&["query", RUN_KEY, "/v", VALUE]).is_some_and(|o| o.status.success())
}

/// The app used to register itself as "Island". If that entry is still there, replace it with
/// the new one (so a person who had it on keeps it on) and remove the old.
#[cfg(windows)]
pub fn migrate_autostart() {
    const OLD_VALUE: &str = "Island";
    if reg(&["query", RUN_KEY, "/v", OLD_VALUE]).is_some_and(|o| o.status.success()) {
        if set_autostart(true) {
            let _ = reg(&["delete", RUN_KEY, "/v", OLD_VALUE, "/f"]);
        }
    }
}

#[cfg(not(windows))]
pub fn migrate_autostart() {}

/// At every start: when "start with Windows" is on, write the value again if it differs from what this
/// exe would write (the app moved, or an old value without the flag), and clear a stale "disabled" flag.
#[cfg(windows)]
pub fn refresh_autostart() {
    if !autostart_enabled() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let want = run_value(&exe);
    let have = reg(&["query", RUN_KEY, "/v", VALUE])
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    if !have.contains(&want) {
        set_autostart(true);
    } else {
        let _ = reg(&["delete", APPROVED_KEY, "/v", VALUE, "/f"]);
    }
}

#[cfg(not(windows))]
pub fn refresh_autostart() {}

/// Turn "start with Windows" on or off. Returns whether the change worked.
#[cfg(windows)]
pub fn set_autostart(on: bool) -> bool {
    let ok = |o: Option<std::process::Output>| o.is_some_and(|o| o.status.success());
    if on {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let written = ok(reg(&[
            "add",
            RUN_KEY,
            "/v",
            VALUE,
            "/t",
            "REG_SZ",
            "/d",
            &run_value(&exe),
            "/f",
        ]));
        // No entry (never disabled) is fine: the result is ignored.
        let _ = reg(&["delete", APPROVED_KEY, "/v", VALUE, "/f"]);
        written
    } else {
        // Already absent counts as success.
        ok(reg(&["delete", RUN_KEY, "/v", VALUE, "/f"])) || !autostart_enabled()
    }
}

#[cfg(not(windows))]
pub fn autostart_enabled() -> bool {
    false
}

#[cfg(not(windows))]
pub fn set_autostart(_on: bool) -> bool {
    false
}

/// Windows' folder picker, shown through PowerShell (no extra crate). It blocks until the person
/// picks a folder or cancels. The dialog is owned by a top-most hidden form so it isn't buried
/// under the always-on-top overlay.
#[cfg(windows)]
pub fn pick_folder() -> Option<std::path::PathBuf> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; \
        Add-Type -AssemblyName System.Windows.Forms; \
        $owner = New-Object System.Windows.Forms.Form -Property @{TopMost = $true}; \
        $dialog = New-Object System.Windows.Forms.FolderBrowserDialog; \
        $dialog.Description = 'Choose the folder for your music library'; \
        if ($dialog.ShowDialog($owner) -eq [System.Windows.Forms.DialogResult]::OK) \
        { [Console]::Out.Write($dialog.SelectedPath) }";
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-STA", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let text = text.trim();
    (!text.is_empty()).then(|| std::path::PathBuf::from(text))
}

#[cfg(not(windows))]
pub fn pick_folder() -> Option<std::path::PathBuf> {
    None
}

/// Open a folder in Explorer (creating it first so there is something to open).
#[cfg(windows)]
pub fn open_folder(dir: &std::path::Path) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let _ = std::fs::create_dir_all(dir);
    let _ = std::process::Command::new("explorer.exe")
        .arg(dir)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

/// Open a web page in the default browser. Only http(s) URLs.
#[cfg(windows)]
pub fn open_url(url: &str) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    if url.starts_with("https://") || url.starts_with("http://") {
        let _ = std::process::Command::new("explorer.exe")
            .arg(url)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
}

#[cfg(not(windows))]
pub fn open_url(_url: &str) {}

#[cfg(not(windows))]
pub fn open_folder(_dir: &std::path::Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_instance_is_refused_until_the_first_exits() {
        // Use an ephemeral port here so the test doesn't depend on the real one being free.
        let first = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = first.local_addr().unwrap().port();
        assert!(TcpListener::bind(("127.0.0.1", port)).is_err());
        drop(first);
        assert!(TcpListener::bind(("127.0.0.1", port)).is_ok());
    }

    #[test]
    fn run_value_is_quoted_for_paths_with_spaces() {
        let v = run_value(std::path::Path::new(r"C:\Program Files\Lemma\lemma.exe"));
        assert_eq!(v, "\"C:\\Program Files\\Lemma\\lemma.exe\" --autostart");
    }

    #[test]
    fn the_login_flag_is_found_only_as_a_whole_argument() {
        let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(started_at_login(args(&["lemma.exe", "--autostart"])));
        assert!(!started_at_login(args(&["lemma.exe"])));
        assert!(!started_at_login(args(&["lemma.exe", "--autostart2"])));
    }
}
