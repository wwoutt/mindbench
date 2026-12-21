# Changelog

What changed in each version of Mindbench. The text under a version is also the
release text on GitHub and the "What's new" text Mindbench shows before updating.

## Unreleased

- **Your MCP servers in Lumo Code conversations too**: with Settings → Engine on
  *Automatic* (Lumo Code installed) or *Lumo Code*, conversations didn't get the servers
  of Skills & plugins → MCP servers (your Home Assistant, GitHub), so the AI fell back
  to searching files. Mindbench now hands the ones that are on to Lumo Code when a
  conversation starts or opens, with their secrets filled in by the app itself.
- **Skills go along by themselves**: a question that names a skill ("lees deze PDF")
  or says a phrase from its description ("caveman mode") gets that skill's text along,
  in the own engine and in Lumo Code; the conversation says which one. Other skills stay
  in the list the AI picks from, now with a firmer nudge to use one that fits.

## 1.0.0

- **A small AI on this computer helps route questions** (desktop, off by default):
  Settings → Small AI on this computer helps split light and heavy work downloads
  Qwen3.5-0.8B (about 510 MB, checked against its SHA-256) and runs it offline with
  llama.cpp. It sorts a question as light or heavy work in 60 to 120 ms on the
  processor; when it's unsure, or slower than 0.8 s, the word rules decide as before.
  On 100 test questions 83 are routed right instead of 56, and no heavy work goes to a
  small AI. A speed test shows how quick it is on your computer; the model leaves
  memory after five minutes without questions.
- **macOS 10.15 (Catalina) or newer** is needed now (was 10.13): the small local
  AI's llama.cpp uses parts of the system that came with 10.15.
- **Faster answers in the own engine**:
  - With **Settings → Let the model think first** off (the default), thinking models
    (Gemini, Groq's gpt-oss, OpenAI's) are asked to think little, so the answer
    starts sooner; a model that doesn't take that is asked without it.
  - Large MCP servers (Home Assistant: about 85 tools) no longer go with every
    request: the AI gets the tool names and loads the ones it needs. A step carries
    a few hundred tokens for them instead of thousands.
  - Tool calls that only read (files, searches, skills, read-only MCP tools) and that
    the AI asks for together run at the same time, and the AI is told to ask for
    them together.
  - A question no longer waits for the server part of a sync round (WebDAV), only
    for its local step, as long as the last round is less than 10 seconds old.
  - Long answers stream in smoothly: the text is laid out at most every 80 ms and
    code blocks are coloured once (a long answer with code took about 3.7 s of work
    while streaming in, now about 0.16 s).
  - The connection to an AI (and to a WebDAV server) stays open between requests,
    API keys are read from the keyring once, the conversation's file isn't read
    whole before each question or for each step, what a turn needs (project, MCP
    tools, skills, plugins) is read at the same time, and MCP servers start when a
    conversation opens, their tool list refreshed in the background.
- **The usage card in the sidebar shows all your AIs**: today's tokens of all AIs
  together (and this week's), then per AI ("Gemini 21k · Groq 1.5k"; hover for the
  requests), and a free AI's limit only once it is half used. It took four to fourteen
  lines for the limits of each free AI, also unused ones without a known limit. The
  usage screen folds those unused AIs into one line, and "free left today" now says
  how many AIs that amount is of (it counted the ones without a known limit too).
- **Fewer tokens in the own engine**: each request leaves out what the AI no longer
  needs, also on AIs with a large window (Gemini): a file read twice goes once, tool
  output of questions before the last one is shortened, and a long conversation's
  older tool output too. The instructions and tool descriptions are shorter, `read_file`
  numbers lines without padding, tool output and web page parts are cut at 20,000
  characters (was 30,000),
  and the AI is asked for short answers without preamble or closing summary (also in
  chats). A coding conversation of three questions now takes about 30% fewer tokens,
  one of six questions about 55% (measured in `tokens.test.ts`).
- **Plugins in the own engine**: your Lumo Code plugins and extensions now work
  without Lumo Code too. Their skills, prompt templates (`/name` in the `/` menu), MCP
  servers, tools and hooks (`session_start`, `user_prompt`, `pre_tool`, `post_tool`,
  `pre_compact`, `session_end`) are used; **Skills & plugins → Plugins** shows what
  each one gives and what's wrong. Prompt templates in `~/.lumo/prompts` and a
  project's `.lumo/prompts` work too.
- MCP servers: a token pasted on its own line under Headers becomes
  `Authorization: Bearer <token>`; before, it became a header's name, stored in the
  open and refused by the server. Such header names are now refused.
- The MCP server list shows only the start of an address (`…/api/webhook/…`), so a
  webhook's secret id isn't on screen.

## 0.9.2

- **Sign in with GitHub** (Skills & plugins → MCP servers): a short code to type in on
  github.com instead of making a token; it sets up GitHub's MCP server, reading repos,
  issues and pull requests, and doesn't expire.
- 🔑 **New token** at an MCP server: put in a new token when the old one expired,
  without removing and adding the server again.

## 0.9.1

- AIs with little room per request (Groq's free models) work again with many MCP
  tools, skills or remembered facts: MCP tools that don't fit are left out for that AI
  (the conversation says so), and skills and memory get at most a tenth of a request.
- Two conversations asking the same MCP server at once start it once, not twice.
- Web pages come without their menus, also when a menu holds icons or another menu;
  before, part of the menu text stayed in what the AI read.
- A model that is gone, with "vision" or "multimodal" in its name, is now remembered
  as gone and skipped, instead of being taken for an AI that can't read photos.
- A long web page that the AI reads in parts is downloaded once: the next parts come
  from memory (for ten minutes).
- Mindbench only contacts openrouter.ai for end dates when an OpenRouter or Gemini AI
  is in your chain (on the computer and the phone), and at most once a week instead
  of twice a day.
- The phone fetches OpenRouter's end dates too: it skips a model past its date and
  says in a chat, once a day, when its model goes away within two weeks.
- A photo in a conversation with the own engine goes at full size only with its own
  question; after that a small copy, about nine times less to send each request.
  Photos and a skill's text now count when Mindbench checks that a request fits.
- After reading text from the web or an MCP server, the AI asks before opening an
  address that appears nowhere in the conversation, and before remembering or
  forgetting something: a page can no longer make it send your data away or plant a
  lasting instruction without you seeing it.

## 0.9.0

- Photos on the phone: 📷 takes one with the camera, 🖼 picks up to four from the
  gallery, and they go with the question to an AI that reads images (Gemini, the
  `…-vl` and Gemma models). An AI that can't is skipped for that question. Images work
  in the own engine on the computer too (📎).
- Speaking instead of typing on the phone (🎤), with Android's own speech recognizer:
  no AI involved.
- Skills in the own engine: the AI loads a skill when a task fits it, and a skill
  picked from the `/` menu goes along with the question.
- Web pages and searching in the own engine: the AI may read pages and search the web
  (DuckDuckGo, or Brave Search with a key). Never addresses on this computer or the
  home network.
- Memory across conversations: short facts about you that the AI adds when you tell
  it something lasting, listed and editable in Settings, and shared encrypted with
  your other devices through sync. The phone uses them too.
- New AI: the **Lumo API**, Proton's Lumo with an API key of your own (from the API
  page in Lumo or `lumo keys create`). Unlike signing in to Lumo, it works without
  Lumo Code: in Mindbench's own engine and in the phone app too, where Lumo wasn't
  possible before. Models `lumo-lite` and `lumo-max`; paid per use with the credits
  of your Lumo Ultra, Lumo business or Proton Visionary plan.
- Models that come and go: when a provider says a model is gone ("No endpoints
  found", "decommissioned", "model not found"), Mindbench moves on to the next AI and
  skips that model from then on, on the computer and the phone. OpenRouter's end dates
  count too: a note after an answer says when a model goes, and a model past its date
  is skipped. Settings shows it per AI, with a replacement of the same kind and cost to
  switch to (OpenRouter's `~…-latest` names first, which follow the newest model).
- MCP servers in Mindbench's own engine: AIs without Lumo Code can now use the tools
  of MCP servers too, in Chat and Code: control your Home Assistant, for instance. Add
  them under **Skills & plugins → MCP servers** (a URL or a command, tokens go to your
  keyring) or take over Lumo Code's. Tools that only read go ahead, the others ask
  first. Speaks both the new MCP of July 2026 and the older versions. A tool with a page
  of its own (MCP Apps) shows it in the chat, closed off from the rest of Mindbench.

## 0.8.3

- Phone: everything you set up is now under **⚙ Settings** (top right): AIs, syncing
  with your computer and the version, each saying what is set up now. A new phone
  offers to take everything over from your computer straight away, and the WebDAV
  server comes first there, as it needs no other app.
- Phone: chats you start on the phone now go to your computer too (once linked), as
  chats there, and what you add on the computer comes back to the phone. Deleting
  one deletes it on both.
- See how sync is doing: "Synced 12 s ago", or "Server can't be reached since 10:42",
  on the computer (Settings › Other devices, and ⚠ at ⇄ in the sidebar) and on the
  phone (⚙ Settings › Sync with your computer).
- Phone: Android's back button goes one screen back instead of closing the app.
- A WebDAV address without the folder in it (for example the NAS itself instead of
  …/mindbench/) now says to check the folder's address instead of "error 500".
- Fixed: a sync folder typed as `~/…` now means your home folder.
- Fixed: an address ending in a dot (`https://ai.example.org.`), for Magnitude or a
  WebDAV server, no longer gives a 404.
- The portable Windows version now updates itself too: **Update and restart**
  replaces `mindbench.exe` in its own folder (only with a download signed by
  Mindbench) and keeps the `data` folder. The first time, from 0.8.2 or older,
  replace `mindbench.exe` by hand once more.
- Fixed: **Sign in with another account** (Proton) could hang in the AppImage. Mindbench
  now opens the sign-in page itself, and programs it starts no longer get the
  AppImage's own libraries.

## 0.8.2

- Fixed: the phone app couldn't update itself ("Java exception was thrown"): the
  release build left out a piece of Android it needs to hand the download to the
  installer. **Once more:** install this version by hand (download the APK from the
  release and open it; your chats and keys stay); from here on it updates itself.
  Errors from Android on the phone now say what went wrong.

## 0.8.1

0.8.0 was not released; 0.8.1 has everything in it, plus one fix to the new WebDAV
sync (a file rewritten with the same size right after a sync round could stay behind).

- Smarter syncing: every 2 seconds while you are at it, then as often as you choose
  when it's quiet (Settings › Other devices: 10 seconds to 5 minutes, 30 seconds by
  default), and rarely in the background. Your own answers still go out at once.
  Saves your server, battery and data when nothing happens.
- New: sync without another app. In Settings > Other devices, choose **A WebDAV
  server** (Nextcloud, ownCloud, a NAS with WebDAV) and Mindbench keeps the encrypted
  sync folder there itself: no Syncthing needed on the computer or the phone. A sync
  folder used until now goes along the first time. The server only sees encrypted
  files; the password stays in the keyring.
- New: the phone app updates itself from GitHub releases, no cable or app store
  needed. A card on the chats screen offers the new version; Android asks you to
  confirm. Only Mindbench's own builds are installed: the download must be signed
  with Mindbench's update key and the same Android key as the installed app, so a
  fork's build is refused. The phone app now comes with every release.
  **Once:** a phone app installed before this version can't update itself (it has a
  development signature). Uninstall it and install the APK from the release; the
  computer's conversations stay in the sync folder.
- New: rename and delete conversations. In the list, hover a conversation for ✎
  (rename, or double-click it) and 🗑 (delete). A name uses Lumo Code's own `/rename`,
  so it goes with the conversation to your other devices; an empty name goes back to
  the first question. Deleting asks first and, with sync on, deletes the conversation
  on every device; it doesn't come back from a device that was off. On the phone, tap
  a chat's title (or ✎) to rename it, and delete chats from the list.

## 0.7.0

- New: more out of free use. Free AIs and your own server now go before paid ones
  (**Free first**, on by default), and paid AIs can be set to *Ask first* or *Never*.
  At Groq and Gemini, where each free model has its own daily limit, one button adds
  the free models not in your list yet. AIs on *All work* get light or heavy work by
  their size (guessed from the name). Every AI in the list shows *free*, *paid* or
  *own server*, how much free use is left today and when it is back; a paid
  OpenRouter model offers its free version. The free use left over the whole list
  is shown above it, in the sidebar and on Usage, and each answer says which AI gave
  it and whether that was free.
- New: on the phone you go on in your computer's conversations themselves, without
  claiming or copying them first. Open one under **From your computer** and type: your
  question and the answer go into the same conversation in the sync folder, and your
  computer has them on its next sync round, Lumo Code's conversations too (they stay
  intact: `lumo verify` passes). Turns made on the computer show up on the open phone
  screen within seconds, and while a turn runs on one device the other waits. On the
  phone the AI reads no files and runs nothing; a long conversation goes along with
  its earlier part summed up. This replaces **Continue on phone**, which made a copy
  that stayed on the phone.
- Fixed: when Mindbench moved on to Gemini with Lumo Code (in Code or a chat), its
  first tool call failed ("arguments … were not a valid JSON object: {}{…}") and Gemini then refused
  the conversation. Gemini sends a tool call's arguments as `{}` and then whole, and
  Lumo Code glues them together. Moving on by itself now skips Gemini for Lumo Code
  (you can still pick it yourself); Mindbench's own engine now takes the whole
  arguments and works with Gemini.
- Fixed: two of your messages in a row (a question, then "go on" after a switch to
  another AI) showed as one message after reopening a conversation.

## 0.6.0

- New: Chat works without Lumo Code: on a computer without it, Mindbench talks to the AI
  directly (Groq, Gemini, OpenRouter, OpenAI, Magnitude, Ollama, LM Studio), with the
  backup chain and free limits as usual. Adding an AI fetches the models from the
  provider itself then.
- New: Code without Lumo Code, with Mindbench's own engine: the AI can list,
  find, search and read the project's files with tools Mindbench runs itself, inside
  the project folder and never secret files. It can also change files, with the
  modes Ask (diff first, your OK), Files on their own, Plan and Everything on its
  own; Changes can put each file back. It runs commands in the project folder too
  (asked first in Ask and Files on their own, time limit, Stop ends what it started);
  risky commands always wait for your OK. Long conversations stay within the AI's
  limits (context window, and tokens per minute on a free plan): old tool output is
  shortened, earlier turns are summed up by an AI for light work, and a turn says how
  many requests it took. It follows the project's `AGENTS.md`, `LUMO.md` and
  `CLAUDE.md`, up to the repository root. Its conversations are saved as Lumo Code
  saves sessions, so search finds them and sync takes them to your other devices.
  Settings → Engine chooses Lumo Code or the own engine per device; the own
  engine's conversations open with it next to Lumo Code too. Not tried much with real
  AIs or on Windows yet: please report what goes wrong.
- Fixed: with several people on one computer login, someone without a key of their
  own could use another person's API key. Keys in the keyring are now kept per person;
  the settings say what Lumo Code itself still shares on one login (its Proton sign-in
  and conversations).
- Changed: Mindbench no longer assumes Lumo. With other AIs set up, there is no "Not
  signed in to Proton" and no Lumo chat link; usage shows the AI you use. With only
  Lumo and no Proton sign-in, the start screen asks you to choose an AI. Texts say "the
  AI" instead of "Lumo".
- New: Mindbench asks for your OK before risky actions, in every permission mode (Yolo
  too): publishing or sending (git push, releases, POST requests), deleting for good,
  downloading or installing, system settings, secrets, signing in, other computers and
  writing outside the project. You allow that one call once; "always" isn't offered for
  these. It works through a hook in Lumo Code's `hooks.json` that only acts in Lumo
  Code started by Mindbench. On by default; off under Settings.
- New: Groq and Gemini under **Add an AI**, both with a free key. Free models come first
  in the model list, with their free limits; Gemini comes with a warning that Google may
  use what you send for free. Mindbench adds them to Lumo Code's `providers.json`
  without changing anything else in it. Their keys are kept in the keyring and shared
  (encrypted) like the others.
- New: how much of each free limit is used, for the AIs in your chain: requests (and
  tokens) today and this minute, in the sidebar and on the Usage screen. With sync on it
  counts your other devices' use too, each reply once. The limits learn from your own
  account: limit errors that name the limit, OpenRouter's credits check, and use past a
  limit without an error (a higher plan). An AI that hit its limit shows as used up
  until the limit starts over.
- New: switching before a free limit runs out. Before each turn Mindbench takes the
  first AI of your chain with room left, so a turn doesn't start on an AI that is
  nearly out, and goes back to your main AI once its limit starts over.
- New: light and heavy work. Set each AI of the chain to everything, light work or
  heavy work; Mindbench guesses per message which it is and takes the first AI with
  room meant for it. A conversation can be set to light or heavy by hand in its header.
- New: **Plan first** in a conversation's header. The AI for heavy work makes a plan
  without changing anything; **Carry out with …** under it lets the AI for light work
  do it. Type to get a better plan first.
- New: Magnitude, a model server of your own (for example on a NAS), as an AI: its
  address and network key in "Add an AI", on the computer and the phone. The README
  says how to reach it away from home through a tunnel, without opening a port.
- New: several people in one sync folder, each with their own passphrase, seeing
  only their own conversations, settings and keys. Settings ask who you are when
  others already use the folder ("I'm new" makes a space of your own).
- Safer: what Mindbench keeps about the conversation sync (titles, projects, and
  branches kept when two devices went on at once) is now encrypted with the vault
  key, also files from before. The README says how to keep several people apart.
- New: a portable Windows version (`Mindbench_x.y.z_x64-portable.zip`), to run from a
  folder or USB stick without installing. Settings and chats stay in the folder; API
  keys stay in each computer's Credential Manager. Mindbench also finds Lumo Code
  where its Windows installer puts it, or next to `mindbench.exe`.
- New (in progress): an Android app for chatting with the free AIs (Groq, Gemini,
  OpenRouter) on your phone, with your own keys kept on the phone. It moves on to the
  next AI when one runs out, and counts the free limits. Keys and AIs can be taken over
  from the computer through the sync folder (Syncthing) and the sync passphrase; the
  phone only reads it. The computer's conversations can be read and searched on the
  phone and continued there as a phone chat with a free AI.
- Fixed: Lumo Code's "needs an API key" now counts as an AI that isn't set up, and
  opening a conversation with such an AI goes on with the next one.

## 0.5.1

- New: carry on on any device, through a folder you sync yourself (Syncthing, Nextcloud,
  a NAS); choose it under **Settings > Other devices**. A conversation started on one
  device continues on the others: the same conversation, not a copy, a few seconds after
  the last turn. Conversations from your other devices are simply in your list, with
  their project
  (⇄ shows where one was last used). Projects match by git remote or folder name; others
  can be linked to a folder under **Other devices**.
- While a turn runs on one device, the others show **Busy on …** and wait. If two devices
  went on at once, the newest turn wins and the other version is kept to read, under
  **Other devices > Forks**.
- Everything in the sync folder is encrypted with your passphrase, conversations
  included, down to titles, project names and file names; the folder can safely go into
  a cloud backup. If you tried a 0.4 test build: update all your devices, since 0.4 can't
  read the new format; each device removes its old plain copies by itself.
- Search finds conversations from all your devices, also in projects not linked on this
  one yet. Open such a result to read it, and link its project to carry on.
- Today's and this week's usage now include turns made on your other devices.
- Tip: in Syncthing, set the folder's **fsWatcherDelayS** to 1 for switching within
  seconds (see the README).
- New: share settings and API keys between your devices, so you set them up once. With
  the same passphrase on each device, Mindbench puts your AIs, options and keys into the
  sync folder, encrypted (Argon2id and XChaCha20-Poly1305). The passphrase stays in each
  device's keyring. Lumo Code's Proton sign-in is not shared.
- Each device gets its own name, with four random characters, since many computers
  share a default name.
- Security: images in replies are no longer loaded from the internet. A reply could
  otherwise send data out through an image address, for example after Lumo read a
  booby-trapped file.
- Security (Windows): "Open" in the changes panel now shows scripts such as `.js`,
  `.wsf`, `.hta` and `.reg` in their folder instead of opening them, because Windows
  would run them.
- For developers: the dev bridge only answers the dev UI, so other websites can't make
  it run programs.

## 0.5.0

Not released on its own: its changes are in 0.5.1.

## 0.4.1

Not released on its own: its changes are in 0.5.1.

## 0.4.0

Not released on its own: its changes are in 0.5.1.

## 0.3.2

- Fixed: Claude (Anthropic) showed "HTTP 400: anthropic-version: header is required"
  in Settings. Lumo Code can't fetch Anthropic's model list; Mindbench now asks
  Anthropic itself when it has your key, and otherwise offers the current Claude
  models.

## 0.3.1

- **Add an AI** in three steps: pick the provider, sign in to Proton or paste an API
  key (checked with the provider right away), then pick a model from the list that
  provider really offers. The model fields in Settings suggest those models too and
  show whether each AI works.
- API keys entered in Mindbench are kept in the system keyring (GNOME Keyring or
  KWallet, the macOS Keychain, the Windows Credential Manager) and only given to
  Lumo Code. Keys from `lumo setup` keep working.
- Fixed: a text with the same placeholder twice showed it the second time.

## 0.3.0

- **Backup AIs** (Settings > AIs and backups): sign in to several AIs and put them
  in order. When the AI in use runs out of tokens, credits or its limit, or isn't
  set up, Mindbench carries on with the next one in the same conversation, without
  waiting for Lumo Code's retries. The chat header shows which AI is working and
  lets you switch by hand. Switch off "Switch by itself" to get a button instead.
  A local model makes a free last backup ("As backup" in the local model list).
- **Local model in one click** (Settings): Mindbench finds Ollama and LM Studio on
  your computer, lists their models and uses the one you pick. With Ollama it can
  also download a model for you. Free, and your conversations stay on your computer.
- **Claude skills** (Skills & plugins): pick the skills you have in Claude Code and
  the Claude apps and link them to Lumo, so they work in every project and chat.
- **Images and files in a message**: paste or drop them in the message box, or use
  the 📎 button. Type `@` to point Lumo at a file in your project.
- **Changes per session**: a panel (Ctrl+J) lists the files Lumo changed, with
  buttons to open a file in your editor, show it in its folder, or revert it to how
  it was before Lumo. Reverting only happens while the file is still as Lumo left it.
- **Search all conversations** (Ctrl+Shift+F), in Chat and every project.
- **Notifications** when Lumo finishes a long task or asks for permission while you
  work in another window (switch off in Settings).
- **Export a conversation as Markdown**.
- **Command palette** (Ctrl+K) and keyboard shortcuts; the list is in Settings.
- The "What's new" text now shows when Mindbench offers an update.
- Fixed: "Open" for a skill did nothing in the desktop app.
- Fixed: a tool card could be replaced by a later one with the same id.
- Fixed: restarting Lumo Code quickly could close the new connection.

## 0.2.0

**Lantaarn is now called Mindbench**, with a new name and icon. The repository moved
to `wwoutt/mindbench`; the old address still forwards, so Lantaarn 0.1.0 finds this
update by itself.

The app identifier changed with the name, so Mindbench starts with fresh settings:
pick your provider again and re-add your project folders. Your conversations are
kept by Lumo Code and are not affected.

## 0.1.0

First release (as Lantaarn): coding sessions with diffs and permission prompts, a
read-only chat and Lumo's own chat, usage limits, skills, plugins and MCP servers,
and signed updates from GitHub.
