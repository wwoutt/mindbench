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
- **Chat**: conversations without a project, read-only, through Lumo Code. Or open
  **Lumo's own chat** (lumo.proton.me) in a window of its own, which works with any
  Proton account, the free plan too.
- **Usage at a glance**: bars for today, this week and the session's context, with
  when they reset, in the sidebar and behind the ring next to the message box.
  Lumo's own remaining limits appear there too when Lumo sends them.
- **Skills, plugins and MCP servers**: list, add and create them, using Lumo Code's
  own folders and commands. **Skills written for Claude work too**: see
  [Claude skills](#claude-skills).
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
   On the free plan, use **Open Lumo chat**, or another provider.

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
| `~/.claude/skills/<name>/` (your personal Claude skills) | not by itself: copy or link it to `~/.lumo/skills/` |
| Skills inside Claude plugins | not by itself: copy or link the skill folder to `~/.lumo/skills/` |

To make all your personal Claude skills available in every project:

```bash
mkdir -p ~/.lumo/skills
for d in ~/.claude/skills/*/; do ln -s "$d" ~/.lumo/skills/; done
```

A linked skill stays in step with the Claude one: edit it in one place. To use a
skill, type `/` in the message box and pick it, or just ask for what it does: Lumo
picks a skill by its description, as Claude does. Instructions in a skill that name
Claude-only tools are read by Lumo as plain text, so a skill that depends on such a
tool may need a small edit.

## Your keys and privacy

- **Mindbench stores no API keys and never reads them.** Keys stay where Lumo Code
  keeps them: in `~/.lumo` (set with `lumo login` / `lumo setup`) or in environment
  variables. Of Lumo Code's settings, Mindbench only reads `provider` and `model`
  from `~/.lumo/config.json`.
- Conversations are stored by Lumo Code on your computer (`~/.lumo/sessions`). When
  you are signed in to Lumo, Lumo Code also keeps an end-to-end encrypted copy in your
  Lumo account; switch on **Local only** in Settings to stop that.
- The Lumo chat window is Proton's own website. It gets none of Mindbench's
  permissions, so the site can't reach your files or the app.
- Apart from the Lumo chat window, Mindbench itself connects only to GitHub, to look
  for updates (switch off in Settings > Updates). Lumo Code connects to the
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
2. `npm version 0.2.0` sets the version in `package.json`, `Cargo.toml` and
   `Cargo.lock`, commits and tags `v0.2.0`.
3. `git push --follow-tags`. The Release workflow checks for secrets, runs the tests,
   builds every platform and makes a draft release with the signed files and
   `latest.json`.
4. Check the draft on GitHub and publish it. Installed copies see it from then on.
   The tag holds the exact source of the release.

### Layout

| Path | What |
|---|---|
| `src-tauri/src/lib.rs` | Starts `lumo acp`, passes its JSON-RPC lines, runs `lumo` commands, skills, chat folder, Lumo chat window |
| `src-tauri/src/usage.rs` | Reads token use and limits from Lumo Code's session files |
| `src/lib/rpc.ts` | JSON-RPC 2.0 over newline-delimited JSON |
| `src/lib/transcript.ts` | Turns ACP `session/update` into the chat's items |
| `src/lib/agent.ts` | One connection per folder: sessions, prompts, permissions, options |
| `src/lib/chat.ts` | Options and folder for chats |
| `src/lib/usage.ts` | Usage, plan check and limit bars |
| `src/lib/updater.ts` | Update check and install |
| `src/lib/bridge.ts` | Tauri calls, or the dev bridge in a browser |
| `src/components/` | Sidebar, chat, tool cards, diffs, composer, usage, settings, skills & plugins |
| `tools/` | Dev bridge, version sync, secret check |
| `.github/workflows/` | Checks on every push; release builds on a version tag |

## License

Mindbench is free software under the [GNU General Public License v3.0 or later](LICENSE).
Third-party libraries keep their own licenses; see [THIRD_PARTY.md](THIRD_PARTY.md).

Made by [wwoutt](https://github.com/wwoutt) with the help of Claude (Anthropic).
