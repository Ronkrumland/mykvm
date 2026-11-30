use anyhow::{Context, Result};
use std::path::Path;

#[cfg(target_os = "macos")]
pub fn install(config_path: Option<&Path>) -> Result<()> {
    use std::fs;
    use std::process::Command;

    let exe = std::env::current_exe().context("Could not determine mykvm executable path")?;
    let home = std::env::var_os("HOME").context("HOME environment variable not set")?;
    let agents_dir = std::path::PathBuf::from(&home).join("Library/LaunchAgents");
    fs::create_dir_all(&agents_dir)?;

    let log_dir = std::path::PathBuf::from(&home).join("Library/Logs/mykvm");
    fs::create_dir_all(&log_dir)?;

    let plist_path = agents_dir.join("com.mykvm.agent.plist");

    let mut args = vec![
        format!("        <string>{}</string>", xml_escape(&exe.to_string_lossy())),
        "        <string>watch</string>".to_string(),
    ];
    if let Some(cfg) = config_path {
        args.push("        <string>--config</string>".to_string());
        args.push(format!(
            "        <string>{}</string>",
            xml_escape(&cfg.to_string_lossy())
        ));
    }

    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>com.mykvm.agent</string>
    <key>ProgramArguments</key>
    <array>
{args}
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <true/>
    <key>StandardOutPath</key>
    <string>{stdout}</string>
    <key>StandardErrorPath</key>
    <string>{stderr}</string>
</dict>
</plist>
"#,
        args = args.join("\n"),
        stdout = xml_escape(&log_dir.join("mykvm.out.log").to_string_lossy()),
        stderr = xml_escape(&log_dir.join("mykvm.err.log").to_string_lossy()),
    );

    // Unload existing agent if present (ignore errors if not loaded)
    let _ = Command::new("launchctl")
        .args(["unload", "-w"])
        .arg(&plist_path)
        .status();

    fs::write(&plist_path, plist)
        .with_context(|| format!("Failed to write LaunchAgent plist at {}", plist_path.display()))?;

    let status = Command::new("launchctl")
        .args(["load", "-w"])
        .arg(&plist_path)
        .status()
        .context("Failed to execute launchctl load")?;

    if !status.success() {
        anyhow::bail!("launchctl load exited with status {status}");
    }

    println!("Installed and started LaunchAgent: {}", plist_path.display());
    println!("Logs: {}", log_dir.display());
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn uninstall() -> Result<()> {
    use std::fs;
    use std::process::Command;

    let home = std::env::var_os("HOME").context("HOME environment variable not set")?;
    let plist_path = std::path::PathBuf::from(&home).join("Library/LaunchAgents/com.mykvm.agent.plist");

    if plist_path.exists() {
        let _ = Command::new("launchctl")
            .args(["unload", "-w"])
            .arg(&plist_path)
            .status();
        fs::remove_file(&plist_path)
            .with_context(|| format!("Failed to remove {}", plist_path.display()))?;
        println!("Removed LaunchAgent: {}", plist_path.display());
    } else {
        println!("LaunchAgent is not installed ({})", plist_path.display());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn status() -> Result<()> {
    use std::process::Command;

    let home = std::env::var_os("HOME").context("HOME environment variable not set")?;
    let plist_path = std::path::PathBuf::from(&home).join("Library/LaunchAgents/com.mykvm.agent.plist");
    println!(
        "Plist: {} ({})",
        plist_path.display(),
        if plist_path.exists() { "installed" } else { "not installed" }
    );

    let out = Command::new("launchctl")
        .args(["list", "com.mykvm.agent"])
        .output();
    match out {
        Ok(o) if o.status.success() => {
            println!("Status: loaded");
            let stdout = String::from_utf8_lossy(&o.stdout);
            for line in stdout.lines().take(6) {
                println!("  {line}");
            }
        }
        _ => println!("Status: not loaded"),
    }
    Ok(())
}

#[cfg(any(target_os = "macos", windows))]
fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(windows)]
fn windows_launcher_path() -> Result<std::path::PathBuf> {
    let proj = directories::ProjectDirs::from("", "", "mykvm")
        .context("Could not determine mykvm data directory")?;
    Ok(proj.data_local_dir().join("run-mykvm.vbs"))
}

#[cfg(windows)]
fn windows_current_user() -> Result<String> {
    let user = std::env::var("USERNAME").context("USERNAME environment variable not set")?;
    match std::env::var("USERDOMAIN") {
        Ok(domain) if !domain.is_empty() => Ok(format!("{domain}\\{user}")),
        _ => Ok(user),
    }
}

#[cfg(windows)]
pub fn install(config_path: Option<&Path>) -> Result<()> {
    use std::fs;
    use std::process::Command;

    let exe = std::env::current_exe().context("Could not determine mykvm executable path")?;
    let mut cmd = format!("\"{}\" watch", exe.display());
    if let Some(cfg) = config_path {
        cmd.push_str(&format!(" --config \"{}\"", cfg.display()));
    }

    // Write a tiny VBScript wrapper so Task Scheduler launches mykvm with no console window (SW_HIDE = 0).
    let vbs_path = windows_launcher_path()?;
    if let Some(parent) = vbs_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let vbs = format!(
        "Set shell = CreateObject(\"WScript.Shell\")\r\nshell.Run \"{}\", 0, True\r\n",
        cmd.replace('"', "\"\"")
    );
    fs::write(&vbs_path, vbs)
        .with_context(|| format!("Failed to write launcher script at {}", vbs_path.display()))?;

    let user_id = windows_current_user()?;
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>mykvm background USB watcher for DDC/CI monitor input switching</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{user_id}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user_id}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>wscript.exe</Command>
      <Arguments>"{vbs}"</Arguments>
    </Exec>
  </Actions>
</Task>
"#,
        user_id = xml_escape(&user_id),
        vbs = xml_escape(&vbs_path.to_string_lossy()),
    );

    let xml_path = vbs_path.with_file_name("mykvm-task.xml");
    // schtasks /Create /XML expects UTF-16 LE with BOM
    let mut xml_bytes = Vec::with_capacity(2 + xml.len() * 2);
    xml_bytes.extend_from_slice(&[0xFF, 0xFE]);
    for unit in xml.encode_utf16() {
        xml_bytes.extend_from_slice(&unit.to_le_bytes());
    }
    fs::write(&xml_path, xml_bytes)
        .with_context(|| format!("Failed to write task XML at {}", xml_path.display()))?;

    let status = Command::new("schtasks")
        .args(["/Create", "/TN", "mykvm", "/XML"])
        .arg(&xml_path)
        .arg("/F")
        .status()
        .context("Failed to execute schtasks")?;

    let _ = fs::remove_file(&xml_path);

    if !status.success() {
        anyhow::bail!("schtasks /Create exited with status {status}");
    }

    println!("Installed Windows Scheduled Task 'mykvm' (runs hidden at logon, no timeout).");
    println!("Launcher: {}", vbs_path.display());
    println!("Start it now with: schtasks /Run /TN mykvm");
    Ok(())
}

#[cfg(windows)]
pub fn uninstall() -> Result<()> {
    use std::fs;
    use std::process::Command;

    let _ = Command::new("schtasks").args(["/End", "/TN", "mykvm"]).status();

    let status = Command::new("schtasks")
        .args(["/Delete", "/TN", "mykvm", "/F"])
        .status()
        .context("Failed to execute schtasks")?;

    if !status.success() {
        anyhow::bail!("schtasks /Delete exited with status {status}");
    }

    if let Ok(vbs_path) = windows_launcher_path() {
        if vbs_path.exists() {
            let _ = fs::remove_file(&vbs_path);
        }
    }

    println!("Removed Windows Scheduled Task 'mykvm'.");
    Ok(())
}

#[cfg(windows)]
pub fn status() -> Result<()> {
    use std::process::Command;

    let out = Command::new("schtasks")
        .args(["/Query", "/TN", "mykvm", "/FO", "LIST"])
        .output()
        .context("Failed to execute schtasks")?;

    if out.status.success() {
        println!("{}", String::from_utf8_lossy(&out.stdout));
    } else {
        println!("Scheduled Task 'mykvm' is not installed.");
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn install(_config_path: Option<&Path>) -> Result<()> {
    anyhow::bail!("Service management is only supported on macOS and Windows in v1")
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn uninstall() -> Result<()> {
    anyhow::bail!("Service management is only supported on macOS and Windows in v1")
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn status() -> Result<()> {
    anyhow::bail!("Service management is only supported on macOS and Windows in v1")
}
