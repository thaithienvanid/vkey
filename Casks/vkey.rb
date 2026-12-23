cask "vkey" do
  version "0.1.0"
  sha256 "252a41952f1acbc0eb46dab288a5a8b2b9733f2fdc8c95402e532c12ff074379"

  url "https://github.com/thaithienvanid/vkey/releases/download/v#{version}/VKey-#{version}-macos-universal.dmg"
  name "VKey"
  desc "Vietnamese input method"
  homepage "https://github.com/thaithienvanid/vkey"

  depends_on macos: ">= :sonoma"

  app "VKey.app"

  postflight do
    # Remove download quarantine for free ad-hoc / self-signed releases.
    system_command "/usr/bin/xattr",
                   args: ["-cr", "#{appdir}/VKey.app"],
                   sudo: false

    # `brew upgrade` runs the uninstall stanza of the old version, which removes the engine.
    # Put the matching engine back, or macOS silently falls back to the ABC layout.
    ime = "/Library/Input Methods/vkey-ime.app"
    system_command "/usr/bin/ditto",
                   args: ["#{appdir}/VKey.app/Contents/Resources/vkey-ime.app", ime],
                   sudo: true
    system_command "/usr/sbin/chown",
                   args: ["-R", "root:wheel", ime],
                   sudo: true
    # As root for the list that sandboxed apps read, then for the user, so that VKey can be added
    # without logging out first.
    [true, false].each do |as_root|
      system_command "#{ime}/Contents/MacOS/vkey-ime",
                     args:         ["--register-input-source"],
                     sudo:         as_root,
                     must_succeed: false
    end
    system_command "/usr/bin/killall",
                   args:         ["vkey-ime"],
                   must_succeed: false
  end

  uninstall quit: [
              "dev.vkey.app",
              "dev.vkey.inputmethod.vkey",
            ],
            delete: [
              "/Library/Input Methods/vkey-ime.app",
              "~/Library/Input Methods/vkey-ime.app",
            ]

  zap trash: [
    "~/Library/Application Support/vkey",
    "~/Library/Caches/dev.vkey.app",
    "~/Library/WebKit/dev.vkey.app",
    "~/Library/Preferences/dev.vkey.app.plist",
    "~/Library/Preferences/dev.vkey.inputmethod.vkey.plist",
  ]

  caveats <<~EOS
    Open VKey from Applications and follow the three steps. If VKey is not enabled by itself,
    add it in:
      System Settings → Keyboard → Input Sources → Edit… → "+" → Vietnamese

    If an app receives no keys from VKey after an upgrade, log out and back in once.
  EOS
end
