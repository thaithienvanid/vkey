# Operations

The procedures for releasing, deploying and supporting VKey. Changing the code is in [CONTRIBUTING.md](../CONTRIBUTING.md#develop-and-merge). "The maintainer" is whoever has write access to the repository.

## From a commit to a user

```mermaid
flowchart LR
    pr["Pull request<br/>CI on 3 systems"] --> main["main"]
    main -- "tag vX.Y.Z" --> build["Release workflow<br/>build on 3 systems"]
    build --> publish["Packages, checksums,<br/>SBOM, attestations"]
    publish --> gh["GitHub release"]
    gh -- "pull request" --> brew["Homebrew cask"]
```

**Not automated:** version numbers, the changelog, the manual checklist, merging the change to the Homebrew cask, notarisation, signing in CI, Linux package repositories, and monitoring. VKey has no servers and no telemetry, so problems become known only through reports.

## Release

*Before:* the [entry criteria](test-plan.md#entry-and-exit-criteria) are met.

1. Set the new version in every file with `cargo xtask bump-version <X.Y.Z>`. `cargo xtask check-versions` names the files that disagree.
2. In `CHANGELOG.md`, move the *Unreleased* entries under the new version and date.
3. On the release branch, run the *Release* workflow by hand (Actions → Release → Run workflow). It builds every package without publishing or attesting anything.
4. Go through the [release checklist](test-plan.md#release-checklist) with those packages.
5. Merge, then tag the merge commit:

   ```sh
   git tag vX.Y.Z
   git push origin vX.Y.Z
   ```

6. Wait for the workflow to publish the release, and edit the generated notes. If GitHub had no runner for a job, choose *Re-run failed jobs*; nothing is published until every package is built.
7. [Update the Homebrew cask](#update-the-homebrew-cask) at once. Until then, `brew` refuses the download, because the cask has the new version and the old checksum.

A tag with a hyphen, such as `v1.2.0-rc.1`, is published as a pre-release, which update checks and the cask ignore.

*Verify:* the release has the `.dmg`, `-setup.exe`, `.tar.gz` and `.deb` for both `x86_64`/`amd64` and `aarch64`/`arm64`, `VKey-sbom.cdx.json` and `SHA256SUMS`, and a downloaded package passes [these checks](security.md#check-a-download). *Roll back:* see below.

## Update the Homebrew cask

*Before:* the release is published.

The release workflow opens a pull request with the checksum of the published `.dmg`, after checking the file against `SHA256SUMS`. It leaves the cask alone for a pre-release, and when `main` already has another version.

1. In the pull request, choose *Approve workflows to run*, because GitHub does not start CI by itself for a pull request made by a workflow. Merge it when CI passes.

This needs *Allow GitHub Actions to create and approve pull requests* (Settings → Actions → General), which is off in a new repository. Without it the last job fails after pushing the branch `release/cask-vX.Y.Z`; open the pull request from that branch yourself. To do everything by hand:

1. Download the published files and compare them:

   ```sh
   gh release download vX.Y.Z --pattern SHA256SUMS --pattern '*.dmg'
   shasum -a 256 --check --ignore-missing SHA256SUMS
   ```

2. Run `cargo xtask update-cask SHA256SUMS`, open a pull request and merge it.

*Verify*, on a Mac with the previous version:

```sh
brew update
brew upgrade --cask vkey
```

Typing must still work afterwards. *Roll back:* revert the change to the cask.

## Roll back a release

*When:* a published release has a severity 1 or 2 defect or a security problem.

1. On GitHub, edit the release, mark it as a pre-release and say why in the notes. Update checks and the *Latest* link then use the previous full release.
2. Revert `version` and `sha256` in `Casks/vkey.rb` to the previous release. `check-versions` compares the cask with the workspace, so it reports a mismatch until the fixed version is prepared.
3. Fix the defect and release a higher patch version. People who already installed the bad version are offered only a higher one.
4. If the problem is a security problem, publish an advisory as well.

Do not move or reuse a tag: checksums and attestations refer to it.

*Verify:* the *Latest* link opens the intended release. A user can go back sooner by installing the previous package; the settings app then offers to replace the engine.

## Handle a typing bug report

1. Make sure that the report names the app, system, VKey version, method, the keys typed and the text that appeared. Remind the reporter not to include private text.
2. Try the same keys in *Try it* in the settings app. A wrong result there is an engine fault.
3. For an engine fault, add the keys and the expected text to [`tests/golden`](../tests/golden/README.md), see the test fail, then fix it.
4. If only one app is affected, try the other insertion strategy under **Apps**. If the app or system causes it, add it to [known limitations](platforms.md#known-limitations). Do not add a workaround for one app to the code.
5. Set the [severity](test-plan.md#defect-severity), and release a fix at once for severity 1.

*Verify:* the reporter, or someone with the same app, confirms the fix.

## Handle a security report

*Before:* private vulnerability reporting is turned on in the repository settings (Security → Advisories).

1. Acknowledge the report in the private advisory within 72 hours.
2. Reproduce it and decide on the severity and the affected versions. Keep the discussion in the advisory.
3. Prepare the fix in the advisory's private fork. CI does not run there, so run the checks locally.
4. [Release](#release) the fix. If users are at risk now, first [roll back](#roll-back-a-release) the affected release.
5. Publish the advisory, credit the reporter if they agree, and request a CVE if others need to track it.
6. Write down the cause and what would have caught it, and add a test.

*Verify:* the fixed release is the latest one, and the advisory names it.

## Deploy in an organisation

*Before:* the package has been [checked](security.md#check-a-download) and tried on one machine.

### Policy

All keys are optional.

| macOS and Windows | Linux | Effect |
| --- | --- | --- |
| `LockedMethod` | `locked_method` | Forces an input method: `telex`, `simple_telex`, `vni` or the ID of a custom one |
| `DisableUpdateCheck` | `disable_update_check` | Turns off update checks |
| `ExcludedApps` | `excluded_apps` | Turns VKey off in these apps; `*` is allowed at the start or end |

- **macOS.** Deploy a configuration profile for the preference domain `dev.vkey.app`; macOS writes the file.
- **Windows.** Set values in `HKLM\Software\Policies\VKey`, for example with Group Policy: `LockedMethod` as `REG_SZ`, `DisableUpdateCheck` as `REG_DWORD`, `ExcludedApps` as `REG_MULTI_SZ`. Only administrators can write there.
- **Linux.** Write `/etc/vkey/policy.toml`, owned by root:

  ```toml
  locked_method = "telex"
  disable_update_check = true
  excluded_apps = ["keepassxc", "citrix-*"]
  ```

A key that VKey does not know, or a value of the wrong kind, is reported in the settings app and does not affect the other keys. As it may be a misspelt one, a restriction that disappears in the same edit stays until the mistake is repaired ([details](tech-spec.md#configuration)). Entries of a property list that hold a dictionary are ignored, because no key of VKey does.

macOS and Linux apply a changed policy from the next word. Windows reads it when an app starts and when a VKey setting changes, so sign out and in again to apply it everywhere.

### Installation

**macOS.** Copy `VKey.app` to `/Applications`, then as root:

```sh
ditto "/Applications/VKey.app/Contents/Resources/vkey-ime.app" "/Library/Input Methods/vkey-ime.app"
chown -R root:wheel "/Library/Input Methods/vkey-ime.app"
"/Library/Input Methods/vkey-ime.app/Contents/MacOS/vkey-ime" --register-input-source
```

The last command lets people add VKey without logging in again. Opening the settings app once does the same for the current user.

**Windows.** From an elevated prompt:

```bat
VKey-X.Y.Z-windows-x86_64-setup.exe /S
```

**Linux.** `apt install ./vkey_X.Y.Z_amd64.deb` (`arm64` on ARM), or extract the `.tar.gz` at the root of the file system.

Each user then adds VKey to their input sources once, or clicks the button in the settings app.

*Verify:* the settings app shows VKey as installed and the policy settings as locked.

*Roll back:*

| System | Remove |
| --- | --- |
| macOS | `rm -rf "/Library/Input Methods/vkey-ime.app" "/Applications/VKey.app"` as root |
| Windows | `"%ProgramFiles%\VKey\uninstall.exe" /S`, elevated |
| Linux | `apt remove vkey`; after a `.tar.gz`, delete the files listed by `tar -tzf` |

Personal settings stay in place.

## Update dependencies

Dependabot opens weekly pull requests for GitHub Actions and the three Cargo workspaces. Minor and patch updates are grouped; major updates come separately.

1. Read the changelog of each major update.
2. Check that CI passes, including `cargo deny check`. The settings app has its own rules in `app/deny.toml`, which allow a network client.
3. For Tauri or Leptos, also run the [settings app tests](test-plan.md#automated-tests) and open the real app.
4. Merge. For a security fix in a shipped component, release a patch version.

*Verify:* CI passes on `main`. *Roll back:* revert the pull request.

## Introduce or rotate signing certificates

No certificates are in use today: macOS builds are signed ad hoc and Windows builds are not signed ([why](decisions.md#sign-ad-hoc-until-certificates-exist)).

**macOS**

1. Create a *Developer ID Application* certificate in a paid Apple Developer account. Store the key and its password as GitHub secrets, never in the repository.
2. Add a step to `release.yml` that imports the certificate into a temporary keychain. This step does not exist yet. Setting `VKEY_SIGN_IDENTITY` without it makes the build fail.
3. Set the secret `VKEY_SIGN_IDENTITY` to the name of the certificate. The build then uses the hardened runtime and a timestamp.
4. Add notarisation of the `.dmg` (`xcrun notarytool submit --wait`, then `xcrun stapler staple`). This does not exist yet either.
5. Remove the step in `Casks/vkey.rb` that clears the quarantine mark.

*Verify:* `spctl --assess --type execute --verbose VKey.app` accepts the app on a Mac that has never seen it.

**Windows**

1. Obtain a code-signing certificate or a signing service.
2. Sign the two engine files in `target/windows-engine` before the installer is built, and let Tauri sign the settings app, the uninstaller and the installer with its `signCommand` option. Neither exists yet.

*Verify:* `signtool verify /pa` accepts the installer and every installed file.

**Rotate:** add the new certificate, release with it, then delete the old secret. Revoke the old certificate only if its key was exposed, because revoking can also stop software that was already signed. *Roll back:* restore the previous secret.
