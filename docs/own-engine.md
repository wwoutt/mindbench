# Plan: Mindbench's own engine

Goal: Code works without Lumo Code. The AI thinks through its API (tool calling);
Mindbench itself reads, searches, changes files and runs commands on this computer.
Nothing extra to install. Lumo Code stays supported: when it is installed you choose
which engine to use.

## How it fits in

- **The loop** goes in `src/lib/direct.ts`, which already stands in for `lumo acp`
  for Chat. It gets tools: ask the AI, run the tools it asks for, send the results
  back, until the AI gives an answer without tool calls.
- **The tools** run on the Rust side, in a new `src-tauri/src/engine.rs`. The web
  view never gets direct file or shell access; every call is checked there (project
  folder only, secret files refused, `guard.rs` rules).
- **The screen stays the same.** The engine sends the same ACP messages as Lumo Code
  (`tool_call`, `tool_call_update`, `session/request_permission`), so tool cards,
  the permission card, the guard, plan first, switching AIs and limits keep working.
- **Talking to the AI** stays in `src-tauri/src/chat.rs` (OpenAI chat API, which
  Groq, Gemini, OpenRouter, OpenAI, Magnitude, Ollama and LM Studio all speak),
  extended with `tools` and streamed `tool_calls`.

## Steps

Each step ends in something that works and is tested, and can be committed on its
own.

### 1. Tool calling in chat.rs — done
`chat_send` takes `tools`; `ChatDone` has `tool_calls` and `finish`; messages can be
tool calls and tool results (`role: "tool"`). Tested with streams in each provider's
documented form and a stand-in server; checking them against the real providers is
part of step 9. A refusal for tools becomes `model-no-tools: …`, which moves on to
the next AI. Not yet handled: Groq's `tool_use_failed` (a broken call by the model),
which the loop in step 2 answers by asking again.

- Send `tools` with the request; read streamed `tool_calls` (pieces of arguments
  arrive spread over many events) and give them back with the reply.
- Messages with `role: "tool"` and `tool_call_id` in the history.
- Tests with recorded replies of Groq, Gemini and OpenRouter (they differ a little,
  Gemini's OpenAI layer especially).
- A model without tool support gives a clear message ("this model can't use tools,
  pick another for Code").

### 2. Read-only tools (Code in "plan" mode) — done
`engine.rs` (`list_dir`, `find_files`, `search`, `read_file`, inside the project
folder, symbolic links checked, secret files refused, output cut at 20 000
characters), the tool specs and instructions in `engine.ts`, the loop in `direct.ts`
(at most 25 tool rounds, Stop between and during rounds, broken arguments go back to
the AI as an error, Groq's `tool_use_failed` asked again once). Code opens without
Lumo Code; Chat stays without tools. Tested with unit tests and the dev bridge's
fake AI; real AIs in step 9.

- `read_file` (with line range), `list_dir`, `find_files` (glob), `search` (text in
  files, skipping `.git`, `node_modules`, `target` and `.gitignore`d files).
- Only inside the project folder; secret files (`.env`, keys) refused, as in
  `guard.rs`. Long output cut off, with a note to the AI.
- The loop in direct.ts with a step limit and Stop that also stops a tool.
- Result: ask questions about a project, have it explained, make a plan. Changes
  nothing yet.

### 3. Changing files — done
`edit_file` and `write_file` in `engine.rs`, with a preview (nothing written) to show
the diff before asking. Modes Ask / Auto-edit / Plan / Yolo as a session option; Ask
asks with the diff ("allow", "also later in this conversation", "refuse"); Plan
doesn't offer or allow changes. A change is an ACP diff with the whole file before and
after, so the existing **Changes** panel lists it and puts files back (only while
unchanged since). Diffs over 200 000 characters aren't kept with the saved
conversation (step 7 moves conversations out of localStorage). Instead of an "undo
this turn" button, Changes undoes per file.

- `write_file` and `edit_file` (replace an exact piece of text; refuses when the
  text isn't found or appears more than once).
- Modes as with Lumo Code: Ask (permission card per change), Auto-edit (file changes
  go ahead, commands ask), Plan (read only), Yolo.
- The change shown as a diff in the tool card.
- **Undo**: a copy of each file before its first change in a turn, and a "Undo this
  turn" button.

### 4. Running commands — done
`run_command` in `engine.rs`: `sh -c` (Unix, its own process group) or `cmd /D /S /C`
(Windows, untested: no Windows build here), stdin closed, no pager or git password
prompt, 120 s by default and at most 600, Stop and the time limit end the whole
process group, output as "engine-output" events while it runs (the card shows the
last 40 lines), long output cut in the middle. Ask and Auto-edit ask for each command
("always allow this command in this project" stores the exact line), Yolo doesn't,
Plan refuses. A risky command (guard.rs) is always asked, only "allow once", and
`engine.rs` itself refuses it unless that approval is there (same approval files as
the Lumo Code hook).

- `run_command` in the project folder: `sh -c` on Linux, `cmd /C` on Windows.
- Time limit, output limit, stopped with Stop; a few lines of output while it runs.
- Always the guard first (`guard.rs`: publish, delete, install, system, …): held
  back or asked, in every mode.
- Ask mode: every command asks; a "always allow this command in this project" list.

### 5. Long conversations — done
`context.ts`: about four characters a token; the budget per request is 75% of the
model's context window (known models by name, 32k otherwise, 8k for Ollama and LM
Studio) and, on a free plan, 85% of the tokens per minute (learned from a limit error
first, else `freeAis.ts`), minus 2,000 for the reply. Before every request, whatever
the budget (`fold`): the result of a reading call made again later (same file, same
search) is replaced by a note, and in the questions before the last one tool output
is cut to 800 characters and long texts in the AI's own calls (a file written) are
left out. History over 24,000 tokens (`SOFT_ROOM`): all but the last four tool results
are cut to 1,500 and then 300 characters, on every AI. Over budget: all but the last
two, the same way. Still over and there are earlier
turns: the AI for light work (else this one) sums them up, stored as `summary` on the
conversation; requests then send the summary and the turns after it. Still over (one
huge result): every tool result is cut to an equal share. The context meter shows the
request's size against the budget. A turn of three or more requests ends with a notice
(the usage screen already counts every request, the summary's too).

### 6. Project instructions and the system prompt — done
`engine.ts systemPrompt`: the tools of the mode, read before changing, small steps,
check with commands, say what changed. `engine.rs engine_context` reads `AGENTS.md`,
`LUMO.md` and `CLAUDE.md` (32k characters each at most) from the project folder and,
when it is inside a git repository, from the folders above it up to the root (four at
most); the repository's first, the closest last. They go last in the system prompt, at
most a fifth of the request's budget (the closest kept whole first), marked as the
project's own instructions that don't override the user or Mindbench's rules. With the
guard on, `guard.rs RULES` (the text Lumo Code gets from the hook) goes in too. Read
again at the start of every turn, so edits to them count from the next question.

### 7. Sessions, sync and search — done
`sessions.rs`: every conversation of the own engine (Chat and Code) is a JSONL file in
`$LUMO_HOME/sessions/<lumo_dir_name(cwd)>/<ms>_<id>.jsonl`, as Lumo Code keeps its
sessions: a `session` line (with `"engine":"mindbench"`), `user`, `assistant` (with
`tool_calls`), `tool_result` (with `title`, `summary`, `content`, and the diff), a
`mindbench` line when the mode changes and a `compaction` line with the summary.
Only appended to, in one write per save, so the vault (unchanged) takes them to
other devices, `search.rs` finds them and the phone reads them with `steps_in`.
`direct.ts` writes after the question, after each tool and at the end of a turn;
`session/load` reads the file again each time, and a turn reads it again when its
size changed (the vault added a turn from another device). Lumo Code's sessions in
the same folder are listed and shown, but not continued: that would break their
signature chain. Tested: two devices through the real vault (`vault.rs` test), and
the dev UI (written, reloaded, found by search).

On a computer with Lumo Code these conversations open with the own engine (step 8).

### 8. Choosing the engine — done
`settings.engine` ("auto", "lumo", "mindbench"; per device, not shared by sync),
`engineMode.ts useDirect`, applied at start (Settings says so). With Lumo Code, an
`AgentConnection` also lists the own engine's conversations of the project
(`engine_sessions`, `own`) and runs those with a `DirectPeer` next to Lumo Code
(`peerOf`), with the first AI of the chain from the current one that Mindbench can
reach itself; Lumo Code's list drops their ids. Tested in the dev UI with a stand-in
`lumo acp` (both kinds in one list, each continued with its own engine) and with
"mindbench" chosen while Lumo Code is there. Switching AI keeps the tool history (one
format for all providers, step 1); an AI without tools moves on to the next with a
note (`model-no-tools`, step 1).

### 9. Testing with real AIs (you)
- Real keys for Groq, Gemini, OpenRouter, Magnitude; a small test project.
- Fixed tasks: explain the project, fix a failing test, add a function, run tests.
- Compare with Lumo Code on the same tasks; adjust the system prompt and limits.
- The checklist (in Dutch): [testlijst-eigen-motor.md](testlijst-eigen-motor.md).

### 10. Docs and release — done (0.6.0)
- README: what the own engine can and can't do yet, the modes, undo, the guard.
- CHANGELOG, then a release when you say so.

### 11. MCP servers — done
`mcp.rs`: Mindbench's own list (`mcp.json` in its data folder, the `mcpServers` form),
secrets as `${secret:NAME}` in the keyring, servers taken over from Lumo Code's list on
request. A command (stdio) or a URL (Streamable HTTP); each is asked `server/discover`
with the 2026-07-28 `_meta` first, and anything else gets the older `initialize`
handshake (with `Mcp-Session-Id` over HTTP, started again on a 404). Over HTTP the
2026-07-28 headers (`Mcp-Method`, `Mcp-Name`, `Mcp-Param-*` for `x-mcp-header`
arguments, Base64 for other characters) and answers as JSON or an event stream. Tools
go to the AI as `mcp__server__tool` (at most 64 characters) in Chat and Code; reading
ones (`readOnlyHint`) run without asking, the others ask unless the mode is Yolo, plan
mode only offers the reading ones. A server's request for input (MRTR, elicitation,
sampling) is refused. MCP Apps: a tool's `ui://` page is read once, served under
`mcpapp://` with its own Content-Security-Policy (from `_meta.ui.csp`, strict without)
in a frame with `sandbox="allow-scripts allow-forms"`, and spoken to with the
`ui/…` postMessage protocol (`McpApp.vue`); its tool calls (only tools offered to apps)
ask first. Tested with `tools/mcp-test-server.mjs` (both versions, stdio and HTTP,
sessions, tokens) in `mcp.rs`'s tests and the dev UI.

### 12. Web, skills, memory, images — done
`web.rs`: `web_fetch` (HTML to text with links, 20,000 characters per part, 3 MB at
most) and `web_search` (DuckDuckGo's page without scripts, or Brave's API with a key in
the keyring). Only public addresses: every host is resolved and checked (loopback,
private, link-local, CGNAT, ULA, mapped IPv4), at every redirect, and the checked
address is the one connected to (no DNS rebinding). `skill_read` in `lib.rs`: a skill
from `list_skills` by name, its SKILL.md with a list of its files, or one file inside
its folder. `memory.rs`: facts in `mindbench-memory.enc` in your space of the sync
folder, sealed like `share.rs` (Argon2id + XChaCha20-Poly1305), merged by id and time
with deletions kept; not opened when its time hasn't changed. `builtins.ts` gives the
AI `skill`, `web_search`, `web_fetch`, `remember` and `forget` (all without asking;
they only read, or change only the memory, which the user sees). Images: user messages
carry `images` (data addresses) that `chat.rs` sends as `image_url` parts; a refusal
becomes `model-no-images`. The phone skips such an AI for that question; on the
computer the error says to pick another. Android's speech recognizer through a
`@JavascriptInterface` in `MainActivity.kt` (`RecognizerIntent`, no permission).

## Plugins

`plugins.rs` reads your Lumo Code plugins from `$LUMO_HOME/config.json` (folder:
`path`, else `$LUMO_HOME/plugins/<name>`, where `lumo plugin add` clones or unpacks
them) and extensions from `$LUMO_HOME/extensions`, fills in options (defaults,
`${ENV}`; a required one missing leaves the plugin out) and gives the rest of the
engine: skills and prompt templates (`list_skills` in lib.rs), MCP servers
(`mcp::running_list`, yours win on a name), command tools (listed with the MCP tools as
`mcp__<plugin>__<tool>`, so they share the asking and the cards; `call_tool` runs them)
and hooks (`plugin_hooks`, read by `hooks.ts`, run by `direct.ts`). Project plugins and
`ui` stay with Lumo Code; so does `turn_end`.

## Not in the first version

Sub-agents stay Lumo Code only for now. MCP: OAuth sign-in, answering a
server's questions, and the phone app. Web and skills on the phone (its chats use no
tools). Images aren't kept in a conversation's file.

## Risks

- **Free models are weaker at tool use** than Lumo or Claude: more mistakes in edits,
  loops. Edits that don't apply are refused, not guessed; the step limit stops loops.
- **Free limits run out faster**: every tool step is a request.
- **Commands are powerful**: the guard and the permission card are the safety net;
  the engine never runs a command outside the project folder on its own.
- **Size**: steps 1-4 are the core (a few sessions of work); 5-8 make it pleasant to
  use for longer work.
