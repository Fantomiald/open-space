# What Atrium takes from Electron, and what Rune and GPUI give instead

State of 22 December 2026. Versions looked at: Atrium 2.7.1 (Electron 44.5.1, electron-updater 6.8.9), Rune at
`24276e4` on `dev`, GPUI 0.3.0 with GPUI Kit 1.1.0 (the versions of the GPUI window), wry 0.57.4.

**How to read a cell.** **exists**: the toolkit does it, our code only calls it. **partial**: part of it, or with a
limit that is written there. **to build**: nothing in the toolkit, to be written or taken from another library.
**not needed**: a native app has no such problem. **impossible**: no way found at all (no cell is in this case).

**How it was checked.** Every cell was **read** in source or documentation; its link goes to the place. No window,
tray, notification or package was made or shown, so no cell is **tried**. "To build" means nothing was found in the
toolkit's platform code, not that it was proved absent from every crate. The one thing tried is in the section on the
published app.

## Count

| Toolkit, system | exists | partial | to build | not needed | impossible |
| --- | --- | --- | --- | --- | --- |
| Rune, macOS | 18 | 3 | 2 | 2 | 0 |
| Rune, Windows | 16 | 5 | 2 | 2 | 0 |
| Rune, Linux | 13 | 6 | 3 | 3 | 0 |
| GPUI, macOS | 11 | 4 | 8 | 2 | 0 |
| GPUI, Windows | 8 | 7 | 8 | 2 | 0 |
| GPUI, Linux | 7 | 7 | 8 | 3 | 0 |

Atrium ships no Linux app today: the Linux column is what a native one would get.

## Feature by feature

### 1. Main window: size, smallest size, title, colour behind the page, place and maximized state kept, place dropped when off screen

Electron: `BrowserWindow`, `screen`. Atrium: [main.ts:167](../../desktop/main.ts#L167).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-host/src/window/placement.rs#L152) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-host/src/window/placement.rs#L152) | **partial** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-host/src/window/placement.rs#L152) Wayland gives no window position |
| GPUI | **exists** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#2829) | **exists** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#2829) | **partial** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#2829) no window position on Wayland |

Writing the file and checking the screens is our code in all cases.

### 2. Title bar hidden, traffic lights moved, page head drags the window, taken-out windows have no buttons

Electron: `BrowserWindow` (`titleBarStyle`, `setWindowButtonVisibility`). Atrium: [main.ts:343](../../desktop/main.ts#L343).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-host/src/window/chrome.rs#L47) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-el/src/el/layout/pointer.rs#L44) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-el/src/el/layout/pointer.rs#L44) |
| GPUI | **exists** [source](https://docs.rs/crate/gpui/0.3.0/source/src/window.rs#3750) hides the three buttons | **exists** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#3062) transparent bar, drawn by the app | **exists** [source](https://docs.rs/crate/gpui/0.3.0/source/src/window.rs#3696) move started by the app |

Atrium keeps the system title bar on Windows and Linux.

### 3. Windows taken out: kept on top (switchable while open), on every desktop and over a full screen app

Electron: `setAlwaysOnTop`, `setVisibleOnAllWorkspaces`, `isAlwaysOnTop`. Atrium: [main.ts:325](../../desktop/main.ts#L325).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-host/src/window/spec/options.rs#L405) window level and Spaces flags; [the switch while open](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-host/src/window/host/lifecycle.rs#L193) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-host/src/window/host/lifecycle.rs#L193) on top only, as in Electron | **partial** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-host/src/window/host/lifecycle.rs#L193) X11; nothing found that keeps a Wayland window on top |
| GPUI | **partial** [source](https://docs.rs/crate/gpui_platform_macos/0.3.0/source/src/window.rs#1300) `Floating` is on top but stays on one Space; `PopUp` covers full screen but is a non-activating panel; chosen at creation | **partial** [source](https://docs.rs/crate/gpui_platform_windows/0.3.0/source/src/window.rs#502) only `PopUp` windows, chosen at creation | **to build** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#3067) a Wayland layer is another kind of surface, not a normal window |


### 4. Closing keeps sessions going (hidden to the tray on Windows), Dock click brings it back, clean quit

Electron: `app` (`window-all-closed`, `activate`, `before-quit`, `quit`), `event.preventDefault`. Atrium: [main.ts:544](../../desktop/main.ts#L544).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-host/src/app/hooks.rs#L290) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-host/src/window/handle/requests.rs#L473) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-host/src/app/run.rs#L251) |
| GPUI | **exists** [source](https://docs.rs/crate/gpui/0.3.0/source/src/app.rs#374) with `QuitMode::Explicit` | **partial** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#1290) no hide for one window: close and open again, or the raw handle | **partial** [source](https://docs.rs/crate/gpui/0.3.0/source/src/app.rs#531) same |

Quit request hook: [Rune](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-host/src/app/quit_request.rs#L102), [GPUI](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#498). SIGTERM needs a signal handler in both.

### 5. Tray icon with tooltip, click and menu (Windows only today)

Electron: `Tray`, `nativeImage`, `Menu`. Atrium: [main.ts:411](../../desktop/main.ts#L411).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-shell/src/tray/handle.rs#L23) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-shell/src/tray/handle.rs#L23) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-shell/src/tray.rs#L176) StatusNotifierItem; GNOME needs an extension |
| GPUI | **to build** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#394) no tray in the platform interface | **to build** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#394) | **to build** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#394) |

For GPUI the [tray-icon](https://crates.io/crates/tray-icon) crate is the candidate (not tried).

### 6. Application menu: app, edit, view, window (none on Windows)

Electron: `Menu` (`role`). Atrium: [main.ts:505](../../desktop/main.ts#L505).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-host/src/app/options/window_policy.rs#L193) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/ELECTRON.md#L56) not wanted: Atrium removes it | **to build** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/ELECTRON.md#L56) no native menu bar; keys only |
| GPUI | **exists** [source](https://docs.rs/crate/gpui_platform_macos/0.3.0/source/src/platform.rs#1180) | **exists** [source](https://docs.rs/crate/gpui_platform_windows/0.3.0/source/src/platform.rs#971) not wanted: Atrium removes it | **partial** [source](https://docs.rs/crate/gpui-component/1.1.0/source/src/menu/app_menu_bar.rs#28) menu bar drawn in the window |


### 7. Right click on a picture: save it, copy it

Electron: `Menu.popup`, `copyImageAt`, `downloadURL`. Atrium: [main.ts:364](../../desktop/main.ts#L364).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/ELECTRON.md#L57) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/ELECTRON.md#L57) | **partial** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/ELECTRON.md#L57) no native popup: an in-window menu |
| GPUI | **exists** [source](https://docs.rs/crate/gpui-component/1.1.0/source/src/menu/context_menu.rs#75) drawn in the window | **exists** [source](https://docs.rs/crate/gpui-component/1.1.0/source/src/menu/context_menu.rs#75) | **exists** [source](https://docs.rs/crate/gpui-component/1.1.0/source/src/menu/context_menu.rs#75) |

Copying the picture: [Rune](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-el/src/clipboard/tx.rs#L303), [GPUI](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#3332). Saving is a save dialog and a file write.

### 8. Notification for a session, click opens it

Electron: `Notification`, `app.setAppUserModelId`. Atrium: [main.ts:380](../../desktop/main.ts#L380).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-notify/src/lib.rs#L441) bundled app only | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-notify/src/lib.rs#L441) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-notify/src/lib.rs#L234) |
| GPUI | **exists** [source](https://docs.rs/crate/gpui_platform_macos/0.3.0/source/src/system_notifications.rs#299) | **exists** [source](https://docs.rs/crate/gpui_platform_windows/0.3.0/source/src/system_notifications.rs#173) | **exists** [source](https://docs.rs/crate/gpui_platform_linux/0.3.0/source/src/linux/platform.rs#1012) |


### 9. Count of sessions waiting, on the Dock or taskbar icon

Electron: `app.dock.setBadge`, `setOverlayIcon`, `nativeImage`. Atrium: [main.ts:197](../../desktop/main.ts#L197).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-shell/src/taskbar.rs#L148) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-shell/src/taskbar/windows.rs#L1) draws the numbered disc itself | **partial** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-shell/src/taskbar.rs#L148) Unity launcher protocol only |
| GPUI | **to build** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#394) | **to build** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#394) `ITaskbarList3` | **to build** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#394) |

Today the Windows digits are drawn by hand in [badge.ts:7](../../desktop/badge.ts#L7).

### 10. Keys sealed by the system (refused when Linux has no keyring)

Electron: `safeStorage`. Atrium: [main.ts:92](../../desktop/main.ts#L92).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-shell/src/credentials.rs#L159) | **partial** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-shell/src/credentials/windows.rs#L16) one entry holds 2,560 bytes, a key may be 20,000 characters | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-shell/src/credentials.rs#L159) Secret Service |
| GPUI | **exists** [source](https://docs.rs/crate/gpui_platform_macos/0.3.0/source/src/platform.rs#1274) | **partial** [source](https://docs.rs/crate/gpui_platform_windows/0.3.0/source/src/platform.rs#1066) same 2,560 byte limit | **exists** [source](https://docs.rs/crate/gpui_platform_linux/0.3.0/source/src/linux/platform.rs#1082) |

Both store a secret, neither "seals a string" as `safeStorage` does. On Windows the simple way is one random key in the credential store and the vault encrypted with it (to build).

### 11. Moving the keys Electron already sealed

Electron: `safeStorage.decryptStringAsync`. Atrium: [main.ts:99](../../desktop/main.ts#L99).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **to build** [source](https://chromium.googlesource.com/chromium/src/+/refs/tags/152.0.7977.130/components/os_crypt/async/browser/keychain_key_provider.mm#61) | **to build** [source](https://chromium.googlesource.com/chromium/src/+/refs/tags/152.0.7977.130/components/os_crypt/async/browser/dpapi_key_provider.cc#105) | **to build** [source](https://chromium.googlesource.com/chromium/src/+/refs/tags/152.0.7977.130/components/os_crypt/async/browser/freedesktop_secret_key_provider.cc#864) |
| GPUI | **to build** [source](https://chromium.googlesource.com/chromium/src/+/refs/tags/152.0.7977.130/components/os_crypt/async/browser/keychain_key_provider.mm#61) | **to build** [source](https://chromium.googlesource.com/chromium/src/+/refs/tags/152.0.7977.130/components/os_crypt/async/browser/dpapi_key_provider.cc#105) | **to build** [source](https://chromium.googlesource.com/chromium/src/+/refs/tags/152.0.7977.130/components/os_crypt/async/browser/freedesktop_secret_key_provider.cc#864) |

The work is the same for both toolkits, see below.

### 12. Updates from the GitHub release: look at launch and hourly, download with progress, install on restart or quit

Electron: `electronUpdater.autoUpdater` (`checkForUpdates`, `quitAndInstall`). Atrium: [main.ts:448](../../desktop/main.ts#L448).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **partial** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-update/src/feed/electron_yaml.rs#L49) reads `latest-mac.yml`; swapping our zip in not tried | **partial** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-update/src/feed/mod.rs#L566) reads `latest.yml`; an `.exe` is classed as an installer, running ours not tried | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-update/src/lib.rs#L10) Atrium publishes no Linux build |
| GPUI | **to build** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#394) no updater | **to build** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#394) | **to build** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#394) |

Candidates for GPUI, none tried: [cargo-packager-updater](https://crates.io/crates/cargo-packager-updater), [velopack](https://crates.io/crates/velopack), Sparkle on macOS. None of them is part of GPUI.

### 13. Packages: `.dmg` and `.zip`, one click per user NSIS installer with our script, usage strings

Electron: `electron-builder` (`electron-builder.yml`). Atrium: [electron-builder.yml:64](../../electron-builder.yml#L64).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-cli/README.md#L29) | **partial** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-cli/README.md#L29) MSIX, `.zip` or folder, no NSIS | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-cli/README.md#L29) `.deb`, AppImage |
| GPUI | **to build** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#394) GPUI ships no packager | **to build** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#394) | **to build** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#394) |

Existing Windows installs are NSIS ones updated by running the next installer ([installer.nsh](../../desktop/build/installer.nsh)): a native build has to keep producing NSIS, or move those users once. [cargo-packager](https://crates.io/crates/cargo-packager) makes NSIS and `.dmg` (not tried).

### 14. Signing, hardened runtime, entitlements, notarising

Electron: `electron-builder` (`hardenedRuntime`, `entitlements`). Atrium: [electron-builder.yml:44](../../electron-builder.yml#L44).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-cli/src/bundle/macos.rs#L270) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-cli/README.md#L29) `signtool` | **not needed** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-cli/README.md#L29) nothing to sign |
| GPUI | **to build** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#394) `codesign` and `notarytool` in our own script | **to build** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#394) `signtool` | **not needed** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#394) |


### 15. Only the signed app may ask for the keys (fuses, asar integrity)

Electron: `electronFuses`. Atrium: [electron-builder.yml:31](../../electron-builder.yml#L31).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **not needed** [source](https://www.electronjs.org/docs/latest/tutorial/fuses) no script engine to switch off | **not needed** [source](https://www.electronjs.org/docs/latest/tutorial/fuses) no script engine to switch off | **not needed** [source](https://www.electronjs.org/docs/latest/tutorial/fuses) no script engine to switch off |
| GPUI | **not needed** [source](https://www.electronjs.org/docs/latest/tutorial/fuses) same | **not needed** [source](https://www.electronjs.org/docs/latest/tutorial/fuses) same | **not needed** [source](https://www.electronjs.org/docs/latest/tutorial/fuses) same |

The signature still has to stay the same, or the Keychain asks again.

### 16. Folder picker (the page uses it on Windows)

Electron: `dialog.showOpenDialog`. Atrium: [main.ts:475](../../desktop/main.ts#L475).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-shell/src/file_dialog.rs#L304) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-shell/src/file_dialog.rs#L304) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-shell/src/file_dialog.rs#L304) |
| GPUI | **exists** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#3167) | **exists** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#3167) | **exists** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#3167) |


### 17. claude.ai pages beside a session: one kept sign-in per account, sign out, Google and Apple popups, navigation kept on those sites, Chrome user agent

Electron: `<webview>`, `session.fromPartition`, `clearStorageData`, `setUserAgent`, `will-attach-webview`, `BrowserWindow.fromWebContents`, `setWindowOpenHandler`, `will-navigate`, `will-redirect`. Atrium: [main.ts:248](../../desktop/main.ts#L248).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **partial** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-shell/src/native_view/mod.rs#L27) a host for a view; we add wry; [one data store per account](https://docs.rs/crate/wry/0.57.4/source/src/lib.rs#1624) needs macOS 14 | **partial** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-shell/src/native_view/mod.rs#L27) WebView2 through wry, a data folder per account | **partial** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-shell/src/native_view/mod.rs#L43) X11 only for WebKitGTK |
| GPUI | **partial** [source](https://docs.rs/crate/gpui-webview/1.1.0/source/src/lib.rs#195) wry view; menus and dialogs are drawn under it | **partial** [source](https://docs.rs/crate/gpui-webview/1.1.0/source/src/lib.rs#195) same | **partial** [source](https://docs.rs/crate/gpui-webview/1.1.0/source/src/lib.rs#195) X11 or XWayland only |

wry has the handlers for [navigation](https://docs.rs/crate/wry/0.57.4/source/src/lib.rs#1309) and new windows. Whether Google sign-in accepts a system web view that says it is Chrome is **not tried**: it is the largest doubt in this table.

#### Trying the claude.ai page web view

On macOS 14 or later, from the repository root, this runs the real web view against made-up loopback pages in windows that are never shown:

```sh
cargo run --manifest-path native/Cargo.toml -p atrium-rune --example claude_pages -- --self-test
```

It checks kept and isolated cookies, sign-out with the panel closed, links and redirects that leave for the browser, frames of other hosts that load inside the page, the Chrome user agent, and that no local file, IPC bridge or Atrium script is reachable. External popups are denied. An approved sign-in popup is left to the visible check below, since WebKit can show that window; `ATRIUM_CLAUDE_POPUP_PROOF=1` adds it to the self-test, closed by its page and by hand.

This command opens a visible window for a person to try a real sign-in:

```sh
ATRIUM_CLAUDE_ACCOUNT='a-label' ATRIUM_CLAUDE_URL='https://claude.ai/' cargo run --manifest-path native/Cargo.toml -p atrium-rune --example claude_pages
```

Try Google and Apple sign-in, then close and reopen the command to check that the sign-in was kept. The account label keeps different sign-ins apart; it does not need to be an email address. `ATRIUM_CLAUDE_URL` can name a published page instead. External links open in the browser, and closing the window quits the proof. If Google or Apple refuses the web view, open the same address in the browser. The loopback test cannot answer that platform question.

macOS keeps one persistent website data store per account, verifies it before loading a page, and clears only that store on sign-out. Sign-in popups use the opener's configuration and store, with their own navigation guards, and close when their page asks for it. Only the page itself is held to claude.ai and the sign-in pages: the frames inside it (a published page's content, a sign-in challenge) load whatever their host, as in the Electron app. In the app, a page that cannot be shown, stops, or does not finish loading within 15 seconds falls back to the browser; the visible command above has no such time limit. A sign-out that fails or gets no answer in that time is reported as unfinished. Windows keeps one WebView2 data directory per account and sends sign-in popups to the browser so that they keep their guards. Other systems open Claude pages in the browser, keep no sign-in of their own, and say to sign out there. The Windows path still needs a build and sign-in check on Windows.

### 18. One instance; a second launch shows the window

Electron: `app.requestSingleInstanceLock`, `second-instance`. Atrium: [main.ts:537](../../desktop/main.ts#L537).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-shell/src/open_url/instance.rs#L73) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-shell/src/open_url/instance.rs#L73) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-shell/src/open_url/instance.rs#L73) |
| GPUI | **to build** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#394) | **to build** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#394) | **to build** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#394) |

A bundled macOS app is opened once by the system, but not when its binary is started by hand.

### 19. The server as a child: environment, log, messages both ways, restarted if it dies, told to stop

Electron: `utilityProcess.fork`, `UtilityProcess` (`postMessage`, `kill`). Atrium: [main.ts:110](../../desktop/main.ts#L110).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **to build** [source](https://doc.rust-lang.org/std/process/struct.Command.html) | **to build** [source](https://doc.rust-lang.org/std/process/struct.Command.html) | **to build** [source](https://doc.rust-lang.org/std/process/struct.Command.html) |
| GPUI | **to build** [source](https://doc.rust-lang.org/std/process/struct.Command.html) | **to build** [source](https://doc.rust-lang.org/std/process/struct.Command.html) | **to build** [source](https://doc.rust-lang.org/std/process/struct.Command.html) |

No toolkit part. The messages ([app-port.ts](../../server/app-port.ts)) need another channel, and Node has to be shipped or replaced: Electron is our Node today.

### 20. Links open in the browser

Electron: `shell.openExternal`. Atrium: [main.ts:376](../../desktop/main.ts#L376).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/ELECTRON.md#L68) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/ELECTRON.md#L68) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/ELECTRON.md#L68) |
| GPUI | **exists** [source](https://docs.rs/crate/gpui/0.3.0/source/src/app.rs#2199) | **exists** [source](https://docs.rs/crate/gpui/0.3.0/source/src/app.rs#2199) | **exists** [source](https://docs.rs/crate/gpui/0.3.0/source/src/app.rs#2199) |


### 21. A sent file opened in a window of the app (PDF included)

Electron: `setWindowOpenHandler`, `did-create-window`, `plugins` (PDF viewer). Atrium: [main.ts:210](../../desktop/main.ts#L210).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **partial** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-image/src/pdf/macos.rs#L1) page pictures, no viewer | **partial** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune/Cargo.toml#L320) same, not read per system | **partial** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune/Cargo.toml#L320) same |
| GPUI | **partial** [source](https://docs.rs/crate/gpui-webview/1.1.0/source/src/lib.rs#195) in the web view; a PDF view of its own is to build | **partial** [source](https://docs.rs/crate/gpui-webview/1.1.0/source/src/lib.rs#195) | **partial** [source](https://docs.rs/crate/gpui-webview/1.1.0/source/src/lib.rs#195) |


### 22. Title bar and menus dark whatever the system says

Electron: `nativeTheme.themeSource`. Atrium: [main.ts:504](../../desktop/main.ts#L504).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/ELECTRON.md#L69) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/ELECTRON.md#L69) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/ELECTRON.md#L69) |
| GPUI | **exists** [source](https://docs.rs/crate/gpui_platform_macos/0.3.0/source/src/platform.rs#790) | **partial** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#467) the default does nothing: the bar follows Windows | **partial** [source](https://docs.rs/crate/gpui/0.3.0/source/src/platform.rs#467) same default |


### 23. Spell checking in the message box

Electron: `spellcheck` (web preference). Atrium: [main.ts:176](../../desktop/main.ts#L176).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-spell/Cargo.toml#L6) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-spell/Cargo.toml#L6) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-spell/Cargo.toml#L6) |
| GPUI | **partial** [source](https://docs.rs/crate/gpui-base/1.1.0/source/src/input/base/spelling.rs#17) the interface only: we bring the checker | **partial** [source](https://docs.rs/crate/gpui-base/1.1.0/source/src/input/base/spelling.rs#17) the interface only: we bring the checker | **partial** [source](https://docs.rs/crate/gpui-base/1.1.0/source/src/input/base/spelling.rs#17) the interface only: we bring the checker |


### 24. Microphone for dictation

Electron: `NSMicrophoneUsageDescription`, renderer `getUserMedia`. Atrium: [electron-builder.yml:50](../../electron-builder.yml#L50).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-media-av/src/recorder/mod.rs#L40) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-media-av/src/recorder/mod.rs#L40) | **exists** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/crates/rune-media-av/src/recorder/mod.rs#L40) |
| GPUI | **exists** [source](https://docs.rs/crate/gpui-component/1.1.0/source/src/speech/microphone.rs#4) feature `speech` | **exists** [source](https://docs.rs/crate/gpui-component/1.1.0/source/src/speech/microphone.rs#4) feature `speech` | **exists** [source](https://docs.rs/crate/gpui-component/1.1.0/source/src/speech/microphone.rs#4) feature `speech` |


### 25. Messages between page and app

Electron: `ipcMain.handle`, `ipcRenderer.invoke`, `contextBridge`, preload. Atrium: [preload.cjs:5](../../desktop/preload.cjs#L5).

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Rune | **not needed** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/ELECTRON.md#L7) one process | **not needed** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/ELECTRON.md#L7) one process | **not needed** [source](https://github.com/anomalyco/rune/blob/24276e44debab3d2fd8bc634827549b51b205841/ELECTRON.md#L7) one process |
| GPUI | **not needed** [source](https://docs.rs/crate/gpui/0.3.0/source/src/app.rs#966) one process | **not needed** [source](https://docs.rs/crate/gpui/0.3.0/source/src/app.rs#966) one process | **not needed** [source](https://docs.rs/crate/gpui/0.3.0/source/src/app.rs#966) one process |


## Moving the sealed keys

`server/vault.ts` keeps each value as base64 of what `safeStorage` returned. Electron uses Chromium's format, so a
native app can open it, but it has to do what Chromium does: `native/app/src/desktop/keys.rs`. Every name below is
the one of `package.json` (`open-space`), which Electron takes over the product's (`Atrium`).

| System | Where the key is | Format |
| --- | --- | --- |
| macOS | Keychain password, service `open-space Safe Storage`, account `open-space Key` ([Electron](https://github.com/electron/electron/blob/v44.5.1/shell/browser/electron_browser_main_parts.cc#L692) sets both names, then its [patch](https://github.com/electron/electron/blob/v44.5.1/patches/chromium/feat_ensure_mas_builds_of_the_same_application_can_use_safestorage.patch) adds ` Key` to the account) | `v10`, then AES-128-CBC, key from PBKDF2-HMAC-SHA1 with salt `saltysalt` and 1003 rounds ([source](https://chromium.googlesource.com/chromium/src/+/refs/tags/152.0.7977.130/components/os_crypt/async/browser/keychain_key_provider.mm#61)), IV of 16 spaces ([source](https://chromium.googlesource.com/chromium/src/+/refs/tags/152.0.7977.130/components/os_crypt/async/common/encryptor.cc#38)) |
| Windows | `os_crypt.encrypted_key` in the app's `Local State` file, wrapped by DPAPI ([source](https://chromium.googlesource.com/chromium/src/+/refs/tags/152.0.7977.130/components/os_crypt/async/browser/dpapi_key_provider.cc#29)) | `v10`, then AES-256-GCM with a 12 byte nonce ([source](https://chromium.googlesource.com/chromium/src/+/refs/tags/152.0.7977.130/components/os_crypt/async/browser/dpapi_key_provider.cc#105)) |
| Linux | Secret Service item with the attribute `application: open-space`, or KWallet entry `open-space Safe Storage` in the folder `open-space Keys`; the desktop says which of the two | `v11`, then AES-128-CBC, PBKDF2 with 1 round ([source](https://chromium.googlesource.com/chromium/src/+/refs/tags/152.0.7977.130/components/os_crypt/async/browser/freedesktop_secret_key_provider.cc#864)) |

**Tried** against Electron 44.5.1, with made up keys and names:

| System | What was tried | Not tried |
| --- | --- | --- |
| macOS | Values sealed by each open in the other (Electron with its mock Keychain); the real Keychain entry Electron makes is found under these names and refused to another program | The system's question answered "allow", and an app signed like the published one |
| Linux | Both ways with a real GNOME Keyring and a real KWallet 5, in a container | KWallet 4 and 6 |
| Windows | Vectors made from Chromium's constants; the code compiles | A real Windows: DPAPI never ran |

On macOS another program reading that Keychain entry makes the system ask the user. An app signed with the same
identity should be let through; this has to be tried with the signed app before anything is promised. A value that
cannot be opened already counts as missing in the vault, so the worst case is that keys are typed again. On macOS
and Windows the vault stays after a refusal, as in the installed app: new keys are kept in memory only and are gone at
the next launch, though the page still names the system's store. With no vault the server would write the keys of
triggers, mods and accounts to its own files in clear, which is left to a Linux with no keyring.

## The published app

**Tried**, on the 2.7.1 release, without opening the app: the macOS zip for Apple chips is signed with a Developer ID
certificate, has the hardened runtime, and carries a stapled notarisation ticket. The release holds `latest-mac.yml`
and `latest.yml`, the two files an updater reads.

```sh
gh release download v2.7.1 -R Fantomiald/open-space -p 'Atrium-2.7.1-arm64-mac.zip' -p 'latest*.yml'
ditto -x -k Atrium-2.7.1-arm64-mac.zip x
codesign -dvv x/Atrium.app
spctl -a -vv x/Atrium.app
xcrun stapler validate x/Atrium.app
```

A native app that replaces this one through the update feed should keep the identifier
`io.github.fantomiald.open-space` and the same signing team.

## Every Electron name in `desktop/`

```sh
grep -hE "from 'electron(-updater)?'|require\('electron'\)" desktop/*.ts desktop/*.cjs
```

| Name | Features |
| --- | --- |
| `app` | 4, 8, 9, 18 |
| `BrowserWindow` | 1, 2, 3, 21 |
| `contextBridge` | 25 |
| `dialog` | 16 |
| `electronUpdater` | 12 |
| `ipcMain` | 25 |
| `ipcRenderer` | 25 |
| `Menu` | 6, 7, 5 |
| `nativeImage` | 5, 9 |
| `nativeTheme` | 22 |
| `Notification` | 8 |
| `safeStorage` | 10, 11 |
| `screen` | 1 |
| `session` | 17 |
| `shell` | 20 |
| `Tray` | 5 |
| `utilityProcess` | 19 |
| `UtilityProcess` | 19 |

Besides these imports, `Electron.*` appears as a type only (`Rectangle`, `WebContents`, `Event`,
`IpcMainInvokeEvent`). Finding the login shell's `PATH` and opening a terminal or an editor use Node's process
functions, not Electron: any native app can do the same.
