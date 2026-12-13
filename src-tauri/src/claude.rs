// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Claude skills in Lumo Code. A skill is the same thing for both (a folder with a
// SKILL.md), so a personal Claude skill becomes a Lumo skill by putting a link to
// its folder in ~/.lumo/skills. This finds the skills Claude Code has on this
// computer (~/.claude/skills and installed plugins) and adds or removes those links.
// Only links are made and removed: the Claude skill folders are never changed.

use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Serialize, Clone)]
pub struct ClaudeSkill {
    name: String,
    description: String,
    /// The skill's folder.
    dir: String,
    /// "personal" (~/.claude/skills) or "plugin".
    source: String,
    /// ~/.lumo/skills has a link to this folder.
    linked: bool,
    /// ~/.lumo/skills already has something else under this name.
    taken: bool,
}

fn claude_home() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| super::home_dir().map(|h| h.join(".claude")))
}

fn lumo_skills() -> Option<PathBuf> {
    super::lumo_home().map(|h| h.join("skills"))
}

/// Folders holding a SKILL.md under `dir`, at most `depth` levels down. Skips
/// `marketplaces` (plugin catalogs, not installed plugins) and hidden folders.
fn find_skill_dirs(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if dir.join("SKILL.md").is_file() {
        out.push(dir.to_path_buf());
        return;
    }
    if depth == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut subs: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter(|e| {
            let n = e.file_name();
            let n = n.to_string_lossy();
            !n.starts_with('.') && n != "marketplaces" && n != "node_modules"
        })
        .map(|e| e.path())
        .collect();
    // Newest version folder first, so a plugin's latest copy of a skill wins.
    subs.sort_by(|a, b| b.cmp(a));
    for sub in subs {
        find_skill_dirs(&sub, depth - 1, out);
    }
}

fn link_name(dir: &Path) -> String {
    dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn same_dir(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

fn discover() -> Vec<ClaudeSkill> {
    let Some(home) = claude_home() else { return Vec::new() };
    let target = lumo_skills();
    let mut found: Vec<(PathBuf, &str)> = Vec::new();
    let mut personal = Vec::new();
    find_skill_dirs(&home.join("skills"), 3, &mut personal);
    found.extend(personal.into_iter().map(|d| (d, "personal")));
    let mut plugin = Vec::new();
    find_skill_dirs(&home.join("plugins"), 7, &mut plugin);
    found.extend(plugin.into_iter().map(|d| (d, "plugin")));

    let mut out: Vec<ClaudeSkill> = Vec::new();
    for (dir, source) in found {
        let name = link_name(&dir);
        if name.is_empty() || out.iter().any(|s| s.name == name) {
            continue;
        }
        let text = std::fs::read_to_string(dir.join("SKILL.md")).unwrap_or_default();
        let (_, description) = super::parse_front_matter(&text);
        let existing = target.as_ref().map(|t| t.join(&name));
        let exists = existing.as_ref().is_some_and(|p| p.symlink_metadata().is_ok());
        let linked = exists && existing.as_ref().is_some_and(|p| same_dir(p, &dir));
        out.push(ClaudeSkill {
            name,
            description: description.unwrap_or_default(),
            dir: dir.to_string_lossy().into_owned(),
            source: source.to_string(),
            linked,
            taken: exists && !linked,
        });
    }
    out.sort_by(|a, b| (a.source != "personal", a.name.to_lowercase()).cmp(&(b.source != "personal", b.name.to_lowercase())));
    out
}

/// The Claude skills on this computer and whether each is linked into Lumo Code.
#[tauri::command]
pub fn claude_skills() -> Vec<ClaudeSkill> {
    discover()
}

#[cfg(unix)]
fn make_link(from: &Path, to: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(from, to)
}

#[cfg(windows)]
fn make_link(from: &Path, to: &Path) -> std::io::Result<()> {
    // Directory symlinks need Developer Mode on Windows; a junction doesn't.
    std::os::windows::fs::symlink_dir(from, to).or_else(|_| {
        std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(to)
            .arg(from)
            .output()
            .and_then(|o| if o.status.success() { Ok(()) } else { Err(std::io::Error::other("mklink failed")) })
    })
}

/// Links the given Claude skill folders into ~/.lumo/skills. Only folders that
/// `claude_skills` reports are accepted. Returns the names that were linked.
#[tauri::command]
pub fn link_claude_skills(dirs: Vec<String>) -> Result<Vec<String>, String> {
    let target = lumo_skills().ok_or("no-home")?;
    std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    let known = discover();
    let mut done = Vec::new();
    for dir in dirs {
        let Some(skill) = known.iter().find(|s| s.dir == dir) else { continue };
        if skill.linked || skill.taken {
            continue;
        }
        make_link(Path::new(&skill.dir), &target.join(&skill.name)).map_err(|e| e.to_string())?;
        done.push(skill.name.clone());
    }
    Ok(done)
}

/// Removes the link for a Claude skill from ~/.lumo/skills. Only a link to that
/// skill's folder is removed, never a real folder.
#[tauri::command]
pub fn unlink_claude_skill(dir: String) -> Result<(), String> {
    let skill = discover().into_iter().find(|s| s.dir == dir).ok_or("unknown-skill")?;
    if !skill.linked {
        return Ok(());
    }
    let link = lumo_skills().ok_or("no-home")?.join(&skill.name);
    let meta = link.symlink_metadata().map_err(|e| e.to_string())?;
    if meta.file_type().is_symlink() {
        std::fs::remove_file(&link).or_else(|_| std::fs::remove_dir(&link)).map_err(|e| e.to_string())
    } else if cfg!(windows) {
        // A junction: remove_dir drops the link, not the folder it points to.
        std::fs::remove_dir(&link).map_err(|e| e.to_string())
    } else {
        Err("not-a-link".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_skill_folders_but_not_marketplaces() {
        let root = std::env::temp_dir().join(format!("mindbench-skills-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for d in ["a/skills/one", "marketplaces/x/skills/two", "b/1.0/skills/three"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
            std::fs::write(root.join(d).join("SKILL.md"), "---\nname: x\n---\n").unwrap();
        }
        let mut out = Vec::new();
        find_skill_dirs(&root, 7, &mut out);
        let mut names: Vec<String> = out.iter().map(|p| link_name(p)).collect();
        names.sort();
        assert_eq!(names, ["one", "three"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn links_and_unlinks_a_claude_skill() {
        let root = std::env::temp_dir().join(format!("mindbench-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let skill = root.join("claude/skills/greet");
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::write(skill.join("SKILL.md"), "---\nname: greet\ndescription: Says hi\n---\n").unwrap();
        std::env::set_var("CLAUDE_CONFIG_DIR", root.join("claude"));
        std::env::set_var("LUMO_HOME", root.join("lumo"));

        let list = claude_skills();
        assert_eq!(list.len(), 1);
        assert!(!list[0].linked);
        let dir = list[0].dir.clone();
        // A folder that isn't a found Claude skill is refused.
        assert!(link_claude_skills(vec![root.to_string_lossy().into_owned()]).unwrap().is_empty());
        assert_eq!(link_claude_skills(vec![dir.clone()]).unwrap(), ["greet"]);
        assert!(claude_skills()[0].linked);
        assert!(root.join("lumo/skills/greet/SKILL.md").is_file());
        unlink_claude_skill(dir).unwrap();
        assert!(!claude_skills()[0].linked);
        assert!(skill.join("SKILL.md").is_file(), "the Claude skill itself stays");
        let _ = std::fs::remove_dir_all(&root);
    }
}
