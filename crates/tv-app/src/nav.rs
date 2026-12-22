//! Where the user is and what is selected. No drawing here, so the control
//! rules can be tested without a window.
//!
//! The selection is an index that is always valid: every screen has at least
//! one thing to select, and moves stop at the edges.

use tv_input::Action;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    YouTube,
    Jellyfin,
    Moonlight,
}

impl Section {
    pub const ALL: [Self; 3] = [Self::YouTube, Self::Jellyfin, Self::Moonlight];

    pub fn label(self) -> &'static str {
        match self {
            Self::YouTube => "YouTube",
            Self::Jellyfin => "Jellyfin",
            Self::Moonlight => "Moonlight",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tile {
    pub title: String,
    pub subtitle: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub title: String,
    pub tiles: Vec<Tile>,
}

/// Rows of tiles. Every row remembers its own selected tile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Browse {
    rows: Vec<Row>,
    row: usize,
    cols: Vec<usize>,
}

impl Browse {
    /// Rows without tiles are left out: there is nothing to select in them.
    /// At least one row must have a tile.
    pub fn new(mut rows: Vec<Row>) -> Self {
        rows.retain(|r| !r.tiles.is_empty());
        assert!(!rows.is_empty(), "a screen needs something to select");
        Self {
            cols: vec![0; rows.len()],
            row: 0,
            rows,
        }
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn row(&self) -> usize {
        self.row
    }

    pub fn col(&self, row: usize) -> usize {
        self.cols[row]
    }

    pub fn selected(&self) -> &Tile {
        &self.rows[self.row].tiles[self.cols[self.row]]
    }

    fn handle(&mut self, action: Action) {
        let col = &mut self.cols[self.row];
        match action {
            Action::Left => *col = col.saturating_sub(1),
            Action::Right => *col = (*col + 1).min(self.rows[self.row].tiles.len() - 1),
            Action::Up => self.row = self.row.saturating_sub(1),
            Action::Down => self.row = (self.row + 1).min(self.rows.len() - 1),
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Home,
    Section,
    /// The page of the tile selected in the section.
    Item,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nav {
    screen: Screen,
    /// The selected home tile. It is also the section that is open.
    section: usize,
    browse: [Browse; 3],
}

impl Nav {
    pub fn new(rows: impl Fn(Section) -> Vec<Row>) -> Self {
        Self {
            screen: Screen::Home,
            section: 0,
            browse: Section::ALL.map(|s| Browse::new(rows(s))),
        }
    }

    pub fn screen(&self) -> Screen {
        self.screen
    }

    pub fn section(&self) -> Section {
        Section::ALL[self.section]
    }

    pub fn section_index(&self) -> usize {
        self.section
    }

    pub fn browse(&self) -> &Browse {
        &self.browse[self.section]
    }

    pub fn handle(&mut self, action: Action) {
        // A long press has no meaning of its own yet, so it is a plain OK.
        let ok = matches!(action, Action::Ok | Action::OkLong);
        if action == Action::Home {
            self.screen = Screen::Home;
            return;
        }
        match self.screen {
            Screen::Home => match action {
                Action::Left => self.section = self.section.saturating_sub(1),
                Action::Right => self.section = (self.section + 1).min(Section::ALL.len() - 1),
                _ if ok => self.screen = Screen::Section,
                _ => {}
            },
            Screen::Section => match action {
                Action::Back => self.screen = Screen::Home,
                _ if ok => self.screen = Screen::Item,
                _ => self.browse[self.section].handle(action),
            },
            // The only button on this page is Back.
            Screen::Item => {
                if ok || action == Action::Back {
                    self.screen = Screen::Section;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;

    fn nav() -> Nav {
        Nav::new(crate::sample::rows)
    }

    fn run(nav: &mut Nav, actions: &[Action]) {
        for a in actions {
            nav.handle(*a);
        }
    }

    #[test]
    fn home_moves_one_tile_per_step_and_stops_at_the_edges() {
        let mut n = nav();
        let mut seen = vec![n.section()];
        for a in [Left, Right, Right, Right, Left, Up, Down] {
            n.handle(a);
            seen.push(n.section());
        }
        use Section::*;
        assert_eq!(
            seen,
            [
                YouTube, YouTube, Jellyfin, Moonlight, Moonlight, Jellyfin, Jellyfin, Jellyfin
            ]
        );
    }

    #[test]
    fn back_returns_to_the_exact_tile() {
        let mut n = nav();
        run(&mut n, &[Right, Ok, Down, Down, Right, Right, Right]);
        let before = n.clone();
        run(&mut n, &[Ok]);
        assert_eq!(n.screen(), Screen::Item);
        run(&mut n, &[Back]);
        assert_eq!(n, before);
        run(&mut n, &[Back]);
        assert_eq!((n.screen(), n.section()), (Screen::Home, Section::Jellyfin));
        // Opening the section again also finds the same tile.
        run(&mut n, &[Ok]);
        assert_eq!(n, before);
    }

    #[test]
    fn home_works_from_every_screen_and_keeps_the_tile() {
        for path in [&[][..], &[Ok], &[Ok, Ok]] {
            let mut n = nav();
            run(&mut n, &[Right, Right]);
            run(&mut n, path);
            run(&mut n, &[Home]);
            assert_eq!(
                (n.screen(), n.section()),
                (Screen::Home, Section::Moonlight)
            );
        }
    }

    #[test]
    fn back_on_home_changes_nothing() {
        let mut n = nav();
        run(&mut n, &[Right]);
        let before = n.clone();
        run(&mut n, &[Back, Home]);
        assert_eq!(n, before);
    }

    #[test]
    fn rows_remember_their_tile() {
        let mut n = nav();
        run(&mut n, &[Ok, Right, Right, Down, Right, Up]);
        assert_eq!((n.browse().row(), n.browse().col(0)), (0, 2));
        run(&mut n, &[Down]);
        assert_eq!((n.browse().row(), n.browse().col(1)), (1, 1));
    }

    #[test]
    fn empty_rows_cannot_be_selected() {
        let tile = Tile {
            title: "a".into(),
            subtitle: String::new(),
        };
        let row = |tiles: Vec<Tile>| Row {
            title: String::new(),
            tiles,
        };
        let mut b = Browse::new(vec![row(vec![]), row(vec![tile.clone()]), row(vec![])]);
        for a in [Down, Right, Up, Left] {
            b.handle(a);
            assert_eq!(b.selected(), &tile);
        }
    }

    #[test]
    fn something_is_always_selected() {
        // A long, fixed, random-looking walk over every action.
        let all = [Up, Down, Left, Right, Ok, OkLong, Back, Home];
        let mut n = nav();
        let mut seed = 1_u32;
        for _ in 0..200_000 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            // Mostly arrows, so that the walk reaches the far tiles.
            let pick = (seed >> 24) as usize;
            let action = if pick < 200 {
                all[pick % 4]
            } else {
                all[pick % 8]
            };
            n.handle(action);
            let b = n.browse();
            assert!(b.row() < b.rows().len());
            assert!(!b.selected().title.is_empty());
        }
    }
}
