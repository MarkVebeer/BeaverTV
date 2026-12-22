//! Made-up content, until the YouTube, Jellyfin and Moonlight parts arrive.

use crate::nav::{Row, Section, Tile};

pub fn rows(section: Section) -> Vec<Row> {
    let (rows, kind): (&[(&str, usize)], &str) = match section {
        Section::YouTube => (
            &[("Home", 12), ("Subscriptions", 9), ("History", 5)],
            "Sample video",
        ),
        Section::Jellyfin => (
            &[
                ("Continue Watching", 4),
                ("Next Up", 7),
                ("Movies", 14),
                ("Shows", 10),
            ],
            "Sample title",
        ),
        Section::Moonlight => (&[("Games", 8)], "Sample game"),
    };
    rows.iter()
        .map(|&(title, count)| Row {
            title: title.into(),
            tiles: (1..=count)
                .map(|n| Tile {
                    title: format!("{kind} {n}"),
                    subtitle: title.into(),
                })
                .collect(),
        })
        .collect()
}
