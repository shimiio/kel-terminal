//! Projects: `projects/<name>.toml` in Kel's folder (`config::dir`), a recipe for a set of tabs.
//!
//! `kel <name>` opens one: each tab starts in its folder and types its command, as
//! if you did. The file holds no running programs (those can't be saved): Kel
//! starts them again.
//!
//! When the window closes, Kel writes the file again with the tabs open then
//! (see `save`): the project is what you left open.
//!
//! ```toml
//! folder = 'C:\code\kel-terminal'   # single quotes: a '\' stays a '\'
//! color = "#e0af68"                 # optional: its name and icons in this color
//! shell = "pwsh.exe -NoLogo"        # optional: its tabs' shell, not the config's
//!
//! [[tab]]
//! name = "editor"
//! command = "nvim ."
//!
//! [[tab]]
//! name = "server"
//! command = "npm run dev"
//! start = "enter"   # typed, not run: Enter, when its turn comes
//!
//! [[tab]]
//! name = "deploy"
//! command = "git push"
//! start = "key"     # not typed: Ctrl+Shift+R runs it, when you want it
//!
//! [[tab]]
//! folder = "docs"   # inside the project's folder
//!
//! [[tab]]
//! shell = "wsl.exe -d Ubuntu"   # optional: this tab's own shell
//! ```

use crate::config;
use crate::keys::Action;
use crate::palette::Item;
use crate::sidebar::Entry;
use crate::theme;
use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// On top of a file Kel wrote.
const HEADER: &str = "\
# Kel writes this file when you leave the project or close the window: its tabs
# as they were then.
# Edit it while the project isn't open, or Kel writes over it. Comments don't stay.

";

/// `deny_unknown_fields`: a typo (`[[tabs]]`, `comand`) is an error, not a tab
/// that silently goes missing.
/// `skip_serializing_if`: a line that says nothing isn't written.
#[derive(Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Project {
    /// The project's folder: tabs start here; their own folders are inside it.
    pub folder: PathBuf,
    /// The project's own accent color: its name before the tabs and the tab
    /// icons. Without it, none: gray (or the theme's `accent`, if it has one).
    /// A window then says which project
    /// it is at a glance.
    #[serde(
        default,
        deserialize_with = "theme::optional_hex",
        serialize_with = "theme::write_hex",
        skip_serializing_if = "Option::is_none"
    )]
    pub color: Option<u32>,
    /// The shell of its tabs, new ones too, as `shell` in the config (which
    /// it takes the place of). Without it: the config's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<String>,
    /// `[[tab]]` in the file, one per tab, left to right.
    #[serde(default, rename = "tab", skip_serializing_if = "Vec::is_empty")]
    pub tabs: Vec<TabRecipe>,
}

/// When a tab's command starts: `start` in its `[[tab]]`, "Start" on its card.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum When {
    /// Typed and run when the project opens. What no line means.
    #[default]
    Now,
    /// Typed, not run: it stays in the line, your Enter starts it, when
    /// something it needs is up.
    Enter,
    /// Not typed at all, only kept: Ctrl+Shift+R (or the palette) runs it when
    /// you want it. For what's run now and then: a deploy, the tests.
    Key,
}

impl When {
    fn is_now(&self) -> bool {
        *self == When::Now
    }
}

/// One tab of a project. Every line is optional: `[[tab]]` alone is a shell in
/// the project's folder.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(from = "TabFile")]
pub struct TabRecipe {
    /// Shown in the tab bar instead of the program's title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Where it starts: inside the project's folder (`"src"`), or a full path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<PathBuf>,
    /// Typed into the shell once it's ready, e.g. `nvim .`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// When the command starts. Not written while it's at once.
    #[serde(skip_serializing_if = "When::is_now")]
    pub start: When,
    /// This tab's own shell, e.g. `wsl.exe -d Ubuntu`: not the project's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shell: Option<String>,
}

/// A `[[tab]]` as files have it: `TabRecipe`'s lines, and `wait = true`, which
/// said `start = "enter"` before there was `start` (Kel 0.2). Read, so those
/// files still open; written as `start` the next time Kel saves the project.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TabFile {
    name: Option<String>,
    folder: Option<PathBuf>,
    command: Option<String>,
    start: Option<When>,
    #[serde(default)]
    wait: bool,
    shell: Option<String>,
}

impl From<TabFile> for TabRecipe {
    fn from(file: TabFile) -> TabRecipe {
        // `start` wins where a file has both.
        let old = if file.wait { When::Enter } else { When::Now };
        TabRecipe {
            name: file.name,
            folder: file.folder,
            command: file.command,
            start: file.start.unwrap_or(old),
            shell: file.shell,
        }
    }
}

impl Project {
    /// The tabs to open: the file's, or one plain tab if it lists none.
    pub fn tabs(&self) -> Vec<TabRecipe> {
        if self.tabs.is_empty() {
            vec![TabRecipe::default()]
        } else {
            self.tabs.clone()
        }
    }

    /// The shell `tab` starts: its own, else the project's, else `config`
    /// (the config's, or the system's).
    pub fn shell_of(&self, tab: &TabRecipe, config: impl FnOnce() -> String) -> String {
        tab.shell
            .clone()
            .or_else(|| self.shell.clone())
            .unwrap_or_else(config)
    }

    /// Where `tab` starts. A full path in `tab.folder` replaces the project's
    /// (that's what `join` does with one).
    pub fn folder_of(&self, tab: &TabRecipe) -> PathBuf {
        match &tab.folder {
            Some(folder) => self.folder.join(folder),
            None => self.folder.clone(),
        }
    }

    /// The other way round: `folder` as a tab's `folder` line. Inside the project's
    /// folder: the rest of the path (`src\term`); the folder itself: no line;
    /// elsewhere: the full path. Big and small letters are the same folder on
    /// Windows and macOS, and the shell reports them as typed (`cd SRC`); on
    /// Linux `Code` and `code` are two folders.
    pub fn tab_folder(&self, folder: &Path) -> Option<PathBuf> {
        let same = |a: &std::ffi::OsStr, b: &std::ffi::OsStr| {
            if cfg!(any(windows, target_os = "macos")) {
                a.eq_ignore_ascii_case(b)
            } else {
                a == b
            }
        };
        let mut rest = folder.components();
        let inside = self.folder.components().all(|part| {
            rest.next()
                .is_some_and(|next| same(next.as_os_str(), part.as_os_str()))
        });
        match inside {
            true if rest.as_path().as_os_str().is_empty() => None,
            true => Some(rest.as_path().to_path_buf()),
            false => Some(folder.to_path_buf()),
        }
    }

    /// The file's text, as Kel writes it.
    fn to_file(&self) -> anyhow::Result<String> {
        Ok(format!("{HEADER}{}", toml::to_string(self)?))
    }
}

/// Where the projects live, e.g. `C:\Users\you\AppData\Roaming\kel\projects`.
pub fn dir() -> anyhow::Result<PathBuf> {
    Ok(config::dir()?.join("projects"))
}

/// Reads the project `name` (its file's name, without `.toml`).
pub fn load(name: &str) -> anyhow::Result<Project> {
    let file = format!("{name}.toml");
    let path = dir()?.join(&file);
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("no project \"{name}\": can't read {}", path.display()))?;
    config::parse_toml(&file, &text)
}

/// The projects in `folder`: its `.toml` files' names, without `.toml`, A to Z.
pub fn names_in(folder: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new(); // no projects yet: no folder either
    };
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "toml"))
        .filter_map(|path| Some(path.file_stem()?.to_string_lossy().into_owned()))
        .collect();
    names.sort();
    names
}

/// The projects as command palette lines: "Open project: kel", with its folder
/// at the right. `current` is the project on screen: "here".
pub fn palette_items(current: Option<&str>) -> Vec<Item> {
    let Ok(dir) = dir() else {
        return Vec::new();
    };
    names_ordered(&dir)
        .into_iter()
        .map(|name| {
            let hint = if current == Some(name.as_str()) {
                "here".to_string()
            } else {
                match load(&name) {
                    Ok(project) => short_folder(&project.folder),
                    // Opening it shows why, in the tab bar.
                    Err(_) => "can't read its file".to_string(),
                }
            };
            Item {
                label: format!("Open project: {name}"),
                hint,
                action: Action::OpenProject(name),
            }
        })
        .collect()
}

/// The projects as the sidebar lists them: each with its color and folder.
/// `current` is the project on screen: "here".
pub fn sidebar_entries(current: Option<&str>) -> Vec<Entry> {
    let Ok(dir) = dir() else {
        return Vec::new();
    };
    let entries = arranged_in(&dir).into_iter().map(|(name, group)| {
        let here = current == Some(name.as_str());
        Entry {
            group,
            ..entry(name, here)
        }
    });
    entries.collect()
}

/// The projects, in the order you put them in the sidebar.
pub fn names() -> Vec<String> {
    dir().map(|dir| names_ordered(&dir)).unwrap_or_default()
}

/// The projects in `folder`, in the order you put them in the sidebar (see
/// `arranged`).
fn names_ordered(folder: &Path) -> Vec<String> {
    let arranged = arranged_in(folder).into_iter();
    arranged.map(|(name, _)| name).collect()
}

/// The projects in `folder` and their groups, as the sidebar lists them.
fn arranged_in(folder: &Path) -> Vec<(String, Option<String>)> {
    arranged(names_in(folder), &read_order(folder))
}

/// `names` (the projects there are, by name) in the order `order` lists them:
/// the ones it lists first, as listed; the rest after them, by name (new ones).
/// A name it lists that's gone is left out.
#[cfg(test)]
fn ordered(names: Vec<String>, order: &[String]) -> Vec<String> {
    let arranged = arranged(names, order).into_iter();
    arranged.map(|(name, _)| name).collect()
}

/// `names` (the projects there are) in the order of `order.txt`'s `lines`, each
/// in its group: a line `major:` starts the group "major", the names under it
/// are in it (a project's name has no `:`). The ones above any group are in
/// none, and come first; new ones (not listed) after them, by name; then the
/// groups, each together, in the order they first come. A name it lists that's
/// gone is left out, and a group with none.
fn arranged(names: Vec<String>, lines: &[String]) -> Vec<(String, Option<String>)> {
    let mut listed: Vec<(String, Option<String>)> = Vec::new();
    let mut group: Option<String> = None;
    for line in lines {
        if let Some(name) = line.strip_suffix(':') {
            group = Some(name.trim().to_string()).filter(|name| !name.is_empty());
        } else if names.contains(line) && !listed.iter().any(|(n, _)| n == line) {
            listed.push((line.clone(), group.clone()));
        }
    }
    let new = names
        .into_iter()
        .filter(|name| !listed.iter().any(|(n, _)| n == name));
    let mut groups: Vec<Option<String>> = vec![None];
    for (_, group) in &listed {
        if !groups.contains(group) {
            groups.push(group.clone());
        }
    }
    let mut new = Some(new);
    let mut arranged = Vec::with_capacity(listed.len());
    for group in &groups {
        arranged.extend(listed.iter().filter(|(_, g)| g == group).cloned());
        if let Some(new) = new.take() {
            arranged.extend(new.map(|name| (name, None)));
        }
    }
    arranged
}

/// `order.txt`'s lines for `order`: the names, and a group's name with a `:`
/// before its projects.
fn order_lines(order: &[(String, Option<String>)]) -> Vec<String> {
    let mut lines = Vec::with_capacity(order.len());
    let mut group: Option<&str> = None;
    for (name, g) in order {
        if g.as_deref() != group {
            group = g.as_deref();
            // Back to none (there are none after a group in the sidebar): ":".
            lines.push(format!("{}:", group.unwrap_or("")));
        }
        lines.push(name.clone());
    }
    lines
}

/// Puts the project `name` in `group` (`None`: in none), last in it; a group
/// not there yet comes last.
pub fn set_group(name: &str, group: Option<&str>) -> anyhow::Result<()> {
    set_group_in(&dir()?, name, group)
}

/// `set_group`, of a project in `folder`.
fn set_group_in(folder: &Path, name: &str, group: Option<&str>) -> anyhow::Result<()> {
    let mut order = arranged_in(folder);
    let Some(at) = order.iter().position(|(n, _)| n == name) else {
        return Ok(()); // no such project: nothing to put anywhere
    };
    let group = group.map(str::to_string);
    if order[at].1 == group {
        return Ok(());
    }
    order.remove(at);
    let last = order.iter().rposition(|(_, g)| *g == group);
    let to = match (last, &group) {
        (Some(last), _) => last + 1,
        // In none, and none are: first.
        (None, None) => 0,
        (None, Some(_)) => order.len(),
    };
    order.insert(to, (name.to_string(), group));
    write_order(folder, &order_lines(&order))
}

/// The order of the projects: `order.txt` next to them, a name a line, and
/// their groups' names (see `arranged`). None written yet: an empty one (by
/// name, then).
fn read_order(folder: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(folder.join(ORDER_FILE)).unwrap_or_default();
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(String::from)
        .collect()
}

/// Keeps `order` as the projects' order and groups (dragged in the sidebar, or
/// Alt+↑↓).
pub fn save_order(order: &[(String, Option<String>)]) -> anyhow::Result<()> {
    write_order(&dir()?, &order_lines(order))
}

/// Writes `lines` as `order.txt` of the projects in `folder`.
fn write_order(folder: &Path, lines: &[String]) -> anyhow::Result<()> {
    std::fs::create_dir_all(folder)?;
    let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
    std::fs::write(folder.join(ORDER_FILE), text).context("can't save the projects' order")
}

/// Deletes the project `name`: its file, and its line in the order. Its folder,
/// the code in it, isn't touched: Kel never deletes your files. Gone from the
/// recent ones too, which are its file's time.
pub fn delete(name: &str) -> anyhow::Result<()> {
    delete_in(&dir()?, name)
}

/// `delete`, of a project in `folder`.
fn delete_in(folder: &Path, name: &str) -> anyhow::Result<()> {
    std::fs::remove_file(folder.join(format!("{name}.toml")))
        .with_context(|| format!("can't delete project \"{name}\""))?;
    let order = read_order(folder);
    if order.iter().any(|n| n == name) {
        let order: Vec<String> = order.into_iter().filter(|n| n != name).collect();
        write_order(folder, &order)?;
    }
    Ok(())
}

/// The projects' order, next to their files. Not `.toml`: not a project.
const ORDER_FILE: &str = "order.txt";

/// The projects used last, newest first, at most `count`, for the start screen:
/// by when their file was written, which Kel does when you leave a project or
/// close the window.
pub fn recent_entries(count: usize) -> Vec<Entry> {
    let Ok(dir) = dir() else {
        return Vec::new();
    };
    let written = names_in(&dir).into_iter().map(|name| {
        let file = dir.join(format!("{name}.toml"));
        let time = std::fs::metadata(file).and_then(|m| m.modified());
        (time.unwrap_or(SystemTime::UNIX_EPOCH), name)
    });
    let names = newest_first(written.collect(), count);
    names.into_iter().map(|name| entry(name, false)).collect()
}

/// The names of the `count` newest, newest first. The same time (two files
/// written in one go): by name.
fn newest_first(mut written: Vec<(SystemTime, String)>, count: usize) -> Vec<String> {
    written.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    written
        .into_iter()
        .take(count)
        .map(|(_, name)| name)
        .collect()
}

/// The project `name` as a row of the sidebar or the start screen: its color,
/// and where it is ("here" if it's on screen).
fn entry(name: String, here: bool) -> Entry {
    let (color, hint) = match load(&name) {
        Ok(project) if here => (project.color, "here".to_string()),
        Ok(project) => (project.color, short_folder(&project.folder)),
        Err(_) => (None, "can't read its file".to_string()),
    };
    Entry {
        name,
        color,
        hint,
        current: here,
        live: Default::default(), // App knows: `update_live`
        group: None,              // `order.txt` says: `sidebar_entries`
    }
}

/// The palette's line for saving the tabs as the project `typed`: "Save the tabs
/// as project: myapp", with `folder` (where it will be) at the right. None for a
/// name that can't be a file's, or a project that's already there: its "Open
/// project" line is listed instead.
pub fn save_item(typed: &str, folder: &Path, existing: &[String]) -> Option<Item> {
    let name = typed.trim();
    let taken = existing.iter().any(|e| e.eq_ignore_ascii_case(name));
    if !valid_name(name) || taken {
        return None;
    }
    Some(Item {
        label: format!("Save the tabs as project: {name}"),
        hint: short_folder(folder),
        action: Action::SaveProject(name.to_string()),
    })
}

/// Whether `name` can be a project's file name on Windows: not empty, none of
/// `\ / : * ? " < > |`, no `.` or space at the end (Windows drops them), not a
/// device name like `CON` or `COM1`, and not too long to read in the tab bar.
pub fn valid_name(name: &str) -> bool {
    const DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];
    let lower = name.to_ascii_lowercase();
    let device = DEVICES.contains(&lower.as_str())
        || ["com", "lpt"].iter().any(|d| {
            lower
                .strip_prefix(d)
                .is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
        });
    let bad_char = |c: char| c.is_control() || "\\/:*?\"<>|".contains(c);
    !name.is_empty()
        && name.chars().count() <= 64
        && !name.contains(bad_char)
        && !name.ends_with(['.', ' '])
        && !device
}

/// Renames the project `old` to `new`: its file. Not to a name a file can't
/// have, and not over another project.
pub fn rename(old: &str, new: &str) -> anyhow::Result<()> {
    if !valid_name(new) {
        anyhow::bail!("\"{new}\" can't be a project's name");
    }
    // "kel" → "Kel" is the same file on Windows: not another project.
    if !new.eq_ignore_ascii_case(old) && exists(new) {
        anyhow::bail!("project \"{new}\" already exists");
    }
    let dir = dir()?;
    let file = |name: &str| dir.join(format!("{name}.toml"));
    std::fs::rename(file(old), file(new))
        .with_context(|| format!("can't rename project \"{old}\""))?;
    // Its place in the order stays.
    let order = read_order(&dir);
    if order.iter().any(|name| name == old) {
        let order: Vec<String> = order
            .into_iter()
            .map(|name| if name == old { new.to_string() } else { name })
            .collect();
        write_order(&dir, &order)?;
    }
    Ok(())
}

/// Writes `color` into the file of the project `name`, which isn't open (an open
/// one keeps its color in the window, and writes it with its tabs).
pub fn set_color(name: &str, color: Option<u32>) -> anyhow::Result<()> {
    let mut project = load(name)?;
    project.color = color;
    save(name, &project)
}

/// What `kel <arg>` opens (see `launch`).
#[derive(Debug, PartialEq)]
pub enum Launch {
    /// `kel`: home, its start screen.
    Home,
    /// `kel <name>`: the project.
    Project(String),
    /// `kel <folder>`, as Explorer's "Open in Kel" runs it: home, its tab in
    /// that folder, no start screen (you came to work there).
    Folder(PathBuf),
}

/// What `kel <arg>` opens: a project of that name; else, if it's a folder, the
/// project whose folder it is, or home with a tab there; else the project
/// (which isn't there: Kel says so).
pub fn launch(arg: Option<String>) -> Launch {
    let Some(arg) = arg else {
        return Launch::Home;
    };
    if valid_name(&arg) && exists(&arg) {
        return Launch::Project(arg);
    }
    let path = PathBuf::from(clean_arg(&arg));
    if !path.is_dir() {
        return Launch::Project(arg);
    }
    match project_of_folder(&path) {
        Some(name) => Launch::Project(name),
        // `absolute`, not `canonicalize`: no `\\?\` in front, which the shell
        // would show in its prompt.
        None => Launch::Folder(std::path::absolute(&path).unwrap_or(path)),
    }
}

/// A folder as Explorer passes it, mended. A drive's top, `"C:\"` in quotes,
/// comes as `C:"` (and a space, at times): the `\` before the closing quote is
/// read as escaping it.
fn clean_arg(arg: &str) -> String {
    let arg = arg.trim_end_matches(['"', ' ']);
    match arg.len() == 2 && arg.ends_with(':') {
        true => format!("{arg}\\"),
        false => arg.to_string(),
    }
}

/// The project whose folder is `folder`, if any: right-click a project's
/// folder in Explorer, and the project opens.
fn project_of_folder(folder: &Path) -> Option<String> {
    let same = |a: &Path, b: &Path| match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    names()
        .into_iter()
        .find(|name| load(name).is_ok_and(|p| same(&p.folder, folder)))
}

/// Whether the project `name` has a file already.
pub fn exists(name: &str) -> bool {
    dir().is_ok_and(|dir| dir.join(format!("{name}.toml")).exists())
}

/// A folder's last two parts, enough to tell projects apart:
/// `C:\code\major-projects\kel-terminal` → `…\major-projects\kel-terminal`.
fn short_folder(folder: &Path) -> String {
    let parts: Vec<_> = folder.components().collect();
    // `C:\code` is 3 parts: `C:`, `\`, `code`. Short already.
    if parts.len() <= 4 {
        return folder.display().to_string();
    }
    let tail: PathBuf = parts[parts.len() - 2..].iter().collect();
    format!("…{}{}", std::path::MAIN_SEPARATOR, tail.display())
}

/// Writes the project `name`'s file, over the old one.
pub fn save(name: &str, project: &Project) -> anyhow::Result<()> {
    let path = dir()?.join(format!("{name}.toml"));
    let save = || -> anyhow::Result<()> {
        // First to a file next to it, then in its place: if Kel stops halfway
        // (the PC turns off), the old file is still whole.
        let new = path.with_extension("toml.new");
        // The first project ever: no folder for them yet.
        std::fs::create_dir_all(dir()?)?;
        std::fs::write(&new, project.to_file()?)?;
        std::fs::rename(&new, &path)?;
        Ok(())
    };
    save().with_context(|| format!("can't save project \"{name}\" to {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_as_explorer_passes_it() {
        assert_eq!(clean_arg(r"C:\code\kel"), r"C:\code\kel");
        assert_eq!(clean_arg("C:\""), r"C:\");
        assert_eq!(clean_arg("D:\" "), r"D:\");
        assert_eq!(launch(None), Launch::Home);
        // Not a project, not a folder: the project, for Kel to say it isn't there.
        let nothing = "no-such-project-or-folder-x9".to_string();
        assert_eq!(launch(Some(nothing.clone())), Launch::Project(nothing));
    }

    #[test]
    fn the_order_of_the_projects() {
        let names = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let there = names(&["api", "kel", "notes", "web"]);
        // No order yet: by name.
        assert_eq!(ordered(there.clone(), &[]), there);
        // web and kel moved up; notes and api, not listed, after them by name;
        // "old" is gone, a second "kel" doesn't count.
        let order = names(&["web", "old", "kel", "kel"]);
        assert_eq!(ordered(there, &order), ["web", "kel", "api", "notes"]);
    }

    #[test]
    fn projects_in_groups() {
        let names = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let there = names(&["api", "kel", "new", "notes", "vps", "web"]);
        // vps in none; kel and web in "major", notes in "minor", api in
        // "major" again (written by hand): with the other two. new: unlisted.
        let lines = names(&[
            "vps", "major:", "kel", "web", "minor:", "notes", "major:", "api",
        ]);
        let arranged = arranged(there, &lines);
        let group = |g: &str| Some(g.to_string());
        assert_eq!(
            arranged,
            [
                ("vps".to_string(), None),
                ("new".to_string(), None),
                ("kel".to_string(), group("major")),
                ("web".to_string(), group("major")),
                ("api".to_string(), group("major")),
                ("notes".to_string(), group("minor")),
            ]
        );
        // Written back: each group's name once, before its projects.
        assert_eq!(
            order_lines(&arranged),
            [
                "vps", "new", "major:", "kel", "web", "api", "minor:", "notes"
            ]
        );
    }

    #[test]
    fn putting_a_project_in_a_group() {
        let folder = std::env::temp_dir().join(format!("kel-test-group-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for name in ["api", "kel", "notes", "web"] {
            std::fs::write(folder.join(format!("{name}.toml")), "folder = 'x'\n").unwrap();
        }
        let lines = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        write_order(&folder, &lines(&["api", "notes", "major:", "kel", "web"])).unwrap();
        // Into a group there: last in it.
        set_group_in(&folder, "api", Some("major")).unwrap();
        assert_eq!(
            read_order(&folder),
            lines(&["notes", "major:", "kel", "web", "api"])
        );
        // A new group: last.
        set_group_in(&folder, "notes", Some("lab")).unwrap();
        assert_eq!(
            read_order(&folder),
            lines(&["major:", "kel", "web", "api", "lab:", "notes"])
        );
        // Out of them: first, in none; "lab" with none in it is gone.
        set_group_in(&folder, "notes", None).unwrap();
        assert_eq!(
            read_order(&folder),
            lines(&["notes", "major:", "kel", "web", "api"])
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn deleting_a_project() {
        let folder = std::env::temp_dir().join(format!("kel-test-delete-{}", std::process::id()));
        let code = folder.join("code");
        std::fs::create_dir_all(&code).unwrap();
        for name in ["api", "web"] {
            std::fs::write(folder.join(format!("{name}.toml")), "folder = 'x'\n").unwrap();
        }
        let names = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        write_order(&folder, &names(&["web", "api"])).unwrap();
        delete_in(&folder, "web").unwrap();
        // Its file and its line go; the others and any other folder stay.
        assert_eq!(names_in(&folder), ["api"]);
        assert_eq!(read_order(&folder), ["api"]);
        assert!(code.is_dir());
        // Not there: an error, nothing else changes.
        assert!(delete_in(&folder, "web").is_err());
        assert_eq!(names_in(&folder), ["api"]);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn recent_projects_newest_first() {
        let at = |s| SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s);
        let written = vec![
            (at(10), "old".to_string()),
            (at(30), "web".to_string()),
            (at(20), "kel".to_string()),
            (at(30), "api".to_string()), // the same time as web: by name
        ];
        assert_eq!(newest_first(written.clone(), 3), ["api", "web", "kel"]);
        assert_eq!(newest_first(written, 10).len(), 4);
    }

    const EXAMPLE: &str = r#"
folder = 'C:\code\kel'

[[tab]]
name = "editor"
command = "nvim ."

[[tab]]
folder = "docs"

[[tab]]
folder = 'D:\other'
"#;

    #[test]
    fn reads_a_project() {
        let project: Project = config::parse_toml("kel.toml", EXAMPLE).unwrap();
        assert_eq!(project.folder, PathBuf::from(r"C:\code\kel"));
        assert_eq!(project.tabs.len(), 3);
        assert_eq!(project.tabs[0].name.as_deref(), Some("editor"));
        assert_eq!(project.tabs[0].command.as_deref(), Some("nvim ."));
        assert_eq!(project.tabs[1].command, None);
    }

    // A Windows path (`C:\code`) is one odd name on Linux and macOS, where `\`
    // is a letter: these tests are Windows', `unix_folders` theirs.
    #[cfg(windows)]
    #[test]
    fn tab_folders() {
        let project: Project = config::parse_toml("kel.toml", EXAMPLE).unwrap();
        let folders: Vec<PathBuf> = project
            .tabs()
            .iter()
            .map(|t| project.folder_of(t))
            .collect();
        assert_eq!(
            folders,
            [r"C:\code\kel", r"C:\code\kel\docs", r"D:\other"].map(PathBuf::from)
        );
    }

    #[test]
    fn no_tabs_is_one_plain_tab() {
        let project: Project = config::parse_toml("kel.toml", "folder = 'C:\\code'").unwrap();
        assert_eq!(project.tabs(), [TabRecipe::default()]);
    }

    #[cfg(windows)]
    #[test]
    fn folders_as_tab_folders() {
        let project: Project = config::parse_toml("kel.toml", EXAMPLE).unwrap();
        let tab_folder = |folder: &str| project.tab_folder(Path::new(folder));
        assert_eq!(tab_folder(r"C:\code\kel"), None);
        assert_eq!(tab_folder(r"c:\Code\KEL\"), None);
        assert_eq!(
            tab_folder(r"C:\code\kel\src\term"),
            Some(r"src\term".into())
        );
        assert_eq!(tab_folder(r"C:\code\kelp"), Some(r"C:\code\kelp".into()));
        assert_eq!(tab_folder(r"C:\code"), Some(r"C:\code".into()));
    }

    #[cfg(unix)]
    #[test]
    fn unix_folders() {
        let text = "folder = '/home/me/kel'\n[[tab]]\n[[tab]]\nfolder = 'docs'\n[[tab]]\nfolder = '/srv/other'\n";
        let project: Project = config::parse_toml("kel.toml", text).unwrap();
        let folders: Vec<PathBuf> = project
            .tabs()
            .iter()
            .map(|t| project.folder_of(t))
            .collect();
        let expected = ["/home/me/kel", "/home/me/kel/docs", "/srv/other"];
        assert_eq!(folders, expected.map(PathBuf::from));

        let tab_folder = |folder: &str| project.tab_folder(Path::new(folder));
        assert_eq!(tab_folder("/home/me/kel"), None);
        assert_eq!(tab_folder("/home/me/kel/"), None);
        assert_eq!(tab_folder("/home/me/kel/src/term"), Some("src/term".into()));
        assert_eq!(tab_folder("/home/me/kelp"), Some("/home/me/kelp".into()));
        // Linux: another folder; macOS: the same one, in other letters.
        let other_case = tab_folder("/home/me/KEL");
        if cfg!(target_os = "macos") {
            assert_eq!(other_case, None);
        } else {
            assert_eq!(other_case, Some("/home/me/KEL".into()));
        }
    }

    #[test]
    fn the_color_reads_and_stays() {
        let text = "folder = 'C:\\code'\ncolor = \"#E0af68\"\n";
        let project: Project = config::parse_toml("kel.toml", text).unwrap();
        assert_eq!(project.color, Some(0xe0af68));
        // Written back in small letters, right after the folder.
        let saved = project.to_file().unwrap();
        assert!(saved.contains("color = \"#e0af68\""), "{saved}");
        // No color: no line.
        let plain: Project = config::parse_toml("kel.toml", "folder = 'C:\\code'").unwrap();
        assert_eq!(plain.color, None);
        assert!(!plain.to_file().unwrap().contains("color"));
        let bad = config::parse_toml::<Project>("kel.toml", "folder = 'C:'\ncolor = \"orange\"");
        assert!(bad.unwrap_err().to_string().contains("not a color"));
    }

    #[test]
    fn a_tab_s_shell() {
        let text = "folder = 'C:\\code'
shell = \"pwsh.exe -NoLogo\"

[[tab]]

[[tab]]
shell = \"wsl.exe -d Ubuntu\"
";
        let project: Project = config::parse_toml("kel.toml", text).unwrap();
        let config = || "powershell.exe".to_string();
        let tabs = project.tabs();
        // The tab's own, else the project's; the config's only without both.
        assert_eq!(project.shell_of(&tabs[0], config), "pwsh.exe -NoLogo");
        assert_eq!(project.shell_of(&tabs[1], config), "wsl.exe -d Ubuntu");
        let plain: Project = config::parse_toml("kel.toml", "folder = 'C:\\code'").unwrap();
        assert_eq!(
            plain.shell_of(&TabRecipe::default(), config),
            "powershell.exe"
        );
        // Both stay when Kel writes the file; none: no line.
        let saved = project.to_file().unwrap();
        assert!(saved.contains("shell = \"pwsh.exe -NoLogo\""), "{saved}");
        assert!(saved.contains("shell = \"wsl.exe -d Ubuntu\""), "{saved}");
        assert!(!plain.to_file().unwrap().contains("shell"));
    }

    #[test]
    fn when_a_command_starts() {
        let text = "folder = 'C:\\code'

[[tab]]
command = \"npm run dev\"
start = \"enter\"

[[tab]]
command = \"nvim .\"

[[tab]]
command = \"git push\"
start = \"key\"
";
        let project: Project = config::parse_toml("kel.toml", text).unwrap();
        assert_eq!(project.tabs[0].start, When::Enter);
        // Without the line it runs at once, as it always did.
        assert_eq!(project.tabs[1].start, When::Now);
        assert_eq!(project.tabs[2].start, When::Key);
        // Only those that don't get a line in the file.
        let saved = project.to_file().unwrap();
        assert_eq!(saved.matches("start").count(), 2, "{saved}");
        assert!(saved.contains("start = \"enter\""), "{saved}");
        assert!(saved.contains("start = \"key\""), "{saved}");
        // A word that isn't one of them: an error that names them.
        let bad = text.replace("\"key\"", "\"later\"");
        let e = config::parse_toml::<Project>("kel.toml", &bad).unwrap_err();
        assert!(format!("{e:#}").contains("`now`, `enter`, `key`"), "{e:#}");
    }

    #[test]
    fn the_old_wait_still_reads() {
        // Kel 0.2's files: `wait = true` was `start = "enter"`.
        let text = "folder = 'C:\\code'

[[tab]]
command = \"npm run dev\"
wait = true

[[tab]]
command = \"nvim .\"
wait = false

[[tab]]
command = \"git push\"
wait = true
start = \"key\"
";
        let project: Project = config::parse_toml("kel.toml", text).unwrap();
        assert_eq!(project.tabs[0].start, When::Enter);
        assert_eq!(project.tabs[1].start, When::Now);
        assert_eq!(project.tabs[2].start, When::Key); // `start` wins
        // Saved the new way.
        let saved = project.to_file().unwrap();
        assert!(!saved.contains("wait"), "{saved}");
        assert!(saved.contains("start = \"enter\""), "{saved}");
    }

    #[test]
    fn saved_file_reads_back() {
        let project: Project = config::parse_toml("kel.toml", EXAMPLE).unwrap();
        let text = project.to_file().unwrap();
        assert!(text.starts_with(HEADER));
        assert!(text.contains("folder = 'C:\\code\\kel'"), "{text}");
        assert_eq!(
            config::parse_toml::<Project>("kel.toml", &text).unwrap(),
            project
        );
    }

    #[test]
    fn project_names_from_the_files() {
        let folder = std::env::temp_dir().join(format!("kel-test-projects-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for file in ["web.toml", "kel.toml", "notes.txt", "kel.toml.new"] {
            std::fs::write(folder.join(file), "").unwrap();
        }
        assert_eq!(names_in(&folder), ["kel", "web"]);
        std::fs::remove_dir_all(&folder).unwrap();
        // No folder: no projects, no error.
        assert!(names_in(&folder).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn short_folders() {
        let short = |folder: &str| short_folder(Path::new(folder));
        assert_eq!(short(r"C:\code\kel"), r"C:\code\kel");
        assert_eq!(
            short(r"C:\Users\Public\major-projects\kel-terminal"),
            r"…\major-projects\kel-terminal"
        );
    }

    #[test]
    fn project_names() {
        for good in ["myapp", "kel-terminal", "web 2", "notes.v2", "Конспекты"] {
            assert!(valid_name(good), "{good}");
        }
        for bad in [
            "", "a/b", "a\\b", "c:", "what?", "\"q\"", "dot.", "space ", "CON", "com1",
        ] {
            assert!(!valid_name(bad), "{bad}");
        }
        assert!(valid_name("console") && valid_name("com10")); // not devices
    }

    #[test]
    fn the_save_line() {
        let existing = ["kel".to_string()];
        let folder = Path::new(r"C:\code\myapp");
        let item = save_item("  myapp ", folder, &existing).unwrap();
        assert_eq!(item.label, "Save the tabs as project: myapp");
        assert_eq!(item.hint, r"C:\code\myapp");
        assert_eq!(item.action, Action::SaveProject("myapp".into()));
        // Taken (in any case), or not a file name: no line.
        assert_eq!(save_item("KEL", folder, &existing), None);
        assert_eq!(save_item("a/b", folder, &existing), None);
    }

    #[test]
    fn typos_are_errors() {
        let typo = "folder = 'C:\\code'\n[[tabs]]\ncommand = 'nvim'";
        let error = config::parse_toml::<Project>("kel.toml", typo).unwrap_err();
        assert!(
            error.to_string().starts_with("kel.toml, line 2:"),
            "{error}"
        );
    }
}
