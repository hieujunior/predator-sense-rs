//! Native Windows GUI Installer & Uninstaller for PredatorSense RS.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::Context;
use clap::Parser;
use eframe::egui;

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
    /// Run silently without GUI or MessageBox prompts.
    #[arg(long)]
    quiet: bool,
    /// Register Windows Admin logon autostart task without prompting.
    #[arg(long)]
    autostart: bool,
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    if args.quiet {
        return if args.uninstall {
            run_uninstall()
        } else {
            run_install(true, args.autostart, false, false)
        };
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([520.0, 390.0])
            .with_resizable(false)
            .with_title("PredatorSense RS v0.1.0 — Setup"),
        ..Default::default()
    };

    let is_uninstall = args.uninstall;
    let _ = eframe::run_native(
        "PredatorSense RS Setup",
        options,
        Box::new(move |_cc| Ok(Box::new(SetupApp::new(is_uninstall)))),
    );
    Ok(())
}

struct SetupApp {
    already_installed: bool,
    uninstall_mode: bool,
    create_shortcuts: bool,
    autostart: bool,
    stop_acer_services: bool,
    launch_after: bool,
    done: bool,
    status: String,
    error: Option<String>,
}

impl SetupApp {
    fn new(uninstall_mode: bool) -> Self {
        let already_installed = Path::new(INSTALL_DIR).join("predator-ui.exe").exists();
        Self {
            already_installed,
            uninstall_mode,
            create_shortcuts: true,
            autostart: true,
            stop_acer_services: false,
            launch_after: true,
            done: false,
            status: if uninstall_mode {
                "Ready to uninstall PredatorSense RS.".to_string()
            } else if already_installed {
                "PredatorSense RS is already installed. You can Repair/Update or Uninstall."
                    .to_string()
            } else {
                "Ready to install PredatorSense RS (PHN16-71).".to_string()
            },
            error: None,
        }
    }
}

impl eframe::App for SetupApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(6.0);
            ui.heading("PredatorSense RS v0.1.0 — Windows Setup");
            ui.label("Native Rust hardware control & RGB suite for Predator PHN16-71");
            ui.separator();
            ui.add_space(6.0);

            if !is_admin() {
                ui.colored_label(
                    egui::Color32::from_rgb(255, 90, 90),
                    "Administrator privileges required to install into Program Files.",
                );
                if ui.button("Restart Setup as Administrator (UAC)").clicked() && relaunch_as_admin()
                {
                    std::process::exit(0);
                }
                ui.add_space(6.0);
            }

            if !self.uninstall_mode && !self.done {
                ui.label(format!("Install folder: {INSTALL_DIR}"));
                ui.add_space(8.0);
                ui.checkbox(
                    &mut self.create_shortcuts,
                    "Create Start Menu & Desktop shortcuts",
                );
                ui.checkbox(
                    &mut self.autostart,
                    "Start automatically with Windows (Admin Task, minimized to tray)",
                );
                ui.checkbox(
                    &mut self.stop_acer_services,
                    "Stop running Acer PredatorSense background services",
                );
                ui.checkbox(
                    &mut self.launch_after,
                    "Launch PredatorSense RS after installation",
                );
            } else if self.uninstall_mode && !self.done {
                ui.label(format!(
                    "This will remove PredatorSense RS from {INSTALL_DIR} and clean shortcuts/autostart."
                ));
            }

            ui.add_space(12.0);
            if let Some(err) = &self.error {
                ui.colored_label(egui::Color32::from_rgb(255, 90, 90), err);
            } else {
                ui.colored_label(egui::Color32::from_rgb(100, 220, 160), &self.status);
            }

            ui.with_layout(egui::Layout::bottom_up(egui::Align::RIGHT), |ui| {
                ui.horizontal(|ui| {
                    if self.done {
                        if ui.button("Close").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        return;
                    }
                    if ui.button("Cancel").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    if (self.already_installed || self.uninstall_mode)
                        && ui.button("Uninstall").clicked()
                    {
                        match run_uninstall() {
                            Ok(()) => {
                                self.done = true;
                                self.error = None;
                                self.status = "PredatorSense RS uninstalled.".to_string();
                            }
                            Err(err) => self.error = Some(format!("{err:#}")),
                        }
                    }
                    if !self.uninstall_mode {
                        let btn_text = if self.already_installed {
                            "Update / Reinstall"
                        } else {
                            "Install"
                        };
                        if ui.button(btn_text).clicked() {
                            match run_install(
                                self.create_shortcuts,
                                self.autostart,
                                self.stop_acer_services,
                                self.launch_after,
                            ) {
                                Ok(()) => {
                                    self.done = true;
                                    self.error = None;
                                    self.status =
                                        "Installation complete! PredatorSense RS is ready."
                                            .to_string();
                                }
                                Err(err) => self.error = Some(format!("{err:#}")),
                            }
                        }
                    }
                });
                ui.separator();
            });
        });
    }
}

fn run_install(
    create_shortcuts: bool,
    autostart: bool,
    stop_acer: bool,
    launch_after: bool,
) -> anyhow::Result<()> {
    if PAYLOAD_UI.is_empty() || PAYLOAD_CLI.is_empty() {
        anyhow::bail!(
            "predator-setup was built without `--features bundle`; run scripts/package-release.ps1"
        );
    }

    if stop_acer {
        for svc in [
            "AASSvc",
            "ASMSvc",
            "AcerServiceSvc",
            "AcerAgentService",
            "AcerHardwareService",
            "AcerSysMonitorService",
            "AcerLightingService",
        ] {
            let _ = run_hidden("sc", &["stop", svc]);
        }
    }

    let install_dir = PathBuf::from(INSTALL_DIR);
    fs::create_dir_all(&install_dir)
        .with_context(|| format!("failed to create {} (run as Administrator)", install_dir.display()))?;

    let ui_dst = install_dir.join("predator-ui.exe");
    let cli_dst = install_dir.join("predator-cli.exe");
    let setup_dst = install_dir.join("predator-setup.exe");

    fs::write(&ui_dst, PAYLOAD_UI).context("failed to write predator-ui.exe (close running app first)")?;
    fs::write(&cli_dst, PAYLOAD_CLI).context("failed to write predator-cli.exe")?;

    if let Ok(self_exe) = std::env::current_exe() {
        if self_exe != setup_dst {
            let _ = fs::copy(&self_exe, &setup_dst);
        }
    }

    if create_shortcuts {
        create_shortcut(&ui_dst, Path::new(START_MENU_LNK))?;
        create_shortcut(&ui_dst, Path::new(DESKTOP_LNK))?;
    }
    write_uninstall_registry(&install_dir, &setup_dst, &ui_dst)?;

    if autostart {
        register_autostart_task(&ui_dst)?;
    }

    if launch_after {
        let _ = Command::new(&ui_dst).spawn();
    }
    Ok(())
}

fn run_uninstall() -> anyhow::Result<()> {
    let _ = run_hidden("taskkill", &["/F", "/IM", "predator-ui.exe"]);
    let _ = run_hidden("schtasks", &["/Delete", "/TN", "PredatorSenseRS", "/F"]);
    let _ = fs::remove_file(START_MENU_LNK);
    let _ = fs::remove_file(DESKTOP_LNK);
    let _ = run_hidden("reg", &["delete", UNINSTALL_REG_KEY, "/f"]);

    let install_dir = PathBuf::from(INSTALL_DIR);
    let _ = fs::remove_file(install_dir.join("predator-ui.exe"));
    let _ = fs::remove_file(install_dir.join("predator-cli.exe"));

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
    let dir = ui_exe
        .parent()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| INSTALL_DIR.to_string());
    let ps = format!(
        "$a=New-ScheduledTaskAction -Execute '{}' -Argument '--minimized' -WorkingDirectory '{}'; \
         $t=New-ScheduledTaskTrigger -AtLogOn; \
         $s=New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -StartWhenAvailable; \
         $p=New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive -RunLevel Highest; \
         Register-ScheduledTask -TaskName 'PredatorSenseRS' -Action $a -Trigger $t -Settings $s -Principal $p -Force | Out-Null",
        ui_exe.display(),
        dir
    );
    run_hidden("powershell", &["-NoProfile", "-Command", &ps])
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

fn is_admin() -> bool {
    let mut cmd = Command::new("net");
    cmd.args(["session"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.output().map(|o| o.status.success()).unwrap_or(false)
}

#[cfg(windows)]
fn relaunch_as_admin() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let ps = format!("Start-Process -FilePath '{}' -Verb RunAs", exe.display());
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-Command", &ps]);
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000);
    cmd.spawn().is_ok()
}

#[cfg(not(windows))]
fn relaunch_as_admin() -> bool {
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
