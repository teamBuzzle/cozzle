# Install cozzle: steps for a coding agent

You are a coding agent, and your user asked you to install cozzle, the desktop app from https://github.com/teamBuzzle/cozzle. Follow the steps in order. People who install by hand: see [Getting started](wiki/Getting-Started.md#1-install).

Talk to the user in their language. If you cannot tell it from their messages, use the system language.

## Rules

- Use only the files and commands on this page. All downloads come from `github.com/teamBuzzle/cozzle`, `api.github.com/repos/teamBuzzle/cozzle` and `raw.githubusercontent.com/teamBuzzle/cozzle`, over HTTPS.
- If a check fails, stop. Tell the user the exact message and that nothing was installed. Do not look for a way around it.
- Never turn off or weaken Gatekeeper, SmartScreen, antivirus or any other protection.
- Do not use `sudo` or an administrator shell. The one exception is the Linux system library in step 3, and only after the user agrees. The user types the password in their own terminal, never in the chat.
- Ask the user before you replace an installed cozzle.
- Never quit, restart or kill cozzle or `cozzle-cli`. You may be running inside it, and `cozzle-cli` keeps the user's terminals alive.
- Never delete or change cozzle's settings and data (step 5 lists the folders).

## 1. Check the system

| System | Supported | Check |
|---|---|---|
| macOS | 12 or later, Apple silicon or Intel | `sw_vers -productVersion` |
| Linux | x86_64 or aarch64, glibc 2.39 or later (such as Ubuntu 24.04, Debian 13, Fedora 44) | `uname -m`, `getconf GNU_LIBC_VERSION` |
| Windows | x86_64 (PowerShell prints `9`) | `(Get-CimInstance Win32_Processor).Architecture` |

Anything else, WSL included: stop. Tell the user which system you found and that cozzle has no tested release for it.

## 2. Look for an installed or running cozzle

Running, on macOS and Linux (`-a` matters: without it macOS hides the programs you run inside):

```sh
echo "${COZZLE_ADDR:-not inside cozzle}"; pgrep -ax 'cozzle|cozzle-cli'
```

Running, on Windows:

```powershell
"$env:COZZLE_ADDR"; Get-Process cozzle, cozzle-cli -ErrorAction SilentlyContinue
```

If `COZZLE_ADDR` is set or a process shows up, install nothing. Tell the user to click **Update Now** on cozzle's update card, or to choose **Check for Updates…** in cozzle. That update keeps their terminals running. Then stop.

Installed:

| System | Look at | Version |
|---|---|---|
| macOS | `/Applications/cozzle.app`, `~/Applications/cozzle.app`, `brew list --cask cozzle` | `defaults read <path to cozzle.app>/Contents/Info CFBundleShortVersionString` |
| Linux | `~/.local/bin/cozzle`, `dpkg -s cozzle`, `rpm -q cozzle` | Only the package managers know it |
| Windows | `(Get-ItemProperty HKCU:\Software\Classes\cozzle\shell\open\command -ErrorAction SilentlyContinue).'(default)'` | In the app only |

If you find one, tell the user where it is and its version if known, then:

- Installed with Homebrew: ask, then run `brew upgrade --cask cozzle` instead of step 3.
- Installed as a `.deb` or `.rpm`, or on Windows: stop. Point the user to [Getting started](https://github.com/teamBuzzle/cozzle/blob/main/docs/wiki/Getting-Started.md#updating-cozzle) for the update.
- Otherwise: ask whether to replace it with the latest release. Settings and data stay. Go on only after a yes.

## 3. Install on macOS or Linux

1. Download the official install script to a new folder. Do not pipe it into a shell.

   ```sh
   dir=$(mktemp -d) && echo "$dir"
   curl -fsSL --proto '=https' https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh -o "$dir/install.sh"
   ```

2. Read the whole script. It should only download the latest release, check it against the release's `SHA256SUMS.txt`, and install into the places named in step 5. If it does anything else, stop and tell the user.
3. On macOS, tell the user before you run it: cozzle has no Apple Developer ID signature, so macOS cannot check who made it. After the checksum matches, the script clears the download quarantine flag on `cozzle.app` only, so that it opens. Gatekeeper stays on. Run no other command against a macOS warning.
4. Run the file you read, with the folder from item 1:

   ```sh
   sh "<folder>/install.sh"
   ```

Read the output:

| Output | Do |
|---|---|
| `Installed: <path>` | Installed, and the checksum matched. Go to step 5 |
| `Signature verified` | The signature of the checksum list was checked too |
| `checking the SHA-256 checksum only` | Not an error: this computer's `openssl` cannot check the signature. Mention it in the report |
| `checksum mismatch` or `signature check failed` | Stop. Nothing was installed. Do not install the file in another way. Point the user to https://github.com/teamBuzzle/cozzle/issues |
| `cozzle needs WebKitGTK 4.1` | Linux: show the user the install command from the message and ask them to run it in their own terminal. When it is done, run the script again |
| Any other `cozzle install:` line | Stop and tell the user the line |

## 4. Install on Windows

There is no install script for Windows. Run this in PowerShell, whole and unchanged: the outer `& { }` makes an error stop all of it. It downloads the latest zip, compares it with `SHA256SUMS.txt` and unpacks it into a new folder. It stops if the folder exists or the checksum differs.

```powershell
& {
  $ErrorActionPreference = 'Stop'
  $ProgressPreference = 'SilentlyContinue'  # the progress bar slows the download down many times
  $target = Join-Path $env:LOCALAPPDATA 'Programs\cozzle'
  if (Test-Path $target) { throw "$target exists already" }
  $tag = (Invoke-RestMethod 'https://api.github.com/repos/teamBuzzle/cozzle/releases/latest').tag_name
  $zip = "cozzle-$tag-windows-x86_64.zip"
  $dir = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid())
  New-Item -ItemType Directory $dir | Out-Null
  foreach ($name in $zip, 'SHA256SUMS.txt') {
    Invoke-WebRequest -UseBasicParsing "https://github.com/teamBuzzle/cozzle/releases/download/$tag/$name" -OutFile (Join-Path $dir $name)
  }
  $hash = (Get-FileHash -Algorithm SHA256 (Join-Path $dir $zip)).Hash.ToLower()
  if ((Get-Content (Join-Path $dir 'SHA256SUMS.txt')) -cnotcontains "$hash  $zip") { throw 'checksum mismatch' }
  Expand-Archive (Join-Path $dir $zip) $target
  "Installed: $target\cozzle.exe ($tag)"
}
```

Keep `cozzle-cli.exe` next to `cozzle.exe`. The programs are not code-signed, so SmartScreen may warn at the first start. Tell the user that. Whether to go on is their decision, so do not click it away or unblock the files for them.

## 5. Report to the user

Do not start cozzle yourself. Tell the user:

1. The version: from the file name in the `Downloading cozzle-v<version>-…` line, or the last line on Windows.
2. What was checked: the checksum, and the signature if the script said so.
3. Where it is, how to open it and how to remove it:

| System | Location | Open | Remove (quit cozzle first) |
|---|---|---|---|
| macOS | The path after `Installed:` | From the Applications folder | Move `cozzle.app` to the Trash. With Homebrew: `brew uninstall --cask cozzle` |
| Linux | `~/.local/bin/cozzle`, `cozzle-cli` and `cozzle-hook-linux-*` next to it; in `${XDG_DATA_HOME:-~/.local/share}`: `applications/cozzle.desktop`, `icons/hicolor/512x512/apps/cozzle.png`, `licenses/cozzle` | From the app menu | Delete those files |
| Windows | `%LOCALAPPDATA%\Programs\cozzle` | Run `cozzle.exe` in that folder | Delete the folder. If Windows says a file is in use, restart the computer first |

4. Removing the app keeps settings and data: `~/.config/cozzle`, `~/.cache/cozzle`, `~/.local/state/cozzle` and the web view's site data. The full list is in [Security and privacy](https://github.com/teamBuzzle/cozzle/blob/main/docs/wiki/Security-and-Privacy.md#what-stays-on-disk).
5. New versions: cozzle shows **Update Now**.
