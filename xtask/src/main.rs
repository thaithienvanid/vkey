use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask must live inside workspace root")
        .to_path_buf()
}

fn is_offline() -> bool {
    env::var("VKEY_OFFLINE").as_deref() == Ok("1")
}

fn add_cargo_flags(cmd: &mut Command) {
    // The packaging steps look for the results below each workspace.
    use_own_target_dir(cmd);
    cmd.arg("--locked");
    if is_offline() {
        cmd.arg("--offline");
    }
}

fn use_own_target_dir(cmd: &mut Command) {
    cmd.env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_BUILD_TARGET_DIR");
}

/// An empty folder for the files of one step. Not below `/tmp`, where other users could put files
/// with the names we use first.
fn scratch_dir(root: &Path, name: &str) -> Result<PathBuf, String> {
    let dir = root.join("target/xtask").join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn run(cmd: &mut Command) -> Result<(), String> {
    let status = cmd
        .status()
        .map_err(|e| format!("failed to spawn {:?}: {e}", cmd.get_program()))?;
    if !status.success() {
        return Err(format!(
            "command {:?} exited with {status}",
            cmd.get_program()
        ));
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(src).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let ty = entry.file_type().map_err(|e| e.to_string())?;
        let dst_path = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &dst_path)?;
        } else if ty.is_symlink() {
            copy_symlink(&entry.path(), &dst_path)?;
        } else {
            fs::copy(entry.path(), dst_path).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn copy_symlink(src: &Path, dst: &Path) -> Result<(), String> {
    let target = fs::read_link(src).map_err(|e| e.to_string())?;
    std::os::unix::fs::symlink(target, dst).map_err(|e| e.to_string())
}

#[cfg(not(unix))]
fn copy_symlink(src: &Path, dst: &Path) -> Result<(), String> {
    fs::copy(src, dst).map(|_| ()).map_err(|e| e.to_string())
}

/// Generate crisp macOS menu-bar icons (`icon_vi.tiff`, `icon_en.tiff`),
/// the 512×512 Settings app icon (`app/src-tauri/icons/icon.png`), and the
/// multi-size Windows icon (`app/src-tauri/icons/icon.ico`) via CoreGraphics/Swift.
fn ensure_icons(root: &Path) -> Result<(), String> {
    let imk_assets = root.join("platforms/macos-imk/assets");
    let app_icons = root.join("app/src-tauri/icons");
    fs::create_dir_all(&imk_assets).map_err(|e| e.to_string())?;
    fs::create_dir_all(&app_icons).map_err(|e| e.to_string())?;

    let icon_vi_tiff = imk_assets.join("icon_vi.tiff");
    let icon_en_tiff = imk_assets.join("icon_en.tiff");
    let app_icon = app_icons.join("icon.png");
    let app_ico = app_icons.join("icon.ico");

    if icon_vi_tiff.exists() && icon_en_tiff.exists() && app_icon.exists() && app_ico.exists() {
        return Ok(());
    }

    let tmp = scratch_dir(root, "icons")?;
    let vi_1x = tmp.join("vkey_icon_vi.png");
    let vi_2x = tmp.join("vkey_icon_vi@2x.png");
    let en_1x = tmp.join("vkey_icon_en.png");
    let en_2x = tmp.join("vkey_icon_en@2x.png");

    let swift_script = r#"
import AppKit
import CoreGraphics
import Foundation

func makeRep(pxWidth: Int, pxHeight: Int, ptWidth: CGFloat, ptHeight: CGFloat, draw: () -> Void) -> NSBitmapImageRep {
    guard let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil,
        pixelsWide: pxWidth,
        pixelsHigh: pxHeight,
        bitsPerSample: 8,
        samplesPerPixel: 4,
        hasAlpha: true,
        isPlanar: false,
        colorSpaceName: .deviceRGB,
        bytesPerRow: pxWidth * 4,
        bitsPerPixel: 32
    ) else { fatalError("failed to create NSBitmapImageRep") }
    rep.size = NSSize(width: ptWidth, height: ptHeight)
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    draw()
    NSGraphicsContext.restoreGraphicsState()
    return rep
}

func renderBitmap(pxWidth: Int, pxHeight: Int, ptWidth: CGFloat, ptHeight: CGFloat, outPath: String, draw: () -> Void) {
    let rep = makeRep(pxWidth: pxWidth, pxHeight: pxHeight, ptWidth: ptWidth, ptHeight: ptHeight, draw: draw)
    guard let png = rep.representation(using: .png, properties: [:]) else {
        fatalError("failed to encode PNG")
    }
    try! png.write(to: URL(fileURLWithPath: outPath))
}

func renderMenuIcon(letter: String, filled: Bool, scale: Int, outPath: String) {
    let px = 16 * scale
    let pt: CGFloat = 16.0
    renderBitmap(pxWidth: px, pxHeight: px, ptWidth: pt, ptHeight: pt, outPath: outPath) {
        // Exact 16x16 pt canvas with 15x11 pt landscape pill matching Apple's ABC / VI badges.
        let badgeColor = NSColor(calibratedWhite: 0.45, alpha: 1.0)
        let rect = NSRect(x: 0.5, y: 2.5, width: 15.0, height: 11.0)
        let path = NSBezierPath(roundedRect: rect, xRadius: 2.6, yRadius: 2.6)
        if filled {
            badgeColor.setFill()
            path.fill()
        } else {
            badgeColor.setStroke()
            path.lineWidth = 1.2
            path.stroke()
        }
        let font = NSFont.systemFont(ofSize: 8.2, weight: .bold)
        let attrs: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: badgeColor]
        let str = NSAttributedString(string: letter, attributes: attrs)
        let glyphBounds = str.boundingRect(with: NSSize(width: pt, height: pt), options: [.usesLineFragmentOrigin])
        let x = rect.midX - glyphBounds.width / 2.0
        let y = rect.midY - (font.capHeight / 2.0) + font.descender
        if filled {
            NSGraphicsContext.current?.compositingOperation = .destinationOut
        }
        str.draw(at: NSPoint(x: x, y: y))
        NSGraphicsContext.current?.compositingOperation = .sourceOver
    }
}

func drawAppIcon(px: Int) -> NSBitmapImageRep {
    let s = CGFloat(px)
    return makeRep(pxWidth: px, pxHeight: px, ptWidth: s, ptHeight: s) {
        let scale = s / 512.0
        let inset = 36.0 * scale
        let side = 440.0 * scale
        let radius = 100.0 * scale
        let rect = NSRect(x: inset, y: inset, width: side, height: side)
        let bg = NSBezierPath(roundedRect: rect, xRadius: radius, yRadius: radius)
        NSColor(calibratedRed: 0.0, green: 0.443, blue: 0.890, alpha: 1.0).setFill()
        bg.fill()
        let font = NSFont.systemFont(ofSize: 270.0 * scale, weight: .bold)
        let attrs: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: NSColor.white]
        let str = NSAttributedString(string: "V", attributes: attrs)
        let strSize = str.size()
        let pt = NSPoint(x: (s - strSize.width) / 2.0, y: (s - strSize.height) / 2.0 - 6.0 * scale)
        str.draw(at: pt)
    }
}

func appendU16LE(_ data: inout Data, _ v: UInt16) {
    var le = v.littleEndian
    withUnsafeBytes(of: &le) { data.append(contentsOf: $0) }
}

func appendU32LE(_ data: inout Data, _ v: UInt32) {
    var le = v.littleEndian
    withUnsafeBytes(of: &le) { data.append(contentsOf: $0) }
}

func appendI32LE(_ data: inout Data, _ v: Int32) {
    var le = v.littleEndian
    withUnsafeBytes(of: &le) { data.append(contentsOf: $0) }
}

func encodeDibPayload(_ rep: NSBitmapImageRep, px: Int) -> Data {
    guard let src = rep.bitmapData else { fatalError("missing bitmapData") }
    let rowBytes = rep.bytesPerRow
    let andStride = ((px + 31) / 32) * 4
    let xorSize = px * px * 4
    let andSize = andStride * px

    var dib = Data(capacity: 40 + xorSize + andSize)
    // BITMAPINFOHEADER (40 bytes)
    appendU32LE(&dib, 40)
    appendI32LE(&dib, Int32(px))
    appendI32LE(&dib, Int32(px * 2))
    appendU16LE(&dib, 1)
    appendU16LE(&dib, 32)
    appendU32LE(&dib, 0)
    appendU32LE(&dib, UInt32(xorSize + andSize))
    appendI32LE(&dib, 0)
    appendI32LE(&dib, 0)
    appendU32LE(&dib, 0)
    appendU32LE(&dib, 0)

    var andMask = Data(count: andSize)
    // Bottom-up rows: un-premultiply RGBA -> straight BGRA + 1-bit AND mask
    for outRow in 0..<px {
        let y = px - 1 - outRow
        for x in 0..<px {
            let off = y * rowBytes + x * 4
            let rp = Int(src[off])
            let gp = Int(src[off + 1])
            let bp = Int(src[off + 2])
            let a = Int(src[off + 3])
            let r = a == 0 ? UInt8(0) : UInt8(min(255, (rp * 255 + a / 2) / a))
            let g = a == 0 ? UInt8(0) : UInt8(min(255, (gp * 255 + a / 2) / a))
            let b = a == 0 ? UInt8(0) : UInt8(min(255, (bp * 255 + a / 2) / a))
            dib.append(b)
            dib.append(g)
            dib.append(r)
            dib.append(UInt8(a))
            if a == 0 {
                let byteIdx = outRow * andStride + (x / 8)
                let bitMask = UInt8(0x80 >> (x % 8))
                andMask[byteIdx] |= bitMask
            }
        }
    }
    dib.append(andMask)
    return dib
}

func renderWindowsIco(outPath: String) {
    let sizes = [16, 32, 48, 256]
    var payloads: [(Int, Data)] = []
    for px in sizes {
        let rep = drawAppIcon(px: px)
        if px == 256 {
            guard let png = rep.representation(using: .png, properties: [:]) else {
                fatalError("failed to encode 256px ICO PNG")
            }
            payloads.append((px, png))
        } else {
            payloads.append((px, encodeDibPayload(rep, px: px)))
        }
    }

    var ico = Data()
    // ICONDIR (6 bytes)
    appendU16LE(&ico, 0)
    appendU16LE(&ico, 1)
    appendU16LE(&ico, UInt16(payloads.count))

    var offset = UInt32(6 + 16 * payloads.count)
    for (px, payload) in payloads {
        let dim = px >= 256 ? UInt8(0) : UInt8(px)
        ico.append(dim)
        ico.append(dim)
        ico.append(0)
        ico.append(0)
        appendU16LE(&ico, 1)
        appendU16LE(&ico, 32)
        appendU32LE(&ico, UInt32(payload.count))
        appendU32LE(&ico, offset)
        offset += UInt32(payload.count)
    }
    for (_, payload) in payloads {
        ico.append(payload)
    }
    try! ico.write(to: URL(fileURLWithPath: outPath))
}

renderMenuIcon(letter: "V", filled: true, scale: 1, outPath: CommandLine.arguments[1])
renderMenuIcon(letter: "V", filled: true, scale: 2, outPath: CommandLine.arguments[2])
renderMenuIcon(letter: "E", filled: false, scale: 1, outPath: CommandLine.arguments[3])
renderMenuIcon(letter: "E", filled: false, scale: 2, outPath: CommandLine.arguments[4])
let appRep = drawAppIcon(px: 512)
try! appRep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: CommandLine.arguments[5]))
renderWindowsIco(outPath: CommandLine.arguments[6])
"#;

    let tmp_swift = tmp.join("vkey_gen_icons.swift");
    fs::write(&tmp_swift, swift_script).map_err(|e| e.to_string())?;
    run(Command::new("swift")
        .arg("-module-cache-path")
        .arg(tmp.join("cache"))
        .arg(&tmp_swift)
        .args([&vi_1x, &vi_2x, &en_1x, &en_2x, &app_icon, &app_ico]))?;

    // Combine @1x (16x16) and @2x (32x32) into a single HiDPI TIFF (exact Apple IMK format).
    run(Command::new("tiffutil")
        .arg("-cathidpicheck")
        .arg(&vi_1x)
        .arg(&vi_2x)
        .arg("-out")
        .arg(&icon_vi_tiff))?;
    run(Command::new("tiffutil")
        .arg("-cathidpicheck")
        .arg(&en_1x)
        .arg(&en_2x)
        .arg("-out")
        .arg(&icon_en_tiff))?;

    let _ = fs::remove_dir_all(&tmp);
    Ok(())
}

const MACOS_TARGETS: [&str; 2] = ["aarch64-apple-darwin", "x86_64-apple-darwin"];

/// Build a macOS binary: for this Mac only in debug builds, for Apple silicon and Intel in
/// release builds. `workspace` holds the Cargo workspace that builds `name` with `args`.
fn build_macos_binary(
    workspace: &Path,
    args: &[&str],
    name: &str,
    release: bool,
) -> Result<PathBuf, String> {
    let target_dir = workspace.join("target");
    let cargo_build = || {
        let mut cargo = Command::new("cargo");
        cargo.current_dir(workspace).arg("build").args(args);
        add_cargo_flags(&mut cargo);
        cargo
    };
    if !release {
        run(&mut cargo_build())?;
        return Ok(target_dir.join("debug").join(name));
    }
    let mut thin = Vec::new();
    for target in MACOS_TARGETS {
        run(cargo_build().args(["--release", "--target", target]))?;
        thin.push(target_dir.join(target).join("release").join(name));
    }
    let universal_dir = target_dir.join("universal-apple-darwin/release");
    fs::create_dir_all(&universal_dir).map_err(|e| e.to_string())?;
    let universal = universal_dir.join(name);
    run(Command::new("lipo")
        .args(["-create", "-output"])
        .arg(&universal)
        .args(&thin))?;
    Ok(universal)
}

fn build_ime(root: &Path, release: bool) -> Result<PathBuf, String> {
    ensure_icons(root)?;

    let bin = build_macos_binary(root, &["-p", "vkey-macos-imk"], "vkey-ime", release)?;
    let profile = if release { "release" } else { "debug" };
    let bundle = root.join("target").join(profile).join("vkey-ime.app");

    if bundle.exists() {
        fs::remove_dir_all(&bundle).map_err(|e| e.to_string())?;
    }
    let macos_dir = bundle.join("Contents/MacOS");
    let res_dir = bundle.join("Contents/Resources");
    fs::create_dir_all(&macos_dir).map_err(|e| e.to_string())?;
    fs::create_dir_all(&res_dir).map_err(|e| e.to_string())?;

    fs::copy(&bin, macos_dir.join("vkey-ime")).map_err(|e| e.to_string())?;
    // LaunchServices uses CFBundleVersion to tell a new build from the one it has cached.
    let plist = fs::read_to_string(root.join("platforms/macos-imk/Info.plist"))
        .map_err(|e| e.to_string())?
        .replace("@VKEY_VERSION@", env!("CARGO_PKG_VERSION"));
    fs::write(bundle.join("Contents/Info.plist"), plist).map_err(|e| e.to_string())?;
    fs::copy(
        root.join("platforms/macos-imk/assets/icon_vi.tiff"),
        res_dir.join("icon_vi.tiff"),
    )
    .map_err(|e| e.to_string())?;
    fs::copy(
        root.join("platforms/macos-imk/assets/icon_en.tiff"),
        res_dir.join("icon_en.tiff"),
    )
    .map_err(|e| e.to_string())?;
    copy_dir_recursive(
        &root.join("platforms/macos-imk/lproj/en.lproj"),
        &res_dir.join("en.lproj"),
    )?;
    copy_dir_recursive(
        &root.join("platforms/macos-imk/lproj/vi.lproj"),
        &res_dir.join("vi.lproj"),
    )?;

    // Sign with VKEY_SIGN_IDENTITY if set (e.g. a free self-signed Keychain cert),
    // otherwise ad-hoc sign (`-`) so Apple Silicon macOS runs the bundle cleanly.
    codesign_bundle(&bundle)?;
    verify_zero_egress(&macos_dir.join("vkey-ime"))?;

    println!("Built macOS IME bundle: {}", bundle.display());
    Ok(bundle)
}

/// Sign one bundle. A bundle inside it must already be signed: `--deep` would sign that again with
/// the options of the outer one, and Apple advises against it.
fn codesign_bundle(bundle: &Path) -> Result<(), String> {
    let identity = env::var("VKEY_SIGN_IDENTITY")
        .ok()
        .filter(|identity| !identity.is_empty())
        .unwrap_or_else(|| "-".to_string());
    let mut cmd = Command::new("codesign");
    cmd.args(["--force", "--sign", &identity]);
    if identity != "-" {
        cmd.args(["--options", "runtime"]);
        let use_timestamp = identity.starts_with("Developer ID")
            || env::var("VKEY_SIGN_TIMESTAMP").as_deref() == Ok("1");
        if use_timestamp {
            cmd.arg("--timestamp");
        } else {
            cmd.arg("--timestamp=none");
        }
    }
    cmd.arg(bundle);
    run(&mut cmd)
}

fn shell_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn run_privileged_shell_script(script: &str) -> Result<(), String> {
    let escaped = script.replace('\\', "\\\\").replace('"', "\\\"");
    let as_cmd = format!("do shell script \"{escaped}\" with administrator privileges");
    let output = Command::new("/usr/bin/osascript")
        .args(["-e", &as_cmd])
        .output()
        .map_err(|e| format!("failed to invoke osascript: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "privileged command failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

fn install_ime(root: &Path, release: bool) -> Result<(), String> {
    let bundle = build_ime(root, release)?;
    let home = env::var("HOME").map_err(|e| e.to_string())?;
    let user_dir = PathBuf::from(&home).join("Library/Input Methods");
    for legacy in [user_dir.join("vkey-ime.app"), user_dir.join("vkey.app")] {
        if legacy.exists() {
            let _ = fs::remove_dir_all(&legacy);
        }
    }

    let dst = PathBuf::from("/Library/Input Methods/vkey-ime.app");
    // The script of the settings app, so that both install in the same way.
    let script = root.join("app/src-tauri/src/platform/install_ime.sh");
    run_privileged_shell_script(&format!(
        "/bin/sh {} {} {}",
        shell_single_quote(&script.to_string_lossy()),
        shell_single_quote(&bundle.to_string_lossy()),
        shell_single_quote(&dst.to_string_lossy()),
    ))?;

    // Register for this user before stopping the old program, which macOS may start again at once.
    let _ = Command::new("/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister")
        .args(["-f"])
        .arg(&dst)
        .status();
    let _ = Command::new(dst.join("Contents/MacOS/vkey-ime"))
        .arg("--register-input-source")
        .status();
    // Not `imklaunchagent`, which connects every open app to its input method.
    let _ = Command::new("killall").arg("vkey-ime").status();
    println!("Installed IME bundle to {}", dst.display());
    Ok(())
}

fn build_ui(root: &Path, release: bool) -> Result<(), String> {
    let mut trunk = Command::new("trunk");
    trunk.current_dir(root.join("app/ui")).arg("build");
    use_own_target_dir(&mut trunk);
    if release {
        trunk.arg("--release");
    }
    if is_offline() {
        trunk.args(["--offline", "true"]);
    }
    run(&mut trunk)
}

fn build_app(root: &Path, release: bool) -> Result<PathBuf, String> {
    build_app_inner(root, release, true)
}

fn build_app_inner(root: &Path, release: bool, build_wasm_ui: bool) -> Result<PathBuf, String> {
    let ime_bundle = build_ime(root, release)?;

    // 1. Build Leptos WASM UI with Trunk
    if build_wasm_ui {
        build_ui(root, release)?;
    }

    // 2. Build Tauri 2 Settings binary
    let bin = build_macos_binary(&root.join("app/src-tauri"), &[], "vkey-settings", release)?;

    // 3. Assemble `VKey.app` bundle with embedded IME `vkey-ime.app` in Contents/Resources
    let profile = if release { "release" } else { "debug" };
    let app_bundle = root.join("target").join(profile).join("VKey.app");
    if app_bundle.exists() {
        fs::remove_dir_all(&app_bundle).map_err(|e| e.to_string())?;
    }
    let macos_dir = app_bundle.join("Contents/MacOS");
    let res_dir = app_bundle.join("Contents/Resources");
    fs::create_dir_all(&macos_dir).map_err(|e| e.to_string())?;
    fs::create_dir_all(&res_dir).map_err(|e| e.to_string())?;

    fs::copy(&bin, macos_dir.join("vkey")).map_err(|e| e.to_string())?;
    let icon_png = root.join("app/src-tauri/icons/icon.png");
    fs::copy(&icon_png, res_dir.join("icon.png")).map_err(|e| e.to_string())?;

    // Build native macOS AppIcon.icns so Finder and Dock show the vkey icon.
    run(Command::new("sips")
        .args(["-s", "format", "icns"])
        .arg(&icon_png)
        .arg("--out")
        .arg(res_dir.join("AppIcon.icns")))?;

    copy_dir_recursive(&ime_bundle, &res_dir.join("vkey-ime.app"))?;

    let version = env!("CARGO_PKG_VERSION");
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleExecutable</key>
    <string>vkey</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundleIdentifier</key>
    <string>dev.vkey.app</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>VKey</string>
    <key>CFBundleDisplayName</key>
    <string>VKey</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>{version}</string>
    <key>CFBundleVersion</key>
    <string>{version}</string>
    <key>LSMinimumSystemVersion</key>
    <string>14.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
"#
    );
    fs::write(app_bundle.join("Contents/Info.plist"), plist).map_err(|e| e.to_string())?;

    codesign_bundle(&app_bundle)?;

    println!("Built macOS app bundle: {}", app_bundle.display());
    Ok(app_bundle)
}

fn install_all(root: &Path, release: bool) -> Result<(), String> {
    let app_bundle = build_app(root, release)?;
    install_ime(root, release)?;

    let home = env::var("HOME").map_err(|e| e.to_string())?;
    let apps_dir = PathBuf::from(home).join("Applications");
    fs::create_dir_all(&apps_dir).map_err(|e| e.to_string())?;
    let dst = apps_dir.join("VKey.app");
    if dst.exists() {
        fs::remove_dir_all(&dst).map_err(|e| e.to_string())?;
    }
    copy_dir_recursive(&app_bundle, &dst)?;
    println!("Installed VKey.app to {}", dst.display());
    Ok(())
}

fn build_dmg(root: &Path, release: bool) -> Result<PathBuf, String> {
    let app_bundle = build_app(root, release)?;
    let profile = if release { "release" } else { "debug" };
    let version = env!("CARGO_PKG_VERSION");
    let dmg_path = root
        .join("target")
        .join(profile)
        .join(format!("VKey-{version}-macos-universal.dmg"));
    if dmg_path.exists() {
        fs::remove_file(&dmg_path).map_err(|e| e.to_string())?;
    }

    let stage_dir = scratch_dir(root, "dmg-stage")?;

    copy_dir_recursive(&app_bundle, &stage_dir.join("VKey.app"))?;
    #[cfg(unix)]
    std::os::unix::fs::symlink("/Applications", stage_dir.join("Applications"))
        .map_err(|e| e.to_string())?;

    let readme = r#"VKey for macOS — Installation

1. Drag "VKey.app" into Applications.
2. Open "VKey" and click "Install VKey".
   (Installs vkey-ime.app into /Library/Input Methods so sandboxed apps like Notes
   and Microsoft Teams work natively — no Accessibility permission is required.)

Note on self-signed / ad-hoc builds (no Apple Developer account):
If macOS Gatekeeper says the app cannot be opened after downloading from the web,
run this once in Terminal:

    xattr -cr "/Applications/VKey.app"

Then open "VKey" normally.
"#;
    fs::write(stage_dir.join("Install-README.txt"), readme).map_err(|e| e.to_string())?;

    run(Command::new("hdiutil")
        .args(["create", "-volname", "VKey", "-srcfolder"])
        .arg(&stage_dir)
        .args(["-ov", "-format", "UDZO"])
        .arg(&dmg_path))?;

    let _ = fs::remove_dir_all(&stage_dir);
    println!("Built macOS DMG installer: {}", dmg_path.display());
    Ok(dmg_path)
}

fn uninstall(purge_config: bool) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        // Disable VKey input sources in macOS TIS before removing the bundle so no ghost
        // input source entry stays active in the menu bar.
        let swift_disable = r#"
import Carbon
import Foundation
let bundleId = "dev.vkey.inputmethod.vkey"
if let list = TISCreateInputSourceList(nil, true)?.takeRetainedValue() as? [TISInputSource] {
    for src in list {
        guard let bPtr = TISGetInputSourceProperty(src, kTISPropertyBundleID),
              let sPtr = TISGetInputSourceProperty(src, kTISPropertyInputSourceID) else { continue }
        let bid = Unmanaged<CFString>.fromOpaque(bPtr).takeUnretainedValue() as String
        let sid = Unmanaged<CFString>.fromOpaque(sPtr).takeUnretainedValue() as String
        if bid == bundleId && sid != bundleId {
            TISDisableInputSource(src)
        }
    }
}
CFRunLoopRunInMode(.defaultMode, 0.05, false)
let filter = [kTISPropertyInputSourceID as String: bundleId] as CFDictionary
if let parents = TISCreateInputSourceList(filter, true)?.takeRetainedValue() as? [TISInputSource] {
    for src in parents {
        TISDisableInputSource(src)
    }
}
CFRunLoopRunInMode(.defaultMode, 0.05, false)
"#;
        let _ = Command::new("swift")
            .arg("-module-cache-path")
            .arg(scratch_dir(&workspace_root(), "uninstall")?)
            .arg("-e")
            .arg(swift_disable)
            .status();
    }

    let _ = Command::new("killall").args(["vkey-ime", "vkey"]).status();
    let home = env::var("HOME").map_err(|e| e.to_string())?;
    let home_path = PathBuf::from(&home);
    let mut paths = vec![
        PathBuf::from("/Applications/VKey.app"),
        PathBuf::from("/Applications/vkey.app"),
        PathBuf::from("/Library/Input Methods/vkey-ime.app"),
        PathBuf::from("/Library/Input Methods/vkey.app"),
        home_path.join("Applications/VKey.app"),
        home_path.join("Applications/vkey.app"),
        home_path.join("Library/Input Methods/vkey-ime.app"),
        home_path.join("Library/Input Methods/vkey.app"),
        home_path.join("Library/WebKit/dev.vkey.app"),
        home_path.join("Library/Caches/dev.vkey.app"),
        home_path.join("Library/WebKit/io.github.thaithienvanid.vkey"),
        home_path.join("Library/Caches/io.github.thaithienvanid.vkey"),
    ];
    if purge_config {
        paths.push(home_path.join("Library/Application Support/vkey"));
        paths.push(home_path.join("Library/Preferences/dev.vkey.app.plist"));
        paths.push(home_path.join("Library/Preferences/dev.vkey.inputmethod.vkey.plist"));
    }
    let mut privileged_removals = Vec::new();
    for p in paths {
        if p.exists() {
            let res = if p.is_dir() {
                fs::remove_dir_all(&p)
            } else {
                fs::remove_file(&p)
            };
            match res {
                Ok(()) => println!("Removed {}", p.display()),
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                    privileged_removals.push(p);
                }
                Err(e) => return Err(format!("failed to remove {}: {e}", p.display())),
            }
        }
    }
    if !privileged_removals.is_empty() {
        let quoted: Vec<String> = privileged_removals
            .iter()
            .map(|p| shell_single_quote(&p.to_string_lossy()))
            .collect();
        let script = format!("/bin/rm -rf {}", quoted.join(" "));
        run_privileged_shell_script(&script)?;
        for p in privileged_removals {
            println!("Removed {}", p.display());
        }
    }
    println!("Uninstall complete.");
    Ok(())
}

fn verify_png_8bit_rgba(path: &Path) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    // PNG signature (8 bytes) + IHDR length/type (8 bytes) + width(4) + height(4) + bit_depth(1) + color_type(1)
    if bytes.len() < 26 || &bytes[0..8] != b"\x89PNG\r\n\x1a\n" {
        return Err(format!("{} is not a valid PNG", path.display()));
    }
    let bit_depth = bytes[24];
    let color_type = bytes[25];
    if bit_depth != 8 || color_type != 6 {
        return Err(format!(
            "{} must be 8-bit RGBA (bit_depth=8, color_type=6), got bit_depth={bit_depth}, color_type={color_type}",
            path.display()
        ));
    }
    Ok(())
}

fn verify_windows_ico(path: &Path) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    // ICONDIR: idReserved=0 (2B), idType=1 (2B), idCount>=1 (2B)
    if bytes.len() < 22
        || bytes[0..4] != [0, 0, 1, 0]
        || u16::from_le_bytes([bytes[4], bytes[5]]) == 0
    {
        return Err(format!(
            "{} is not a valid Windows .ico file",
            path.display()
        ));
    }
    Ok(())
}

fn verify_zero_egress(ime_bin: &Path) -> Result<(), String> {
    let otool = Command::new("otool")
        .args(["-L"])
        .arg(ime_bin)
        .output()
        .map_err(|e| format!("failed to run otool -L: {e}"))?;
    if !otool.status.success() {
        return Err(format!("otool -L failed with {}", otool.status));
    }
    let linked = String::from_utf8_lossy(&otool.stdout);
    for forbidden in [
        "CFNetwork.framework",
        "Network.framework",
        "libcurl",
        "libssl",
    ] {
        if linked.contains(forbidden) {
            return Err(format!(
                "Zero-egress violation: {} links forbidden networking library `{forbidden}`",
                ime_bin.display()
            ));
        }
    }

    let nm = Command::new("nm")
        .args(["-u"])
        .arg(ime_bin)
        .output()
        .map_err(|e| format!("failed to run nm -u: {e}"))?;
    if !nm.status.success() {
        return Err(format!("nm -u failed with {}", nm.status));
    }
    let syms = String::from_utf8_lossy(&nm.stdout);
    for line in syms.lines() {
        let sym = line.trim();
        if is_network_symbol(sym) {
            return Err(format!(
                "Zero-egress violation: {} references forbidden networking symbol `{sym}`",
                ime_bin.display()
            ));
        }
    }
    Ok(())
}

/// Whether an undefined symbol of a macOS binary opens a connection or looks up a host name. The
/// system's C library has variants of some functions, such as `_connect$NOCANCEL`.
fn is_network_symbol(symbol: &str) -> bool {
    let name = symbol.split('$').next().unwrap_or_default();
    symbol.contains("NSURLSession")
        || name.starts_with("_nw_connection")
        || name.starts_with("_CFSocket")
        || name.starts_with("_CFStreamCreatePairWithSocket")
        || matches!(
            name,
            "_connect" | "_connectx" | "_sendto" | "_getaddrinfo" | "_gethostbyname"
        )
}

fn run_bench(root: &Path) -> Result<(), String> {
    println!(
        "Running release-mode engine latency benchmark (50,000 keystrokes, p99 < 50 µs gate)…"
    );
    let mut cmd = Command::new("cargo");
    cmd.current_dir(root)
        .args(["test", "--release", "-p", "vkey-engine", "--test", "bench"]);
    add_cargo_flags(&mut cmd);
    cmd.args(["--", "--ignored", "--nocapture"]);
    run(&mut cmd)
}

/// Run a tool that needs the engine. `xtask` itself does not depend on it, so that it need not be
/// rebuilt after every change there.
fn run_engine_example(root: &Path, name: &str, args: &[String]) -> Result<(), String> {
    let mut cmd = Command::new("cargo");
    cmd.current_dir(root)
        .args(["run", "--quiet", "-p", "vkey-engine", "--example", name]);
    add_cargo_flags(&mut cmd);
    run(cmd.arg("--").args(args))
}

fn installed_targets() -> Vec<String> {
    Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn check_cross(root: &Path) -> Result<(), String> {
    println!("Cross-checking Linux target (x86_64-unknown-linux-gnu) with strict Clippy…");
    let mut linux_clippy = Command::new("cargo");
    linux_clippy.current_dir(root).args([
        "clippy",
        "--target",
        "x86_64-unknown-linux-gnu",
        "-p",
        "vkey-adapter",
        "-p",
        "vkey-linux-ibus",
        "-p",
        "vkey-linux-fcitx5",
    ]);
    add_cargo_flags(&mut linux_clippy);
    linux_clippy.args(["--", "-D", "warnings"]);
    run(&mut linux_clippy)?;

    println!("Cross-checking Windows target (x86_64-pc-windows-msvc) with strict Clippy…");
    let mut win_clippy = Command::new("cargo");
    win_clippy.current_dir(root).args([
        "clippy",
        "--target",
        "x86_64-pc-windows-msvc",
        "-p",
        "vkey-adapter",
        "-p",
        "vkey-windows-tsf",
    ]);
    add_cargo_flags(&mut win_clippy);
    win_clippy.args(["--", "-D", "warnings"]);
    run(&mut win_clippy)?;

    println!("Cross-checking full workspace for Linux & Windows…");
    for target in ["x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc"] {
        let mut ws_check = Command::new("cargo");
        ws_check
            .current_dir(root)
            .args(["check", "--workspace", "--target", target]);
        add_cargo_flags(&mut ws_check);
        run(&mut ws_check)?;
    }

    println!("Cross-platform checks passed!");
    Ok(())
}

/// Every file below `dir`, relative to it and sorted.
fn files_under(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(current) = pending.pop() {
        for entry in fs::read_dir(&current).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.is_dir() && !path.is_symlink() {
                pending.push(path);
            } else {
                files.push(path.strip_prefix(dir).unwrap_or(&path).to_path_buf());
            }
        }
    }
    files.sort();
    Ok(files)
}

/// The `Depends` field for these binaries, with the versions they really need. The Fcitx5 addon is
/// not included: only Fcitx5 loads it, and Fcitx5 brings the libraries it uses.
fn shared_library_dependencies(root: &Path, binaries: &[&Path]) -> Result<String, String> {
    let work = scratch_dir(root, "shlibdeps")?;
    // `dpkg-shlibdeps` insists on a source package around it.
    fs::create_dir_all(work.join("debian")).map_err(|e| e.to_string())?;
    fs::write(
        work.join("debian/control"),
        "Source: vkey\n\nPackage: vkey\nArchitecture: any\n",
    )
    .map_err(|e| e.to_string())?;
    let output = Command::new("dpkg-shlibdeps")
        .current_dir(&work)
        .arg("-O")
        .args(binaries)
        .output();
    let _ = fs::remove_dir_all(&work);
    let output = output.map_err(|e| format!("failed to run dpkg-shlibdeps (dpkg-dev): {e}"))?;
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .strip_prefix("shlibs:Depends=")
        .map(str::to_string)
        .ok_or_else(|| {
            format!(
                "dpkg-shlibdeps failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )
        })
}

fn build_linux(root: &Path, release: bool) -> Result<PathBuf, String> {
    if !cfg!(target_os = "linux") {
        return Err("build-linux packages what this system builds, so run it on Linux".into());
    }
    let profile = if release { "release" } else { "debug" };
    let version = env!("CARGO_PKG_VERSION");

    // 1. Build Linux IBus engine + Fcitx5 Rust staticlib
    let mut cargo_ime = Command::new("cargo");
    cargo_ime
        .current_dir(root)
        .args(["build", "-p", "vkey-linux-ibus", "-p", "vkey-linux-fcitx5"]);
    add_cargo_flags(&mut cargo_ime);
    if release {
        cargo_ime.arg("--release");
    }
    run(&mut cargo_ime)?;

    // The D-Bus library also contains a TCP transport, so this file imports name resolution.
    // `vkey-ibus` refuses every address but a local socket; `tests/linux` checks it running.
    verify_zero_egress_elf(
        &root.join("target").join(profile).join("vkey-ibus"),
        &NETWORK_LIBRARIES,
    )?;

    // 2. Build Leptos WASM UI + Tauri Settings binary
    build_ui(root, release)?;

    let mut cargo_app = Command::new("cargo");
    cargo_app
        .current_dir(root.join("app/src-tauri"))
        .arg("build");
    add_cargo_flags(&mut cargo_app);
    if release {
        cargo_app.arg("--release");
    }
    run(&mut cargo_app)?;

    // 3. Stage FHS tree for tar.gz / .deb packaging
    let stage = root.join("target").join(profile).join("linux-stage");
    if stage.exists() {
        fs::remove_dir_all(&stage).map_err(|e| e.to_string())?;
    }
    let usr_bin = stage.join("usr/bin");
    let usr_lib = stage.join("usr/lib/vkey");
    let ibus_dir = stage.join("usr/share/ibus/component");
    let apps_dir = stage.join("usr/share/applications");
    let icons_dir = stage.join("usr/share/icons/hicolor/512x512/apps");
    for d in [&usr_bin, &usr_lib, &ibus_dir, &apps_dir, &icons_dir] {
        fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }

    let ibus_bin = root.join("target").join(profile).join("vkey-ibus");
    let settings_bin = root
        .join("app/src-tauri/target")
        .join(profile)
        .join("vkey-settings");
    fs::copy(&ibus_bin, usr_lib.join("vkey-ibus")).map_err(|e| e.to_string())?;
    fs::copy(&settings_bin, usr_bin.join("vkey-settings")).map_err(|e| e.to_string())?;
    fs::copy(
        root.join("app/src-tauri/icons/icon.png"),
        icons_dir.join("vkey.png"),
    )
    .map_err(|e| e.to_string())?;
    fs::copy(
        root.join("platforms/linux-ibus/data/dev.vkey.VKey.desktop"),
        apps_dir.join("dev.vkey.VKey.desktop"),
    )
    .map_err(|e| e.to_string())?;

    let xml_tpl = fs::read_to_string(root.join("platforms/linux-ibus/data/vkey.xml.in"))
        .map_err(|e| e.to_string())?;
    let xml = xml_tpl
        .replace("@VKEY_IBUS_EXEC@", "/usr/lib/vkey/vkey-ibus")
        .replace("@VKEY_VERSION@", version);
    fs::write(ibus_dir.join("vkey.xml"), xml).map_err(|e| e.to_string())?;

    // 4. Build the Fcitx5 C++ addon with CMake and the headers of Fcitx5Core
    let fcitx_src = root.join("platforms/linux-fcitx5");
    let fcitx_build = root.join("target").join(profile).join("fcitx5-build");
    let rust_lib = root.join("target").join(profile).join("libvkey_fcitx5.a");
    let mut cmake_cfg = Command::new("cmake");
    cmake_cfg
        .arg("-S")
        .arg(&fcitx_src)
        .arg("-B")
        .arg(&fcitx_build)
        .arg("-DCMAKE_INSTALL_PREFIX=/usr")
        .arg(format!(
            "-DCMAKE_BUILD_TYPE={}",
            if release { "Release" } else { "Debug" }
        ))
        .arg(format!("-DVKEY_RUST_LIB={}", rust_lib.display()));
    run(&mut cmake_cfg)?;
    run(Command::new("cmake").arg("--build").arg(&fcitx_build))?;
    run(Command::new("cmake")
        .arg("--install")
        .arg(&fcitx_build)
        .env("DESTDIR", &stage))?;
    for file in files_under(&stage)? {
        if file.extension().is_some_and(|ext| ext == "so") {
            let addon = stage.join(file);
            verify_zero_egress_elf(&addon, &NETWORK_LIBRARIES)?;
            verify_zero_egress_elf(&addon, &NAME_RESOLUTION)?;
        }
    }

    // 5. Create .tar.gz archive
    let arch = env::consts::ARCH;
    let tar_path = root
        .join("target")
        .join(profile)
        .join(format!("VKey-{version}-linux-{arch}.tar.gz"));
    if tar_path.exists() {
        let _ = fs::remove_file(&tar_path);
    }
    // Only files are archived, owned by root: unpacking directory entries as root would hand
    // `/usr/bin` and its siblings to whichever user ID built the archive. The Fcitx5 addon is left
    // out because the directory it belongs in differs between distributions.
    let files = files_under(&stage)?
        .into_iter()
        .filter(|file| !file.iter().any(|part| part == "fcitx5"));
    run(Command::new("tar")
        .args(["--owner=0", "--group=0", "--numeric-owner"])
        .args(["--mode=u=rwX,go=rX", "-czf"])
        .arg(&tar_path)
        .arg("-C")
        .arg(&stage)
        .args(files))?;
    println!("Built Linux tarball: {}", tar_path.display());

    // 6. Build .deb package when dpkg-deb is available
    if Command::new("dpkg-deb").arg("--version").output().is_ok() {
        let deb_arch = match arch {
            "x86_64" => "amd64",
            "aarch64" => "arm64",
            other => other,
        };
        let debian_dir = stage.join("DEBIAN");
        fs::create_dir_all(&debian_dir).map_err(|e| e.to_string())?;
        let depends = shared_library_dependencies(
            root,
            &[&usr_lib.join("vkey-ibus"), &usr_bin.join("vkey-settings")],
        )?;
        // `~` sorts a pre-release before the final version.
        let deb_version = version.replacen('-', "~", 1);
        let control = format!(
            "Package: vkey\nVersion: {deb_version}\nSection: utils\nPriority: optional\nArchitecture: {deb_arch}\nMaintainer: VKey Contributors <vkey@vkey.dev>\nHomepage: https://github.com/thaithienvanid/vkey\nDepends: {depends}, libglib2.0-bin, xdg-utils, curl\nRecommends: ibus | fcitx5\nDescription: Pure-Rust Vietnamese input method for Linux (IBus & Fcitx5)\n VKey provides Telex, Simple Telex, and VNI typing with pure-Rust accuracy.\n"
        );
        fs::write(debian_dir.join("control"), control).map_err(|e| e.to_string())?;
        let deb_path = root
            .join("target")
            .join(profile)
            .join(format!("vkey_{version}_{deb_arch}.deb"));
        run(Command::new("dpkg-deb")
            .args(["--build", "--root-owner-group"])
            .arg(&stage)
            .arg(&deb_path))?;
        println!("Built Linux .deb package: {}", deb_path.display());
    }

    Ok(tar_path)
}

const WINDOWS_X86_TARGET: &str = "i686-pc-windows-msvc";

fn build_windows(root: &Path, release: bool) -> Result<PathBuf, String> {
    let profile = if release { "release" } else { "debug" };
    let version = env!("CARGO_PKG_VERSION");

    // 1. Build the text service. Windows loads it into every application, so 32-bit applications
    //    need a 32-bit DLL as well.
    for target in [None, Some(WINDOWS_X86_TARGET)] {
        let mut cargo_tsf = Command::new("cargo");
        cargo_tsf
            .current_dir(root)
            .args(["build", "-p", "vkey-windows-tsf"]);
        add_cargo_flags(&mut cargo_tsf);
        if release {
            cargo_tsf.arg("--release");
        }
        if let Some(target) = target {
            cargo_tsf.args(["--target", target]);
        }
        run(&mut cargo_tsf)?;
        let target_dir = root.join("target").join(target.unwrap_or_default());
        verify_zero_egress_pe(&target_dir.join(profile).join("vkey_tsf.dll"))?;
    }

    // 2. Collect the engine where `installer.conf.json` picks it up.
    let target_dir = root.join("target");
    let engine = target_dir.join("windows-engine");
    if engine.exists() {
        fs::remove_dir_all(&engine).map_err(|e| e.to_string())?;
    }
    fs::create_dir_all(&engine).map_err(|e| e.to_string())?;
    for (built, name) in [
        (target_dir.join(profile), "vkey_tsf.dll"),
        (
            target_dir.join(WINDOWS_X86_TARGET).join(profile),
            "vkey_tsf_x86.dll",
        ),
    ] {
        fs::copy(built.join("vkey_tsf.dll"), engine.join(name)).map_err(|e| e.to_string())?;
    }

    // 3. Build the settings UI, then the settings application and the installer around everything.
    build_ui(root, release)?;

    let bundle_dir = root
        .join("app/src-tauri/target")
        .join(profile)
        .join("bundle/nsis");
    if bundle_dir.exists() {
        fs::remove_dir_all(&bundle_dir).map_err(|e| e.to_string())?;
    }
    let mut tauri = Command::new("cargo");
    tauri.current_dir(root.join("app/src-tauri")).args([
        "tauri",
        "build",
        "--ci",
        "--bundles",
        "nsis",
        "--config",
        "windows/installer.conf.json",
    ]);
    if !release {
        tauri.arg("--debug");
    }
    tauri.arg("--");
    add_cargo_flags(&mut tauri);
    run(&mut tauri)?;

    let built = fs::read_dir(&bundle_dir)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.extension().is_some_and(|ext| ext == "exe"))
        .ok_or_else(|| format!("no installer in {}", bundle_dir.display()))?;
    let installer = target_dir.join(profile).join(format!(
        "VKey-{version}-windows-{}-setup.exe",
        env::consts::ARCH
    ));
    fs::copy(&built, &installer).map_err(|e| e.to_string())?;
    println!("Built Windows installer: {}", installer.display());
    Ok(installer)
}

fn verify_all(root: &Path, release: bool) -> Result<(), String> {
    ensure_icons(root)?;
    println!("1/7 Building WASM UI & running strict Clippy across workspace, Tauri, and UI…");
    build_ui(root, release)?;

    let mut clippy_ws = Command::new("cargo");
    clippy_ws
        .current_dir(root)
        .args(["clippy", "--all-targets"]);
    add_cargo_flags(&mut clippy_ws);
    clippy_ws.args(["--", "-D", "warnings"]);
    run(&mut clippy_ws)?;

    let mut clippy_tauri = Command::new("cargo");
    clippy_tauri
        .current_dir(root)
        .args(["clippy", "--manifest-path", "app/src-tauri/Cargo.toml"]);
    add_cargo_flags(&mut clippy_tauri);
    clippy_tauri.args(["--", "-D", "warnings"]);
    run(&mut clippy_tauri)?;

    let mut clippy_ui = Command::new("cargo");
    clippy_ui.current_dir(root).args([
        "clippy",
        "--manifest-path",
        "app/ui/Cargo.toml",
        "--target",
        "wasm32-unknown-unknown",
    ]);
    add_cargo_flags(&mut clippy_ui);
    clippy_ui.args(["--", "-D", "warnings"]);
    run(&mut clippy_ui)?;

    println!("2/7 Running workspace test suite…");
    let mut test_ws = Command::new("cargo");
    test_ws.current_dir(root).arg("test");
    add_cargo_flags(&mut test_ws);
    run(&mut test_ws)?;

    let mut test_tauri = Command::new("cargo");
    test_tauri
        .current_dir(root)
        .args(["test", "--manifest-path", "app/src-tauri/Cargo.toml"]);
    add_cargo_flags(&mut test_tauri);
    run(&mut test_tauri)?;

    let targets = installed_targets();
    if targets.iter().any(|t| t == "x86_64-unknown-linux-gnu")
        && targets.iter().any(|t| t == "x86_64-pc-windows-msvc")
    {
        println!("3/7 Running cross-platform Clippy & workspace checks (Linux + Windows)…");
        check_cross(root)?;
    } else {
        println!(
            "3/7 Skipping cross-platform checks (install x86_64-unknown-linux-gnu & x86_64-pc-windows-msvc via rustup to enable)."
        );
    }

    println!("4/7 Building bundles and validating Info.plist + localized strings…");
    let app_bundle = build_app_inner(root, release, false)?;
    let profile = if release { "release" } else { "debug" };
    let ime_bundle = root.join("target").join(profile).join("vkey-ime.app");

    for plist_path in [
        ime_bundle.join("Contents/Info.plist"),
        ime_bundle.join("Contents/Resources/en.lproj/InfoPlist.strings"),
        ime_bundle.join("Contents/Resources/vi.lproj/InfoPlist.strings"),
        app_bundle.join("Contents/Info.plist"),
    ] {
        run(Command::new("plutil").arg("-lint").arg(&plist_path))?;
    }

    let ime_plist =
        fs::read_to_string(ime_bundle.join("Contents/Info.plist")).map_err(|e| e.to_string())?;
    for required_key in [
        "TISInputSourceID",
        "TISIntendedLanguage",
        "TISIconIsTemplate",
        "TISIconLabels",
        "tsInputModeDefaultStateKey",
        "TICapsLockLanguageSwitchCapable",
        "NSSupportsSuddenTermination",
        "InputMethodServerControllerClass",
        "LSUIElement",
        "NSPrincipalClass",
        "ComponentInputModeDict",
    ] {
        if !ime_plist.contains(required_key) {
            return Err(format!(
                "vkey-ime.app Info.plist is missing required IMK key: {required_key}"
            ));
        }
    }
    for forbidden_key in [
        "InputMethodConnectionName",
        "InputMethodServerDelegateClass",
        "dev.vkey.inputmethod.vkey.en",
    ] {
        if ime_plist.contains(forbidden_key) {
            return Err(format!(
                "vkey-ime.app Info.plist must not contain `{forbidden_key}`"
            ));
        }
    }

    println!("5/7 Verifying 8-bit RGBA app icon, Windows .ico & HiDPI IMK TIFF icons…");
    verify_png_8bit_rgba(&root.join("app/src-tauri/icons/icon.png"))?;
    verify_windows_ico(&root.join("app/src-tauri/icons/icon.ico"))?;
    for tiff in [
        root.join("platforms/macos-imk/assets/icon_vi.tiff"),
        root.join("platforms/macos-imk/assets/icon_en.tiff"),
    ] {
        if !tiff.exists() {
            return Err(format!("Missing IMK icon: {}", tiff.display()));
        }
    }

    println!("6/7 Auditing vkey-ime binary for zero network egress…");
    verify_zero_egress(&ime_bundle.join("Contents/MacOS/vkey-ime"))?;

    println!("7/7 Verifying strict code signatures…");
    run(Command::new("codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&ime_bundle))?;
    run(Command::new("codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&app_bundle))?;

    println!("All preflight checks passed!");
    Ok(())
}

/// Inner-loop gate that works on every host OS: versions, formatting, Clippy, tests. `fast` leaves
/// out the whole English dictionary.
fn check(root: &Path, fast: bool) -> Result<(), String> {
    check_versions(root)?;
    for manifest in MANIFESTS {
        run(Command::new("cargo").current_dir(root).args([
            "fmt",
            "--all",
            "--manifest-path",
            manifest,
            "--",
            "--check",
        ]))?;
    }

    let mut clippy = Command::new("cargo");
    clippy
        .current_dir(root)
        .args(["clippy", "--workspace", "--all-targets"]);
    add_cargo_flags(&mut clippy);
    clippy.args(["--", "-D", "warnings"]);
    run(&mut clippy)?;

    let mut test = Command::new("cargo");
    test.current_dir(root).args(["test", "--workspace"]);
    add_cargo_flags(&mut test);
    if fast {
        test.args(["--", "--skip", "a_whole_dictionary"]);
    }
    run(&mut test)?;

    if installed_targets()
        .iter()
        .any(|t| t == "wasm32-unknown-unknown")
    {
        let mut ui = Command::new("cargo");
        ui.current_dir(root).args([
            "clippy",
            "--manifest-path",
            "app/ui/Cargo.toml",
            "--target",
            "wasm32-unknown-unknown",
        ]);
        add_cargo_flags(&mut ui);
        ui.args(["--", "-D", "warnings"]);
        run(&mut ui)?;
    } else {
        println!("Skipping the UI: run `rustup target add wasm32-unknown-unknown` to include it.");
    }
    if fast {
        println!("The dictionary test was skipped. Run `cargo xtask check` before you push.");
    }
    println!("All checks passed.");
    Ok(())
}

const MANIFESTS: [&str; 3] = [
    "Cargo.toml",
    "app/src-tauri/Cargo.toml",
    "app/ui/Cargo.toml",
];

fn version_after<'a>(text: &'a str, marker: &str) -> Option<&'a str> {
    let rest = &text[text.find(marker)? + marker.len()..];
    let start = rest.find(|c: char| c.is_ascii_digit())?;
    let rest = &rest[start..];
    let end = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+')))
        .unwrap_or(rest.len());
    Some(&rest[..end])
}

/// Every file that repeats the release version, with the text just before it.
const VERSION_FILES: [(&str, &str); 5] = [
    ("Cargo.toml", "[workspace.package]\nversion"),
    (
        "app/src-tauri/Cargo.toml",
        "name = \"vkey-settings\"\nversion",
    ),
    ("app/ui/Cargo.toml", "name = \"vkey-ui\"\nversion"),
    ("app/src-tauri/tauri.conf.json", "\"version\""),
    ("Casks/vkey.rb", "version"),
];

/// Every `Cargo.toml` of the repository, with its text.
fn manifests(root: &Path) -> Result<Vec<(String, String)>, String> {
    let mut found = Vec::new();
    for folder in ["crates", "platforms", "app"] {
        for entry in fs::read_dir(root.join(folder)).map_err(|e| e.to_string())? {
            let name = entry.map_err(|e| e.to_string())?.file_name();
            let file = format!("{folder}/{}/Cargo.toml", name.to_string_lossy());
            if let Ok(text) = fs::read_to_string(root.join(&file)) {
                found.push((file, text));
            }
        }
    }
    Ok(found)
}

const INTERNAL_VERSION: &str = "version = \"";

fn is_internal_dependency(line: &str) -> bool {
    line.contains("path = \"") && line.contains(INTERNAL_VERSION)
}

fn internal_versions(manifest: &str) -> impl Iterator<Item = &str> {
    manifest
        .lines()
        .filter(|line| is_internal_dependency(line))
        .filter_map(|line| version_after(line, INTERNAL_VERSION))
}

/// Set the version in every file that [`check_versions`] reads, and in the lock files.
fn bump_version(root: &Path, version: Option<&String>) -> Result<(), String> {
    let version = version.ok_or("usage: cargo xtask bump-version <X.Y.Z>")?;
    let numbers = version.split(['-', '+']).next().unwrap_or_default();
    if version_after(version, "") != Some(version)
        || numbers.split('.').count() != 3
        || !numbers.split('.').all(|part| part.parse::<u32>().is_ok())
    {
        return Err(format!("{version} is no version like 1.2.3 or 1.2.3-rc.1"));
    }
    for (file, marker) in VERSION_FILES {
        let path = root.join(file);
        let text = fs::read_to_string(&path).map_err(|e| format!("cannot read {file}: {e}"))?;
        let updated = with_version(&text, marker, version)
            .ok_or_else(|| format!("no version found in {file}"))?;
        fs::write(&path, updated).map_err(|e| e.to_string())?;
    }
    for (file, text) in manifests(root)? {
        let updated: String = text
            .split_inclusive('\n')
            .map(|line| {
                is_internal_dependency(line)
                    .then(|| with_version(line, INTERNAL_VERSION, version))
                    .flatten()
                    .unwrap_or_else(|| line.to_string())
            })
            .collect();
        fs::write(root.join(file), updated).map_err(|e| e.to_string())?;
    }
    for manifest in MANIFESTS {
        let mut update = Command::new("cargo");
        update
            .current_dir(root)
            .args(["update", "--workspace", "--manifest-path", manifest]);
        if is_offline() {
            update.arg("--offline");
        }
        run(&mut update)?;
    }
    println!("Every file has version {version} now. Continue with CHANGELOG.md.");
    Ok(())
}

/// `text` with the version after `marker` replaced.
fn with_version(text: &str, marker: &str, version: &str) -> Option<String> {
    let from = text.find(marker)?;
    let old = version_after(text, marker)?;
    let at = from + text[from..].find(old)?;
    Some(format!(
        "{}{version}{}",
        &text[..at],
        &text[at + old.len()..]
    ))
}

/// Fail when a file disagrees with the workspace version, or with the release tag in CI.
fn check_versions(root: &Path) -> Result<(), String> {
    let expected = env!("CARGO_PKG_VERSION");
    let mut wrong = Vec::new();
    for (file, marker) in VERSION_FILES {
        let text = fs::read_to_string(root.join(file))
            .map_err(|e| format!("cannot read {file}: {e}"))?
            .replace("\r\n", "\n");
        match version_after(&text, marker) {
            Some(v) if v == expected => {}
            found => wrong.push(format!("{file}: {}", found.unwrap_or("no version found"))),
        }
    }
    for (file, text) in manifests(root)? {
        for found in internal_versions(&text) {
            if found != expected {
                wrong.push(format!("{file}, a dependency: {found}"));
            }
        }
    }
    if env::var("GITHUB_REF_TYPE").as_deref() == Ok("tag") {
        let tag = env::var("GITHUB_REF_NAME").unwrap_or_default();
        if tag != format!("v{expected}") {
            wrong.push(format!("git tag: {tag}"));
        }
    }
    if wrong.is_empty() {
        println!("Version {expected} is consistent in all files.");
        Ok(())
    } else {
        Err(format!(
            "expected version {expected} everywhere, but found:\n  {}",
            wrong.join("\n  ")
        ))
    }
}

/// Put the checksum of the published `.dmg` into the Homebrew cask. The version is not touched: it
/// is changed when a release is prepared, so a cask with another one belongs to another release.
fn update_cask(root: &Path, sums: Option<&String>) -> Result<(), String> {
    let sums = sums.ok_or("usage: cargo xtask update-cask <SHA256SUMS>")?;
    let sums = fs::read_to_string(sums).map_err(|e| format!("cannot read {sums}: {e}"))?;
    check_versions(root)?;
    let path = root.join("Casks/vkey.rb");
    let cask = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let updated = cask_with_checksum(&cask, &sums, env!("CARGO_PKG_VERSION"))?;
    fs::write(&path, updated).map_err(|e| e.to_string())
}

fn cask_with_checksum(cask: &str, sums: &str, version: &str) -> Result<String, String> {
    let dmg = format!("VKey-{version}-macos-universal.dmg");
    let checksum = sums
        .lines()
        .filter_map(|line| line.split_once(char::is_whitespace))
        // `sha256sum` marks files read in binary mode with an asterisk.
        .find(|(_, name)| name.trim_start().trim_start_matches('*') == dmg)
        .map(|(checksum, _)| checksum)
        .ok_or_else(|| format!("no checksum for {dmg}"))?;
    if checksum.len() != 64 || !checksum.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("not a SHA-256 checksum: {checksum}"));
    }
    let marker = "sha256 \"";
    let start = cask.find(marker).ok_or("no sha256 in the cask")? + marker.len();
    let end = start
        + cask[start..]
            .find('"')
            .ok_or("no end of sha256 in the cask")?;
    Ok(format!("{}{checksum}{}", &cask[..start], &cask[end..]))
}

const NETWORK_LIBRARIES: [&str; 5] = ["libcurl", "libssl", "libcrypto", "libgnutls", "libnss3"];
const NAME_RESOLUTION: [&str; 3] = ["getaddrinfo", "gethostbyname", "res_query"];

/// Zero-egress audit for a Linux input method file: it must not reference any of `forbidden`.
fn verify_zero_egress_elf(binary: &Path, forbidden: &[&str]) -> Result<(), String> {
    let out = Command::new("readelf")
        .args(["-W", "--dynamic", "--dyn-syms"])
        .arg(binary)
        .output()
        .map_err(|e| format!("failed to run readelf: {e}"))?;
    if !out.status.success() {
        return Err(format!("readelf failed on {}", binary.display()));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    if let Some(found) = forbidden.iter().find(|name| text.contains(**name)) {
        return Err(format!(
            "Zero-egress violation: {} references `{found}`",
            binary.display()
        ));
    }
    println!("Zero-egress audit passed: {}", binary.display());
    Ok(())
}

fn delayed_libraries<Pe: object::read::pe::ImageNtHeaders>(
    file: &object::read::pe::PeFile<'_, Pe>,
) -> object::Result<Vec<String>> {
    let table = file
        .data_directories()
        .delay_load_import_table(file.data(), &file.section_table())?;
    let mut names = Vec::new();
    if let Some(table) = table {
        let mut descriptors = table.descriptors()?;
        while let Some(descriptor) = descriptors.next()? {
            let name = table.name(descriptor.dll_name_rva.get(object::LittleEndian))?;
            names.push(String::from_utf8_lossy(name).into_owned());
        }
    }
    Ok(names)
}

/// Zero-egress audit for the Windows text service: it must not import a networking library.
fn verify_zero_egress_pe(binary: &Path) -> Result<(), String> {
    use object::Object;

    let data = fs::read(binary).map_err(|e| format!("cannot read {}: {e}", binary.display()))?;
    let cannot_parse = |e: object::Error| format!("cannot parse {}: {e}", binary.display());
    let file = object::File::parse(&*data).map_err(cannot_parse)?;
    let mut libraries: Vec<String> = Vec::new();
    for import in file.imports().map_err(cannot_parse)? {
        let import = import.map_err(cannot_parse)?;
        libraries.push(String::from_utf8_lossy(import.library()).into_owned());
    }
    // Libraries that are loaded at the first call are listed separately.
    let delayed = match &file {
        object::File::Pe32(pe) => delayed_libraries(pe),
        object::File::Pe64(pe) => delayed_libraries(pe),
        _ => return Err(format!("{} is no Windows DLL", binary.display())),
    };
    libraries.extend(delayed.map_err(cannot_parse)?);
    for library in libraries {
        let library = library.to_ascii_lowercase();
        if matches!(
            library.as_str(),
            "ws2_32.dll"
                | "wsock32.dll"
                | "winhttp.dll"
                | "wininet.dll"
                | "urlmon.dll"
                | "dnsapi.dll"
                | "httpapi.dll"
                | "iphlpapi.dll"
                | "webio.dll"
        ) {
            return Err(format!(
                "Zero-egress violation: {} imports `{library}`",
                binary.display()
            ));
        }
    }
    println!("Zero-egress audit passed: {}", binary.display());
    Ok(())
}

const USAGE: &str = "\
Usage: cargo xtask <check|check-versions|update-cask|build-ime|install-ime|build-app|install-all|reinstall|uninstall|build-dmg|build-linux|build-windows|check-cross|verify|bench|doubles|explain|bump-version> [--release] [--purge] [--fast]
Optional: VKEY_SIGN_IDENTITY=\"Your Cert\" (defaults to free ad-hoc '-') | VKEY_OFFLINE=1";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if let Some(unknown) = args.iter().find(|a| {
        a.starts_with('-') && !["--release", "--purge", "--fast", "--help"].contains(&a.as_str())
    }) {
        eprintln!("xtask error: unknown option {unknown}\n{USAGE}");
        return ExitCode::FAILURE;
    }
    let release = args.iter().any(|a| a == "--release");
    let fast = args.iter().any(|a| a == "--fast");
    let purge = args.iter().any(|a| a == "--purge");
    let cmd = args.first().map(String::as_str).unwrap_or("help");
    let root = workspace_root();

    let res = match cmd {
        "build-ime" => build_ime(&root, release).map(|_| ()),
        "install-ime" => install_ime(&root, release),
        "build-app" => build_app(&root, release).map(|_| ()),
        "install-all" => install_all(&root, release),
        "reinstall" => uninstall(purge).and_then(|()| install_all(&root, release)),
        "uninstall" => uninstall(purge),
        "build-dmg" => build_dmg(&root, release).map(|_| ()),
        "build-linux" => build_linux(&root, release).map(|_| ()),
        "build-windows" => build_windows(&root, release).map(|_| ()),
        "check-cross" => check_cross(&root),
        "verify" => verify_all(&root, release),
        "bench" => run_bench(&root),
        "doubles" => run_engine_example(&root, "doubles", &[]),
        "explain" => run_engine_example(&root, "explain", &args[1..]),
        "check" => check(&root, fast),
        "bump-version" => bump_version(&root, args.get(1)),
        "check-versions" => check_versions(&root),
        "update-cask" => update_cask(&root, args.get(1)),
        "help" | "--help" => {
            println!("{USAGE}");
            Ok(())
        }
        other => Err(format!("unknown command {other}\n{USAGE}")),
    };

    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xtask error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_variant_of_a_network_function_is_found() {
        for symbol in [
            "_connect",
            "_connect$NOCANCEL",
            "_connect$UNIX2003",
            "_sendto",
            "_getaddrinfo",
            "_nw_connection_create",
            "_OBJC_CLASS_$_NSURLSession",
        ] {
            assert!(is_network_symbol(symbol), "{symbol}");
        }
        for symbol in [
            "_write",
            "_CFRunLoopRun",
            "_dispatch_async",
            "_OBJC_CLASS_$_NSPanel",
        ] {
            assert!(!is_network_symbol(symbol), "{symbol}");
        }
    }

    #[test]
    fn a_version_is_replaced_only_after_its_marker() {
        let text = "a = \"1.0.0\"\nversion = \"1.0.0\"\nb = \"1.0.0\"\n";
        assert_eq!(
            with_version(text, "version", "1.1.0-rc.1").as_deref(),
            Some("a = \"1.0.0\"\nversion = \"1.1.0-rc.1\"\nb = \"1.0.0\"\n")
        );
        let line = "x = { path = \"../x2\", version = \"1.0.0\" }";
        assert!(is_internal_dependency(line));
        assert_eq!(internal_versions(line).collect::<Vec<_>>(), ["1.0.0"]);
    }

    #[test]
    fn the_cask_gets_the_checksum_of_its_own_version() {
        let cask = "version \"1.2.3\"\n  sha256 \"old\"\n\n  url \"x\"\n";
        let sum = "0123456789abcdef".repeat(4);
        for separator in ["  ", " *"] {
            let sums = format!(
                "{}  VKey-1.2.2-macos-universal.dmg\n{sum}{separator}VKey-1.2.3-macos-universal.dmg\n",
                "f".repeat(64)
            );
            assert_eq!(
                cask_with_checksum(cask, &sums, "1.2.3"),
                Ok(cask.replace("old", &sum))
            );
            assert!(cask_with_checksum(cask, &sums, "1.2.4").is_err());
        }
        let short = "abc  VKey-1.2.3-macos-universal.dmg";
        assert!(cask_with_checksum(cask, short, "1.2.3").is_err());
    }
}
