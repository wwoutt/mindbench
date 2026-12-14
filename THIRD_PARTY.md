# Third-party software

Mindbench is GPL-3.0-or-later. It uses these libraries, each under its own license,
all compatible with the GPL v3. Their license texts ship with the packages
(`node_modules/<name>/LICENSE`, and the crates' sources for Rust).

| Library | Used for | License |
|---|---|---|
| [Tauri](https://tauri.app) (`tauri`, `@tauri-apps/*`, dialog, opener, updater, process and notification plugins) | Desktop shell | MIT or Apache-2.0 |
| [keyring](https://github.com/hwchen/keyring-rs) | API keys in the system keyring | MIT or Apache-2.0 |
| [rustls](https://github.com/rustls/rustls) | HTTPS for Anthropic's model list | Apache-2.0, ISC or MIT |
| [argon2](https://github.com/RustCrypto/password-hashes) | Key from the sync passphrase | MIT or Apache-2.0 |
| [chacha20poly1305](https://github.com/RustCrypto/AEADs) | Encrypting shared settings, keys and conversations | Apache-2.0 or MIT |
| [blake2](https://github.com/RustCrypto/hashes) | Folder names in the sync folder that reveal nothing | MIT or Apache-2.0 |
| [@agentclientprotocol/sdk](https://github.com/agentclientprotocol/typescript-sdk) | ACP types | Apache-2.0 |
| [Vue](https://vuejs.org) | UI | MIT |
| [marked](https://marked.js.org) | Markdown | MIT |
| [DOMPurify](https://github.com/cure53/DOMPurify) | Cleaning rendered HTML | MPL-2.0 or Apache-2.0 (used under Apache-2.0) |
| [highlight.js](https://highlightjs.org) | Code colours | BSD-3-Clause |
| [jsdiff](https://github.com/kpdecker/jsdiff) (`diff`) | Diffs | BSD-3-Clause |
| [serde](https://serde.rs), serde_json | Rust data | MIT or Apache-2.0 |
| [reqwest](https://github.com/seanmonstar/reqwest) | Talking to Ollama and LM Studio on 127.0.0.1 (already used by the updater) | MIT or Apache-2.0 |

Development only (not in the app): Vite, @vitejs/plugin-vue, TypeScript, vue-tsc,
Vitest (MIT / Apache-2.0).

Lumo Code itself is not part of Mindbench; it is a separate program (GPL-3.0) that
Mindbench starts.
