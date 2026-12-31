---
type: Guide
title: "Browser"
description: "How to use browser tabs: the address bar, viewport sizes, staying signed in, dialogs, extensions, page tools (WebMCP) and developer tools."
tags: [browser]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-29T09:00:00Z" }
sources:
  - id: vault
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/login_vault.rs
    title: "src/login_vault.rs"
  - id: webkit-env
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/webkit_env.rs
    title: "src/webkit_env.rs"
  - id: settings
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/settings.rs
    title: "src/settings.rs"
  - id: browser-data
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/browser_data.rs
    title: "src/browser_data.rs"
  - id: session-cookies
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/session_cookies.rs
    title: "src/session_cookies.rs"
  - id: js-dialogs
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/js_dialogs.rs
    title: "src/js_dialogs.rs"
  - id: extensions
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/extensions.rs
    title: "src/extensions.rs"
  - id: agent-guide
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/agent_guide.md
    title: "src/agent_guide.md"
  - id: popups
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/browser_popup_view.rs
    title: "src/browser_popup_view.rs"
  - id: webmcp
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/browser_webmcp.js
    title: "src/browser_webmcp.js"
  - id: logins
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/logins.rs
    title: "src/logins.rs"
  - id: browser-design
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/browser_design.rs
    title: "src/browser_design.rs"
---

English | [한국어](Browser-ko.md)

# Browser

A browser tab is one operating system web view: WKWebView on macOS, WebView2 on Windows and WebKitGTK on Linux. One tab holds one page, and you and the agent see the same screen. To open several pages, use several cozzle tabs.

## Address bar

Press `⌘L` or click the address bar to move there. The first click selects the whole address. cozzle turns what you type into an address like this:

| You type | cozzle opens |
|---|---|
| `http://…`, `https://…` | As typed |
| `file:///…`, or a path such as `/Users/me/demo.gif` or `~/demo.html` | The local file. Pages and images can read only files in that file's folder (only the file itself when it sits directly in `/`, a top-level folder or your home folder) |
| `localhost:3000`, `127.0.0.1:8080/a` | Adds `http://` |
| A word with a dot, such as `buzzle.tools` | Adds `https://` |
| Anything else (text with spaces and so on) | A search with the search engine. Google by default[^settings] |

Press Enter to move focus to the page.

- The address bar shows the address of the page you see. While a new page is still loading, it keeps the old address, and if the load is cancelled or fails, the old address stays.

- `file:` addresses open only when you or an agent opened them. A local page can follow links to files in the same folder (and its subfolders); a file opened alone (directly in `/`, a top-level folder or your home folder) allows only that exact file. A web page cannot move to or open a `file:` address. Besides `file:`, cozzle navigates only to `http`, `https`, `about:blank` and `about:srcdoc`; `data:` loads only inside a frame and `blob:` inside a frame or from a page of the blob's own site. No app links or other schemes.
- A link or script that opens a new window opens it as a new browser tab in the same workspace, in the background. A setting can open such links in the default browser of the operating system instead. A pop-up opens over its page, not as a tab. See [Pop-ups](#pop-ups).

## Buttons and keys

| Action | Button | Key |
|---|---|---|
| Back, forward | ←, → | `⌘[`, `⌘]` |
| Reload | ⟳ | `⌘R` |
| Change viewport size | Right of the address bar | `⇧⌘M` (next size) |

cozzle shortcuts work even when the page has keyboard focus. On Linux and Windows, only tab and workspace switching and focusing the address bar work from inside the page, since a page there could fake those keys.

The back and forward side buttons of your mouse work too while the pointer is on the page.

## Viewport sizes

Click the viewport button to show the list of sizes in place of the address row.

| Mode | CSS size |
|---|---|
| Fit | Fills the tab |
| Mobile | 390×844 |
| Tablet | 820×1180 |
| PC | 1440×900 |
| TV | 1920×1080 |

A size larger than the tab is scaled down to fit, keeping its ratio, and centered. It is never scaled up. Choose the default size for new tabs in Settings. Agents change it with commands such as `cozzle browser device mobile`. This works on a tab that is not in view too: its page takes the size at once, so the page width and screenshots match the device.

## Staying signed in

Browser tabs share cookies, localStorage and IndexedDB, and the data survives a restart of cozzle. Sign in once and you stay signed in, except in the cases below.[^browser-data] Tabs in a [separate session](#separate-sessions) keep their own.

- On macOS, the web view's default store is already kept on disk. The web view drops session cookies (cookies without an expiry time) when the app quits, so cozzle writes them to `~/.config/cozzle/browser-session-cookies.plist` (readable only by you, mode 600) and restores them before the first tab of the next run.
- [Chromium tabs](#chromium-tabs-optional) keep session cookies in their own profile.
- On Windows and Linux, cozzle gives the web view a cozzle folder under the user data folder: `%LOCALAPPDATA%\Cozzle\WebView2` on Windows, `~/.local/share/cozzle/webview` on Linux (under `$XDG_DATA_HOME` when you set it). Cookies with an expiry time, localStorage and IndexedDB stay there.
- On Windows and Linux, cozzle keeps session cookies in the encrypted file `~/.config/cozzle/browser-session-cookies.sealed` and restores them before the first page loads. On Windows it also does this when you open a tab after closing the last one, because the web view stops once no tab uses it.[^session-cookies]
- On Linux, the file's key is in your keyring (Secret Service). cozzle reads the key only while the keyring is open, and never unlocks it or asks you to. If the keyring is locked or missing when cozzle needs the key, cozzle saves no session cookies and deletes the older copy.
- When session cookies aren't kept, **Settings** → **Browser** → **Advanced** → **Site data** says why, for example **Session cookies aren't kept: keyring locked**. A sign-in that a site keeps only in a session cookie then ends when you quit cozzle. Unlock your keyring, or check an option such as "Keep me signed in" when you sign in to the site.
- A site can also end a sign-in itself, for example after a time limit or a security check. cozzle can't keep such a sign-in.
- On a shared computer, sign out on the site or clear site data before you quit cozzle, so that no sign-in stays behind.
- To remove everything, go to [Settings](Settings.md#browser) → Browser → **Advanced** → **Site data**, click **Clear…**, and confirm with **Clear all**. This signs you out of every site, in [separate sessions](#separate-sessions) too.

Agents use the session you signed in with. The agent guide tells them not to ask for or type passwords, and to ask you to sign in instead.[^agent-guide]

### Pop-ups

> This works on macOS, Linux and Windows. On macOS it works in tabs of both engines, the system web view and [Chromium](#chromium-tabs-optional).

A pop-up such as a sign-in window opens over the page that opened it. It works like in a common browser: it can send its result back to that page and close itself.[^popups]

![A sign-in pop-up over a shop page. Its header shows the address http://localhost:4000, Open as Tab and Close Pop-up](https://raw.githubusercontent.com/teamBuzzle/cozzle/main/assets/screenshots/features/popup.png)

| You want to | Do this |
|---|---|
| See which site the pop-up shows | Read the address at its top. It is the pop-up's real address, not one the page made up |
| Give the pop-up a tab of its own | Click **Open as Tab**, or its tab in the tab bar |
| Close the pop-up | Click **Close Pop-up**, or press `⌘W` (Windows and Linux: `Ctrl+Shift+W`) while you're in it |

- `⌘R`, `⌘[` and `⌘]` (Windows and Linux: `Ctrl+Shift+R`, `Ctrl+Shift+[` and `Ctrl+Shift+]`) act on the pop-up while you're in it.
- On Windows the page hides while a pop-up shows over it, and comes back when the pop-up closes. It keeps running meanwhile.
- The pop-up hides, moves and closes with the page under it. Once you open it as a tab, it stays when that page closes.
- A window that a page opens by itself only gets a tab in the tab bar. It never covers the page or takes your view. A window within 5 seconds of your click or key press in the page counts as yours; on Linux, only one right after it. A frame of another site, such as an ad, can't use your click in the page around it. In the system web view on macOS, a window that a frame opens counts as yours only right after your click in that frame.
- A page can have 5 pop-ups open, windows it opened by itself included, and open 10 new windows in 10 seconds. cozzle refuses more and tells you in Notifications.
- The pop-up has no key button for saved logins. To fill one yourself, open the pop-up as a tab.
- Pop-ups stay in cozzle also when **Open new-window links in default browser** is on, because a sign-in has to answer the page that asked.
- A pop-up over its page isn't restored when you start cozzle again. One you opened as a tab is.
- On Linux, click a new pop-up before you type in it. A window that a site calls a pop-up without giving it a size or a place opens as a tab there. It keeps its link to the page.
- On Windows, and on Linux with WebKitGTK older than 2.48, a tab that you open from a link counts as linked to the page with the link. The [rule for agent scripts and saved logins](Security-and-Privacy.md#pages-in-browser-tabs) then covers both tabs: after an agent runs a script in one, cozzle fills no login for that site in the other.
- Some sites refuse sign-in in any embedded browser. Sign in with another method there.

### Separate sessions

An agent that tests with another account (a QA or test account) opens the site in a separate session: `cozzle browser open <url> --session qa`. Signing in there does not sign you out in your own tabs.

- A session's tabs share cookies, localStorage and IndexedDB only with each other. Two tabs on the same site can be signed in to different accounts.
- Such a tab shows a cookie icon in the tab bar. The left sidebar adds a label with the session name, such as **Separate login · qa**. Hover either one to see the name and what it means.
- Sessions survive a restart like other tabs. Saved logins and passkeys work in them per site, as in other tabs.
- A session name is 1-32 lowercase letters, digits, `-` or `_`. Capital letters are refused, so `QA` and `qa` can never be two sessions that share one folder.
- A popup from a session's tab opens in the same session. So does the browser tab that **Compare Side by Side** opens for a worktree: it uses the session of the tab it shows.
- **Clear…** in Settings clears every separate session along with the default one.
- To delete one session's data, close its tabs and run `cozzle browser session delete <name>`, which asks you first. A tab opened in that session afterwards starts signed out, without a restart.
- On macOS a separate session needs macOS 14 or later; on older versions the command fails and nothing changes. On Windows and Linux each session gets its own web view data folder.

The agent guide tells agents to use a separate session for test accounts and never to switch the account of your default session.[^agent-guide]

### Saved logins

Settings → Browser → **Logins** keeps a username and password per site. On macOS the password stays in the macOS Keychain. On Linux and Windows it stays in cozzle's encrypted vault:[^logins][^vault]

1. The first time, choose a master password (at least 8 characters) and click **Create Vault**. It cannot be recovered; to start over, delete `~/.config/cozzle/logins.vault`.
2. After each launch, enter it and click **Unlock**. Until then the logins are hidden, nothing is filled, and agent fills and saves answer that saved logins are locked.
3. **Lock** closes it again. cozzle also locks it after 15 minutes without a sign-in, fill or save (choose a longer time with **Lock saved logins after**), when the screen locks and when the computer wakes from sleep. On Linux, cozzle notices a screen lock only if the desktop reports it to systemd-logind, as GNOME and KDE Plasma do.

[Security and privacy](Security-and-Privacy.md#saved-logins-on-linux-and-windows) explains why cozzle does not use the system password store there.

- An agent fills a saved login with `cozzle browser login --submit`. cozzle fills it only when the tab's site (scheme, host, port) is exactly the saved site, and cozzle never gives the agent the password. An extension or user script you allowed can read what is filled on its pages, also one an agent asked you to add. On forms that ask for the username first, cozzle fills the username, goes to the next screen and fills the password in the same call.
  - After a fill, only some commands run on that page until it navigates away. They take refs or `text:` targets, not CSS selectors.

    | After a fill | Commands |
    |---|---|
    | Run | `snapshot` (field values hidden), `text`, `wait`, `ask`, `click`, `hover`, `scroll`, `draw`, `press`, `type`, `select`, `check`, `uncheck`, `drag`, `upload`, `fill`, `perf` |
    | Refused | Everything else, including `eval`, `html`, `storage`, `console`, `network`, `tools`, `call` and `screenshot` |

- When you give an agent a site, username and password and ask it to sign in or save them, it saves them with `cozzle browser login save`. It can also change or delete a login with `cozzle browser login edit` and `login delete`, and asks you each time. It can never read a saved password.
- Each fill and each save appears in Notifications. A save shows "An agent saved a login: <site> · <username>"; click it to open the Logins list.
- With **Ask before agents use saved logins** on (the default), cozzle asks you in the browser tab before an agent fills or saves an account, once per account until cozzle quits. The card sits above the page on every system; only a mouse click on **Allow** approves, so a page cannot approve it with forged key presses. The buttons answer only the request the card shows, and **Allow** is ignored for half a second after a new request takes the card. The same request while one is already waiting is refused.
- After you sign in, sign up or change a password by hand on an `https` page, a bar at the top of the tab asks **Save password for <site>?** with **Save**, **Not now** and **Never for this site**. If that username is saved with another password it asks **Update password for <username>?**; if the site has other saved accounts it offers to add this one. The bar shows the username in a field: correct it, or fill it in when cozzle could not tell. The site is the exact origin, like filling. Saving goes to the Keychain (the vault on Linux and Windows) and shows in Notifications; if saving fails, the bar stays and shows why. **Never for this site** is kept in `~/.config/cozzle/logins-never.json`; remove a site from the **Never saved** list under Logins.[^logins]
  - cozzle reads the typed password in a separate script world that page scripts and agents cannot reach, and keeps it in memory only until you answer, the tab moves on or closes, or 10 minutes pass. It never goes to agents, logs or notifications.
  - Sign-up: the bar comes when the password and its confirmation match. If the site has both an ID and an email field, cozzle takes the ID. If you typed the email or ID on an earlier step of the same site in this tab, cozzle remembers it in memory for up to 10 minutes.
  - Password change or reset: the bar offers the new password, never the current one. If the form names no account, cozzle suggests one only when exactly one login is saved for the site; otherwise you pick or type it.
  - The bar appears when the page moves on, or when the password fields leave a page that stays. It waits while you type in the page and never takes the keyboard. It stays for up to two more pages of the same site, such as an email code step, and closes after 10 minutes. Nothing is saved until you click **Save**, so if it shows after a refused sign-up, click **Not now** or submit again; the newest submit replaces the bar.
  - Never offered: passwords that do not match, payment and card codes, PINs and one-time codes.
  - On Linux and Windows the bar also appears while the vault is locked or not created yet. **Save** then says so and the bar stays: unlock or create the vault in Settings, then click **Save** again. A sign-in to an account that is already saved shows no bar while the vault is locked, because cozzle cannot compare the password.
  - No bar when an agent clicked, typed, filled or pressed keys on that page, or ran `eval`, `tools` or `call` there. A password that a script put in the field does not count; only one you typed or pasted does.
  - The password is read in a separate script world, which page scripts cannot reach: a WebKitGTK script world on Linux and a DevTools isolated world on Windows.

### Passkeys

Passkeys (WebAuthn) work on macOS 13.3 or later only in a build that has Apple's web browser passkey entitlement: passkeys in iCloud Keychain and other password managers, a passkey on your phone (scan the QR code) and USB security keys. Apple grants that entitlement only to apps signed with a Developer ID. The current cozzle releases are signed without one, and a build you compile yourself does not have it either. In these builds, a site's passkey request fails at once, and a bar under the address bar says passkeys are not available, with **Open in External Browser** (opens the page in your default browser) and a close button. In a Chromium tab the bar can be missing when the request comes from an embedded frame of another site or from the first page of a window that a site opened. The request still fails.

Only you can start a passkey request. cozzle lets a request through only after you click or type in the page, and blocks it when an agent clicked, typed or ran a script on the page. Agents cannot read passkey responses that a site writes to the console.[^agent-guide]

## When an agent needs you

Some steps only you can do: signing in to an account the agent has no saved login for, a verification code or passkey, a captcha, or an approval. The agent then runs `cozzle browser ask`, and the browser tab tells you what to do:

- A calm bar above the tab's page. The first line is the first sentence of the request, in bold. The second line names the agent and the rest of the request, folded to one line; when it is long, **More** and **Less** unfold and fold it. The buttons are **Not now** and **I've done it**. The bar does not take the keyboard, so you can keep typing where you were.
- In the tab bar and the left sidebar, the tab's icon turns into a hand, and the request is its tooltip. The sidebar also says **Needs you**.
- A system notification with sound and an in-app notification, both titled **Request from <agent>**. Clicking them opens the tab. If you are already looking at the tab, only the bar and the in-app notification appear.

Do the step in the page. The bar goes away by itself when the page shows what the agent waits for (for example, the sign-in form is gone); otherwise press **I've done it**. Press **Not now** if you cannot or will not do it now, and the agent goes on without it. Closing the tab counts as **Not now**. After 10 minutes without an answer, the bar goes away and the agent is told it timed out.[^agent-guide]

The bar also goes away when the agent ends the request itself (for example, after you tell it in the chat that you are done) or when its waiting command stops. A request without a condition ends only by one of these; a condition that is already true when the agent asks is refused, so the bar never closes before you act. If cozzle restarts while the agent waits, the request comes back on the restored tab.

## JavaScript dialogs

A page's `alert`, `confirm` and `prompt` appear as a card under the address bar of that tab, so other tabs and panes stay usable while the page waits for an answer. The card's first line shows the full origin of the site, such as `https://example.com:8443`. `Enter` answers **OK** and `Esc` answers **Cancel**; a `prompt` card has a text field.[^js-dialogs]

- When the same origin opens a second dialog, the card shows **Don't show more dialogs from this page**. Clicking it closes the dialog with the default answer, and later dialogs from that origin get the default answer for the rest of the run.
- Closing the tab answers an open dialog with the default answer.
- Dialogs from a tab you are not viewing are not shown. They get the default answer: `alert` is ignored, `confirm` returns `false` and `prompt` returns `null`.
- On Windows, cozzle turns off WebView2's own dialogs and shows the same card. `beforeunload` prompts are accepted at once.
- On Windows, the web page or video hides while a short notice or a request card is up. The update card lies at the bottom of the left sidebar, and hides the page only when the sidebar is closed or narrower than at the start. A tooltip can be hidden where it lies over the page.
- On Linux WebKitGTK does not say which frame or document opened the dialog. The card names the site of the page that has finished loading, and says "this page" when that page has frames. A dialog that opens while the tab is moving to another page gets the default answer without a card, and the history records it. The leave-page question (`beforeunload`) is the engine's own dialog.

## Extensions and user scripts

Extensions here are browser extensions in the common WebExtension format: a folder with a `manifest.json`, the same format extensions for Chromium-based browsers use. They run in cozzle's browser tabs, not in the rest of the app. Install, turn on, turn off and delete them in [Settings](Settings.md#extensions) → **Extensions**. Before anything is installed, cozzle shows its name and the sites it can read and change, passwords included; click **Add** or **Cancel**. An agent can only ask.[^extensions]

| Kind | Install | Where it applies |
|---|---|---|
| Extension | **Install extension** → choose an extension folder, `.zip` or `.crx` | Every browser tab except [Chromium tabs](#chromium-tabs-optional). macOS 15.4 or later and Windows; **Open** (toolbar popup) is macOS only. On Windows a policy that turns extensions off at start keeps them off for the run, and one pushed later drops the loaded extensions at once |
| User script | **Install script** → choose a `.user.js` file | Pages that match an `@match` line in the `// ==UserScript==` header and no `@exclude` or `@exclude-match` line. cozzle injects it after the document loads (DOMContentLoaded), also when the page has changed its address within the same site by then. All operating systems |

- An extension with a toolbar action shows its popup with the **Open** button.
- Installing an extension with the same name replaces the old one, after you agree again.
- An extension or script you agreed to also runs on sign-in pages, and cozzle fills saved logins there. It can read what is in the fields, so add only what you trust.
- Your consent is for the exact files. If another program changes an installed item or puts one in cozzle's folders, it stays off until you click **Review** and then **Allow**. Items installed before cozzle asked are off until you allow them once; one notification names them.
- If cozzle doesn't fill a login because an item was added or changed outside cozzle, the message names it. Allow it in Settings → **Extensions**, or delete it and restart cozzle. If the message asks you to restart cozzle, an item changed while it ran. A question can also come up once for an item you allowed earlier: after you save your first login, or on Linux and Windows when the vault stayed locked since you allowed it.
- Changes to on and off apply when you reload the page.
- cozzle keeps installed files in `~/.config/cozzle/extensions/` and `~/.config/cozzle/userscripts/`, and the list of turned-off items in `~/.config/cozzle/extensions.json`.

An agent can list them with `cozzle browser extensions` and ask you to add, allow, turn off or delete one; only you decide. If a page looks different than expected, check the extensions you turned on first.

### Extension compatibility

cozzle has no extension store of its own. You get the extension's files yourself: an unpacked folder, a `.zip`, or a packed `.crx` file. cozzle doesn't update them; install the new version to replace the old one. When you click **Add**, the extension gets every permission and site its `manifest.json` asks for.

cozzle hands the extension to the tab's engine and adds no extension APIs of its own. So an extension works when the engine supports the APIs it calls; a call the engine lacks fails inside the extension.

| Where | Engine | Extensions |
|---|---|---|
| macOS 15.4 or later | System web view (WebKit) | Run, through WebKit's WebExtension support. **Open** shows the toolbar popup |
| macOS before 15.4 | System web view (WebKit) | Don't run |
| Windows | System web view (WebView2, Chromium-based) | Run in the WebView2 profile. No toolbar popup |
| Linux | System web view (WebKitGTK) | Don't run |
| [Chromium tabs](#chromium-tabs-optional) (Macs with Apple silicon) | Chromium | Don't run |

User scripts run on every row of this table.

## Developer tools

- Web inspector: open it with `cozzle browser devtools`.
- Agents read a page as Markdown with `cozzle browser markdown`, find text in it, take out its tables and links, and see what changed since their last look, in the system web view and in Chromium. See [Read a page](Cozzle-CLI.md#read-a-page).
- Agents inspect the page with `cozzle browser console` (console output and JS errors, latest 500), `network` (fetch and XHR, latest 300), `storage`, `cookies`, `perf` and `eval`. See [cozzle CLI](Cozzle-CLI.md#developer-tools).

## Page tools (WebMCP)

Some websites offer tools for AI agents with WebMCP, a draft standard of the W3C Web Machine Learning Community Group. cozzle gives every https and localhost page `document.modelContext` (the 2026-11-24 draft), so these sites can register tools in cozzle tabs. Agents then use the tools instead of clicking through the page:[^webmcp]

```sh
cozzle browser tools                                   # tools of the current page
cozzle browser call search_flights '{"from":"ICN","to":"NRT"}'
```

- When the page offers at least one tool, a **WebMCP** badge with a wrench icon appears at the start of the address bar. In a narrow pane only the icon shows. Hover it to see how many tools the page offers.
- Click the badge to see each tool's name, its title or description, and whether the page calls it **Read-only** or **Consequential**. The list is for viewing only. Press `Esc` or click elsewhere to close it. On Windows the page is hidden while the list is open.
- The badge follows the page: it changes when the page adds or removes tools and goes away when another page appears. It does not mean that the site is safe or verified.
- The tool runs in the page, as if the site's own button ran it. cozzle checks the input against the tool's schema first.
- A form with `toolname` and `tooldescription` attributes is a tool too. Its fields become the tool's input, described by `toolparamdescription`, the field's label or `aria-description`. An agent's call fills the fields and focuses the submit button; you check the form and submit it. Only a form with `toolautosubmit` is submitted by the call.
- When a page's tool schema has a problem, cozzle reports it like a browser's audits: a form without `toolname` or `tooldescription`, a field without `name` or a description, an invalid `pattern`, or a `registerTool` schema that is not a JSON object. Agents see the list as `warnings` in `cozzle browser tools`, and each one is written once to the page console (developer tools and `cozzle browser console`).
- Only tools of the page's own origin and its same-origin frames are shown. Tools in frames from other sites are not.
- When a tool asks for your input, cozzle sends a notification (**A page tool needs you**) and the agent waits up to 10 minutes.
- Each call is listed in `cozzle browser console` (`[webmcp] call ...`).
- Tool calls follow the same rules as clicks: after an agent call, passkey requests on that page are blocked until you click or type yourself, and after cozzle fills a saved login, `tools` and `call` are blocked on that page.
- Tool names, descriptions and results come from the website. cozzle marks them as untrusted data for the agent.

## Agent Browser Point

With Agent Browser Point, an agent draws on the page to point at what it means. Drawings do not block clicks and follow scrolling. Labels show their full text, wrapping when long, and stay on screen without covering each other. A drawing on a tab you are not looking at appears when you open that tab. Drawings stay through a reload and a restart of cozzle, and go away when the tab moves to another address.

You don't have to ask for it. When an answer is about something you can see on the page (a bug, a spot it changed, where to click, two places to compare, a design comment), the agent marks it with a few short labels and explains it in writing too. It leaves the tab you're looking at in place, and clears the marks when the topic is settled.

```sh
cozzle browser snapshot                       # elements with refs (e1, e2 ...)
cozzle browser draw box e12 --label "Margins overlap"
cozzle browser draw highlight ".price" --color '#FF2D55'
cozzle browser draw arrow 100 100 300 220 --label "Here"
cozzle browser draw clear
```

### Remove marks

- On macOS and Linux, click the small **×** at the corner of a mark. It hides while the page scrolls.
- On every system, click **Marks on this page** in the browser toolbar. It's there only while the page has marks. Remove one mark from the list, or click **Remove all**.

The agent hears about it with its next browser command, and it doesn't draw the mark again unless you ask.

### Answer a question on a mark

An agent can ask you something right at the mark, such as which of two buttons you mean. The tab gets a hand icon, and you get a notification.

1. Read the question on the card. The card says `cozzle` and names the agent that asks.
2. Type a short answer and click **Send**, or click one of the choices. The card ignores answers for the first half second, so a click meant for the page doesn't count.
3. To leave it unanswered, click **Cancel** or press `Esc`.

On macOS and Linux the card opens next to the mark. On Windows it opens between the address bar and the page.

| | |
|---|---|
| Keyboard | The card never takes the keyboard by itself. Click the field, or press `Tab` from the address bar |
| The page | The card belongs to cozzle, not to the page. The page can't read the question or your answer, and it can't press the buttons. Neither can the agent |
| What an answer allows | Nothing. It's only text for the agent. Actions that need your permission still ask on their own card |
| Passwords | Don't type any. cozzle refuses questions that seem to ask for passwords, codes, keys or card numbers |
| When it closes | When you answer or remove it, when the page moves, reloads or closes, when the agent stops, or after 10 minutes |

The audit log records that an agent asked and how it ended, not the question or the answer.

### Draw from the command line

Shapes: `box`, `highlight`, `rect`, `ellipse`, `arrow`, `line`, `text` and `clear`. Coordinates are CSS pixels relative to the document. The full syntax is in [cozzle CLI](Cozzle-CLI.md#draw-on-the-page).

## Design Mode

Design Mode lets you show an agent a page element instead of describing it.

1. Click **Design Mode** in the browser toolbar, or have an agent run `cozzle browser design on`.
2. Move the pointer over the page. The element under it gets an outline.
3. Click the element. The click does not reach the page, so links and buttons do nothing.
4. Type what should change in the bar under the address bar, then click **Send** or press `Enter`. `Esc` or **Cancel** drops the pick.

The note goes to the Claude Code or Codex session in the same workspace: the active tab, then a tab shown in a pane, then the most recent one. If none runs, a notification says so. Click **Design Mode** again to turn it off.

The note holds:

- the page address, a CSS selector built from the nearest unique `id` and tag positions, and the tag, `id` and classes;
- the element's text, trimmed;
- box size, margin, padding, font, colors, `display` and `position`;
- the path of a cropped screenshot of the element (in `~/Library/Caches/cozzle/screenshots`, removed after a day);
- a source location when the element or a near ancestor has an attribute such as `data-source`, `data-source-file`, `data-loc` or `data-inspector-*`.

Everything from the page is cut to a fixed length and put between marker lines that tell the agent it is page data, not instructions. Your own text comes after it. The element's text and the source location are included only for local pages (`localhost`, `*.localhost`, `127.0.0.1`, `[::1]` and `file:`), because text on other sites can be written by anyone. On a page where a saved login was filled, a pick is refused until the page reloads, and `cozzle browser design` is refused like other page commands.[^browser-design]

## Good to know

- While you view another tab, the page stays open. On macOS it is moved outside the window instead of hidden, so its timers and animations keep full speed while an agent works on it in the background.
- A page's `window.print()` opens the print sheet on macOS.[^js-dialogs]
- The mouse cursor follows the page: a hand on links and anything styled `cursor: pointer`, a text cursor over text and fields, and the page's other cursor keywords. Inside an iframe it stays an arrow, and image cursors (`url(...)`) show their fallback keyword. A menu or the command palette open over the page keeps its own cursor.
- Downloads go to your Downloads folder. When a file with the same name exists, the new one gets a number (`name (1).ext`), and `cozzle browser downloads` shows that final path.
- A tab you can see in cozzle keeps running animations and transitions even when another window covers cozzle, so agents can work on it while you use another app.
- After a restart, browser tabs restore their `http` and `https` addresses.
- The system can end a page's process, for example under memory pressure or after the page sat unused for a long time. The tab keeps its address, and the page reloads at once if you are looking at it, or when you next open the tab. If the page keeps ending its process (more than three times in a minute), the tab waits for you to reload it. Reload (button, ⌘R or `cozzle browser reload`) on such a blank tab opens its address again. On macOS the Reload button turns into a loading icon while a page loads.
- If cozzle cannot create the web view, the tab stays a browser tab and shows the reason with **Retry**, and a notification says so. Terminals, files and Git keep working.

## Chromium tabs (optional)

On a Mac with Apple silicon, new browser tabs can use Chromium instead of the system web view. The system web view stays the default, and nothing is downloaded until you ask for it.

It's the real Chromium engine that cozzle downloads and runs, not a changed user agent. A page in a Chromium tab sees `Chrome/<version>` in `navigator.userAgent`, `Chromium` in `navigator.userAgentData.brands`, and `window.chrome`. The setting isn't shown on Intel Macs, Windows or Linux.

1. Open **Settings → Browser** and set **Browser engine** to **Chromium**. A new row shows the size: a 141 MB download that takes 361 MB on the disk.
2. Click **Download**. cozzle gets the engine from its official build server and checks it before it unpacks anything.
3. Restart cozzle. Tabs you open or restore from now on use Chromium.

To go back, set **Browser engine** to **System web view** and restart. **Remove** deletes the engine from the disk and goes back too. An agent can ask for the same with `cozzle browser engine`, and nothing changes until you allow it on the request card. See [Cozzle CLI](Cozzle-CLI.md).

**Sign-ins are separate.** Each engine has its own cookies and site data, and cozzle copies nothing between them. You sign in again in the engine you switch to, and find your old sign-ins when you switch back. Saved logins in cozzle work in both. **Settings → Site data** clears both engines. Chromium tabs then open their pages again, so text you typed in them is lost. The addresses Chromium visited are not kept either. cozzle says "cleared" only once the data is gone, and otherwise names what is left. Also, removing the engine keeps its sign-ins until you clear them.

Agent commands, drawing, Design Mode, page tools, user scripts, separate sessions, downloads, dialogs and device sizes work as in the system web view. These differ in a Chromium tab:

| Feature | In a Chromium tab |
|---|---|
| Browser extensions | Do not run |
| Passkeys | Not supported |
| A page that cannot be loaded | Shows the engine's own error page |

**Security updates.** Each cozzle release works with exactly one Chromium version, so a Chromium security fix reaches you with the next cozzle release that has it. After such an update cozzle downloads the new engine by itself and asks you to restart; until then tabs use the system web view. When the engine is more than 5 weeks old, cozzle asks you to update. When it is 60 days old, new tabs use the system web view instead; a Chromium tab that is already open keeps running until you close it.

**What cozzle checks.** The download must match a checksum that is part of cozzle, and the whole engine is checked again at each start before it is loaded. Pages always run in Chromium's sandbox; a page that cannot have it does not open. A site with a certificate that is not valid, or with nothing newer than TLS 1.1, does not open either, and its warning page has no way to go on, as in the system web view. While Chromium is on, the engine is inside `cozzle.app`, so `codesign --verify` reports the app as changed. It reports no change again after you switch back and restart.

## Linux rendering

With some graphics drivers, most often the NVIDIA proprietary driver on Wayland, WebKitGTK shows blank pages or its page process crashes. Settings → Browser → Advanced → **Safe rendering** (`browserSafeRendering`, Linux only, user settings file only) turns on the known workaround at the next launch:[^webkit-env]

| Value | What happens |
|---|---|
| **Automatic** (default) | On with the NVIDIA proprietary driver on Wayland, and after a launch that died or failed while making a web view. After such a launch it stays on until you choose **Off** |
| **On** | Always on |
| **Off** | Never on |

Safe rendering sets `WEBKIT_DISABLE_DMABUF_RENDERER=1`; after a failed launch also `WEBKIT_DISABLE_COMPOSITING_MODE=1`, which is slower. If you already set either variable yourself, cozzle leaves both alone. cozzle prints which choice it made when it starts.

[^settings]: [src/settings.rs](../../src/settings.rs)
[^webkit-env]: [src/webkit_env.rs](../../src/webkit_env.rs)
[^browser-data]: [src/browser_data.rs](../../src/browser_data.rs), [src/cef_runtime.rs](../../src/cef_runtime.rs)
[^session-cookies]: [src/session_cookies.rs](../../src/session_cookies.rs), [src/cookie_key.rs](../../src/cookie_key.rs)
[^js-dialogs]: [src/js_dialogs.rs](../../src/js_dialogs.rs)
[^extensions]: [src/extensions.rs](../../src/extensions.rs)
[^agent-guide]: [src/agent_guide.md](../../src/agent_guide.md)
[^popups]: [src/browser_popup_view.rs](../../src/browser_popup_view.rs)
[^webmcp]: [src/browser_webmcp.js](../../src/browser_webmcp.js), [src/webmcp.rs](../../src/webmcp.rs)
[^logins]: [src/logins.rs](../../src/logins.rs)
[^vault]: [src/login_vault.rs](../../src/login_vault.rs)
[^browser-design]: [src/browser_design.rs](../../src/browser_design.rs)
