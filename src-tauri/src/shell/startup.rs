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
pub fn refresh_autostart() {
    #[cfg(target_os = "linux")]
    crate::platform::linux::autostart::refresh();
}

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
    #[cfg(target_os = "linux")]
    {
        crate::platform::linux::autostart::enabled()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

#[cfg(not(windows))]
pub fn set_autostart(on: bool) -> bool {
    #[cfg(target_os = "linux")]
    {
        crate::platform::linux::autostart::set(on)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = on;
        false
    }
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

/// Pick a video or picture for the full-screen background (Update 44). Blocks until closed.
#[cfg(windows)]
pub fn pick_media() -> Option<std::path::PathBuf> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; \
        Add-Type -AssemblyName System.Windows.Forms; \
        $owner = New-Object System.Windows.Forms.Form -Property @{TopMost = $true}; \
        $dialog = New-Object System.Windows.Forms.OpenFileDialog; \
        $dialog.Title = 'Choose a video or picture for the background'; \
        $dialog.Filter = 'Video and pictures|*.mp4;*.webm;*.m4v;*.mov;*.gif;*.png;*.jpg;*.jpeg;*.webp|All files|*.*'; \
        if ($dialog.ShowDialog($owner) -eq [System.Windows.Forms.DialogResult]::OK) \
        { [Console]::Out.Write($dialog.FileName) }";
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-STA", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let text = text.trim();
    (!text.is_empty()).then(|| std::path::PathBuf::from(text))
}

/// Same on Linux: zenity (GNOME) or kdialog (KDE).
#[cfg(not(windows))]
pub fn pick_media() -> Option<std::path::PathBuf> {
    #[cfg(target_os = "linux")]
    {
        let tries: [(&str, &[&str]); 2] = [
            (
                "zenity",
                &[
                    "--file-selection",
                    "--title=Choose a video or picture for the background",
                    "--file-filter=Video and pictures | *.mp4 *.webm *.m4v *.mov *.gif *.png *.jpg *.jpeg *.webp",
                ],
            ),
            (
                "kdialog",
                &["--getopenfilename", ".", "*.mp4 *.webm *.m4v *.mov *.gif *.png *.jpg *.jpeg *.webp|Video and pictures"],
            ),
        ];
        for (program, args) in tries {
            if let Ok(out) = std::process::Command::new(program).args(args).output() {
                let text = String::from_utf8_lossy(&out.stdout);
                let text = text.trim();
                if out.status.success() && !text.is_empty() {
                    return Some(std::path::PathBuf::from(text));
                }
                if out.status.code() == Some(1) {
                    return None; // the person cancelled
                }
            }
        }
    }
    None
}

/// The desktop's own folder picker: zenity (GNOME) or kdialog (KDE). Blocks until closed.
#[cfg(not(windows))]
pub fn pick_folder() -> Option<std::path::PathBuf> {
    #[cfg(target_os = "linux")]
    {
        let tries: [(&str, &[&str]); 2] = [
            (
                "zenity",
                &["--file-selection", "--directory", "--title=Choose the folder for your music library"],
            ),
            ("kdialog", &["--getexistingdirectory", "."]),
        ];
        for (program, args) in tries {
            if let Ok(out) = std::process::Command::new(program).args(args).output() {
                let text = String::from_utf8_lossy(&out.stdout);
                let text = text.trim();
                if out.status.success() && !text.is_empty() {
                    return Some(std::path::PathBuf::from(text));
                }
                if out.status.code() == Some(1) {
                    return None; // the person cancelled
                }
            }
        }
    }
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
pub fn open_url(url: &str) {
    #[cfg(target_os = "linux")]
    if url.starts_with("https://") || url.starts_with("http://") {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
    #[cfg(not(target_os = "linux"))]
    let _ = url;
}

#[cfg(not(windows))]
pub fn open_folder(dir: &std::path::Path) {
    #[cfg(target_os = "linux")]
    {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
    #[cfg(not(target_os = "linux"))]
    let _ = dir;
}

/// `--hotkey N` on the command line: a GNOME shortcut started this copy (Linux), N is the number.
pub fn hotkey_arg(args: impl IntoIterator<Item = String>) -> Option<i32> {
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        if a == "--hotkey" {
            return it.next()?.parse().ok();
        }
    }
    None
}

fn message(id: i32) -> String {
    format!("hotkey {id}\n")
}

fn parse_message(line: &str) -> Option<i32> {
    line.trim().strip_prefix("hotkey ")?.trim().parse().ok()
}

/// Tell the running Lemma that hotkey `id` was pressed. False when none is running.
pub fn forward_hotkey(id: i32) -> bool {
    forward_to(LOCK_PORT, id)
}

fn forward_to(port: u16, id: i32) -> bool {
    use std::io::Write;
    std::net::TcpStream::connect(("127.0.0.1", port))
        .and_then(|mut s| s.write_all(message(id).as_bytes()))
        .is_ok()
}

/// Answer `forward_hotkey` calls on the single-instance port: each "hotkey N" line goes to `on_hotkey`.
pub fn serve(listener: &TcpListener, on_hotkey: impl Fn(i32) + Send + 'static) {
    use std::io::{BufRead, BufReader};
    let Ok(listener) = listener.try_clone() else {
        return;
    };
    let _ = std::thread::Builder::new()
        .name("instance".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
                let mut line = String::new();
                if BufReader::new(stream).read_line(&mut line).is_ok() {
                    if let Some(id) = parse_message(&line) {
                        on_hotkey(id);
                    }
                }
            }
        });
}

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
    fn a_hotkey_number_travels_from_the_second_copy_to_the_first() {
        let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(hotkey_arg(args(&["lemma", "--hotkey", "12"])), Some(12));
        assert_eq!(hotkey_arg(args(&["lemma", "--hotkey"])), None);
        assert_eq!(hotkey_arg(args(&["lemma", "--hotkey", "x"])), None);
        assert_eq!(hotkey_arg(args(&["lemma"])), None);
        assert_eq!(parse_message(&message(7)), Some(7));
        assert_eq!(parse_message("nonsense"), None);

        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel();
        serve(&listener, move |id| {
            let _ = tx.send(id);
        });
        assert!(forward_to(port, 5));
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(3)).unwrap(), 5);
        // Junk is ignored and does not stop the listener.
        use std::io::Write;
        let _ = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap().write_all(b"junk\n");
        assert!(forward_to(port, 9));
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(3)).unwrap(), 9);
    }

    #[test]
    fn the_login_flag_is_found_only_as_a_whole_argument() {
        let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(started_at_login(args(&["lemma.exe", "--autostart"])));
        assert!(!started_at_login(args(&["lemma.exe"])));
        assert!(!started_at_login(args(&["lemma.exe", "--autostart2"])));
    }
}
