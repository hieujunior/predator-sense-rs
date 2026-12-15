//! Native Windows Installer & Uninstaller for PredatorSense RS.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::Context;
use clap::Parser;

const INSTALL_DIR: &str = r"C:\Program Files\PredatorSense RS";
const UNINSTALL_REG_KEY: &str =
    r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PredatorSenseRS";
const START_MENU_LNK: &str =
    r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\PredatorSense RS.lnk";
const DESKTOP_LNK: &str = r"C:\Users\Public\Desktop\PredatorSense RS.lnk";

#[cfg(feature = "bundle")]
const PAYLOAD_UI: &[u8] = include_bytes!("../../../target/release/predator-ui.exe");
#[cfg(not(feature = "bundle"))]
const PAYLOAD_UI: &[u8] = &[];

#[cfg(feature = "bundle")]
const PAYLOAD_CLI: &[u8] = include_bytes!("../../../target/release/predator-cli.exe");
#[cfg(not(feature = "bundle"))]
const PAYLOAD_CLI: &[u8] = &[];

#[derive(Debug, Parser)]
#[command(name = "predator-setup", about = "PredatorSense RS Windows Installer")]
struct Args {
    /// Uninstall PredatorSense RS.
    #[arg(long)]
    uninstall: bool,
    /// Run silently without MessageBox prompts.
    #[arg(long)]
    quiet: bool,
    /// Register Windows Admin logon autostart task without prompting.
    #[arg(long)]
    autostart: bool,
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let res = if args.uninstall {
        run_uninstall(args.quiet)
    } else {
        run_install(&args)
    };

    if let Err(err) = &res {
        if !args.quiet {
            show_message_box("PredatorSense RS Setup Error", &format!("{err:#}"), false);
        }
    }
    res
}

fn run_install(args: &Args) -> anyhow::Result<()> {
    if PAYLOAD_UI.is_empty() || PAYLOAD_CLI.is_empty() {
        anyhow::bail!(
            "predator-setup was built without `--features bundle`; run scripts/package-release.ps1"
        );
    }

    let install_dir = PathBuf::from(INSTALL_DIR);
    fs::create_dir_all(&install_dir)
        .with_context(|| format!("failed to create {} (run as Administrator)", install_dir.display()))?;

    let ui_dst = install_dir.join("predator-ui.exe");
    let cli_dst = install_dir.join("predator-cli.exe");
    let setup_dst = install_dir.join("predator-setup.exe");

    fs::write(&ui_dst, PAYLOAD_UI).context("failed to write predator-ui.exe")?;
    fs::write(&cli_dst, PAYLOAD_CLI).context("failed to write predator-cli.exe")?;

    if let Ok(self_exe) = std::env::current_exe() {
        if self_exe != setup_dst {
            let _ = fs::copy(&self_exe, &setup_dst);
        }
    }

    create_shortcut(&ui_dst, Path::new(START_MENU_LNK))?;
    create_shortcut(&ui_dst, Path::new(DESKTOP_LNK))?;
    write_uninstall_registry(&install_dir, &setup_dst, &ui_dst)?;

    let want_autostart = if args.autostart {
        true
    } else if args.quiet {
        false
    } else {
        ask_yes_no(
            "PredatorSense RS Setup",
            "Start PredatorSense RS automatically with Windows (minimized to tray, Admin privileges)?",
        )
    };

    if want_autostart {
        register_autostart_task(&ui_dst)?;
    }

    if !args.quiet {
        show_message_box(
            "PredatorSense RS Setup",
            "PredatorSense RS has been installed to C:\\Program Files\\PredatorSense RS\\.",
            true,
        );
    }
    Ok(())
}

fn run_uninstall(quiet: bool) -> anyhow::Result<()> {
    let _ = run_hidden(
        "schtasks",
        &["/Delete", "/TN", "PredatorSenseRS", "/F"],
    );
    let _ = fs::remove_file(START_MENU_LNK);
    let _ = fs::remove_file(DESKTOP_LNK);
    let _ = run_hidden("reg", &["delete", UNINSTALL_REG_KEY, "/f"]);

    let install_dir = PathBuf::from(INSTALL_DIR);
    let _ = fs::remove_file(install_dir.join("predator-ui.exe"));
    let _ = fs::remove_file(install_dir.join("predator-cli.exe"));

    // Schedule self-cleanup in case predator-setup.exe is running from INSTALL_DIR.
    if install_dir.exists() {
        let cmd_str = format!("ping -n 2 127.0.0.1 >nul & rmdir /s /q \"{INSTALL_DIR}\"");
        let mut cmd = Command::new("cmd");
        cmd.args(["/c", &cmd_str]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let _ = cmd.spawn();
    }

    if !quiet {
        show_message_box(
            "PredatorSense RS Uninstall",
            "PredatorSense RS has been uninstalled.",
            true,
        );
    }
    Ok(())
}

fn create_shortcut(target: &Path, shortcut: &Path) -> anyhow::Result<()> {
    let ps = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.WorkingDirectory='{}';$s.Save()",
        shortcut.display(),
        target.display(),
        target.parent().unwrap_or(Path::new(INSTALL_DIR)).display()
    );
    run_hidden("powershell", &["-NoProfile", "-Command", &ps])
}

fn write_uninstall_registry(
    install_dir: &Path,
    setup_exe: &Path,
    ui_exe: &Path,
) -> anyhow::Result<()> {
    let uninstall_cmd = format!("\"{}\" --uninstall", setup_exe.display());
    let install_str = install_dir.display().to_string();
    let icon_str = ui_exe.display().to_string();
    let version = env!("CARGO_PKG_VERSION");

    for (name, val) in [
        ("DisplayName", "PredatorSense RS"),
        ("DisplayVersion", version),
        ("Publisher", "PredatorSense-RS Contributors"),
        ("InstallLocation", &install_str),
        ("DisplayIcon", &icon_str),
        ("UninstallString", &uninstall_cmd),
    ] {
        run_hidden(
            "reg",
            &["add", UNINSTALL_REG_KEY, "/v", name, "/t", "REG_SZ", "/d", val, "/f"],
        )?;
    }
    Ok(())
}

fn register_autostart_task(ui_exe: &Path) -> anyhow::Result<()> {
    let tr = format!("\"{}\" --minimized", ui_exe.display());
    run_hidden(
        "schtasks",
        &[
            "/Create",
            "/TN",
            "PredatorSenseRS",
            "/TR",
            &tr,
            "/SC",
            "ONLOGON",
            "/RL",
            "HIGHEST",
            "/F",
        ],
    )
}

fn run_hidden(program: &str, args: &[&str]) -> anyhow::Result<()> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd
        .output()
        .with_context(|| format!("failed to execute {program}"))?;
    if out.status.success() {
        Ok(())
    } else {
        anyhow::bail!(
            "{program} exited {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        )
    }
}

#[cfg(windows)]
fn show_message_box(title: &str, body: &str, info: bool) {
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, MB_ICONERROR, MB_ICONINFORMATION, MB_OK,
    };

    let t: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let b: Vec<u16> = body.encode_utf16().chain(std::iter::once(0)).collect();
    let flags = MB_OK | if info { MB_ICONINFORMATION } else { MB_ICONERROR };
    unsafe {
        let _ = MessageBoxW(None, PCWSTR(b.as_ptr()), PCWSTR(t.as_ptr()), flags);
    }
}

#[cfg(not(windows))]
fn show_message_box(_title: &str, _body: &str, _info: bool) {}

#[cfg(windows)]
fn ask_yes_no(title: &str, body: &str) -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, IDYES, MB_ICONQUESTION, MB_YESNO,
    };

    let t: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let b: Vec<u16> = body.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(b.as_ptr()),
            PCWSTR(t.as_ptr()),
            MB_YESNO | MB_ICONQUESTION,
        ) == IDYES
    }
}

#[cfg(not(windows))]
fn ask_yes_no(_title: &str, _body: &str) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_uninstall_and_quiet_flags() {
        let args = Args::try_parse_from(["predator-setup", "--uninstall", "--quiet"])
            .expect("parse args");
        assert!(args.uninstall);
        assert!(args.quiet);
    }
}
