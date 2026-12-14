# Mindbench

**A desktop app for [Lumo Code](https://proton.me/blog/lumo-code-api), Proton's
open-source coding agent.** Mindbench is a workbench for working with an AI agent:
chats and coding sessions side by side, tool calls with diffs, permission prompts,
the agent's plan, usage bars, and screens for skills, plugins and MCP servers.

> Formerly called Lantaarn (version 0.1.0).

> **Not an official Proton product.** Mindbench is an independent, community-made
> app. "Lumo" and "Proton" are only used to say which program it works with.

![Coding session: a proposed edit shown as a diff, waiting for permission](docs/code.png)

<table>
  <tr>
    <td><img src="docs/chat.png" alt="Chat: pick a chat in Mindbench or Lumo's own chat"></td>
    <td><img src="docs/usage.png" alt="Usage limits popover with bars for today and this week"></td>
  </tr>
</table>

<sub>Screenshots use Lumo Code's built-in `mock` provider, so no model was called.</sub>

## Features

- **Code**: open a project folder and work with Lumo Code in it. Replies stream in,
  tool calls show as cards, file edits as diffs, and nothing is changed without your
  permission (unless you pick another mode). The agent's plan is shown above the
  message box.
- **Backup AIs**: put several AIs in order (Lumo, Claude, OpenAI, OpenRouter, a
  local model). When one runs out of tokens, credits or its limit, Mindbench goes on
  with the next one in the same conversation.
- **Local model in one click**: Mindbench finds Ollama or LM Studio on your
  computer, lists their models and uses the one you pick; with Ollama it can download
  one for you. Free, and your conversations stay on your computer. See
  [Local model](#local-model).
- **Images and files in a message**: paste or drop screenshots and text files into
  the message box, or use the 📎 button. Type `@` to point Lumo at a file in the
  project.
- **Changes per session**: a panel lists every file Lumo changed in the session,
  with buttons to open it in your editor, show it in its folder, or revert it. A
  revert only happens while the file is still exactly as Lumo left it, so your own
  later edits are never overwritten.
- **Search all conversations**, in Chat and every project, also those from your other
  devices (including projects not linked here yet), and open a result.
- **Carry on on any device**: the same conversation, within seconds, through a folder
  you sync yourself (Syncthing, Nextcloud, a NAS), encrypted with your passphrase.
- **Notifications** when Lumo finishes a long task (15 seconds or more) or asks for
  permission while you work in another window.
- **Export a conversation as Markdown**, with messages, tool calls and diffs.
- **Command palette and shortcuts**: Ctrl+K (⌘K on a Mac) for every action.
- **Chat**: conversations without a project, read-only, through Lumo Code. Or open
  **Lumo's own chat** (lumo.proton.me) in a window of its own, which works with any
  Proton account, the free plan too.
- **Usage at a glance**: bars for today, this week and the session's context, with
  when they reset, in the sidebar and behind the ring next to the message box.
  Lumo's own remaining limits appear there too when Lumo sends them.
- **Skills, plugins and MCP servers**: list, add and create them, using Lumo Code's
  own folders and commands. **Skills written for Claude work too**, and Mindbench
  links yours in a few clicks: see [Claude skills](#claude-skills).
- **Updates from GitHub**: Mindbench checks for a newer version and installs it in
  one click. Every update is signed and checked before it is installed.
- Dutch and English, dark and light.

## Install

1. Install **Lumo Code** first, with Proton's installer (see the
   [Lumo Code announcement](https://proton.me/blog/lumo-code-api)). Mindbench finds
   `lumo` on your `PATH` or in `~/.local/bin`; otherwise set its path in Settings.
2. Download Mindbench from the [Releases](https://github.com/wwoutt/mindbench/releases)
   page:

   | System | File | Updates itself |
   |---|---|---|
   | Linux, any distribution (recommended on Fedora Atomic, Bazzite, SteamOS and other immutable systems) | `Mindbench_x.y.z_amd64.AppImage` | yes |
   | Debian, Ubuntu, Mint | `Mindbench_x.y.z_amd64.deb` | yes |
   | Fedora, openSUSE | `Mindbench-x.y.z-1.x86_64.rpm` | yes |
   | Windows | `Mindbench_x.y.z_x64-setup.exe` or `.msi` | yes |
   | macOS | `Mindbench_x.y.z_universal.dmg` | yes |

   For the AppImage: make it executable (`chmod +x Mindbench_*.AppImage`) and start
   it. [Gear Lever](https://flathub.org/apps/it.mijorus.gearlever) can add it to
   your app menu.

   The Windows and macOS builds are made by GitHub Actions but haven't been tried on
   those systems yet. Reports are welcome.
3. Sign in to Lumo or set up another provider, in a terminal:

   ```bash
   lumo login     # your Proton account
   lumo setup     # or pick a provider (Anthropic, OpenAI, OpenRouter, Ollama, ...)
   ```

   Lumo Code with Lumo as the model needs a Proton plan that includes the Lumo API.
   On the free plan, use **Open Lumo chat**, another provider, or a free
   [local model](#local-model) (no sign-in needed).

## Claude skills

Skills made for Claude (Claude Code, the Claude apps) work in Mindbench without
changes. A skill is the same thing in both: a folder with a `SKILL.md` that starts
with a `name` and a `description`, plus any files it needs. Lumo Code reads that
format, and Mindbench shows the skills it finds in the `/` menu of the message box
and under **Skills & plugins**.

| Where the skill is | Used by Mindbench |
|---|---|
| `.claude/skills/<name>/` in a project | yes, in that project, nothing to do |
| `.lumo/skills/` or `.agents/skills/` in a project | yes, in that project |
| `~/.lumo/skills/<name>/` | yes, in every project and chat |
| `~/.claude/skills/<name>/` (your personal Claude skills) | after linking it (see below) |
| Skills inside installed Claude plugins | after linking it (see below) |

**Linking your Claude skills:** open **Skills & plugins**. Under **Claude skills**
Mindbench lists the skills it finds in `~/.claude` (your own and those of installed
plugins). Tick the ones you want, or **Select all**, and click **Link**. Mindbench puts
a link to each skill's folder in `~/.lumo/skills`, so Lumo uses it in every project
and chat. **Unlink** removes only that link; Claude's own folders are never changed.

Without Mindbench, the same in a terminal:

```bash
mkdir -p ~/.lumo/skills
for d in ~/.claude/skills/*/; do ln -s "$d" ~/.lumo/skills/; done
```

A linked skill stays in step with the Claude one: edit it in one place. To use a
skill, type `/` in the message box and pick it, or just ask for what it does: Lumo
picks a skill by its description, as Claude does. Instructions in a skill that name
Claude-only tools are read by Lumo as plain text, so a skill that depends on such a
tool may need a small edit.

## Backup AIs

In **Settings > AIs and backups** you set a main AI and as many backups as you like,
in order. Each one is a Lumo Code provider with a model: Lumo, Claude (`anthropic`),
OpenAI, OpenRouter, Ollama or LM Studio.

When the AI in use can't go on, Mindbench starts Lumo Code with the next AI, opens
the same conversation there and asks it to carry on. The new AI gets the whole
conversation so far. A note in the conversation says which AI took over and why.

Mindbench moves on when:

- the AI has no tokens, credits or quota left (HTTP 402 or 429, "insufficient
  credits", "exceeded your quota", a usage limit);
- your Lumo plan doesn't include the Lumo API;
- the AI isn't set up (no API key, not signed in, HTTP 401 or 403).

Lumo Code itself waits and tries again up to 10 times when an AI is rate limited.
Mindbench doesn't wait when the reason is used-up tokens or credits, or when the
wait is 20 seconds or more; it switches at once. Other errors (a file that isn't
there, a context that's too long) don't switch.

The chat header shows which AI is working; pick another there to switch by hand.
Switch off **Switch by itself** to get a "Continue with the next AI" button instead.
The next session starts with the main AI again.

### Adding an AI

**+ Add an AI** (or **Set up…** next to an AI) opens a window in three steps:

1. **Pick the provider**: Lumo, Claude, OpenAI, OpenRouter, Groq, Gemini, Ollama or
   LM Studio.
2. **Set it up.** Mindbench first checks whether the provider already works (a key
   from `lumo setup` or an environment variable counts). If not:
   - **Lumo**: sign in with Proton; Lumo Code opens your browser (`lumo login`). If
     you're signed in but your plan has no Lumo API, Mindbench says so.
   - **Claude, OpenAI, OpenRouter, Groq, Gemini**: paste an API key. Mindbench checks
     it with the provider right away and only saves it when it works. Groq and Gemini
     keys are free, without payment details (see [Free AIs](#free-ais)).
   - **Ollama, LM Studio**: start the program and load a model; no key.
3. **Pick a model** from the list the provider itself gives (`lumo models`), with a
   search field, or type another name. For Claude, Lumo Code can't fetch Anthropic's
   list; Mindbench asks Anthropic itself when it has your key, and otherwise offers
   the current Claude models. Models you can use for free come first, with their free
   limits. Add it as a backup or make it the main AI.

The model fields in the list of AIs also suggest the provider's models, and show
whether each AI works.

### Keys

A key you enter in Mindbench is kept in your **system keyring** (GNOME Keyring or
KWallet on Linux, the Keychain on macOS, the Credential Manager on Windows), never
in a file, a setting or the repository. Mindbench hands it to Lumo Code as the
environment variable Lumo Code reads (`ANTHROPIC_API_KEY`, `OPENAI_API_KEY`,
`OPENROUTER_API_KEY`, `GROQ_API_KEY`, `GEMINI_API_KEY`) when it starts Lumo Code with
that provider; it goes nowhere else (and into the sync folder only encrypted, when you
share keys). **Remove the saved key** in the same window deletes it again.

Keys set the usual way, with `lumo setup` or as environment variables, keep working.
A local model needs no key and makes a free last backup: use **As backup** in the
local model list.

### Free AIs

Mindbench is made to get as much as possible out of free accounts, one per provider
(more accounts at one provider is against their terms). Free today, with limits that
the providers change now and then (Mindbench keeps them, with where they come from, in
`src/lib/freeAis.ts`):

| AI | Free limit | Note |
|---|---|---|
| Lumo | your Proton plan's (Lumo Code reports it) | end-to-end encrypted |
| Groq | 10 requests a minute, 100 a day, per model | |
| OpenRouter, models ending in `:free` | 20 a minute, 50 a day (1,000 once you bought 10 credits) | some free models log prompts: check the model's page |
| Gemini | per model, shown in Google AI Studio | Google may use what you send for free to improve its products: not for private code |
| Ollama, LM Studio | none, runs on your computer | |

Lumo Code has no provider of its own for Groq and Gemini. When you add one, Mindbench
adds it to `~/.lumo/providers.json` (`base_url` and `api_key_env`, no key). It never
changes or removes what is there: a provider you set up yourself under the same name
stays yours, and a file that isn't valid JSON is left alone (Mindbench says so).

## Conversations on other devices

Start a conversation on your laptop and carry on on your desktop: the same
conversation, not a copy, a few seconds after the last turn. Mindbench does this
through a folder you sync between your devices yourself: with
[Syncthing](https://syncthing.net/), Nextcloud, a network share or a NAS. Mindbench has
no server or account of its own, and everything in the folder is encrypted.

1. In **Settings > Other devices**, choose the synced folder. Use a folder just for this.
2. Check **This device's name**; it starts as the computer's name with four random
   characters. The other devices show it where a conversation was last used.
3. Set a passphrase (at least 10 characters), the same one on each device.
4. Do the same on your other devices, with the same synced folder.

How it works:

- Every two seconds, and right after each turn, Mindbench writes what this device's
  conversations gained into the folder, and takes in what the other devices' gained.
  Lumo Code only ever adds to a session file, so only the new part travels: a small
  encrypted *segment* per turn.
- Your conversations are in your list as usual, with their project. A conversation last
  used elsewhere shows ⇄; hover it to see where. Open it and carry on: Lumo Code picks up
  the same session, with its whole history, on whichever AI you use there.
- A project is the same project on every device when it has the same git remote
  (`origin`) or, without one, the same folder name. Projects that match link by
  themselves. Others show up under **Other devices** in the sidebar, where you can read
  their conversations and link the project to a folder on this device. Chats (the Chat
  side) always match.
- While a turn runs on one device, the others show **Busy on …** and wait; the turn
  appears as soon as it ends, and then you carry on. If two devices go on in the same
  conversation at once (for example both offline), the newest turn wins on every device
  and the other version is kept under **Other devices > Forks**, to read. Nothing is lost.
- **Search** (Ctrl+Shift+F) finds conversations from every device. Those in a project
  that isn't linked here yet are decrypted on this device to search them, never written
  out in plain text; open one to read it, and link its project to carry on.
- Only the conversation travels, not your project's files: keep those in sync with git
  (or Syncthing) yourself.

For switching within seconds, turn on **Watch for Changes** for the folder in Syncthing
and set **fsWatcherDelayS** (folder, Advanced) to 1, on every device and on the NAS. By
default Syncthing waits 10 seconds before it sends a change.

Encryption: the folder holds `mindbench-vault.json` (a random vault key, wrapped with a
key from your passphrase through Argon2id, 64 MiB, 3 passes) and
`mindbench-conversations/<id>/<segment>.seg` files, each sealed with XChaCha20-Poly1305
under the vault key. Folder names are keyed hashes of the session ids, so the
conversation files show no titles, project names, paths, device names or session ids.
(The settings file next to them shows which device wrote it last; see below.) Changing the
passphrase only rewraps the vault key. Mindbench refuses a folder inside `~/.lumo` (or
one that contains it). Clear the folder field to stop.

Mindbench 0.4 put plain copies in `<folder>/<device name>/`; each device removes its own
once it runs 0.5. Update all devices: 0.4 can't read the new format.

### Sharing settings and keys

The passphrase also shares your settings and API keys, so you set them up on one
device only. To change the passphrase, change it on one device and then enter the new
one on the others.

- Shared: the AIs (main AI, backup AIs, models), switching by itself, the options, the
  notifications and updates switches, the usage budgets, and the API keys Mindbench
  keeps in the keyring (Claude, OpenAI, OpenRouter).
- Not shared: Lumo Code's Proton sign-in (`lumo login`, kept by Lumo Code in `~/.lumo`;
  sign in once on each device), folders, the path to `lumo`, the device name and the
  language.
- Everything goes into one file, `mindbench-settings.enc` in the sync folder,
  encrypted with XChaCha20-Poly1305. The key comes from your passphrase through
  Argon2id (64 MiB, 3 passes, a fresh salt each time). Which device wrote it last
  and when is readable but bound to the data, so it can't be changed unnoticed.
- The passphrase never goes into the folder: each device keeps it in its own system
  keyring. The keys move between the keyring and the file in Mindbench's Rust side and
  never reach the window. Anyone who has the file and your passphrase can read your
  keys, so pick a passphrase you don't use elsewhere.
- Every minute Mindbench takes over newer settings from another device (and restarts
  Lumo Code if the AI changed), then shares its own if they changed. The last change
  wins. A device joining takes over what was shared first and adds the keys only it
  had. A key you delete on one device, delete on the others too.

## Keyboard shortcuts

| Keys | Does |
|---|---|
| Ctrl+K | Command palette: every action, project and recent session |
| Ctrl+N | New session (or new chat) |
| Ctrl+Shift+F | Search all conversations |
| Ctrl+1 / Ctrl+2 | Chat / Code |
| Ctrl+J | Changes in this session |
| Ctrl+Shift+E | Export the conversation as Markdown |
| Ctrl+, | Settings |

On a Mac, use ⌘ instead of Ctrl.

## Local model

A model on your own computer costs nothing, needs no account and keeps your
conversations off the internet. Lumo Code talks to [Ollama](https://ollama.com) and
[LM Studio](https://lmstudio.ai); Mindbench sets that up for you.

1. Install and start Ollama or LM Studio.
2. In Mindbench, open **Settings**. Under **Local model** it shows what it finds.
3. With Ollama, pick a suggested model (or type a name from the
   [Ollama library](https://ollama.com/library)) and click **Download**. In LM Studio,
   download and load a model in LM Studio itself, then click **Search again**.
4. Click **Use** next to a model. New sessions and chats use it from then on.

Mindbench only contacts `127.0.0.1` for this, at the addresses Lumo Code's `ollama`
(port 11434) and `lmstudio` (port 1234) providers use. Local models are slower and
less capable than Lumo or Claude, especially without a fast graphics card; pick one
that handles tool calls (the suggestions do).

## Your keys and privacy

- **Mindbench never reads Lumo Code's keys or sign-in.** Those stay where Lumo Code
  keeps them: in `~/.lumo` (set with `lumo login` / `lumo setup`) or in environment
  variables. An API key you enter in Mindbench itself goes into your system keyring,
  never into a file, and only to Lumo Code (see [Keys](#keys)). Of Lumo Code's settings, Mindbench only reads `provider` and `model`
  from `~/.lumo/config.json`. For Claude skills it reads only the `SKILL.md` files in
  `~/.claude`, never Claude's sign-in or settings.
- Conversations are stored by Lumo Code on your computer (`~/.lumo/sessions`). When
  you are signed in to Lumo, Lumo Code also keeps an end-to-end encrypted copy in your
  Lumo account; switch on **Local only** in Settings to stop that.
- With a sync folder set, Mindbench puts your conversations there, encrypted with your
  passphrase, and nothing else from `~/.lumo` (see
  [Conversations on other devices](#conversations-on-other-devices)). Mindbench itself
  sends nothing over the network for this; your sync program does. Shared settings and
  API keys also only go there encrypted (see
  [Sharing settings and keys](#sharing-settings-and-keys)).
- Images in replies are not loaded from the internet, so a reply can't send data out
  through an image address (for example after Lumo read a booby-trapped file).
- The Lumo chat window is Proton's own website. It gets none of Mindbench's
  permissions, so the site can't reach your files or the app.
- Apart from the Lumo chat window, Mindbench itself connects only to GitHub, to look
  for updates (switch off in Settings > Updates), and to Ollama and LM Studio on your
  own computer (`127.0.0.1`) when you open Settings. Lumo Code connects to the
  provider you chose, as it does without Mindbench.

### For contributors: keeping secrets out of the repository

The repository has a check that refuses commits with API keys, tokens, private keys
or personal details:

- `.githooks/pre-commit` runs `tools/check-secrets.sh` on what you stage. `npm
  install` switches the hook on (`git config core.hooksPath .githooks`).
- It blocks key files (`*.key`, `.env`, `credentials.json`, ...) and anything that
  looks like an Anthropic, OpenAI, OpenRouter, GitHub, AWS, Google or Slack key, a
  private key or a Tauri signing key.
- Words of your own (your e-mail address, say) go one per line in
  `.git/info/private-words`. That file stays on your computer; Git never commits it.
- GitHub runs the same check on every push (`.github/workflows/checks.yml`) and
  before every release.
- Run it by hand with `npm run check:secrets`.

If a key does slip into a commit, revoke it with the provider straight away: removing
it from the repository doesn't make it secret again.

## How it works

Mindbench doesn't change or bundle Lumo Code. It starts `lumo acp` and talks to it
over the [Agent Client Protocol](https://agentclientprotocol.com) (ACP), the same
way editors such as Zed do. So everything Lumo Code can do (models, skills,
plugins, MCP servers, hooks, the privacy guard, session sync) keeps working, and a
new Lumo Code needs no new Mindbench.

- One `lumo acp` process per project folder; it holds that folder's sessions.
  Sessions are listed with ACP `session/list` and reopened with `session/load`.
- Chats run in a folder of Mindbench's own (`<app data>/chats`), read-only
  (`--mode plan`) and with the `minimal` harness, whose short prompt sets no coding
  rules.
- Settings (provider, model, privacy guard, local only, web search, reasoning)
  become `lumo` options.
- Skills come from the folders Lumo Code uses: `~/.lumo/skills`, and in a project
  `.lumo/skills`, `.agents/skills` and `.claude/skills`. Plugins, MCP servers and
  the account run the matching `lumo` commands.

<details>
<summary><b>Where the usage numbers come from</b></summary>

The usage card refreshes at start, after every reply, after signing in or out, and
every 5 minutes.

- **Account and plan**: `lumo whoami`, plus a plan check: Mindbench opens a throwaway
  Lumo session in its own cache folder (never synced, removed again). On a plan
  without the Lumo API that fails before any model is called, and the card says so.
- **Lumo API usage according to Proton**: tokens and calls per API key over the last
  30 days, from `lumo keys list`.
- **Tokens on this computer**: today, this week, 7 and 30 days, per provider and per
  day, added up from the replies in Lumo Code's session files.
- **Today / This week bars**: against budgets you set on the Usage page (blue, amber
  from 75 %, red from 90 %). Today resets at 00:00, the week on Monday 00:00.
- **Remaining Lumo limits**: Lumo's API sends `remaining_limits` with its replies;
  the newest one in the session files becomes a bar.
- **Context**: how full the session's context window is, and the cost when the
  provider reports it.

</details>

## Updates

At start and every 6 hours Mindbench reads `latest.json` of the newest GitHub
release. When there is a newer version a card appears in the sidebar; **Update and
restart** downloads it, checks its signature against the public key in
`src-tauri/tauri.conf.json`, installs it and restarts. A download that isn't signed
with the matching private key is refused. Running replies stop on restart; your
conversations stay saved.

## Development

Needs Node.js 20+ and Rust. On Linux also the WebKitGTK 4.1 development files
(`libwebkit2gtk-4.1-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`,
`libxdo-dev`, `libssl-dev`, `build-essential` on Debian/Ubuntu).

```bash
npm install                # also switches on the secret check
npm run tauri dev          # the desktop app
npm run dev:browser        # the UI in a browser, via tools/dev-bridge.mjs
npm test                   # unit tests (vitest)
cd src-tauri && cargo test # Rust tests
npm run tauri build        # packages for this platform
```

With the `mock` provider (Settings > Provider) Lumo Code answers without a model,
which is handy for trying the UI. In a mock session,
`!tool filesystem__fs_edit {"path":"a.txt","old_string":"a","new_string":"b"}` makes
it call a tool, so permission prompts and diffs can be seen.

### Making a release

1. Once: add two repository secrets, `TAURI_SIGNING_PRIVATE_KEY` (the contents of
   the private signing key, kept outside the repository) and
   `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (empty if it has none). Keep a backup of the
   private key: without it, installed copies can never be updated again.
2. Write what changed in `CHANGELOG.md` and rename its `## Unreleased` heading to the
   new version, e.g. `## 0.3.0`. That text becomes the release text on GitHub and the
   "What's new" text Mindbench shows before updating.
3. `npm version 0.3.0` checks that the changelog has that section, sets the version in
   `package.json`, `Cargo.toml` and `Cargo.lock`, commits and tags `v0.3.0`.
4. `git push --follow-tags`. The Release workflow checks for secrets, runs the tests,
   builds every platform and makes a draft release with the signed files and
   `latest.json`.
5. Check the draft on GitHub and publish it. Installed copies see it from then on.
   The tag holds the exact source of the release.

### Layout

| Path | What |
|---|---|
| `src-tauri/src/lib.rs` | Starts `lumo acp`, passes its JSON-RPC lines, runs `lumo` commands, skills, chat folder, Lumo chat window |
| `src-tauri/src/usage.rs` | Reads token use and limits from Lumo Code's session files |
| `src-tauri/src/local.rs` | Finds Ollama and LM Studio, downloads Ollama models |
| `src-tauri/src/claude.rs` | Finds Claude skills and links them into `~/.lumo/skills` |
| `src-tauri/src/files.rs` | Project files for `@`, reverting a file, opening files, saving an export |
| `src-tauri/src/search.rs` | Search in Lumo Code's session files (and, through `vault.rs`, the sync folder) |
| `src-tauri/src/sync.rs` | Sync folder check, device name, reading a session as steps |
| `src-tauri/src/vault.rs` | Conversations across devices: encrypted segments, taking over, forks |
| `src-tauri/examples/vault_cli.rs` | Dev only: `vault.rs` over stdin/stdout, for the dev bridge and tests |
| `src-tauri/src/share.rs` | Settings and keys shared through the sync folder, encrypted |
| `src/lib/rpc.ts` | JSON-RPC 2.0 over newline-delimited JSON |
| `src/lib/transcript.ts` | Turns ACP `session/update` into the chat's items |
| `src/lib/agent.ts` | One connection per folder: sessions, prompts, permissions, options |
| `src/lib/chat.ts` | Options and folder for chats |
| `src/lib/usage.ts` | Usage, plan check and limit bars |
| `src/lib/updater.ts` | Update check and install |
| `src/lib/local.ts` | Local models: find, download, use |
| `src/lib/attachments.ts` | Images, files and `@` mentions in a message |
| `src/lib/fallback.ts` | Backup AIs: when an AI has run out |
| `src/lib/freeAis.ts` | Free AIs and their free limits, with sources (for spreading work over them) |
| `src/lib/ai.ts` | Model lists per provider, keys, Proton sign-in |
| `src/components/AddAiDialog.vue` | The "Add an AI" window |
| `src-tauri/src/ai.rs` | `lumo models`, keys in the system keyring, `lumo login` |
| `src/components/AiChain.vue` | The list of AIs in Settings |
| `src/lib/changes.ts` | Files changed in a session, for the changes panel |
| `src/lib/exportMd.ts` | A conversation as Markdown |
| `src/lib/sync.ts` | Sync rounds every two seconds, busy marks, linking projects, shared settings |
| `src/lib/notify.ts` | Desktop notifications |
| `src/lib/shortcuts.ts` | Keyboard shortcuts |
| `src/lib/bridge.ts` | Tauri calls, or the dev bridge in a browser |
| `src/components/` | Sidebar, chat, tool cards, diffs, composer, usage, settings, skills & plugins |
| `tools/` | Dev bridge, version sync, release notes, secret check |
| `CHANGELOG.md` | What changed per version; the release text |
| `.github/workflows/` | Checks on every push; release builds on a version tag |

## License

Mindbench is free software under the [GNU General Public License v3.0 or later](LICENSE).
Third-party libraries keep their own licenses; see [THIRD_PARTY.md](THIRD_PARTY.md).

Made by [wwoutt](https://github.com/wwoutt) with the help of Claude (Anthropic).
