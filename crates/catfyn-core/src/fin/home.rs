//! The rows of the home page.

use crate::jellyfin::Item;

/// A row on the Browse screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub title: String,
    pub items: Vec<Item>,
    /// Library tiles (wide, text) instead of posters.
    pub libraries: bool,
}

impl Row {
    /// Continue watching and Next up: landscape stills, and OK plays.
    pub fn continues(&self) -> bool {
        self.title == CONTINUE || self.title == NEXT_UP
    }
}

pub(super) const CONTINUE: &str = "Continue watching";
const NEXT_UP: &str = "Next up";

/// Everything the Browse screen shows, loaded in one go.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HomeData {
    pub resume: Vec<Item>,
    pub next_up: Vec<Item>,
    pub libraries: Vec<Item>,
    /// Latest items per library (same order as `libraries`).
    pub latest: Vec<(String, Vec<Item>)>,
}

fn same_series(a: &Item, b: &Item) -> bool {
    !a.series_id.is_empty() && a.series_id == b.series_id
}

/// Continue watching lists each series once (its most recently played
/// episode, which the server lists first); half-watched movies all stay
/// ("same series, multiple half-played episodes all show up").
pub fn one_per_series(items: &[Item]) -> Vec<Item> {
    let mut v: Vec<Item> = Vec::new();
    for i in items {
        if !v.iter().any(|x| same_series(x, i)) {
            v.push(i.clone());
        }
    }
    v
}

impl HomeData {
    /// What is part way through. A switch on an item's page also ends that,
    /// before the server's new list is here.
    fn half_watched(&self) -> Vec<Item> {
        let begun = |i: &&Item| i.position > 0.0 || i.played_pct.is_some_and(|p| p > 0.0);
        let list: Vec<Item> = self.resume.iter().filter(begun).cloned().collect();
        one_per_series(&list)
    }

    /// Next up, without what was marked as watched since.
    fn unwatched_next(&self) -> Vec<Item> {
        let list = self.next_up.iter().filter(|i| !i.played);
        list.cloned().collect()
    }

    pub fn rows(&self) -> Vec<Row> {
        let mut v = Vec::new();
        for (title, items) in [
            (CONTINUE, self.half_watched()),
            (NEXT_UP, self.unwatched_next()),
        ] {
            if !items.is_empty() {
                v.push(Row {
                    title: title.into(),
                    items,
                    libraries: false,
                });
            }
        }
        if !self.libraries.is_empty() {
            v.push(Row {
                title: "Libraries".into(),
                items: self.libraries.clone(),
                libraries: true,
            });
        }
        for (lib, items) in &self.latest {
            if !items.is_empty() {
                v.push(Row {
                    title: format!("Latest in {lib}"),
                    items: items.clone(),
                    libraries: false,
                });
            }
        }
        v
    }
}
