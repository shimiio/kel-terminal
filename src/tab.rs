//! One tab: a shell in its own pseudo-terminal, its screen, and two threads.
//!
//! - The **reader thread** waits for the shell's output, parses it into the grid,
//!   and sends `UserEvent::PtyOutput` so the main thread redraws.
//! - The **waiter thread** waits for the shell to end (`exit`, or the tab closed)
//!   and sends `UserEvent::PtyExited`. On Windows the output doesn't end when the
//!   shell does (ConPTY keeps it open), so only this thread can tell.
//!
//! The events carry the tab's id, not its place in the list: places change when
//! a tab before it closes, the id stays.
//!
//! The reader thread and the main thread both need the `Terminal`, so it lives in an
//! `Arc<Mutex<..>>`: `Arc` lets both threads own it, `Mutex` lets only one use it at a
//! time. Lock it, use it, let the lock go. Locking it twice at once freezes the app.

use crate::app::UserEvent;
use crate::icons;
use crate::project::When;
use crate::pty;
use crate::shell_integration;
use crate::term::{Mark, Terminal};
use portable_pty::{Child, ChildKiller, MasterPty, PtySize};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use vte::Parser;
use winit::event_loop::EventLoopProxy;

pub type TabId = u64;

/// After a resize, ConPTY sends the whole screen again: measured, 1 ms after it,
/// ~270 bytes. Output this soon after a resize is that copy, not anything new.
const RESIZE_ECHO: Duration = Duration::from_millis(300);

/// A command shows as running only after this long: `cd` or `ls` end sooner,
/// and their mark would only blink.
const BUSY_DELAY: Duration = Duration::from_millis(500);

/// What a tab knows about its shell's commands, from the marks (see `shell_integration`).
#[derive(Default)]
pub struct CommandState {
    /// Since when a command runs, if one does.
    running_since: Option<Instant>,
    /// A command ended while the tab was not on screen: did it work? A green
    /// or red dot, until the tab is seen.
    pub done: Option<bool>,
    /// The text of the command that runs, as the shell sent it (`633;E`), e.g.
    /// `docker compose up`: picks the tab's icon.
    pub line: Option<String>,
    /// The shell said it's at its prompt (it says "ended" before each one),
    /// and no command started since: the last line on its screen is the
    /// prompt. Never, in a shell that says nothing (cmd).
    pub at_prompt: bool,
    /// The last commands run, oldest first, at most `RECENT`: each one's first
    /// line, and how it ended once it did (`false`: it failed). Since the tab
    /// opened, in a shell that sends its commands. For `ask`.
    pub recent: VecDeque<(String, Option<bool>)>,
}

/// How many commands a tab remembers (see `CommandState::recent`).
const RECENT: usize = 5;
/// And how much of each: a line pasted into the shell can be pages long.
const RECENT_CHARS: usize = 200;

impl CommandState {
    fn apply(&mut self, mark: Mark, on_screen: bool) {
        match mark {
            Mark::Command(line) => self.line = Some(line),
            Mark::Started => {
                self.running_since = Some(Instant::now());
                self.done = None;
                self.at_prompt = false;
                let line = self.line.as_deref().unwrap_or_default();
                if let Some(line) = line.lines().map(str::trim).find(|line| !line.is_empty()) {
                    self.recent
                        .push_back((line.chars().take(RECENT_CHARS).collect(), None));
                    if self.recent.len() > RECENT {
                        self.recent.pop_front();
                    }
                }
            }
            // Only after a start: the first prompt, or Enter on an empty line,
            // send "ended" too.
            Mark::Ended(ok) => {
                // The command that ran had a text: it's the last one kept.
                let kept = self.line.take().is_some();
                self.at_prompt = true;
                if self.running_since.take().is_some() {
                    if !on_screen {
                        self.done = Some(ok);
                    }
                    if let Some(last) = self.recent.back_mut().filter(|_| kept) {
                        last.1 = Some(ok);
                    }
                }
            }
        }
    }

    /// A command runs: closing the tab would end it.
    pub fn running(&self) -> bool {
        self.running_since.is_some()
    }

    /// A command runs, for longer than `BUSY_DELAY`: a ring on the tab.
    pub fn busy(&self) -> bool {
        self.running_since
            .is_some_and(|since| since.elapsed() >= BUSY_DELAY)
    }
}

pub struct Tab {
    pub id: TabId,
    /// The name in the tab bar: the program's title, made shorter (see `short_title`),
    /// or the shell's name if the program gave none.
    pub title: String,
    /// The project's name for the tab: shown instead of `title` (see `label`).
    pub name: Option<String>,
    /// What started it, as `shell` in the config: e.g. "pwsh.exe -NoLogo".
    shell: String,
    /// Its own `shell` line in the project's file (`[[tab]]`): saved with the
    /// project. `None`: it has the project's (or the config's).
    pub own_shell: Option<String>,
    /// The shell's name, e.g. "powershell".
    shell_name: String,
    /// The title while no command ran: the shell's own (its name, or what a
    /// prompt like oh-my-posh sets). A command that leaves it as it is has no
    /// title of its own: the tab shows the command (see `label`).
    idle_title: String,
    /// The folder the shell started in, if Kel gave one.
    started_in: Option<PathBuf>,
    /// The project's command for the tab, e.g. `nvim .`: typed at start (see
    /// `type_at_start`), and saved with the project.
    pub start_command: Option<String>,
    /// When it starts: at once, on your Enter, or only by Ctrl+Shift+R. Saved
    /// with the project.
    pub start: When,
    /// It stands in the shell's line now, typed and not run (`When::Enter`).
    command_in_line: bool,
    /// What waits for the shell to be ready, to be typed then, with its Enter if
    /// it has one (see `type_when_ready`). Only once, and not saved with the project.
    to_type: Option<String>,
    /// New output since the tab was last on screen: a dot in the tab bar.
    pub activity: bool,
    /// When the grid last changed size (see `RESIZE_ECHO`).
    resized_at: Instant,
    /// Whether a command runs, and how the last one ended.
    pub command: CommandState,
    /// The screen state, shared with the reader thread.
    pub terminal: Arc<Mutex<Terminal>>,
    /// Bytes written here reach the shell as if they were typed.
    writer: Box<dyn Write + Send>,
    /// Our end of the PTY; used to tell the shell about a new size.
    master: Box<dyn MasterPty + Send>,
    /// Ends the shell. The waiter thread holds the shell itself, to wait for it.
    killer: Box<dyn ChildKiller + Send + Sync>,
}

impl Tab {
    /// Starts `shell` in a new tab, in the folder `cwd` (or where Kel runs), as big
    /// as `terminal`'s grid. `terminal` can already hold text (Kel's error messages
    /// at start); the shell starts below it. `history`: the file for its history
    /// of commands, a project's tab's own (see `history`); `None`: the shell's.
    /// `suggestions`: the config's, whether the shell shows ghost suggestions.
    pub fn spawn(
        id: TabId,
        shell: &str,
        cwd: Option<&Path>,
        history: Option<&Path>,
        suggestions: bool,
        terminal: Terminal,
        proxy: EventLoopProxy<UserEvent>,
    ) -> anyhow::Result<Tab> {
        let (rows, cols) = (terminal.grid.rows() as u16, terminal.grid.cols() as u16);
        let (master, child) = pty::spawn_shell(shell, cwd, history, suggestions, rows, cols)?;
        let reader = master.try_clone_reader()?; // shell output comes out here
        // Our keys go in here. At start, ConPTY asks "where is the cursor?" (`ESC[6n`)
        // and shows nothing until the answer comes back through it (see `UserEvent::Reply`).
        let writer = pty::writer(master.as_ref())?;
        let killer = child.clone_killer();

        let terminal = Arc::new(Mutex::new(terminal));
        spawn_reader(id, reader, terminal.clone(), proxy.clone());
        spawn_waiter(id, child, proxy);
        let shell_name = short_title(&crate::shell::split(shell).0);
        Ok(Tab {
            id,
            title: shell_name.clone(),
            idle_title: shell_name.clone(),
            name: None,
            shell: shell.to_string(),
            own_shell: None,
            shell_name,
            started_in: cwd.map(Path::to_path_buf),
            start_command: None,
            start: When::Now,
            command_in_line: false,
            to_type: None,
            activity: false,
            resized_at: Instant::now(),
            command: CommandState::default(),
            terminal,
            writer,
            master,
            killer,
        })
    }

    /// What started it, as `shell` in the config: `pwsh.exe -NoLogo`.
    pub fn shell(&self) -> &str {
        &self.shell
    }

    /// Sends bytes to the shell, as if they were typed.
    pub fn write(&mut self, bytes: &[u8]) {
        // If the shell is gone, the waiter thread reports PtyExited.
        let _ = self.writer.write_all(bytes);
        let _ = self.writer.flush();
    }

    /// What the tab bar shows: the project's name for the tab; else the command
    /// that runs, if it gave no title of its own (`python app.py`, not
    /// "powershell"); else the title (nvim's "Cargo.toml - Nvim").
    pub fn label(&self) -> &str {
        self.name
            .as_deref()
            .or_else(|| self.running_command())
            .unwrap_or(&self.title)
    }

    /// The command that runs, as typed, when the title is still the shell's: its
    /// first line. Only once busy, as the icon (`git status` would only blink).
    fn running_command(&self) -> Option<&str> {
        if !self.command.busy() || self.title != self.idle_title {
            return None;
        }
        let line = self.command.line.as_deref()?;
        line.lines().map(str::trim).find(|line| !line.is_empty())
    }

    /// The icon's name: by what runs (the title, then the command's text), else
    /// by the tab's name (see `icons::pick`). The command only once it's busy:
    /// `git status` ends sooner, its icon would only blink. Picked on each draw:
    /// a few words compared, and a renamed tab or a new title shows right away.
    pub fn icon(&self) -> &'static str {
        let line = self.command.line.as_deref().filter(|_| self.command.busy());
        icons::pick(&self.title, line, self.name.as_deref())
    }

    /// The project's command for this tab, saved with the project. `start` says
    /// what happens to it now, as the project opens: typed and run (see
    /// `type_when_ready`), typed and left in the line for your Enter, or
    /// nothing: kept for Ctrl+Shift+R (see `run_start_command`).
    pub fn type_at_start(&mut self, command: &str, start: When) {
        self.start_command = Some(command.to_string());
        self.start = start;
        match start {
            When::Now => self.type_when_ready(command),
            When::Enter => {
                self.command_in_line = true;
                self.input_when_ready(command.to_string());
            }
            When::Key => {}
        }
    }

    /// Types `command` and Enter into the shell, once it's ready for typing: at
    /// its first prompt. Typed sooner, it would reach ConPTY while it still sets
    /// up. The first prompt is when shell integration first reports the folder;
    /// a shell without it gets the command at once.
    pub fn type_when_ready(&mut self, command: &str) {
        self.input_when_ready(format!("{command}\r"));
    }

    /// Types `text`, as it is, once the shell is ready (see `type_when_ready`). A
    /// shell that's been ready for long sends nothing more: it gets it now.
    fn input_when_ready(&mut self, text: String) {
        let starting = self.terminal.lock().unwrap().cwd.is_none();
        if shell_integration::reports_folder(&self.shell) && starting {
            self.to_type = Some(text);
        } else {
            self.write(text.as_bytes());
        }
    }

    /// Runs the project's command now. One that stands in the line needs only
    /// its Enter: typed again, it would be there twice.
    pub fn run_start_command(&mut self) {
        let Some(command) = self.start_command.clone() else {
            return;
        };
        if std::mem::take(&mut self.command_in_line) && self.to_type.is_none() {
            self.write(b"\r");
        } else {
            self.type_when_ready(&command);
        }
    }

    /// Sends what you typed to the shell. Enter or Ctrl+C: the line is gone, and
    /// the command that stood in it.
    pub fn send_typed(&mut self, bytes: &[u8]) {
        if ends_the_line(bytes) {
            self.command_in_line = false;
        }
        self.write(bytes);
    }

    /// Called on new output: if the shell is ready now, types the waiting command.
    pub fn type_startup_when_ready(&mut self) {
        if self.to_type.is_none() || self.terminal.lock().unwrap().cwd.is_none() {
            return;
        }
        if let Some(text) = self.to_type.take() {
            self.write(text.as_bytes());
        }
    }

    /// Fits the grid to `rows` x `cols` cells and tells the shell, which then redraws.
    pub fn resize(&mut self, rows: usize, cols: usize) {
        let mut terminal = self.terminal.lock().unwrap();
        if (rows, cols) == (terminal.grid.rows(), terminal.grid.cols()) {
            return;
        }
        terminal.grid.resize(rows, cols);
        self.resized_at = Instant::now();
        let _ = self.master.resize(PtySize {
            rows: rows as u16,
            cols: cols as u16,
            pixel_width: 0,
            pixel_height: 0,
        });
    }

    /// Whether the program rang the bell since the last time this was asked.
    pub fn take_bell(&mut self) -> bool {
        std::mem::take(&mut self.terminal.lock().unwrap().bell)
    }

    /// Takes the title the program sent, if it changed. Returns `true` if the
    /// name in the tab bar is now different.
    pub fn refresh_title(&mut self) -> bool {
        let title = match self.terminal.lock().unwrap().title.as_deref() {
            Some(title) if !title.trim().is_empty() => short_title(title),
            // No title, or an empty one: back to the shell's name.
            _ => self.shell_name.clone(),
        };
        if !self.command.running() {
            self.idle_title.clone_from(&title);
        }
        if title == self.title {
            return false;
        }
        self.title = title;
        true
    }

    /// Takes the shell's command marks that came since the last call. Returns
    /// `true` if the tab bar shows something else now.
    pub fn refresh_command(&mut self, on_screen: bool) -> bool {
        let marks = std::mem::take(&mut self.terminal.lock().unwrap().marks);
        let before = (self.command.busy(), self.command.done);
        for mark in marks {
            self.command.apply(mark, on_screen);
        }
        (self.command.busy(), self.command.done) != before
    }

    /// The shell's current folder, as it last said (see `shell_integration`).
    /// Until it says one (and a shell without integration never does): the
    /// folder it started in.
    pub fn cwd(&self) -> Option<PathBuf> {
        let reported = self.terminal.lock().unwrap().cwd.clone();
        reported
            .map(PathBuf::from)
            .or_else(|| self.started_in.clone())
    }

    /// The shell wrote something while the tab is not on screen: light the dot.
    /// Returns `true` if it just lit, so the tab bar needs a redraw.
    pub fn mark_activity(&mut self) -> bool {
        if self.activity || self.resized_at.elapsed() < RESIZE_ECHO {
            return false;
        }
        self.activity = true;
        true
    }

    /// Ends the shell. The tab itself goes away when the waiter thread reports it.
    pub fn kill(&mut self) {
        // On Windows portable-pty reports an error even when this works (it checks
        // the result the wrong way round), so the result says nothing: ignore it.
        let _ = self.killer.kill();
    }
}

impl Drop for Tab {
    /// A tab that goes away takes its shell with it, also when Kel closes.
    fn drop(&mut self) {
        self.kill();
    }
}

/// A title made to fit in a tab: a program's path becomes its name, the rest stays.
/// - `C:\WINDOWS\...\powershell.exe` → `powershell`
/// - `C:\WINDOWS\system32\cmd.exe - ping localhost` → `cmd - ping localhost`
/// - `Cargo.toml - Nvim` → as it is
fn short_title(title: &str) -> String {
    // The path ends at ".exe", in any case ("CMD.EXE"). Lowercase has the same
    // byte length for these letters, so a position in it is one in `title` too.
    match title.to_ascii_lowercase().find(".exe") {
        Some(end) => {
            let path = &title[..end];
            // The name is after the last '\' or '/'.
            let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
            format!("{name}{}", &title[end + 4..])
        }
        None => title.to_string(),
    }
}

/// Reads shell output on a background thread, feeds it to the parser,
/// then wakes the event loop so it can redraw.
fn spawn_reader(
    id: TabId,
    reader: Box<dyn Read + Send>,
    terminal: Arc<Mutex<Terminal>>,
    proxy: EventLoopProxy<UserEvent>,
) {
    pump(reader, terminal, move |replies| {
        // The writer belongs to the main thread, so the answers go there.
        // Err means the event loop has already shut down.
        if !replies.is_empty() && proxy.send_event(UserEvent::Reply(id, replies)).is_err() {
            return false;
        }
        proxy.send_event(UserEvent::PtyOutput(id)).is_ok()
    });
}

/// How many chunks of output can wait to be parsed. Past it, the program waits
/// to write, so `yes` doesn't fill the memory.
const WAITING_CHUNKS: usize = 256;

/// Output from `reader` into `terminal`, on two threads. A frame holds the
/// terminal's lock while it's drawn, and a tty gives a read little (a Mac: about
/// 1 KB). On one thread, a read would wait for the frame, so only one chunk
/// would get in per frame, and text would come out in pieces. So one thread only
/// reads, and the other takes all that came in the meantime at once.
///
/// `notify` is told after each batch, with the answers for the program; `false`
/// ends it all.
fn pump(
    mut reader: Box<dyn Read + Send>,
    terminal: Arc<Mutex<Terminal>>,
    mut notify: impl FnMut(Vec<u8>) -> bool + Send + 'static,
) {
    let (chunks, waiting) = sync_channel::<Vec<u8>>(WAITING_CHUNKS);
    thread::spawn(move || {
        let mut buf = [0u8; 4096];
        // `read` waits until the shell sends something, then gives `n` bytes.
        // 0 or an error: the PTY was closed, the tab is gone.
        while let Ok(n @ 1..) = reader.read(&mut buf) {
            if chunks.send(buf[..n].to_vec()).is_err() {
                return;
            }
        }
    });
    thread::spawn(move || {
        let mut parser = Parser::new();
        while let Ok(first) = waiting.recv() {
            let replies = {
                let mut terminal = terminal.lock().unwrap();
                parser.advance(&mut *terminal, &first);
                // What came while this one waited for the lock. Not more than
                // that: `yes` mustn't keep the lock from the frames.
                for chunk in waiting.try_iter().take(WAITING_CHUNKS) {
                    parser.advance(&mut *terminal, &chunk);
                }
                // Output from last time above the screen: less of it now.
                terminal.grid.settle();
                // Take the answers out, leaving the list empty for the next batch.
                std::mem::take(&mut terminal.replies)
            };
            if !notify(replies) {
                return;
            }
        }
    });
}

/// Waits on a background thread for the shell to end, then tells the event loop.
fn spawn_waiter(
    id: TabId,
    mut child: Box<dyn Child + Send + Sync>,
    proxy: EventLoopProxy<UserEvent>,
) {
    thread::spawn(move || {
        let _ = child.wait();
        let _ = proxy.send_event(UserEvent::PtyExited(id));
    });
}

/// Whether these keys leave the shell's line: Enter (`\r`) or Ctrl+C.
fn ends_the_line(bytes: &[u8]) -> bool {
    bytes.iter().any(|b| matches!(b, b'\r' | 0x03))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program's output, a piece a read.
    struct Pieces(Vec<&'static [u8]>);

    impl Read for Pieces {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let Some(piece) = self.0.pop() else {
                return Ok(0);
            };
            buf[..piece.len()].copy_from_slice(piece);
            Ok(piece.len())
        }
    }

    /// While a frame holds the lock, output keeps coming; when it lets go, all
    /// of it gets in at once, not a piece per frame.
    #[test]
    fn output_waits_for_a_frame_in_one_batch() {
        let terminal = Arc::new(Mutex::new(Terminal::new(2, 10)));
        let frame = terminal.lock().unwrap();
        let (told, batches) = std::sync::mpsc::channel();
        let pieces = Box::new(Pieces(vec![b"c", b"b", b"a"]));
        pump(pieces, terminal.clone(), move |_| told.send(()).is_ok());
        thread::sleep(Duration::from_millis(200)); // a slow frame
        drop(frame);
        batches.recv_timeout(Duration::from_secs(5)).unwrap();
        let terminal = terminal.lock().unwrap();
        let text: String = (0..3).map(|col| terminal.grid.cell(0, col).ch).collect();
        assert_eq!(text, "abc");
        assert!(batches.try_recv().is_err(), "more than one batch");
    }

    #[test]
    fn keys_that_end_the_line() {
        assert!(ends_the_line(b"\r"));
        assert!(ends_the_line(&[0x03]));
        assert!(!ends_the_line(b" --port 4000"));
        assert!(!ends_the_line(&[0x7f])); // Backspace: the line stays
    }

    #[test]
    fn command_ended_unseen() {
        let mut command = CommandState::default();
        command.apply(Mark::Started, false);
        command.apply(Mark::Ended(false), false);
        assert_eq!(command.done, Some(false));
        // A new command clears it.
        command.apply(Mark::Started, false);
        assert_eq!(command.done, None);
    }

    #[test]
    fn command_ended_on_screen_or_never_started() {
        let mut command = CommandState::default();
        command.apply(Mark::Ended(true), false); // the first prompt
        assert_eq!(command.done, None);
        command.apply(Mark::Started, true);
        command.apply(Mark::Ended(true), true); // seen as it happened
        assert_eq!(command.done, None);
    }

    #[test]
    fn busy_after_a_moment() {
        let mut command = CommandState::default();
        command.apply(Mark::Started, true);
        assert!(command.running());
        assert!(!command.busy());
        command.running_since = Some(Instant::now() - BUSY_DELAY);
        assert!(command.busy());
        command.apply(Mark::Ended(true), true);
        assert!(!command.running());
        assert!(!command.busy());
    }

    #[test]
    fn the_command_while_it_runs() {
        let mut command = CommandState::default();
        command.apply(Mark::Command("python app.py\n".into()), true);
        command.apply(Mark::Started, true);
        assert_eq!(command.line.as_deref(), Some("python app.py\n"));
        command.apply(Mark::Ended(true), true);
        assert_eq!(command.line, None);
    }

    #[test]
    fn the_last_commands() {
        let mut command = CommandState::default();
        let mut run = |line: &str, ok: bool| {
            command.apply(Mark::Command(line.into()), true);
            command.apply(Mark::Started, true);
            command.apply(Mark::Ended(ok), true);
        };
        run("git status\n", true);
        run("  cargo biuld  ", false);
        let recent: Vec<_> = command.recent.iter().cloned().collect();
        assert_eq!(
            recent,
            [
                ("git status".to_string(), Some(true)),
                ("cargo biuld".to_string(), Some(false))
            ]
        );
        // Enter on an empty line, a prompt drawn again: no command, and the
        // last one's end stays what it was.
        command.apply(Mark::Ended(true), true);
        command.apply(Mark::Started, true);
        command.apply(Mark::Ended(true), true);
        assert_eq!(command.recent.len(), 2);
        assert_eq!(command.recent[1].1, Some(false));
        // One that still runs: no end yet. And only the last few are kept.
        for n in 0..RECENT {
            command.apply(Mark::Command(format!("echo {n}")), true);
            command.apply(Mark::Started, true);
        }
        assert_eq!(command.recent.len(), RECENT);
        assert_eq!(command.recent[0].0, "echo 0");
        assert_eq!(command.recent[RECENT - 1], ("echo 4".to_string(), None));
    }

    #[test]
    fn short_titles() {
        let powershell = r"C:\WINDOWS\System32\WindowsPowerShell\v1.0\powershell.exe";
        assert_eq!(short_title(powershell), "powershell");
        assert_eq!(short_title("powershell.exe"), "powershell");
        assert_eq!(
            short_title(r"C:\Program Files\PowerShell\7\pwsh.exe"),
            "pwsh"
        );
        assert_eq!(
            short_title(r"C:\WINDOWS\system32\CMD.EXE - ping localhost"),
            "CMD - ping localhost"
        );
        assert_eq!(short_title("Cargo.toml - Nvim"), "Cargo.toml - Nvim");
    }
}
