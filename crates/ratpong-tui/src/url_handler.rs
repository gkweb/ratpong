//! Register `ratpong://` with the OS so clicking a link launches the TUI.
//!
//! macOS — write a thin `.app` bundle whose `Info.plist` declares the URL scheme.
//! Linux — write a `.desktop` file with `x-scheme-handler/ratpong` MIME.
//! Windows — print a `reg add` snippet (deferred).

use std::path::PathBuf;

use anyhow::{Context, Result};

pub fn install() -> Result<()> {
    let exe = std::env::current_exe().context("locate current binary")?;
    let exe = exe.canonicalize().unwrap_or(exe);
    eprintln!("ratpong: registering URL handler for `{}://`", crate::link::SCHEME);
    eprintln!("ratpong: using binary at {}", exe.display());

    #[cfg(target_os = "macos")]
    return install_macos(&exe);

    #[cfg(target_os = "linux")]
    return install_linux(&exe);

    #[cfg(target_os = "windows")]
    return install_windows(&exe);

    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        eprintln!("ratpong: this platform has no automatic handler install yet.");
        eprintln!("        the deep link still works if you launch `ratpong join <url>` manually.");
        Ok(())
    }
}

#[cfg(target_os = "macos")]
fn install_macos(exe: &std::path::Path) -> Result<()> {
    // Writes a .app bundle that registers the URL scheme via Info.plist, with an
    // AppleScript launcher that captures the URL from the GetURL Apple Event
    // (macOS does not pass URL-scheme handler arguments via argv) and then
    // launches ratpong in Terminal.
    let home = dirs::home_dir().context("$HOME")?;
    let bundle = home.join("Applications").join("ratpong.app");
    let macos_dir = bundle.join("Contents/MacOS");
    let resources_dir = bundle.join("Contents/Resources");
    let contents = bundle.join("Contents");
    std::fs::create_dir_all(&macos_dir)?;
    std::fs::create_dir_all(&resources_dir)?;

    let info_plist = contents.join("Info.plist");
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>ratpong</string>
  <key>CFBundleDisplayName</key><string>ratpong</string>
  <key>CFBundleIdentifier</key><string>dev.ratpong</string>
  <key>CFBundleVersion</key><string>{ver}</string>
  <key>CFBundleExecutable</key><string>ratpong-launcher</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>LSUIElement</key><false/>
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleURLName</key><string>ratpong link</string>
      <key>CFBundleURLSchemes</key>
      <array><string>{scheme}</string></array>
    </dict>
  </array>
</dict>
</plist>
"#,
        ver = env!("CARGO_PKG_VERSION"),
        scheme = crate::link::SCHEME,
    );
    std::fs::write(&info_plist, plist)?;

    // AppleScript-driven launcher: on `open location` (GetURL), launch the
    // binary inside a new Terminal window with the URL as an argv parameter.
    let script_src = format!(
        r#"on open location this_URL
    set ratpong_path to "{exe}"
    set quoted_path to quoted form of ratpong_path
    set quoted_url to quoted form of this_URL
    tell application "Terminal"
        activate
        do script quoted_path & " join " & quoted_url
    end tell
end open location"#,
        exe = exe.display(),
    );
    let script_src_path = resources_dir.join("launcher.applescript");
    std::fs::write(&script_src_path, script_src)?;

    // Compile to .scpt + write a one-line shell exec for the bundle.
    let scpt_path = resources_dir.join("launcher.scpt");
    let _ = std::process::Command::new("osacompile")
        .args([
            "-o",
            scpt_path.to_str().unwrap_or(""),
            script_src_path.to_str().unwrap_or(""),
        ])
        .status();

    let launcher_path = macos_dir.join("ratpong-launcher");
    let launcher =
        "#!/bin/sh\nexec /usr/bin/osascript \"$(dirname \"$0\")/../Resources/launcher.scpt\" \"$@\"\n";
    std::fs::write(&launcher_path, launcher)?;
    use std::os::unix::fs::PermissionsExt;
    let mut perms = std::fs::metadata(&launcher_path)?.permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&launcher_path, perms)?;

    let _ = std::process::Command::new("/System/Library/Frameworks/CoreServices.framework/Versions/A/Frameworks/LaunchServices.framework/Versions/A/Support/lsregister")
        .args(["-f", bundle.to_str().unwrap_or("")])
        .status();

    eprintln!("ratpong: installed handler bundle at {}", bundle.display());
    eprintln!("        click any `ratpong://join/...` link — it will open in Terminal.");
    eprintln!("        if it doesn't work yet, log out and back in (LaunchServices cache).");
    Ok(())
}

#[cfg(target_os = "linux")]
fn install_linux(exe: &std::path::Path) -> Result<()> {
    let home = dirs::home_dir().context("$HOME")?;
    let apps_dir = home.join(".local/share/applications");
    std::fs::create_dir_all(&apps_dir)?;
    let desktop_path = apps_dir.join("ratpong.desktop");

    let desktop = format!(
        "[Desktop Entry]\n\
Name=ratpong\n\
Comment=Peer-to-peer terminal Pong\n\
Exec={exe} join %u\n\
Terminal=true\n\
Type=Application\n\
Categories=Game;\n\
MimeType=x-scheme-handler/{scheme};\n",
        exe = exe.display(),
        scheme = crate::link::SCHEME,
    );
    std::fs::write(&desktop_path, desktop)?;

    let _ = std::process::Command::new("update-desktop-database")
        .arg(&apps_dir)
        .status();
    let _ = std::process::Command::new("xdg-mime")
        .args([
            "default",
            "ratpong.desktop",
            &format!("x-scheme-handler/{}", crate::link::SCHEME),
        ])
        .status();

    eprintln!("ratpong: wrote {}", desktop_path.display());
    Ok(())
}

#[cfg(target_os = "windows")]
fn install_windows(exe: &std::path::Path) -> Result<()> {
    eprintln!("ratpong: automatic Windows install is not implemented yet.");
    eprintln!("        run this manually (PowerShell, as admin) to register:");
    eprintln!(
        "          reg add HKCR\\{scheme} /ve /d \"URL:ratpong\" /f",
        scheme = crate::link::SCHEME
    );
    eprintln!(
        "          reg add HKCR\\{scheme} /v \"URL Protocol\" /d \"\" /f",
        scheme = crate::link::SCHEME
    );
    eprintln!(
        "          reg add HKCR\\{scheme}\\shell\\open\\command /ve /d '\"{}\" join \"%1\"' /f",
        exe.display(),
        scheme = crate::link::SCHEME
    );
    Ok(())
}

#[allow(dead_code)]
fn _unused(_: PathBuf) {}
