//! The sidebar (the sidebar button at the tab bar's start, or Ctrl+Shift+B): a panel over the
//! left of the window, the rest dimmed. First `home`, Kel without a project; then
//! the projects, each with its color; last "Save the tabs as a project".
//!
//! ```text
//! ┌────────────────────────┐
//! │ kel▌                   │  ← the logo: its cursor the project's color, blinking
//! │ ○ home                 │
//! │ PROJECTS               │
//! │ ● kel             here │  ← chosen: lit
//! │ ● web      …\code\web  │
//! │ ────────────────────── │
//! │ + Save the tabs as a…  │
//! │                        │
//! │ Ctrl+Shift+B  Esc      │
//! └────────────────────────┘
//! ```
//!
//! Only its state and where its rows are live here: `App` sends the keys and the
//! clicks, `renderer` draws it. Both place the rows with `row_rect`, so a click
//! lands on the row that's drawn there.
//!
//! More projects than fit: the list scrolls (the wheel, or the chosen row
//! going past an end), `home` above it and "Save" below it stay put.
//!
//! Groups: a project can be in one (its card, F2), and the list shows each
//! group's name over its projects, the ones in none first, under "PROJECTS":
//!
//! ```text
//! │ PROJECTS               │  ← the title: the group of the first line shown
//! │ ● myVPS                │
//! │ MAJOR                  │  ← a line of its own, as high as a project's
//! │ ● kel             here │
//! │ ● pare                 │
//! │ MINOR                  │
//! │ ● discordLLM           │
//! ```
//!
//! Alt+↑↓ or a drag past a group's name takes a project into the group there.

use crate::keys::Action;
use crate::layout::{Rect, scaled};

/// Where `home` is, from the panel's top; where the projects start (their title
/// above them); a row's height; the room before "Save" (a line goes there); the
/// bottom, under the list, for the keys' hint. Pixels at 100%.
const HOME_TOP: usize = 64;
const LIST_TOP: usize = 132;
const ROW_HEIGHT: usize = 32;
const SAVE_GAP: usize = 16;
const FOOTER: usize = 48;
/// A title ("PROJECTS", a group's name) is this far above the row under it.
const TITLE_ABOVE: usize = 24;

/// What's going on in a project (or home) open in the window: `App` knows, and
/// tells the sidebar each time it's drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Live {
    /// Its tabs are in this window, on screen or out of sight.
    pub open: bool,
    /// A command runs in one of its tabs (nvim, `npm run dev`).
    pub busy: bool,
    /// One of its tabs has new output, not seen yet.
    pub activity: bool,
}

/// One project in the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    /// Its `color`, for its dot. `None`: a gray dot.
    pub color: Option<u32>,
    /// At the row's right end: where it is, or "here".
    pub hint: String,
    /// It's the project on screen.
    pub current: bool,
    pub live: Live,
    /// Its group (its card's "Group"): `None`, in none.
    pub group: Option<String>,
}

/// A line of the project list: a group's name over its projects, or a project
/// (its place among them).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Line<'a> {
    Group(&'a str),
    Project(usize),
}

/// What a row of the sidebar is.
#[derive(Debug, PartialEq)]
pub enum Row<'a> {
    /// Kel without a project. `here`: it is on screen.
    Home {
        here: bool,
        live: Live,
    },
    Project(&'a Entry),
    /// "Save the tabs as a project".
    Save,
}

pub struct Sidebar {
    projects: Vec<Entry>,
    /// What's going on at home.
    home: Live,
    /// The chosen row: 0 is `home`, then the projects, then "Save".
    selected: usize,
    /// The first project shown, when they don't all fit.
    scroll: usize,
    /// How many projects fit in the panel, as it was last drawn (see `fit`).
    room: usize,
}

impl Sidebar {
    /// The sidebar with these projects. This window's row is chosen: its
    /// project's, or `home` without one.
    pub fn new(projects: Vec<Entry>) -> Sidebar {
        let selected = projects.iter().position(|p| p.current).map_or(0, |i| i + 1);
        Sidebar {
            projects,
            home: Live::default(),
            selected,
            scroll: 0,
            room: usize::MAX, // all, until it's drawn
        }
    }

    /// Fits the list into `panel`, before each draw: how many projects fit,
    /// and the chosen one in view, the list scrolled if it went past an end.
    pub fn fit(&mut self, panel: Rect, scale: f32) {
        let s = |n: usize| scaled(n, scale);
        let top = panel.y + s(LIST_TOP);
        // Under the projects: the gap and "Save", then the footer.
        let bottom = footer_y(panel, scale).saturating_sub(s(SAVE_GAP) + s(ROW_HEIGHT));
        self.room = (bottom.saturating_sub(top) / s(ROW_HEIGHT).max(1)).max(1);
        let room = self.room.min(self.lines().len());
        if let Some(i) = self
            .selected
            .checked_sub(1)
            .filter(|&i| i < self.projects.len())
        {
            let line = self.line_of(i);
            if line < self.scroll {
                self.scroll = line;
            } else if line >= self.scroll + room {
                self.scroll = line + 1 - room;
            }
        }
        self.scroll = self.scroll.min(self.lines().len() - room);
        self.past_group(1);
    }

    /// The list's lines: each group's name before its projects. Not the first
    /// group's: the title over the list says it (`title`).
    pub fn lines(&self) -> Vec<Line<'_>> {
        let mut lines = Vec::with_capacity(self.projects.len());
        for (i, project) in self.projects.iter().enumerate() {
            let group = project.group.as_deref();
            if i > 0
                && group != self.projects[i - 1].group.as_deref()
                && let Some(group) = group
            {
                lines.push(Line::Group(group));
            }
            lines.push(Line::Project(i));
        }
        lines
    }

    /// The line of the project at place `i`.
    fn line_of(&self, i: usize) -> usize {
        let lines = self.lines();
        lines
            .iter()
            .position(|&line| line == Line::Project(i))
            .unwrap_or(0)
    }

    /// The title over the list: the group of its first line shown, as the
    /// sidebar's titles are, in capitals; "PROJECTS" for those in none.
    pub fn title(&self) -> String {
        let first = match self.lines().get(self.scroll) {
            Some(&Line::Project(i)) => self.projects[i].group.as_deref(),
            _ => None,
        };
        first.map_or("PROJECTS".to_string(), str::to_uppercase)
    }

    /// The list scrolled to a group's name: one more line, `step` the way it
    /// went, so the first line shown is a project (the title says its group).
    fn past_group(&mut self, step: isize) {
        let lines = self.lines();
        if let Some(Line::Group(_)) = lines.get(self.scroll) {
            self.scroll = self.scroll.saturating_add_signed(step.signum());
        }
    }

    /// How many lines are shown: all from the first one shown, or as many as fit.
    fn shown(&self) -> usize {
        let lines = self.lines().len();
        self.room.min(lines.saturating_sub(self.scroll))
    }

    /// Scrolls the list by `step` lines (- up, + down), as far as it goes.
    /// Returns `false` if it didn't move.
    pub fn scroll_by(&mut self, step: isize) -> bool {
        let lines = self.lines().len();
        let max = lines - self.room.min(lines);
        let before = self.scroll;
        self.scroll = self.scroll.saturating_add_signed(step).min(max);
        self.past_group(step);
        self.scroll != before
    }

    /// How many lines are out of view: above the list, and below it.
    pub fn hidden(&self) -> (usize, usize) {
        let below = self.lines().len() - self.scroll - self.shown();
        (self.scroll, below)
    }

    /// Where each group's name shown is, and the name.
    pub fn group_rects(&self, panel: Rect, scale: f32) -> Vec<(Rect, &str)> {
        let s = |n: usize| scaled(n, scale);
        let lines = self.lines();
        let shown = self.shown();
        let at = |place: usize| rect_at(panel, scale, s(LIST_TOP) + place * s(ROW_HEIGHT));
        (0..shown)
            .filter_map(|place| match lines[self.scroll + place] {
                Line::Group(name) => Some((at(place), name)),
                Line::Project(_) => None,
            })
            .filter(|(r, _)| fits(panel, scale, *r))
            .collect()
    }

    /// Where row `row` is in the sidebar `panel`, if it's shown. e.g. at 100%,
    /// a panel from y = 8: `home` at 8 + 64; the projects at 8 + 132, 8 + 164…;
    /// with 2 of them, "Save" at 8 + 132 + 64 + 16. Scrolled by 3, the 4th
    /// project is the one at 8 + 132.
    pub fn row_rect(&self, panel: Rect, scale: f32, row: usize) -> Option<Rect> {
        let s = |n: usize| scaled(n, scale);
        let shown = self.shown();
        let y = match row {
            0 => s(HOME_TOP),
            _ if row <= self.projects.len() => {
                let line = self.line_of(row - 1);
                let place = line.checked_sub(self.scroll).filter(|&p| p < shown)?;
                s(LIST_TOP) + place * s(ROW_HEIGHT)
            }
            _ => s(LIST_TOP) + shown.max(1) * s(ROW_HEIGHT) + s(SAVE_GAP),
        };
        let r = rect_at(panel, scale, y);
        fits(panel, scale, r).then_some(r)
    }

    /// Where the shown lines are: from the first one's top to the last one's
    /// bottom.
    pub fn list_rect(&self, panel: Rect, scale: f32) -> Rect {
        let s = |n: usize| scaled(n, scale);
        Rect {
            h: self.shown() * s(ROW_HEIGHT),
            ..rect_at(panel, scale, s(LIST_TOP))
        }
    }

    /// What's going on in each project and at home now: `live(Some(name))` for a
    /// project, `live(None)` for home.
    pub fn update_live(&mut self, live: impl Fn(Option<&str>) -> Live) {
        self.home = live(None);
        for project in &mut self.projects {
            project.live = live(Some(&project.name));
        }
    }

    pub fn projects(&self) -> &[Entry] {
        &self.projects
    }

    /// The rows: `home`, every project, "Save".
    pub fn rows(&self) -> usize {
        self.projects.len() + 2
    }

    /// What row `row` is.
    pub fn row(&self, row: usize) -> Row<'_> {
        match row {
            0 => Row::Home {
                here: !self.projects.iter().any(|p| p.current),
                live: self.home,
            },
            _ => match self.projects.get(row - 1) {
                Some(project) => Row::Project(project),
                None => Row::Save,
            },
        }
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    /// The row under the mouse becomes the chosen one.
    pub fn select(&mut self, row: usize) {
        if row < self.rows() {
            self.selected = row;
        }
    }

    /// Up (-1) or down (1). Past the last row it goes round to the first.
    pub fn move_selection(&mut self, step: isize) {
        let n = self.rows() as isize;
        self.selected = (self.selected as isize + step).rem_euclid(n) as usize;
    }

    /// What Enter (or a click) on the chosen row does: go home, open that
    /// project, or for "Save", the palette, where the new project's name is typed.
    pub fn chosen(&self) -> Action {
        match self.row(self.selected) {
            Row::Home { .. } => Action::OpenHome,
            Row::Project(project) => Action::OpenProject(project.name.clone()),
            Row::Save => Action::Palette,
        }
    }

    /// The projects' names and groups, in the order shown: what `order.txt` keeps.
    pub fn order(&self) -> Vec<(String, Option<String>)> {
        let projects = self.projects.iter();
        projects
            .map(|p| (p.name.clone(), p.group.clone()))
            .collect()
    }

    /// Moves the project at place `from` to place `to` (places among the
    /// projects, not rows), into `group`; the ones between shift by one. The
    /// moved one stays chosen if it was. Returns `false` if nothing changed.
    fn move_project(&mut self, from: usize, to: usize, group: Option<String>) -> bool {
        let n = self.projects.len();
        if from >= n || to >= n || (from == to && self.projects[from].group == group) {
            return false;
        }
        let mut project = self.projects.remove(from);
        project.group = group;
        self.projects.insert(to, project);
        if self.selected == from + 1 {
            self.selected = to + 1;
        }
        true
    }

    /// Alt+↑ (-1) or Alt+↓ (1): the project at place `from` one line up or down.
    /// Within its group it changes places with the next one; at the group's
    /// edge it goes past the group's name, into the group there, in the same
    /// place. Up from the first one in a group, with none above: in no group.
    pub fn shift(&mut self, from: usize, step: isize) -> bool {
        let Some(project) = self.projects.get(from) else {
            return false;
        };
        let group = project.group.clone();
        let to = from as isize + step.signum();
        match usize::try_from(to)
            .ok()
            .and_then(|to| self.projects.get(to))
        {
            Some(next) if next.group == group => self.move_project(from, to as usize, group),
            Some(next) => {
                let group = next.group.clone();
                self.move_project(from, from, group)
            }
            None if to < 0 && group.is_some() => self.move_project(from, from, None),
            None => false,
        }
    }

    /// The chosen project, dragged to `y`: to the place of the one there, in its
    /// group. Over a group's name it goes past it: into that group, first,
    /// coming from above; into the one before it, last, from below. Past an end
    /// of the list, one line past it: the list then scrolls to follow (see
    /// `fit`), or the first or the last. Returns `false` if nothing changed.
    pub fn drag_to(&mut self, panel: Rect, scale: f32, y: usize) -> bool {
        let Some(from) = self.selected.checked_sub(1) else {
            return false;
        };
        let lines = self.lines();
        let first = (panel.y + scaled(LIST_TOP, scale)) as isize;
        let row_h = scaled(ROW_HEIGHT, scale).max(1) as isize;
        let place = (y as isize - first).div_euclid(row_h);
        // Past an end: one step, not as far as the mouse went.
        let line = place.clamp(-1, self.shown() as isize) + self.scroll as isize;
        let line = line.clamp(0, lines.len() as isize - 1) as usize;
        let (to, group) = match lines[line] {
            Line::Project(i) => (i, self.projects[i].group.clone()),
            Line::Group(name) => {
                // The group's first project is on the line after its name.
                let first = match lines.get(line + 1) {
                    Some(&Line::Project(i)) => i,
                    _ => return false,
                };
                if from < first {
                    (first - 1, Some(name.to_string()))
                } else {
                    (first, self.projects[first - 1].group.clone())
                }
            }
        };
        self.move_project(from, to, group)
    }

    /// The row at (x, y) in the window, if one is shown there.
    pub fn row_at(&self, panel: Rect, scale: f32, x: usize, y: usize) -> Option<usize> {
        (0..self.rows()).find(|&row| {
            self.row_rect(panel, scale, row)
                .is_some_and(|r| r.contains(x, y))
        })
    }
}

/// A row's place at `y` from the panel's top. With no projects, the first one's
/// place holds "no projects yet".
pub fn rect_at(panel: Rect, scale: f32, y: usize) -> Rect {
    let s = |n: usize| scaled(n, scale);
    Rect {
        x: panel.x + s(8),
        y: panel.y + y,
        w: panel.w.saturating_sub(s(16)),
        h: s(ROW_HEIGHT),
    }
}

/// Where "no projects yet" goes: the first project's place.
pub fn empty_rect(panel: Rect, scale: f32) -> Rect {
    rect_at(panel, scale, scaled(LIST_TOP, scale))
}

/// Where the projects' title ("PROJECTS", or the first group's name) goes:
/// just above them.
pub fn title_y(panel: Rect, scale: f32) -> usize {
    panel.y + scaled(LIST_TOP - TITLE_ABOVE, scale)
}

/// Where a group's name goes in its line `r`: as far above the row under it as
/// the title is.
pub fn group_title_y(r: Rect, scale: f32) -> usize {
    (r.y + r.h).saturating_sub(scaled(TITLE_ABOVE, scale))
}

/// Whether the row `r` fits above the footer: in a very short window not even
/// one project and "Save" do.
fn fits(panel: Rect, scale: f32, r: Rect) -> bool {
    r.y + r.h + scaled(FOOTER, scale) <= panel.y + panel.h
}

/// Where the keys' hint goes: the footer's top.
pub fn footer_y(panel: Rect, scale: f32) -> usize {
    (panel.y + panel.h).saturating_sub(scaled(FOOTER, scale))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, current: bool) -> Entry {
        Entry {
            name: name.into(),
            color: None,
            hint: String::new(),
            current,
            live: Live::default(),
            group: None,
        }
    }

    #[test]
    fn this_window_s_row_is_chosen_first() {
        let sidebar = Sidebar::new(vec![entry("api", false), entry("kel", true)]);
        assert_eq!(sidebar.selected(), 2);
        assert_eq!(sidebar.chosen(), Action::OpenProject("kel".into()));
        let home = |here| Row::Home {
            here,
            live: Live::default(),
        };
        assert_eq!(sidebar.row(0), home(false));
        // No project here: home.
        let sidebar = Sidebar::new(vec![entry("api", false)]);
        assert_eq!(sidebar.row(0), home(true));
        assert_eq!(sidebar.chosen(), Action::OpenHome);
    }

    #[test]
    fn home_first_save_last() {
        let mut sidebar = Sidebar::new(vec![entry("api", false), entry("kel", false)]);
        assert_eq!(sidebar.rows(), 4);
        assert_eq!(sidebar.row(3), Row::Save);
        sidebar.move_selection(-1); // up from home: "Save"
        assert_eq!(sidebar.chosen(), Action::Palette);
        sidebar.move_selection(1); // and round to home
        assert_eq!(sidebar.chosen(), Action::OpenHome);
        sidebar.move_selection(1);
        assert_eq!(sidebar.chosen(), Action::OpenProject("api".into()));
        // No projects at all: home and "Save".
        let sidebar = Sidebar::new(Vec::new());
        assert_eq!((sidebar.rows(), sidebar.row(1)), (2, Row::Save));
    }

    #[test]
    fn what_s_going_on() {
        let mut sidebar = Sidebar::new(vec![entry("api", false), entry("kel", true)]);
        let busy = Live {
            open: true,
            busy: true,
            activity: false,
        };
        // kel runs something; api isn't open; home is, quiet.
        sidebar.update_live(|name| match name {
            Some("kel") => busy,
            Some(_) => Live::default(),
            None => Live {
                open: true,
                ..Live::default()
            },
        });
        assert_eq!(sidebar.projects()[1].live, busy);
        assert_eq!(sidebar.projects()[0].live, Live::default());
        let Row::Home { live, .. } = sidebar.row(0) else {
            panic!("home is first");
        };
        assert!(live.open && !live.busy);
    }

    /// The names in the order shown, each with its group after a `/`.
    fn names(sidebar: &Sidebar) -> Vec<String> {
        let order = sidebar.order().into_iter();
        order
            .map(|(name, group)| match group {
                Some(group) => format!("{group}/{name}"),
                None => name,
            })
            .collect()
    }

    fn in_group(name: &str, group: &str) -> Entry {
        Entry {
            group: Some(group.into()),
            ..entry(name, false)
        }
    }

    const PANEL: Rect = Rect {
        x: 8,
        y: 8,
        w: 280,
        h: 600,
    };

    #[test]
    fn moving_a_project() {
        let names_ = ["api", "kel", "notes", "web"];
        let mut sidebar = Sidebar::new(names_.iter().map(|n| entry(n, false)).collect());
        sidebar.select(4); // web (row 0 is home)
        for _ in 0..3 {
            assert!(sidebar.shift(sidebar.selected() - 1, -1));
        }
        assert_eq!(names(&sidebar), ["web", "api", "kel", "notes"]);
        assert_eq!(sidebar.selected(), 1); // web, still chosen
        assert!(!sidebar.shift(0, -1)); // the first, in no group: stays
        assert!(!sidebar.shift(3, 1)); // the last
        // Dragged to y: projects from 8 + 132, 32 high.
        assert!(sidebar.drag_to(PANEL, 1.0, 212)); // the 3rd place
        assert_eq!(names(&sidebar), ["api", "kel", "web", "notes"]);
        assert_eq!(sidebar.selected(), 3);
        assert!(sidebar.drag_to(PANEL, 1.0, 62)); // above: the first
        assert_eq!(names(&sidebar), ["web", "api", "kel", "notes"]);
        assert!(!sidebar.drag_to(PANEL, 1.0, 142)); // there already
        assert!(sidebar.drag_to(PANEL, 1.0, 512)); // below: the last
        assert_eq!(names(&sidebar), ["api", "kel", "notes", "web"]);
    }

    #[test]
    fn projects_in_groups() {
        let mut sidebar = Sidebar::new(vec![
            entry("vps", false),
            in_group("kel", "major"),
            in_group("pare", "major"),
            in_group("bot", "minor"),
        ]);
        // The first group is the title's; the others, lines of their own.
        assert_eq!(sidebar.title(), "PROJECTS");
        let lines = sidebar.lines();
        assert_eq!(
            lines,
            [
                Line::Project(0),
                Line::Group("major"),
                Line::Project(1),
                Line::Project(2),
                Line::Group("minor"),
                Line::Project(3),
            ]
        );
        // Rows under the names: vps at 140, MAJOR at 172, kel at 204, pare 236,
        // MINOR 268, bot 300; "Save" after a gap, at 348.
        let y = |row| sidebar.row_rect(PANEL, 1.0, row).unwrap().y;
        assert_eq!([y(1), y(2), y(3), y(4), y(5)], [140, 204, 236, 300, 348]);
        let groups = sidebar.group_rects(PANEL, 1.0);
        let at: Vec<_> = groups.iter().map(|(r, name)| (r.y, *name)).collect();
        assert_eq!(at, [(172, "major"), (268, "minor")]);
        assert_eq!(group_title_y(groups[0].0, 1.0), 172 + 32 - 24);
        assert_eq!(sidebar.row_at(PANEL, 1.0, 50, 180), None); // a group's name

        // Alt+↑↓ past a group's name: into the group there, in the same place.
        sidebar.select(2); // kel
        assert!(sidebar.shift(1, -1));
        assert_eq!(names(&sidebar), ["vps", "kel", "major/pare", "minor/bot"]);
        assert!(sidebar.shift(1, 1)); // back
        assert!(sidebar.shift(2, 1)); // pare, into minor: first in it
        assert_eq!(
            names(&sidebar),
            ["vps", "major/kel", "minor/pare", "minor/bot"]
        );
        assert!(sidebar.shift(2, 1)); // and past bot
        assert_eq!(
            names(&sidebar),
            ["vps", "major/kel", "minor/bot", "minor/pare"]
        );
        assert!(!sidebar.shift(3, 1)); // the last
        // The first, in a group: up, in none. In none already: it stays.
        let mut grouped = Sidebar::new(vec![in_group("kel", "major"), entry("x", false)]);
        assert_eq!(grouped.title(), "MAJOR");
        assert!(grouped.shift(0, -1));
        assert_eq!(names(&grouped), ["kel", "x"]);
        assert!(!grouped.shift(0, -1));

        // Dragged onto a group's name: past it, the way it came.
        let mut sidebar = Sidebar::new(vec![
            entry("vps", false),
            in_group("kel", "major"),
            in_group("bot", "minor"),
        ]);
        // vps at 140, MAJOR 172, kel 204, MINOR 236, bot 268.
        sidebar.select(1); // vps, from above: first in major
        assert!(sidebar.drag_to(PANEL, 1.0, 180));
        assert_eq!(names(&sidebar), ["major/vps", "major/kel", "minor/bot"]);
        // Now the title says MAJOR; kel at 172, MINOR 204, bot 236.
        sidebar.select(3); // bot, from below onto MINOR: last in major
        assert!(sidebar.drag_to(PANEL, 1.0, 210));
        assert_eq!(names(&sidebar), ["major/vps", "major/kel", "major/bot"]);
    }

    #[test]
    fn clicks_land_on_rows() {
        let sidebar = Sidebar::new(vec![entry("api", false), entry("kel", false)]);
        let panel = Rect {
            x: 8,
            y: 8,
            w: 280,
            h: 600,
        };
        // home at 72..104; projects at 140..172 and 172..204; the gap; "Save"
        // at 220..252.
        let at = |y| sidebar.row_at(panel, 1.0, 50, y);
        assert_eq!(at(82), Some(0));
        assert_eq!(at(142), Some(1));
        assert_eq!(at(182), Some(2));
        assert_eq!(at(212), None); // the gap
        assert_eq!(at(232), Some(3));
        assert_eq!(at(42), None); // the logo
        assert_eq!(at(122), None); // the projects' title
        // A short panel: "Save" doesn't fit above the footer, it isn't there.
        let short = Rect { h: 242, ..panel };
        assert_eq!(sidebar.row_at(short, 1.0, 50, 232), None);
    }

    #[test]
    fn more_projects_than_fit_scroll() {
        let names: Vec<String> = (0..10).map(|i| format!("p{i}")).collect();
        let mut sidebar = Sidebar::new(names.iter().map(|n| entry(n, false)).collect());
        // 400 high from 8: the footer at 360; under the projects "Save" and its
        // gap, so they end by 312: from 140, 5 rows of 32 (140..300).
        let panel = Rect {
            x: 8,
            y: 8,
            w: 280,
            h: 400,
        };
        sidebar.fit(panel, 1.0);
        assert_eq!(sidebar.hidden(), (0, 5));
        let at = |sidebar: &Sidebar, y| sidebar.row_at(panel, 1.0, 50, y);
        assert_eq!(at(&sidebar, 142), Some(1)); // p0
        assert_eq!(at(&sidebar, 300 + 16 + 4), Some(11)); // "Save", under the 5
        // The wheel: 3 down shows p3..p7, p3 at the top.
        assert!(sidebar.scroll_by(3));
        assert_eq!(sidebar.hidden(), (3, 2));
        assert_eq!(at(&sidebar, 142), Some(4));
        assert!(sidebar.row_rect(panel, 1.0, 1).is_none()); // p0: out of view
        assert!(sidebar.scroll_by(-9)); // as far as it goes
        assert_eq!(sidebar.hidden(), (0, 5));
        assert!(!sidebar.scroll_by(-1)); // the top already
        // The keys: up from home goes round to "Save", up again to p9, which
        // comes into view.
        sidebar.select(0);
        sidebar.move_selection(-2);
        sidebar.fit(panel, 1.0);
        assert_eq!(sidebar.hidden(), (5, 0));
        assert_eq!(at(&sidebar, 142 + 4 * 32), Some(10)); // p9, the last shown
        // p9 dragged above the list (p5..p9 shown): to the place just above
        // it, p4's; the list follows.
        sidebar.select(10);
        assert!(sidebar.drag_to(panel, 1.0, 20));
        assert_eq!(sidebar.selected(), 5);
        assert!(sidebar.drag_to(panel, 1.0, 700)); // below: the last again
        assert_eq!(sidebar.selected(), 10);
    }
}
