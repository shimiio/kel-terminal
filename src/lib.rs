//! Kel: a small terminal emulator.
//!
//! How the pieces fit together:
//!
//! ```text
//!  keyboard/mouse ──> app ──bytes──> pty (ConPTY) ──> powershell.exe
//!                                                         │
//!  window <── renderer <── term::Grid <── term::Terminal <┘ bytes (text + escape codes)
//!            (pixels)      (cells)        (escape codes → Grid calls)
//! ```
//!
//! - `app`: the window and all events. Owns everything else. Its parts are in
//!   `app/` (events, mouse, tabs, workspaces, overlays, actions).
//! - `keys`: Kel's shortcuts, and the bytes other keys send to the shell.
//! - `ask`: ask for a command (Ctrl+Shift+A): the box, and the question as a
//!   language model on this computer gets it.
//! - `ollama`: the program that runs that model, asked over HTTP.
//! - `check`: PowerShell says whether the commands and parameters of the
//!   model's answer exist, before it goes into the line.
//! - `clock`: the day and the time here, for a moment in the past.
//! - `config`: the settings file, `%APPDATA%\kel\config.toml` (Linux, macOS: `~/.config/kel`).
//! - `fallback`: fonts for the letters the terminal's font lacks (emoji, Chinese).
//! - `font`: finds a font, and turns its letters into pixels.
//! - `frames`: `KEL_FRAMES=1`, how long frames take.
//! - `history`: a project's tabs keep their own history of commands (↑).
//! - `icons`: the tab icons, 8 x 8 pixel grids in code, like the logo.
//! - `layout`: where the terminal panel goes in the window.
//! - `mouse`: the bytes that tell a program (nvim) what the mouse does, if it asked.
//! - `open`: opens a page, a file or a folder the way the system does.
//! - `palette`: the command palette's state: what's typed, what's shown and chosen.
//! - `project`: a project file, the recipe for a set of tabs.
//! - `pty`: starts the shell inside a pseudo-terminal.
//! - `shell`: `shell` in the config: the program and its arguments, or the system's.
//! - `term`: understands what the shell sends and keeps the screen as a grid of cells.
//! - `renderer`: turns that grid into pixels. Its parts are in `renderer/`
//!   (bar, overlays, screens, text, shapes).
//! - `search`: the search in the output (Ctrl+Shift+F): what's typed, the matches.
//! - `session`: a project's tabs keep what they showed, for the next time it opens.
//! - `settings`: the settings panel (Ctrl+,): its settings, what's changed, the
//!   chosen line.
//! - `shortcuts`: Kel's shortcuts as a table, each system's: which keys do what.
//! - `sidebar`: the panel of projects (the sidebar button, Ctrl+Shift+B).
//! - `card`: the small box for changing a tab's name and command.
//! - `start`: the start screen of a new home: the recent projects.
//! - `help`: all the keys and the settings now (Ctrl+Shift+/).
//! - `links`: `https://...` in the output and programs' own links (OSC 8), opened
//!   with Ctrl+click.
//! - `setup`: the install scripts from `setup/`, built into the exe.
//! - `shell_integration`: makes the shell tell Kel its folder, and when a command
//!   starts and ends.
//! - `tab`: one shell with its screen; `app` keeps a list of them.
//! - `theme`: colors as programs ask for them, and the theme that turns them into pixels.
//! - `window_place`: the window opens as it closed: maximized, or its size and place.

pub mod app;
pub mod ask;
pub mod backdrop;
pub mod card;
pub mod check;
pub mod clock;
pub mod config;
pub mod fallback;
pub mod font;
pub mod frames;
pub mod glass;
pub mod help;
pub mod history;
pub mod icons;
pub mod keys;
pub mod layout;
pub mod links;
pub mod logo;
pub mod mouse;
pub mod ollama;
pub mod open;
pub mod palette;
pub mod project;
pub mod pty;
pub mod renderer;
pub mod search;
pub mod session;
pub mod settings;
pub mod setup;
pub mod shell;
pub mod shell_integration;
pub mod shortcuts;
pub mod sidebar;
pub mod start;
pub mod tab;
pub mod term;
pub mod theme;
pub mod window_place;
