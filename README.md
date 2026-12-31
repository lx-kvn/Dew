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
> Dew 0.2.0 is an early version. Try it with a test app before you use it for a release.

## Features

**For people installing your app**

- Drag to install, drag to the Recycle Bin to uninstall. Both also work from the keyboard.
- By default, the app is installed for the current user only, so no administrator permission is needed.
- The first time people install your app, they can choose a different folder.
- If an installation fails or is canceled, the changes made so far are rolled back.
- Updating replaces only the files that changed. Files that the person edited are kept.
- After uninstalling, people can move the files they edited to the Recycle Bin.
- If the app is running during an update or uninstall, Dew offers to close it.
- The installer follows the Windows display language: English, Traditional Chinese, Simplified Chinese, or Japanese. It also follows light and dark mode.

**For you**

- Make installers in the Dew app or from the command line.
- Install for the current user or for all users, and choose whether people can change this.
- Add a command-line tool in your app to PATH.
- Set the file types your app can open. If another app already opens a type, that does not change.
- Create a desktop shortcut. People can clear the check box after the installation to remove it.
- Install and uninstall silently from a script or a deployment tool.
- Use the icon in your app or your own PNG, with optional rounded corners.
- Add a background image, choose the shape of the window, and replace the arrow. The uninstaller can use the same background, a different one, or none.
- Update Dew from **Settings**. Dew installs an update only after it verifies the signature.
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
        <source media="(prefers-color-scheme: dark)" srcset="docs/images/packager-background-en-dark.png">
        <img src="docs/images/packager-background-en-light.png" alt="The Installer tab in Dew, with a background image selected and a preview of the installer">
      </picture>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/images/background-en-dark.png">
        <img src="docs/images/background-en-light.png" alt="The installer for My App with a background image of misty mountains and a lake">
      </picture>
    </td>
  </tr>
  <tr>
    <td align="center">Add a background image</td>
    <td align="center">Installer with a background image</td>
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
gh attestation verify Dew-0.2.0-setup.exe -R lx-kvn/Dew
```

### Release a new version

Make another installer with the same app ID and a new version. When people run the new installer, it updates the installed app.

Open the `.dew.json` configuration file from the previous version, and click **Change** to choose the folder of the new version. Dew keeps your other settings.

Apps do not update automatically. The installers that Dew makes never connect to the internet.

The Dew app connects to the internet only to check for and download new versions of Dew. It gets them from GitHub and sends no information about you or your apps. The automatic check is off by default. You can turn it on or check manually in **Settings**. Dew downloads an update only when you click the update button. If you use the ZIP file, Dew opens the download page instead.

## What an installer changes

| Item | Current user | All users |
|---|---|---|
| App files | `%LOCALAPPDATA%\Programs` | `%ProgramFiles%` |
| Uninstaller and installation record | `%LOCALAPPDATA%\Installer Cache` | `%ProgramFiles%\Common Files\Installer Cache` |
| Start menu shortcut | The user's Start menu | The Start menu for all users |
| Desktop shortcut, unless you turn it off | The user's desktop | The public desktop |

The installer also adds the app to **Installed apps** in Windows Settings. If you choose a command-line tool, its folder is added to PATH.

If you set file types, the installer registers the app for them. If no other app opens a type, double-clicking a file starts your app. If another app already does, the default app does not change, and people can choose your app with **Open with**.

Uninstalling removes these items and keeps the following files:

- Files that were modified after installation.
- Files that the person or the app added to the installation folder.
- Data that the app stores elsewhere, such as settings in `%APPDATA%`.

When modified files are kept, the last page of the uninstaller lists them and offers to move them to the Recycle Bin. Files that the person or the app added are never moved. Files that don't fit in the Recycle Bin stay where they are.

## Silent installation

To install without any windows, for example from a script or a deployment tool, run the setup file with `/quiet`:

```powershell
& ".\My App-1.0.0-setup.exe" /quiet | Out-Null; $LASTEXITCODE
```

PowerShell does not wait for the setup file by itself. `| Out-Null` makes it wait, and `$LASTEXITCODE` then shows the exit code.

| Option | Description |
|---|---|
| `/quiet` | Required. Shows no windows |
| `/currentuser` | Installs for the current user |
| `/allusers` | Installs for all users. Run it as an administrator |
| `"/dir=D:\Apps\My App"` | Installs in this folder. The first installation only |
| `/closeapps` | Asks the app to close if it is running, and waits up to 10 seconds |
| `/forcecloseapps` | Same as `/closeapps`, but ends the app if it does not close. Unsaved changes are lost |
| `/allowdowngrade` | Allows an older version to replace a newer one |

If you do not choose a scope, an installed app keeps its scope, and a new app uses the scope you set when you made the installer.

With `/allusers`, Dew creates any missing folders in the path so that only administrators can change them. If a folder in the path already exists and standard users can change it, the installer stops.

If your deployment tool runs the installer as the `SYSTEM` account, use `/allusers`. In that case, `/closeapps` can't close an app that a user is running, so use `/forcecloseapps` instead.

To uninstall without any windows, run the command in the `QuietUninstallString` value of the app's uninstall entry in the registry. It also accepts `/closeapps` and `/forcecloseapps`.

| Exit code | Meaning |
|---|---|
| 0 | Completed |
| 1 | Failed. All changes were rolled back |
| 2 | An option is not valid, or the program could not start |
| 10 | Administrator rights are required |
| 11 | The app is running, or its files are in use |
| 12 | A newer version is installed |
| 13 | The installation folder is already in use |
| 14 | The folder in `/dir` cannot be used |
| 15 | The app cannot be installed in this scope |
| 16 | The app is installed, but its installation record cannot be read |
| 20 | Not completed. Some changes remain. Run it again to finish |

More codes might be added later, so treat any other nonzero code as a failure.

Each run replaces a log file in `Installer Cache\_logs`, in the location shown in the table above. The log file stays after the app is uninstalled.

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

Keep the configuration file with your source code, and use the same app ID for every version. If the ID changes, Dew treats the new version as a different app.

To set the file types your app can open, add `--file-type` to `dew init`, for example `--file-type ".myapp=My App Document"`. The name after the equals sign is optional. Repeat the option for each type.

To use a background image, add `--background` with a PNG or JPEG file:

```powershell
dew init .\MyApp -o myapp.dew.json --id com.example.myapp --background background.jpg
```

Dew picks the window shape that is closest to the image: 10:7, 16:9, 4:3, 1:1, or 3:4. To choose it yourself, add `--aspect`. The bottom of the window always has a plain area for the folder and progress, so keep the important part of the image near the top. To make the image sharp on displays with scaling, use one that is at least 1440 pixels wide, or 960 pixels wide for 3:4.

Run `dew --help` to see all options.

## Known limitations

- Dew cannot install dependencies such as the Visual C++ or .NET runtimes.
- Dew cannot set up services or scheduled tasks.
- File types always use the icon of the main program, and the command that opens a file cannot be customized.
- Apps installed with an installer made by Dew 0.1.0 cannot be uninstalled silently until they are updated with an installer made by Dew 0.2.0 or later.
- Signing an installer with your own certificate has not been tested. The uninstaller stays unsigned even if you sign the installer.
- Closing apps built with Electron during an update has not been tested.
- When you uninstall an app that was installed for the current user, a copy of the uninstaller stays in the temporary folder. If you uninstall silently, the copy stays in `Installer Cache` instead. It is removed the next time any installer or uninstaller made with Dew runs.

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
