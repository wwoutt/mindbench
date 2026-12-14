# Changelog

What changed in each version of Mindbench. The text under a version is also the
release text on GitHub and the "What's new" text Mindbench shows before updating.

## Unreleased

- New: Groq and Gemini under **Add an AI**, both with a free key. Free models come first
  in the model list, with their free limits; Gemini comes with a warning that Google may
  use what you send for free. Mindbench adds them to Lumo Code's `providers.json`
  without changing anything else in it. Their keys are kept in the keyring and shared
  (encrypted) like the others.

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
