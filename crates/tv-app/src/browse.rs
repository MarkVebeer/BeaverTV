//! Rows of tiles and the selected one. No drawing here, so the control rules
//! can be tested without a window.

use tv_input::Action;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub title: String,
    pub tiles: Vec<String>,
}

/// Every row remembers its own selected tile. The selection is always valid:
/// moves stop at the edges.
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

    pub fn selected(&self) -> &str {
        &self.rows[self.row].tiles[self.cols[self.row]]
    }

    pub fn handle(&mut self, action: Action) {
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

    fn row(tiles: &[&str]) -> Row {
        Row {
            title: String::new(),
            tiles: tiles.iter().map(|t| t.to_string()).collect(),
        }
    }

    #[test]
    fn rows_remember_their_tile() {
        let mut b = Browse::new(vec![row(&["a", "b", "c"]), row(&["d", "e"])]);
        for a in [Right, Right, Right, Down, Right, Up] {
            b.handle(a);
        }
        assert_eq!(b.selected(), "c");
        b.handle(Down);
        assert_eq!(b.selected(), "e");
    }

    #[test]
    fn empty_rows_cannot_be_selected() {
        let mut b = Browse::new(vec![row(&[]), row(&["a"]), row(&[])]);
        for a in [Down, Right, Up, Left] {
            b.handle(a);
            assert_eq!(b.selected(), "a");
        }
    }
}
