//! Rows of tiles and the selected one, by id. No drawing here, so the control
//! rules can be tested without a window.

use tv_input::Action;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub tiles: Vec<String>,
}

/// Every row remembers its own selected tile. The selection is always valid:
/// moves stop at the edges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Browse {
    rows: Vec<Row>,
    row: usize,
    cols: Vec<usize>,
    /// Select this row when it arrives.
    wanted: Option<String>,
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
            wanted: None,
        }
    }

    /// Show other rows. Every selection stays on its tile while that exists,
    /// else at its place.
    pub fn set_rows(&mut self, rows: Vec<Row>) {
        let old = std::mem::replace(self, Self::new(rows));
        let same_row = |r: &Row| old.rows.iter().position(|o| o.id == r.id);
        for (row, col) in self.rows.iter().zip(&mut self.cols) {
            let Some(o) = same_row(row) else { continue };
            let tile = &old.rows[o].tiles[old.cols[o]];
            *col = row
                .tiles
                .iter()
                .position(|t| t == tile)
                .unwrap_or(old.cols[o])
                .min(row.tiles.len() - 1);
        }
        let id = &old.rows[old.row].id;
        self.row = self
            .rows
            .iter()
            .position(|r| r.id == *id)
            .unwrap_or(old.row)
            .min(self.rows.len() - 1);
        if let Some(id) = old.wanted {
            self.want_row(id);
        }
    }

    /// Select a row. False when it is not there.
    pub fn select_row(&mut self, id: &str) -> bool {
        let found = self.rows.iter().position(|r| r.id == id);
        self.row = found.unwrap_or(self.row);
        found.is_some()
    }

    /// Select a row now, or as soon as it arrives, unless the user moves.
    pub fn want_row(&mut self, id: String) {
        self.wanted = (!self.select_row(&id)).then_some(id);
    }

    pub fn wants_row(&self) -> bool {
        self.wanted.is_some()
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

    /// The ids of the selected row and tile.
    pub fn selected(&self) -> (&str, &str) {
        let row = &self.rows[self.row];
        (&row.id, &row.tiles[self.cols[self.row]])
    }

    pub fn handle(&mut self, action: Action) {
        self.wanted = None;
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

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;

    fn row(id: &str, tiles: &[&str]) -> Row {
        Row {
            id: id.into(),
            tiles: tiles.iter().map(|t| t.to_string()).collect(),
        }
    }

    #[test]
    fn rows_remember_their_tile() {
        let mut b = Browse::new(vec![row("1", &["a", "b", "c"]), row("2", &["d", "e"])]);
        for a in [Right, Right, Right, Down, Right, Up] {
            b.handle(a);
        }
        assert_eq!(b.selected(), ("1", "c"));
        b.handle(Down);
        assert_eq!(b.selected(), ("2", "e"));
    }

    #[test]
    fn empty_rows_cannot_be_selected() {
        let mut b = Browse::new(vec![row("1", &[]), row("2", &["a"]), row("3", &[])]);
        for a in [Down, Right, Up, Left] {
            b.handle(a);
            assert_eq!(b.selected(), ("2", "a"));
        }
    }

    #[test]
    fn new_rows_keep_the_selected_tile() {
        let mut b = Browse::new(vec![row("1", &["a", "b"]), row("2", &["c", "d", "e"])]);
        for a in [Down, Right, Right] {
            b.handle(a);
        }
        // A row and a tile came in before the selected one.
        b.set_rows(vec![row("0", &["x"]), row("2", &["b", "c", "d", "e"])]);
        assert_eq!(b.selected(), ("2", "e"));
        // The tile is gone, then the row.
        b.set_rows(vec![row("0", &["x"]), row("2", &["b"])]);
        assert_eq!(b.selected(), ("2", "b"));
        b.set_rows(vec![row("0", &["x"])]);
        assert_eq!(b.selected(), ("0", "x"));
    }
}
