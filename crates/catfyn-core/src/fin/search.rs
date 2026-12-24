//! The search page: what was asked for, and the focus in the results.

use super::{FinEffect, Row};
use crate::input::Action;
use crate::jellyfin::Item;
use crate::osk::Osk;
use crate::scan::Scan;

/// The search page. It stays while other tabs are open.
#[derive(Debug, Clone)]
pub struct Search {
    pub osk: Box<Osk>,
    /// What the server was asked for. Empty: nothing to look for yet.
    pub asked: String,
    /// One row for each kind of title. Older results stay until the next ones
    /// are here.
    pub results: Scan<Row>,
    /// What the results are for.
    shown: String,
    /// The results have focus, not the keyboard.
    pub in_results: bool,
    pub row: usize,
    pub cols: Vec<usize>,
}

/// Typing fewer letters than this finds too much.
const SEARCH_FROM: usize = 2;

impl Search {
    pub(super) fn new() -> Self {
        Self {
            osk: Box::new(Osk::new(false, "Search")),
            asked: String::new(),
            results: Scan::Idle,
            shown: String::new(),
            in_results: false,
            row: 0,
            cols: Vec::new(),
        }
    }

    /// Column with focus in a row of results.
    pub fn col(&self, row: usize) -> usize {
        self.cols.get(row).copied().unwrap_or(0)
    }

    pub fn focused_item(&self) -> Option<&Item> {
        let row = self.results.items().get(self.row)?;
        row.items
            .get(self.col(self.row))
            .filter(|_| self.in_results)
    }

    pub(super) fn are_shown(&self, text: &str) -> bool {
        self.shown == text && matches!(self.results, Scan::Done(_))
    }

    /// Look for what is typed, unless its results are here already.
    pub(super) fn ask(&mut self, typing: bool) -> Vec<FinEffect> {
        let text = self.osk.text().trim().to_string();
        if text.is_empty() || (typing && text.chars().count() < SEARCH_FROM) {
            self.asked.clear();
            self.results = Scan::Idle;
            return vec![];
        }
        if typing && self.asked == text {
            return vec![];
        }
        if self.are_shown(&text) && !self.results.items().is_empty() {
            self.in_results = true;
            return vec![];
        }
        self.asked = text.clone();
        if !matches!(self.results, Scan::Done(_)) {
            self.results = Scan::Busy;
        }
        vec![FinEffect::Search { text, typing }]
    }

    /// Move the focus in the results. False when the action is not a move.
    pub(super) fn step(&mut self, action: Action) -> bool {
        let rows = self.results.items();
        let last = rows
            .get(self.row)
            .map_or(0, |r| r.items.len().saturating_sub(1));
        let col = self.col(self.row);
        let col = match action {
            Action::Up if self.row == 0 => {
                self.in_results = false;
                return true;
            }
            Action::Up => {
                self.row -= 1;
                return true;
            }
            Action::Down => {
                self.row = (self.row + 1).min(rows.len().saturating_sub(1));
                return true;
            }
            Action::Left => col.saturating_sub(1),
            Action::Right => (col + 1).min(last),
            _ => return false,
        };
        self.cols.resize(rows.len(), 0);
        self.cols[self.row] = col;
        true
    }

    /// New results. The same ones again keep the focus on its poster.
    pub(super) fn show(&mut self, new: Vec<Row>) {
        self.in_results &= !new.is_empty();
        if !self.are_shown(&self.asked) {
            self.shown = self.asked.clone();
            self.row = 0;
            self.cols.clear();
            self.results = Scan::Done(new);
            return;
        }
        let old = self.results.items();
        let title = old.get(self.row).map(|r| &r.title);
        let row = new.iter().position(|r| Some(&r.title) == title);
        let cols = new
            .iter()
            .map(|r| {
                let Some(i) = old.iter().position(|o| o.title == r.title) else {
                    return 0;
                };
                let id = old[i].items.get(self.col(i)).map(|x| &x.id);
                let same = r.items.iter().position(|x| Some(&x.id) == id);
                same.unwrap_or(self.col(i))
                    .min(r.items.len().saturating_sub(1))
            })
            .collect();
        self.row = row.unwrap_or(0);
        self.cols = cols;
        self.results = Scan::Done(new);
    }
}
