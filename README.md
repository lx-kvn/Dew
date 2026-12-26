<div align="center">

<img src="docs/images/dew-icon.png" alt="" width="112">

<h1>Dew</h1>

Package any Windows app into an installer that people simply drag to install.

[![Latest release](https://img.shields.io/github/v/release/lx-kvn/Dew?include_prereleases&label=release&color=1b9cc9)](https://github.com/lx-kvn/Dew/releases)
[![Test status](https://img.shields.io/github/actions/workflow/status/lx-kvn/Dew/ci.yml?branch=main&label=tests)](https://github.com/lx-kvn/Dew/actions/workflows/ci.yml)
[![Platform: Windows 11](https://img.shields.io/badge/platform-Windows%2011-1b9cc9)](#get-started)
[![MIT License](https://img.shields.io/badge/license-MIT-1b9cc9)](LICENSE)

[Download](https://github.com/lx-kvn/Dew/releases) • [Get started](#get-started) • [Command line](#command-line) • [Known limitations](#known-limitations)

**English** | [繁體中文](README.zh-TW.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/install-en-dark.webp">
  <img src="docs/images/install-en-light.webp" alt="Dragging the My App icon into the install folder, followed by a progress bar and a message that the app was installed" width="680">
</picture>

</div>

Dew packages a Windows app into a single setup file. To install the app, people drag its icon into a folder, the way they would with a macOS disk image.

> [!NOTE]
> Dew 0.1.0 is an early version. Try it with a test app before you use it for a release.

## Features

**For people installing your app**

- Drag to install, drag to the Recycle Bin to uninstall. Both also work from the keyboard.
- By default, the app is installed for the current user only, so no administrator permission is needed.
- If an installation fails or is canceled, the changes made so far are rolled back.
- Updating replaces only the files that changed. Files that the person edited are kept.
- If the app is running during an update or uninstall, Dew offers to close it.
- The installer follows the Windows display language: English, Traditional Chinese, Simplified Chinese, or Japanese. It also follows light and dark mode.

**For you**

- Make installers in the Dew app or from the command line.
- Install for the current user or for all users, and choose whether people can change this.
- Add a command-line tool in your app to PATH.
- Optionally create a desktop shortcut.
- Use the icon in your app or your own PNG, with optional rounded corners.
- Dew adds about 1.5 MB to your app. The installer has no runtime to download.

<table>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/images/packager-en-dark.png">
        <img src="docs/images/packager-en-light.png" alt="The Dew app with the name, version, publisher, app ID, and main program filled in">
      </picture>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/images/uninstall-en-dark.png">
        <img src="docs/images/uninstall-en-light.png" alt="Dragging the My App icon to the Recycle Bin to uninstall it">
      </picture>
    </td>
  </tr>
  <tr>
    <td align="center">Making an installer</td>
    <td align="center">Uninstalling an app</td>
  </tr>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/images/icon-original-en-dark.png">
        <img src="docs/images/icon-original-en-light.png" alt="The installer showing a square icon that is larger than the folder next to it">
      </picture>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/images/icon-rounded-en-dark.png">
        <img src="docs/images/icon-rounded-en-light.png" alt="The same installer showing the icon with rounded corners and a margin around it">
      </picture>
    </td>
  </tr>
  <tr>
    <td align="center">Original icon</td>
    <td align="center">With rounded corners</td>
  </tr>
</table>

## Get started

1. Download the setup file from [Releases](https://github.com/lx-kvn/Dew/releases) and install Dew. If you prefer not to install it, download and extract the ZIP file.
2. Open Dew, then drag in the folder that contains your app.
3. Enter an app ID such as `com.example.myapp`, check the other details, and select **Create Installer**.

The folder must contain an app that is ready to run, such as a built `.exe` and the files it needs. Dew does not compile source code.

> [!WARNING]
> Dew packages every file in the folder and cannot exclude individual files. Remove keys, passwords, and test data before you make an installer.

Dew needs 64-bit Windows. It has been tested on Windows 11. It has not been tested on Windows 10.

> [!IMPORTANT]
> Dew and the installers it makes are not digitally signed, so Windows might show a security warning when they are opened. Dew does not sign installers for you.

The files on the Releases page are built by GitHub Actions. To check that a file was built from this repository, use the [GitHub CLI](https://cli.github.com):

```powershell
gh attestation verify Dew-0.1.0-setup.exe -R lx-kvn/Dew
```

### Release a new version

Make another installer with the same app ID and a new version. When people run the new installer, it updates the installed app.

Apps do not update automatically. Dew and the installers it makes never connect to the internet.

## What an installer changes

| Item | Current user | All users |
|---|---|---|
| App files | `%LOCALAPPDATA%\Programs` | `%ProgramFiles%` |
| Uninstaller and installation record | `%LOCALAPPDATA%\Installer Cache` | `%ProgramFiles%\Common Files\Installer Cache` |
| Start menu shortcut | The user's Start menu | The Start menu for all users |
| Desktop shortcut, if you turn it on | The user's desktop | The public desktop |

The installer also adds the app to **Installed apps** in Windows Settings. If you choose a command-line tool, its folder is added to PATH.

Uninstalling removes these items and keeps the following files:

- Files that were modified after installation.
- Files that the person or the app added to the installation folder.
- Data that the app stores elsewhere, such as settings in `%APPDATA%`.

## Command line

If you installed Dew, open a new terminal and run `dew`. In the ZIP file, the command-line tool is `bin\dew.exe`. Add the `bin` folder to PATH to run it as `dew`.

Create a configuration file once:

```powershell
dew init .\MyApp -o myapp.dew.json --id com.example.myapp --name "My App"
```

Then build an installer for each version:

```powershell
dew build myapp.dew.json --version 1.0.0
```

This creates `My App-1.0.0-setup.exe` next to the configuration file.

Keep the configuration file with your source code, and use the same app ID for every version. If the ID changes, Dew treats the new version as a different app. Run `dew --help` to see all options.

## Known limitations

- Dew cannot install dependencies such as the Visual C++ or .NET runtimes.
- Dew cannot set up file associations, services, or scheduled tasks.
- Installers have no silent mode.
- Signing an installer with your own certificate has not been tested. The uninstaller stays unsigned even if you sign the installer.
- Closing apps built with Electron during an update has not been tested.
- When you uninstall an app that was installed for the current user, a copy of the uninstaller stays in the temporary folder. It is removed the next time any installer or uninstaller made with Dew runs.

Features under consideration are listed in [Issues](https://github.com/lx-kvn/Dew/labels/enhancement).

## Report a problem or suggest a feature

Report problems in [Issues](https://github.com/lx-kvn/Dew/issues). Include your Windows version, Dew version, and the steps to reproduce the problem. You can also suggest features there.

## Build from source

You need Rust 1.93 or later, the Visual Studio C++ build tools, and PowerShell 7.

```powershell
pwsh -File scripts/dist.ps1 -Out dist
```

`Dew.exe` and `bin\dew.exe` are placed in the `dist` folder. Run the tests with:

```powershell
cargo test --locked --workspace --exclude stub
```

```powershell
cargo test --locked -p stub -- --test-threads=1
```

Design decisions are in [docs/adr](docs/adr), and the roadmap is in [docs/roadmap.md](docs/roadmap.md). These documents are written in Traditional Chinese.

## License

Dew is available under the [MIT License](LICENSE). You choose the license for the apps you package with it.

Every installer includes a small program from Dew. That program already carries the Dew license and the [third-party notices](THIRD-PARTY-LICENSES.txt), so you do not need to add them yourself.
