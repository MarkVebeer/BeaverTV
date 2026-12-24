//! The page of one title, and its buttons.

use super::FinEffect;
use crate::jellyfin::{About, Item, Kind};
use crate::scan::Scan;

/// The page of one title. It shows at once with what the card knew; the rest
/// follows from the server.
#[derive(Debug, Clone)]
pub struct Details {
    pub item: Item,
    pub button: DetailAction,
    pub about: About,
    /// The posters at the bottom: "More like this", or what is in a
    /// collection.
    pub titles: Scan<Item>,
    /// That row has the focus, not the buttons.
    pub in_titles: bool,
    pub col: usize,
}

impl Details {
    /// The button with focus. Another one may have gone with new data.
    pub fn focused(&self) -> DetailAction {
        let actions = self.actions();
        if actions.contains(&self.button) {
            self.button
        } else {
            actions[0]
        }
    }

    /// Everything that the card did not know.
    pub(super) fn load(&self) -> Vec<FinEffect> {
        let (item, id) = (&self.item, self.item.id.clone());
        let titles = if self.is_collection() {
            FinEffect::LoadCollection(id.clone())
        } else {
            // An episode has nothing like it, its series does.
            let of = match item.kind() {
                Kind::Episode | Kind::Season if !item.series_id.is_empty() => &item.series_id,
                _ => &item.id,
            };
            let of = of.clone();
            FinEffect::LoadSimilar { id: id.clone(), of }
        };
        vec![FinEffect::LoadItem(id), titles]
    }

    pub fn is_collection(&self) -> bool {
        self.item.kind() == Kind::Collection
    }

    /// The buttons. A collection can play as soon as its films are here. The
    /// button is there before, so that the focus does not start on a switch.
    pub fn actions(&self) -> Vec<DetailAction> {
        let mut v = detail_actions(&self.item);
        if self.is_collection() {
            match &self.titles {
                Scan::Failed(_) => v.insert(0, DetailAction::Retry),
                Scan::Done(_) if self.next().is_none() => {}
                _ => v.insert(0, DetailAction::Play),
            }
        }
        v
    }

    pub fn label(&self, action: DetailAction) -> &'static str {
        match self.next() {
            Some(film) if action == DetailAction::Play => action.label(film),
            _ => action.label(&self.item),
        }
    }

    /// What Play starts in a collection: the first film not watched yet, or
    /// the first one when all of them are.
    pub(super) fn next(&self) -> Option<&Item> {
        let films = || {
            let titles = self.titles.items().iter();
            titles.filter(|i| self.is_collection() && i.playable())
        };
        films().find(|i| !i.played).or_else(|| films().next())
    }
}

/// A button on a title's page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailAction {
    /// Goes on where it stopped.
    Play,
    FromStart,
    Watched,
    Favorite,
    Series,
    Episodes,
    /// A collection's titles did not load.
    Retry,
}

impl DetailAction {
    pub fn label(self, item: &Item) -> &'static str {
        match self {
            Self::Play if resumes(item) => "Resume",
            Self::Play => "Play",
            Self::FromStart => "Play from start",
            Self::Watched if item.played => "Mark as unwatched",
            Self::Watched => "Mark as watched",
            Self::Favorite if item.favorite => "Remove from favorites",
            Self::Favorite => "Add to favorites",
            Self::Series => "Go to series",
            Self::Episodes => "Episodes",
            Self::Retry => "Try again",
        }
    }
}

/// Far enough in to go on from there.
fn resumes(item: &Item) -> bool {
    item.position > 5.0
}

/// Details buttons for an item.
pub fn detail_actions(item: &Item) -> Vec<DetailAction> {
    let mut v = Vec::new();
    if item.playable() {
        v.push(DetailAction::Play);
        if resumes(item) {
            v.push(DetailAction::FromStart);
        }
    }
    if item.kind() == Kind::Series {
        v.push(DetailAction::Episodes);
    }
    v.extend([DetailAction::Watched, DetailAction::Favorite]);
    if matches!(item.kind(), Kind::Episode | Kind::Season) && !item.series_id.is_empty() {
        v.push(DetailAction::Series);
    }
    v
}
