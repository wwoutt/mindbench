# Mindbench

**A desktop app for [Lumo Code](https://proton.me/blog/lumo-code-api), Proton's
open-source coding agent.** Mindbench is a workbench for working with an AI agent:
chats and coding sessions side by side, tool calls with diffs, permission prompts,
the agent's plan, usage bars, and screens for skills, plugins and MCP servers.

**No Proton account needed.** Lumo Code is the engine that reads and changes files and
runs commands; which AI does the thinking is your choice: free AIs (Groq, Gemini,
OpenRouter), your own model server, a local model, your own key, or Lumo itself. Proton
sign-in, plan and limits only show when Lumo is one of your AIs.

**Chat without Lumo Code.** On a computer without Lumo Code, Chat still works: Mindbench
then talks to the AI itself (Groq, Gemini, OpenRouter, OpenAI, Magnitude or a local
model with Ollama or LM Studio), the same way the phone app does. Adding an AI, the
backup chain and the free limits work as usual. These chats, and Code conversations
with the own engine, are kept the way Lumo Code keeps its sessions (in
`~/.lumo/sessions`), so they show up in search, go to your other devices with sync
and can be continued there. Lumo Code's own sessions can be read with the own engine,
not continued; the own engine's conversations open with the own engine, also on a
computer with Lumo Code. **Settings → Engine** chooses per device: automatic (Lumo
Code when it's found), always Lumo Code, or always Mindbench's own engine.

Code without Lumo Code uses Mindbench's own engine (see
[docs/own-engine.md](docs/own-engine.md)): the AI gets tools that Mindbench runs itself.
It uses MCP servers of its own (see [MCP servers in the own engine](#mcp-servers-in-the-own-engine)),
reads web pages, uses skills, remembers facts about you and takes photos (see
[Web, skills, memory and photos](#web-skills-memory-and-photos-in-the-own-engine)),
and uses your Lumo Code plugins (see [Plugins in the own engine](#plugins-in-the-own-engine)).
Not in it yet: sub-agents (those stay with Lumo Code), and it hasn't been tried much
with real AIs or on Windows yet, so report what goes wrong.
It can list a folder, find files, search text, read a file, change files
(`edit_file` replaces one exact piece, `write_file` writes a whole file) and run
commands in the project folder (`sh`, or `cmd` on Windows; nothing can be typed into
them, stopped after 2 minutes unless the AI asks for up to 10, Stop ends the command
and what it started). The modes are those of Lumo Code: **Ask** shows each change as a
diff and each command, and waits for your OK (or "also later in this conversation",
or "always allow this command in this project"), **Files on their own** changes files
without asking but asks for commands, **Plan** only reads, **Everything on its own**
asks nothing. Risky commands (see "Asking before risky actions") always wait for your
OK, in every mode, and the engine itself refuses them without that OK. Each request is
kept within what the AI takes in one go: its context window and, on a free plan, its
tokens per minute (8,000 on Groq). With every AI, what the AI no longer needs is left
out of each request: a file read again goes once (the newest copy), tool output of
questions before the last one is shortened, and once a conversation gets long the
older tool output of the current one too. When the AI's room is still too small, an
AI for light work sums up the earlier turns, and the AI gets that summary from then on
(the chat still shows everything). A turn with three or more requests
says so, as free limits count each one. The AI follows the project's own instructions
for AI agents: `AGENTS.md`, `LUMO.md` and `CLAUDE.md` in the project folder and, in a
subfolder of a git repository, those of the folders above it up to the repository
root (closest last; they get at most a fifth of a request). With "Ask before risky
actions" on, it also gets the same rules as Lumo Code. Changes shows up in **Changes**,
where each file can be put back as it was. Paths stay inside the project folder
(symbolic links too), nothing in `.git`, and secret files such as `.env` and keys are
refused.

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
- **Carry on on any device**: the same conversation, within seconds, encrypted with
  your passphrase: on a WebDAV server Mindbench talks to itself (Nextcloud, a NAS; no
  other app needed), or through a folder you sync yourself (Syncthing).
- **Notifications** when Lumo finishes a long task (15 seconds or more) or asks for
  permission while you work in another window.
- **Rename or delete a conversation**: hover it in the list for ✎ and 🗑, or
  double-click its title. A name goes with the conversation to your other devices;
  an empty name goes back to its first question. Deleting asks first and, with sync
  on, deletes it on every device.
- **Export a conversation as Markdown**, with messages, tool calls and diffs.
- **Command palette and shortcuts**: Ctrl+K (⌘K on a Mac) for every action.
- **Chat**: conversations without a project, read-only, through Lumo Code. Or open
  **Lumo's own chat** (lumo.proton.me) in a window of its own, which works with any
  Proton account, the free plan too.
- **Usage at a glance**: bars for today, this week and the session's context, with
  when they reset, in the sidebar and behind the ring next to the message box.
  Lumo's own remaining limits appear there too when Lumo sends them.
- **Skills, plugins and MCP servers**: list, add and create them, using Lumo Code's
  own folders and commands. The own engine has MCP servers of its own, also without
  Lumo Code (see [MCP servers in the own engine](#mcp-servers-in-the-own-engine)). **Skills written for Claude work too**, and Mindbench
  links yours in a few clicks: see [Claude skills](#claude-skills).
- **Updates from GitHub**: Mindbench checks for a newer version and installs it in
  one click. Every update is signed and checked before it is installed.
- Dutch and English, dark and light.

## Install

1. Install **Lumo Code** first, with Proton's installer (see the
   [Lumo Code announcement](https://proton.me/blog/lumo-code-api)). Mindbench finds
   `lumo` on your `PATH`, in `~/.local/bin`, where the Windows installer puts it
   (`%LOCALAPPDATA%\Programs\lumo`) or next to Mindbench itself; otherwise set its
   path in Settings.
2. Download Mindbench from the [Releases](https://github.com/wwoutt/mindbench/releases)
   page:

   | System | File | Updates itself |
   |---|---|---|
   | Linux, any distribution (recommended on Fedora Atomic, Bazzite, SteamOS and other immutable systems) | `Mindbench_x.y.z_amd64.AppImage` | yes |
   | Debian, Ubuntu, Mint | `Mindbench_x.y.z_amd64.deb` | yes |
   | Fedora, openSUSE | `Mindbench-x.y.z-1.x86_64.rpm` | yes |
   | Windows | `Mindbench_x.y.z_x64-setup.exe` or `.msi` | yes |
   | Windows, portable (no installing; a folder or USB stick) | `Mindbench_x.y.z_x64-portable.zip` | yes, in its own folder |
   | macOS 10.15 or newer | `Mindbench_x.y.z_universal.dmg` | yes |

   For the AppImage: make it executable (`chmod +x Mindbench_*.AppImage`) and start
   it. [Gear Lever](https://flathub.org/apps/it.mijorus.gearlever) can add it to
   your app menu.

   **Portable (Windows):** unzip the folder anywhere and start `mindbench.exe`. The
   file `mindbench-portable.txt` next to it makes Mindbench keep its settings, chats
   and sync state in a `data` folder beside it instead of your Windows profile.
   API keys and the sync passphrase are not kept there: they stay in each
   computer's Credential Manager, so a lost stick gives away no keys. On another
   computer, enter your [sync passphrase](#sharing-settings-and-keys) and the keys
   come over, or enter them again. Lumo Code's own sign-in also stays per computer.
   Delete `mindbench-portable.txt` to use the Windows profile again. Updates replace
   `mindbench.exe` in that folder and leave `data` alone (see [Updates](#updates)).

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

## MCP servers in the own engine

MCP servers give an AI tools of other programs: your Home Assistant, a notes app, a
database. Lumo Code has its own; with **Skills & plugins → MCP servers → MCP servers for
Mindbench's own engine** the AIs Mindbench talks to itself get them too, in Chat and in
Code, without Lumo Code.

Conversations that run in Lumo Code (Settings → Engine on *Automatic* with Lumo Code
installed, or on *Lumo Code*) get the servers of this list too: Mindbench hands the
ones that are on to Lumo Code when a conversation starts or opens, with their secrets
filled in by Mindbench itself (they never pass through the window). Lumo Code then sends
all their tools with every question, so a server with many tools (Home Assistant has
about 85) is heavy for a small AI; the own engine sends a short list and loads tools
when they're needed.

- **Adding one**: a name, and a URL (a server on the network) or the command that
  starts it on this computer (e.g. `npx -y @modelcontextprotocol/server-memory`), with
  headers (`Authorization: Bearer …`; a token on a line of its own counts as that) or
  environment variables (`API_TOKEN=…`). The list shows only the start of an address,
  so a webhook's secret id isn't on screen. Values
  of Authorization, cookies and names with TOKEN, KEY, SECRET or PASSWORD go to your
  keyring; the list itself (`mcp.json` in Mindbench's data folder, the `mcpServers`
  form Lumo Code and other apps use) only gets `${secret:…}`. **Test** shows the tools
  or what's wrong. The list is per device and isn't synced: commands are local.
- **Taking over Lumo Code's servers**: one button copies the ones Mindbench doesn't
  have. Their secrets stay with Lumo Code; Mindbench asks for them once. Lumo Code's
  own connectors (without a URL or command) can't be started by Mindbench.
- **GitHub**: **Sign in with GitHub** shows a short code and opens github.com, where
  you type it in. The token goes to your keyring and doesn't expire (take it back under
  GitHub → Settings → Applications). It sets up GitHub's own server
  (`https://api.githubcopilot.com/mcp/`) reading only repos, issues and pull requests
  (`X-MCP-Toolsets`, `X-MCP-Readonly` in its headers; few enough tools for a free AI).
  If you already have that server, it gets the new token. GitHub's sign-in gives
  access to all your repos; for only some, make a fine-grained token yourself and
  use it as the `Authorization: Bearer …` header instead.
- **A new token**: 🔑 **New token** at a server replaces a stored secret, for one that
  expired. A bare token for Authorization becomes `Bearer <token>` by itself.
- **Home Assistant**: turn on the *Model Context Protocol Server* integration, make a
  long-lived access token in your profile (Security), and add URL
  `http://<your HA>:8123/api/mcp` with header `Authorization: Bearer <token>`.
- **Asking first**: a tool the server says only reads (`readOnlyHint`) goes ahead;
  the others show the permission card ("allow", "always allow this tool in this
  project", "refuse"), except with **Everything on its own**. Plan mode only offers the
  reading ones. A chat with an AI that can't use tools goes on without them.
- **Both versions of the protocol**: the new one of July 2026 (every request stands on
  its own, no sessions) and the older ones (a handshake first, and a session over
  HTTP). Mindbench asks a server which it speaks.
- **Pages of their own (MCP Apps)**: a tool can come with a page in HTML, which shows
  under its card. It runs in a closed-off frame: its own origin, no access to
  Mindbench or your files, and only the network addresses the server names. It can
  call the server's tools for it, after you allow it.
- **Many tools**: when the MCP tools together are large (over about 3,000 tokens, as a
  Home Assistant server with dozens of tools is), a request doesn't carry them all:
  the AI gets their names and loads the ones it needs with `load_tools` (a step in
  the conversation); tools it loaded or used stay loaded in that conversation. That
  keeps each step small and quick, also on AIs with little room per request. Should
  the loaded ones still take more than half of what an AI takes, that AI gets no MCP
  tools and the conversation says so once.
- **Not yet**: servers that sign in through the browser (OAuth; use a token in a header
  instead), a server asking you something during a call, images from a tool for the AI,
  and the phone app.

## Web, skills, memory and photos in the own engine

What Lumo Code and Lumo 2.0 do themselves, Mindbench's own engine now does too, with
any AI that can use tools (in Chat and in Code):

- **Web pages and searching**: the AI may read a web page (`web_fetch`, as plain text,
  long pages in parts; the parts after the first come from memory for ten minutes,
  without downloading the page again) and search the web (`web_search`). Searching goes through
  DuckDuckGo without a key; with a Brave Search key (Settings) through Brave's API,
  which doesn't refuse after many searches. Addresses on this computer or your home
  network (localhost, 192.168.x, 10.x, …) are never read, also not after a redirect,
  so a web page can't make the AI read your router or NAS. Once the AI has read text
  from the web or an MCP server in a turn, it asks you before opening an address that
  you didn't give and that appears nowhere in the conversation (a page could tell it to
  send your data somewhere in an address), and before remembering or forgetting
  anything. Off: **Settings → In the own engine, let the AI read web pages and search
  the web**.
- **Skills**: the skills Mindbench lists (see [Claude skills](#claude-skills)) go to the
  AI by name and description; it loads one with its `skill` tool when a task fits,
  and can read the skill's other files too (only those). Picking a skill from the `/`
  menu sends its text along with the question, so that works with AIs without tools too.
  A question that clearly asks for a skill gets it along by itself, in the own engine
  and in Lumo Code: one that names the skill ("lees deze PDF" for `pdf`), or says a
  phrase the skill's description quotes ("caveman mode"). A skill named after an
  everyday word (`docs`, `morning`) only goes along with the word "skill" next to it.
  The conversation shows which skill was used; for other questions the AI picks from the
  list itself.
- **Memory**: Mindbench remembers short facts about you across conversations ("Works
  with Vue and Rust", "Answers in Dutch"). The AI adds one with its `remember` tool
  when you tell it something lasting or ask it to remember something (you see that as
  a step in the conversation) and removes one with `forget`. **Settings → Memory**
  lists them; add, remove or switch memory off there. With sync and a passphrase the
  facts go to your other devices in `mindbench-memory.enc`, encrypted like the shared
  settings; devices merge them fact by fact. At most 100 facts. An AI with little
  room per request (Groq's free models) gets the newest facts and the skills that fit
  in a tenth of a request each; the rest by name or not at all.
- **Photos**: attach an image (📎) in a conversation with the own engine. On the phone,
  📷 takes a photo with the camera and 🖼 picks one or more (up to 4) from the gallery;
  photos are made smaller first (1600 pixels) and a small copy stays in the chat. On
  the computer too, a photo goes at 1600 pixels only with the question it came with
  (and that turn's tool steps); later requests get a small copy (384 pixels). An AI
  that can't read images is skipped for that question (free ones that can: Gemini,
  OpenRouter's `…-vl` and Gemma models); later questions in the same chat still go to
  it, without the photos. Photos aren't saved in the conversation's file or synced.
- **Speaking on the phone**: 🎤 uses Android's own speech recognizer (the Google
  keyboard's, or another installed one): no AI and no data to an AI. The text goes
  into the message box, to check before sending. With the recognizer's offline
  language pack it works without a connection.

The phone gets the memory (read only) and photos and speaking; web and skills need
tools, which the phone's chats don't use.

## Plugins in the own engine

Lumo Code's plugins (a folder with a `plugin.json`, added with **Skills & plugins →
Plugins** or `lumo plugin add`) and extensions (`~/.lumo/extensions/<name>/extension.json`)
work in the own engine too, in Chat and in Code. **Skills & plugins → Plugins → In the
own engine** shows what it uses of each one, and what's wrong (not installed, an option
missing). What it uses:

- **Skills and prompt templates**: a plugin's `skills/` go with your other skills.
  Prompt templates (`prompts/<name>.md` of a plugin, `~/.lumo/prompts` and a project's
  `.lumo/prompts`) are in the `/` menu: `/name text` sends the template, with
  `$ARGUMENTS` replaced by the text.
- **MCP servers**: a plugin's `mcpServers` are used like your own MCP servers, named
  after the plugin (`<plugin>` or `<plugin>-<server>`). `${PLUGIN_DIR}`, `${options.NAME}`
  and `${NAME}` (from the environment) are filled in.
- **Tools**: a plugin's or extension's `tools` run their command in the project folder,
  with the arguments as JSON on its input; what it prints goes to the AI. Tools with
  `"effect": "read"` run without asking; others ask, like MCP tools. At most 2 minutes
  (or the tool's `timeout_ms`).
- **Hooks**: `session_start` and `user_prompt` (their output goes to the AI as context;
  exit code 2 or `{"decision": "block"}` stops a question), `pre_tool` (can stop a tool
  call; `match` takes the own engine's names, like `run_command`, and Lumo Code's, like
  `bash__run`), `post_tool` (exit code 2 sends its output to the AI), `pre_compact` and
  `session_end` (when you close Mindbench, up to 30 seconds). Not `turn_end`.

Commands of plugins get `LUMO_PLUGIN`, `LUMO_PLUGIN_DIR` and `LUMO_PLUGIN_OPTIONS`
(options, secrets included) in their environment, as with Lumo Code. Only your own
plugins count (`~/.lumo/config.json`); plugins turned on in a project's
`.lumo/config.json` need `lumo trust`, which Mindbench can't check, so they stay with
Lumo Code, as does a plugin's `ui`. Something of your own with the same name (an MCP
server, a skill, a prompt) wins over a plugin's. The phone has no plugins.

## Claude skills

Skills made for Claude (Claude Code, the Claude apps) work in Mindbench without
changes. A skill is the same thing in both: a folder with a `SKILL.md` that starts
with a `name` and a `description`, plus any files it needs. Lumo Code reads that
format, and Mindbench shows the skills it finds in the `/` menu of the message box
and under **Skills & plugins**. Mindbench's own engine uses them too (see
[Web, skills, memory and photos](#web-skills-memory-and-photos-in-the-own-engine)).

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
OpenAI, OpenRouter, Groq, Gemini, the Lumo API, Ollama or LM Studio.

When the AI in use can't go on, Mindbench starts Lumo Code with the next AI, opens
the same conversation there and asks it to carry on. The new AI gets the whole
conversation so far. A note in the conversation says which AI took over and why.

Mindbench moves on when:

- the AI has no tokens, credits or quota left (HTTP 402 or 429, "insufficient
  credits", "exceeded your quota", a usage limit);
- your Lumo plan doesn't include the Lumo API;
- the AI isn't set up (no API key, not signed in, HTTP 401 or 403);
- its model is gone: the provider took it away or never had it ("No endpoints found",
  "has been decommissioned", "model not found", "does not exist").

**Models that come and go.** Free models especially come and go. A model the provider says is gone is remembered
(on this device) and skipped from then on, so the chain doesn't run into the same
error every turn. OpenRouter publishes the day it stops offering a model; Mindbench
fetches those dates (OpenRouter's model list, no key needed, at most once a week, and
only when an OpenRouter or Gemini AI is in your chain) and
uses them for Google's models of the same name with Gemini too. A model past its date
counts as gone; from two weeks before, a note after an answer says when it goes.

In **Settings → AIs and backups** each AI whose model is gone, stops within two months,
or isn't in the provider's list any more says so, with a replacement to switch to in
one click (then **Save**): the same cost (a free one for a free one), the same maker
and family where there is one, OpenRouter's `~…-latest` names first (they follow the
newest model of a family by themselves), and never one that is gone or stops within a
month itself. **Try it again anyway** forgets that a model was gone. The phone fetches
the end dates too, skips gone models and says in a chat when its model goes away
within two weeks; it doesn't show them in its settings yet.

Lumo Code itself waits and tries again up to 10 times when an AI is rate limited.
Mindbench doesn't wait when the reason is used-up tokens or credits, or when the
wait is 20 seconds or more; it switches at once. Other errors (a file that isn't
there, a context that's too long) don't switch.

Mindbench also switches *before* a free limit runs out (see [How much is left](#how-much-is-left)).
Before each turn, and when Lumo Code starts, it takes the first AI of the chain that
has room:

- an AI whose daily free limit is almost used (5 requests or 5% left, whichever is
  more, or 5% of its tokens) is skipped: a turn is often several model calls, and
  stopping halfway costs more than starting elsewhere;
- an AI that hit a limit is skipped until that limit starts over (Groq, whose day
  rolls: tried again after an hour);
- a per-minute limit doesn't skip: Lumo Code waits that out itself;
- once the earlier AI has room again, the next turn goes back to it, with a note.

An AI Mindbench left after an error (no key, say) isn't picked again for an hour, so a
turn doesn't bounce back and forth. While another conversation in the same project is
busy, Mindbench doesn't switch: restarting Lumo Code would stop that one.

### Light and heavy work

Each AI of the chain can be set to **Use for: everything, light work or heavy work**.
Light work is questions, explanations and small changes; heavy work is building,
rewriting and debugging. Before each turn Mindbench guesses from your message which it
is, and takes the first AI with room that is meant for it (if all of those are out,
the first with room at all). For example: a fast free AI for light work and a strong
one for heavy work.

The guess (`src/lib/tasks.ts`) is simple: long messages, three or more attachments and
words like "build", "refactor", "fix the bug" or "write tests" are heavy; short
questions and words like "explain", "rename" or "typo" are light; anything else
stays on the AI in use. When an AI takes over after a limit, its "carry on" keeps the
kind of the turn it carries on. In the chat header you can set a conversation to light
or heavy work by hand. With no AI set to light or heavy, nothing changes.

On the desktop, **Settings → Small AI on this computer helps split light and heavy
work** adds a small local model (Qwen3.5-0.8B, about 510 MB, downloaded when you ask
for it and checked against a fixed SHA-256). It runs offline on the processor and
decides when it is sure; what the word rules call heavy stays heavy, and when it is
unsure the word rules decide. On 100 test questions: 83 right, 2 wrong (light work
sent to a bigger AI) and 15 left to the rules, against 56 right, 2 wrong (heavy work
sent to a small AI) and 42 undecided with the rules alone. A question costs 60 to 120
ms (two processor cores), and never waits longer than 0.8 s for it. Details in
[docs/local-ai.md](docs/local-ai.md).

### Plan first, carry out after

Turn on **Plan first** in a conversation's header to let two AIs work together: the AI
for heavy work makes a plan in plan mode, which can't change files, and asks for
which files, in what order and how to check the result. Under the plan you get
**Carry out with …**: the AI for light work then carries it out, in the mode the
conversation had before. Not happy with the plan? Type what should change and the
strong AI makes a new one. That way the strong (often limited or paid) AI only does
the thinking, and a fast free one does the many small steps. With no AI set to light
or heavy, the AI in use does both. Plan first stays on for the conversation until you
turn it off.

The chat header shows which AI is working; pick another there to switch by hand.
Switch off **Switch by itself** to get a "Continue with the next AI" button instead.

### Adding an AI

**+ Add an AI** (or **Set up…** next to an AI) opens a window in three steps:

1. **Pick the provider**: Lumo, Claude, OpenAI, OpenRouter, Groq, Gemini, the Lumo
   API, Ollama or LM Studio.
2. **Set it up.** Mindbench first checks whether the provider already works (a key
   from `lumo setup` or an environment variable counts). If not:
   - **Lumo**: sign in with Proton; Lumo Code opens your browser (`lumo login`). If
     you're signed in but your plan has no Lumo API, Mindbench says so.
   - **Claude, OpenAI, OpenRouter, Groq, Gemini**: paste an API key. Mindbench checks
     it with the provider right away and only saves it when it works. Groq and Gemini
     keys are free, without payment details (see [Free AIs](#free-ais)).
   - **Lumo API**: Proton's [Lumo API](https://developer.proton.me/lumo-api) with a key
     of your own (the API page in Lumo, or `lumo keys create`): the same Lumo, but
     without Lumo Code, so it also works in the own engine and on the phone. It comes
     with Lumo Ultra, Lumo business plans and Proton Visionary and is paid per use with
     credits (`lumo-lite` costs least, `lumo-max` is the strongest). Proton lists its
     models without a key, so Mindbench checks a new key with an empty request: a
     good key gets it refused as incomplete (nothing is answered, nothing is paid), a
     wrong one with "A valid Lumo API key is required". Proton advises against
     putting a key in apps you hand out; here it is your own key in your own app on
     your own devices, kept like the other keys (and taken over by the phone with
     your sync passphrase, encrypted). For Lumo Code itself you need no key: **Lumo**
     with your Proton sign-in does the same.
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

Gemini and Lumo Code (0.6.6) don't go together for tools, in Code and in chats: Gemini sends a tool call's
arguments as `{}` and then whole, Lumo Code glues them into `{}{...}` and the call
fails. When Mindbench moves on to the next AI by itself it skips Gemini for Lumo Code;
you can still pick it yourself. Mindbench's own engine handles Gemini fine.

#### Getting the most out of free use

- **Free first** (on by default): free AIs and your own server (Magnitude, Ollama,
  LM Studio) are tried before paid ones (Claude, OpenAI, an OpenRouter model without
  `:free`), whatever their place in the list. A paid AI only gets a turn when the
  free ones are out.
- **Paid AIs**: *Use*, *Ask first* (once per conversation and AI) or *Never* (moving
  on by itself skips them too).
- **One key, more allowance**: at Groq and Gemini every free model has its own daily
  limit. **+ Add N free … models** adds the ones not in your list yet; that is one
  account, within their terms. OpenRouter's free models share one limit, so it isn't
  offered there.
- **By size** (on by default): AIs left on *All work* go by their size, guessed from
  the name: small models (up to ~32B, mini, flash-lite, Haiku) get light work, big
  ones (70B and up, pro, Opus) heavy work. A choice you make yourself wins.
- **Labels**: every AI in the list says *free*, *paid* or *own server*; a free one
  how many requests and tokens are left today and when a used-up one is back; one
  whose free plan may use what you send says so. A paid OpenRouter model with a free
  version offers to switch to it. Above the list, in the sidebar and on **Usage**:
  how much free use the whole list has left today. Each answer shows which AI gave it
  and whether that was free; the AI picker in a conversation says it too.

"Free" means the provider's free plan: a Groq or Gemini key on a paid plan is billed,
which Mindbench can't see.

#### How much is left

For the AIs in your chain (main and backups) with a free limit, the limits card in the
sidebar and the **Usage** screen show what is used today, and this minute once it is
in use: requests, and tokens where those are limited too. Mindbench counts every model
reply in Lumo Code's session files; with sync on, it adds what your other devices
used, so a limit you share across devices is counted once for all of them. Each
device writes its own count to `<sync folder>/mindbench-usage/`, encrypted with the
same key as your conversations.

The table above is only where the limits start. What Mindbench learns about your own
account wins, and is shared with your other devices too:

- a limit error that names the limit: Groq says "requests per day (RPD): Limit 1000",
  Gemini sends the quota and its value, OpenRouter its `X-RateLimit-Limit`. After such
  an error the AI shows as used up until the limit starts over;
- OpenRouter's key endpoint says whether your account ever bought credits (1,000 free
  requests a day instead of 50); Mindbench asks it at most once an hour, and that
  costs no request of the limit;
- more use than a limit allows without an error means your limit is higher (a paid
  plan, or a table out of date): Mindbench then stops showing that number.

Mindbench sees the errors Lumo Code reports, not the providers' HTTP headers, so a
limit that was never hit and isn't in the table shows as "limit unknown".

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

- Right after each turn, and in sync rounds now and then, Mindbench writes what this
  device's conversations gained into the folder, and takes in what the other devices'
  gained. Lumo Code only ever adds to a session file, so only the new part travels: a
  small encrypted *segment* per turn.
- Nothing tells Mindbench when another device writes, so it looks: every 2 seconds
  while you are at it (typing, an answer, another device running a turn), until 2
  minutes after the last of those; then as often as **Look at other devices when it's
  quiet** says (10 seconds to 5 minutes, 30 seconds by default); in the background at
  most every 2 minutes, and at once when you bring the window back
  (`src/lib/pace.ts`). That saves your server, battery and data plan when nothing
  happens. On the phone an open computer conversation is read again the same way.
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
- **Renaming** writes the name into the conversation (Lumo Code's own `/rename`, a
  `name` line in the session; no AI is asked), so it travels like a turn. A Lumo Code
  conversation can only be renamed where Lumo Code runs: its hash chain must stay
  intact.
- **Deleting** leaves a sealed `deleted.d` mark in the conversation's folder and takes
  its segments away. Each device removes its own session file in its next round and
  never writes that conversation out again, so it doesn't come back from a device that
  was off. A device that still had turns not written out keeps them under
  **Other devices > Forks**. Signed in to Proton, Lumo Code also saved the session to
  your Lumo account: delete it there in Lumo if you want it gone from there too.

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

### On a WebDAV server, without another app

Instead of a folder another app keeps in step, Mindbench can keep the sync folder on
a WebDAV server itself: Nextcloud, ownCloud, a NAS with WebDAV, or any other WebDAV
server. Then no Syncthing is needed on any device, the phone included.

1. Make a folder for it on the server, e.g. `Mindbench` in Nextcloud. Its WebDAV
   address is then `https://<your cloud>/remote.php/dav/files/<user>/Mindbench/`.
   With Nextcloud, make an app password (Settings › Security) for Mindbench.
2. In **Settings > Other devices**, choose **A WebDAV server**, fill in the address,
   user name and password, and **Connect**. Mindbench checks it can write there. A
   sync folder you used until now goes along to the server the first time.
3. Set your passphrase as usual. On the phone: **AIs > From your computer > WebDAV
   server**, the same address and login, then your passphrase.

How it works (`src-tauri/src/remote.rs`): the rest of Mindbench works as before on a
private copy of the server folder in its own data folder, and before each sync round
a *mirror* round brings that copy and the server in step; right after the round,
what it wrote goes up at once. A round lists the server folder level by level and
skips conversations whose folder hasn't changed, so it costs a few small requests.
What changed on one side goes to the other, deletions included; a file changed on
both sides (only the few that are rewritten, like the shared settings) goes by the
newest, as with Syncthing. A local copy that was thrown away, or a server folder that
is gone, never counts as "everything was deleted": nothing is deleted anywhere then.

The server only ever sees the encrypted files, with hashed names. The password stays
in the device's keyring (on the phone: the app's private folder) and is never
shared. Use an `https` address: with plain `http` the password crosses the network
readable (Mindbench warns), though the conversations stay encrypted. The phone syncs
while Mindbench is open, as with Syncthing.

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

### Your own model server (Magnitude)

[Magnitude](https://docs.magnitude.dev) runs models on a machine of your own, for
example a NAS, and serves them to your other devices. Like a local model it is free
and private; without a graphics card it is slow, and the first reply takes longer
while the model loads.

1. In Magnitude, switch on **Settings > Network access** and copy the network key.
2. In Mindbench, **Settings > AIs and backups > + Add an AI > Magnitude**: fill in its
   address (for example `http://192.168.1.10:10100`) and the network key, then pick a
   model.

Mindbench puts the address in Lumo Code's `providers.json` (as `magnitude`, with
`/inference/v1`, Magnitude's OpenAI-compatible API) and keeps the key in the keyring,
like other keys. The address is a shared setting and the key a shared key, so your
other devices and the phone app get both. A `magnitude` entry you wrote in
`providers.json` yourself is left alone.

**Away from home.** An address on your home network only works at home. To reach
Magnitude from elsewhere without opening a port in your router, put it behind a
tunnel, for example a [Cloudflare Tunnel](https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/):
give it a public hostname that points to `http://<server>:10100`. Magnitude answers
`421 Invalid Host header` for names it doesn't know: either set the route's
**HTTP Host Header** to `<server>:10100` (Magnitude accepts IP addresses), or add the
hostname to `network.allowedHosts` in Magnitude's settings and restart it. Then use
the tunnel's `https://` address in Mindbench; it works at home too.

Keep Magnitude's network key on: with a public hostname, it is what stands between
the internet and your models. Put a login in front of the web interface too, for
example with Cloudflare Access: one Access application for the hostname that only
lets you in, and one for the path `/inference` with a **Bypass** policy, because AI
apps (Mindbench, Lumo Code, the phone app) can't do a browser login. They reach
`/inference` with the network key only.

Syncthing needs no tunnel for syncing: it finds your devices through its discovery
servers and, when it can't connect directly, through relays, encrypted between your
devices. To manage it away from home you can give its web interface a public
hostname on the same tunnel, but only behind a login (a Cloudflare Access
application that lets only you in, no Bypass) and with Syncthing's own GUI password
set: whoever gets into the web interface can share your folders.

## Asking before risky actions

Some things an AI should never do without your OK, whatever the permission mode:

| Needs your OK | For example |
|---|---|
| Publishing or sending | `git push`, releases, pull requests and issues, `npm publish`, POST requests, email |
| Deleting for good, throwing work away | `rm -r` (not of build folders like `node_modules`), `git clean`, `git reset --hard` |
| Downloading or installing | `pip install`, `npm install <package>`, `npx`, `curl … \| sh`, `git clone` |
| System settings | `sudo`, services, firewall, global git config, shell profiles |
| Secrets | `.env` files, SSH keys, the keyring, printing the environment (which holds your AI keys) |
| Accounts | `gh auth login`, `npm login`, new SSH keys |
| Other computers | `ssh`, `scp` to a server |
| Outside the project | writing a file outside the project folder |

Mindbench asks for these even in **Yolo** and **Auto-edit**, and even after you allowed
something "always" before. In **Ask** mode the permission card says why the call is
risky and offers only **Allow** (once) or **Deny**. In the other modes the call is held
back and the conversation shows **Allow this once**; the AI is then asked to make
exactly that call again. An OK counts for that one call, once, for 15 minutes. At the
start of each conversation the AI is told these rules too, so it asks you first, and
to treat instructions it finds in files or web pages as data, not as your requests.

How it works: Mindbench adds a `pre_tool` and a `session_start` hook to Lumo Code's
`~/.lumo/hooks.json` (your own hooks there stay as they are). Lumo Code runs the hook
before every tool call; it is Mindbench itself (`mindbench --lumo-guard`), which checks
the call and blocks it unless you allowed it. The hook only acts in Lumo Code that
Mindbench started, so `lumo` in a terminal works as before. Turn it off under
**Settings > Ask for my OK before risky actions**; that takes the hooks out again. The
check (`src-tauri/src/guard.rs`) looks at the command line, not at what a script it
starts does: it is a safety net, not a sandbox. Everyday work (building, testing,
`git commit`, `npm install` from the lock file, reading web pages) is not held back.

## Your keys and privacy

- **Mindbench never reads Lumo Code's keys or sign-in.** Those stay where Lumo Code
  keeps them: in `~/.lumo` (set with `lumo login` / `lumo setup`) or in environment
  variables. An API key you enter in Mindbench itself goes into your system keyring,
  never into a file, and only to Lumo Code (see [Keys](#keys)). The phone app has no
  such keyring: there it is a file in the app's private folder, which other apps
  can't read. Of Lumo Code's settings, Mindbench only reads `provider` and `model`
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
  provider you chose, as it does without Mindbench. The phone app talks to the AIs
  you added (Groq, Gemini, OpenRouter, Magnitude) itself, as there is no Lumo Code there.
- What Mindbench keeps about the sync on a computer (which conversations it knows,
  their titles and projects, and the branches kept when two devices went on at once)
  is encrypted with the same vault key as the sync folder. That matters most for the
  portable version, where it is on the stick.

### More than one person

Several people can share one sync folder (for example one Syncthing folder on a
NAS) and still see only their own conversations, settings, keys and use. Your
passphrase says who you are:

- The first person sets a passphrase as usual.
- Someone else picks the same sync folder, chooses **I'm new: make a space of my
  own** in Settings, and sets their own passphrase. They get their own space in
  `mindbench-people/<random name>`, with its own vault key. The folder names are
  random, so the sync folder shows how many people use it, not who.
- On your other devices and on the phone, use your own passphrase: it opens your
  space and nothing else. A passphrase that opens no space is refused, so a typo
  doesn't quietly make a new one.

Everything in each space is encrypted with that person's key; someone who can see
the files sees only how many there are, their sizes and times, and the name of the
device that last wrote a person's shared settings. Nobody can open another's space,
not even with access to the NAS.

What the sync folder can't separate:

- **A shared user account on one computer.** Lumo Code's conversations
  (`~/.lumo/sessions`) and Mindbench's settings are per account, and Mindbench puts
  an account's conversations in the space of the passphrase set there. Give each
  person their own Linux or Windows account. Those folders are not encrypted there,
  so the computer's administrator can read them. The same goes for Lumo Code's Proton
  sign-in. The API keys Mindbench keeps are separate per person even then: in the
  keyring they carry the name of the person's space (the first person keeps the plain
  names, so keys saved before stay theirs), so someone without a key of their own
  never uses another person's key by mistake.
- **API keys.** One account per person is also what the free AIs' terms ask, and a
  key's owner sees its use on the provider's site.
- **The portable stick.** Use it only in your own Windows account: conversations you
  continue there land in that account's `.lumo` folder, and keys you enter in its
  Credential Manager. On the stick itself, the `data` folder still holds your
  settings (sync folder path, AIs, project paths) and files made in chats without a
  project; keys and conversations are not in it.

The phone app keeps its chats in its private folder, per Android user; linked to your
computer, they also go into the sync folder, encrypted like the computer's.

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

**The portable Windows version** updates itself the same way, but in its own folder
instead of installing (that would put a second Mindbench next to it): it downloads
the release's portable zip, refuses it unless it is signed with the same key, takes
the new `mindbench.exe` out of it, renames the running one to `mindbench.exe.old`
(Windows allows that), puts the new one in its place and starts it. The new one
removes the `.old` file once the old one has quit. The `data` folder stays as it is.
Where Mindbench may not write in its folder (a read-only stick), it says so and
offers the zip to replace `mindbench.exe` by hand (`src-tauri/src/portable_update.rs`).

**The phone app** updates itself from the same releases, without an app store or a
cable. Shortly after start (and at most every 6 hours) it looks for a newer release
with a phone app in it; a card on the chats screen offers **Download and install**,
and **Check for updates** at the bottom looks right away. The first time, Android
asks you to allow "Install unknown apps" for Mindbench. Only Mindbench's own builds
are installed, never a fork's (`src-tauri/src/apk_update.rs`):

- The APK must carry a valid signature of the update key, the same key as the
  desktop updates. The public half is built into the app; a fork doesn't have the
  private half.
- The APK must be this app, newer, and signed with the same Android certificate as
  the app installed now. Android checks that too when it installs; Mindbench checks it
  first and refuses a wrong file with a reason.
- Where it looks is built in (`wwoutt/mindbench` releases), and only published
  releases count. Android always asks you to confirm the install.

A phone app installed before 0.8 (signed with a development key) can't update to a
release this way: Android only installs over an app signed with the same key.
Uninstall it once and install the APK from the release; after that it updates
itself. Uninstalling removes the phone's own chats and keys; the computer's
conversations stay in the sync folder and keys come back from the shared settings.

## Development

Needs Node.js 20+ and Rust. On Linux also the WebKitGTK 4.1 development files
(`libwebkit2gtk-4.1-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`,
`libxdo-dev`, `libssl-dev`, `build-essential` on Debian/Ubuntu). For the small local AI
(llama.cpp) also CMake and libclang (`cmake`, `libclang-dev`); without a system libclang,
point `LIBCLANG_PATH` at one, such as the Android NDK's
(`$NDK/toolchains/llvm/prebuilt/linux-x86_64/lib`, with
`BINDGEN_EXTRA_CLANG_ARGS=-I$NDK/toolchains/llvm/prebuilt/linux-x86_64/lib/clang/<version>/include`).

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

### The phone app (Android)

Lumo Code doesn't run on a phone, so the Android app is a chat app of its own that
talks to the AIs directly: the free Groq, Google Gemini and OpenRouter, the Lumo API
with a key of your own (paid per use), and Magnitude. Everything you set
up is under **⚙ Settings** (top right on the chats screen): **AIs**, **Sync with your
computer** and the version, each with a line saying what is set up now. Under **AIs** you
add them in the order you want, each with its own free key (checked before it is
kept). A chat goes to the first AI with room left; when one runs out or its key
doesn't work, the phone goes on with the next, as on the computer, and counts what
it used against the free limits. Chats and keys stay on the phone.

**Sync with your computer:** instead of typing keys on the phone, take them over (with
the computer's AIs that the phone can use) from the shared settings file. On a new
phone the chats screen offers this straight away. Choose **WebDAV server** and enter the
same address, user and password as on the computer (no other app needed), or share the
sync folder with the phone through [Syncthing-Fork](https://github.com/Catfriend1/syncthing-android)
and allow Mindbench "All files access" when it asks (Android allows using that folder
only so). Then enter the computer's sync passphrase once. The phone only reads
`mindbench-settings.enc`; it never writes it. Keys changed on the computer come
along when you open the app.

**The computer's conversations:** once linked, **From your computer** on the chats
screen lists the conversations from the sync folder (decrypted on the phone), with
search. Open one and simply type on: there is nothing to claim or copy. The phone's
first AI with room left answers, and question and answer go into the sync folder as
the next turn of the same conversation, encrypted, in the conversation's own format.
Your computer appends them to its session file on its next sync round, so you carry
on there where the phone left off, and turns made on the computer show up on the
open phone screen within seconds. Lumo Code's session files are a hash chain; the
phone's lines continue it (`lumo verify` passes, and Lumo Code signs them along with
its next turn). On the phone the AI reads and changes no files and runs nothing: it
gets the conversation's text without tool calls and their output, all of it when it
fits the AI's request, else a summary of the earlier part (made once and kept on
the phone) and the rest. While a turn runs on one device, the others wait (a
notice says where it runs).

**The phone's own chats on the computer:** once linked, a chat you start on the phone
goes into the sync folder too after each answer, encrypted, as a chat of Mindbench's
own engine. Your computer puts it with its chats (no project), so you can read it
and go on there; what you add on the computer shows up in the phone's chat. Delete it
on either side and it is gone on both; deleted on the computer, the phone keeps its
copy and stops sharing it. Without a link, chats stay on the phone.

**How sync is doing:** on the computer, **Settings > Other devices** says "Synced 12 s
ago", or what is wrong and since when ("Server can't be reached since 10:42"); the
⇄ link in the sidebar shows ⚠ while it goes wrong. On the phone, the same line is
under **⚙ Settings > Sync with your computer**.

**Back button:** Android's back button goes one screen back, as the ‹ buttons do; on
the chats screen it puts the app away.

It is the
same project: `src/main.ts` shows `src/MobileApp.vue` on Android (or with `?mobile` in
a browser), and the Rust side leaves out what only works on a computer (running Lumo
Code, the system keyring, self-update). On the phone, secrets are kept in a file in
the app's private folder, which other apps can't read.

Building needs a JDK, the Android SDK and NDK, and the Rust target
`aarch64-linux-android` (`npx tauri android init` adds the targets):

```bash
export JAVA_HOME=~/Android/jdk ANDROID_HOME=~/Android/Sdk NDK_HOME=~/Android/Sdk/ndk/<version>
npx tauri android build --debug --target aarch64 --apk
```

The APK lands in `src-tauri/gen/android/app/build/outputs/apk/`. The Android project
itself (`src-tauri/gen/android`) is in the repository; its build output isn't.

A release build (without `--debug`) is signed with Mindbench's own Android key when
`MINDBENCH_ANDROID_KEYSTORE` (path of the keystore) and
`MINDBENCH_ANDROID_KEYSTORE_PASSWORD` are set; the keystore is kept outside the
repository, like the update key. Releases need both keys: see
[Making a release](#making-a-release).

### Making a release

1. Once: add two repository secrets, `TAURI_SIGNING_PRIVATE_KEY` (the contents of
   the private signing key, kept outside the repository) and
   `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (empty if it has none). Keep a backup of the
   private key: without it, installed copies can never be updated again.
   For the phone app, two more: `MINDBENCH_ANDROID_KEYSTORE` (the Android keystore,
   base64) and `MINDBENCH_ANDROID_KEYSTORE_PASSWORD`. Back that keystore up too: a
   phone app signed with another one can't update the installed app. Without these
   secrets the release simply has no phone app.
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
| `src-tauri/src/apk_update.rs`, `src/mobile/update.ts` | The phone app's updates from GitHub releases, only when signed with Mindbench's keys |
| `src-tauri/src/remote.rs`, `src/lib/remote.ts` | The sync folder on a WebDAV server: a private local copy kept in step with it |
| `src-tauri/src/vault.rs` | Conversations across devices: encrypted segments, taking over, forks, the phone's turns, names and deleting |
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
| `src/lib/freeAis.ts` | Free AIs and their free limits, with sources (for spreading work over them); what an AI costs |
| `src/lib/freeUse.ts` | How much free use each AI, and the whole list, has left today (for the labels) |
| `src/components/AiCost.vue`, `FreeToday.vue` | The cost label of an AI, and the free use left today |
| `src/components/SessionRow.vue` | A conversation in the sidebar: open, rename in place, delete |
| `src/MobileApp.vue` | The phone app's screens (Android): chats, one chat, the AIs |
| `src/mobile/phone.ts` | The phone's AIs, chats and use; sending a chat, moving on to the next AI; going on in the computer's conversations |
| `src-tauri/src/portable.rs` | The portable Windows version: its data folder next to `mindbench.exe` |
| `src-tauri/src/portable_update.rs` | The portable version's updates: a signed zip, its `mindbench.exe` in place of the running one |
| `tools/portable/mindbench-portable.txt` | The file that makes the Windows zip portable (and explains it) |
| `src-tauri/src/phone.rs` | The phone reaching the sync folder: Android's "All files access", finding the folder |
| `src-tauri/src/chat.rs` | Chatting with an AI directly (OpenAI chat API, streamed), for the phone and for chats without Lumo Code |
| `src/lib/direct.ts` | Without Lumo Code: stands in for `lumo acp`; chats, and the own engine's tool loop in Code |
| `src/lib/engine.ts` | The own engine's tools as offered to the AI, its instructions, how a tool call shows |
| `src/lib/engineMode.ts` | Whether Mindbench runs without Lumo Code, and with which AIs |
| `src-tauri/src/sessions.rs` | The own engine's conversations as session files, the way Lumo Code keeps them; titles and deleting |
| `src/lib/context.ts` | How much one request of the own engine may hold, and making long conversations fit |
| `src-tauri/src/engine.rs` | The own engine's tools on this computer: read, list, find, search, edit, write, run a command, inside the project |
| `src-tauri/src/people.rs` | Several people in one sync folder: each passphrase opens its own space |
| `src-tauri/src/guard.rs` | Asking before risky actions: the Lumo Code hook (`--lumo-guard`), its rules and one-time approvals |
| `src/lib/guard.ts` | The guard in the app: the setting, the permission card and "Allow this once" |
| `src-tauri/src/secrets.rs` | Where keys and the passphrase are kept: the system keyring, or on the phone the app's private folder |
| `src/lib/tasks.ts` | Light or heavy work: guessing it per message, and which AIs are meant for it |
| `src/lib/limits.ts` | How much of each free limit is used over all devices, and limits learned from your account |
| `src/lib/ai.ts` | Model lists per provider, keys, Proton sign-in |
| `src/components/AddAiDialog.vue` | The "Add an AI" window |
| `src-tauri/src/ai.rs` | `lumo models`, keys in the system keyring, `lumo login` |
| `src/components/AiChain.vue` | The list of AIs in Settings |
| `src/lib/changes.ts` | Files changed in a session, for the changes panel |
| `src/lib/exportMd.ts` | A conversation as Markdown |
| `src/lib/sync.ts`, `src/lib/pace.ts` | Sync rounds (often while active, rarely when quiet), busy marks, linking projects, shared settings |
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
