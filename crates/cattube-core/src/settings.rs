//! The rows of the settings, and how they are grouped.

/// Settings rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingRow {
    /// Account `i` (OK uses it, Options signs it out).
    Account(usize),
    AddAccount,
    Quality,
    Codec,
    Hdr,
    Speed,
    Subtitles,
    SubtitleLanguage,
    Autoplay,
    Buffer,
    /// The country recommendations are for.
    Region,
    /// Watch history: the account's, or only this TV's.
    SyncHistory,
    SponsorBlock,
    /// Skip by itself, or show a button.
    SkipMode,
    /// One SponsorBlock category (index into `community::CATEGORIES`).
    Category(usize),
    /// The phone remote: shows the "Link with TV code" code.
    LinkPhone,
    UpdateYtDlp,
}

/// Settings are shown by group: the groups in a list on the left, the
/// focused group's rows on the right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingGroup {
    Accounts,
    Video,
    Playback,
    SponsorBlock,
    Phone,
    About,
}

impl SettingGroup {
    pub fn label(self) -> &'static str {
        match self {
            Self::Accounts => "Accounts",
            Self::Video => "Video",
            Self::Playback => "Playback",
            Self::SponsorBlock => "SponsorBlock",
            Self::Phone => "Phone remote",
            Self::About => "About",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Accounts => "play",
            Self::Video => "display",
            Self::Playback => "play",
            Self::SponsorBlock => "check",
            Self::Phone => "phone",
            Self::About => "download",
        }
    }
}

pub fn group_of(row: SettingRow) -> SettingGroup {
    match row {
        SettingRow::Account(_) | SettingRow::AddAccount => SettingGroup::Accounts,
        SettingRow::Quality | SettingRow::Codec | SettingRow::Hdr => SettingGroup::Video,
        SettingRow::Speed
        | SettingRow::Subtitles
        | SettingRow::SubtitleLanguage
        | SettingRow::Autoplay
        | SettingRow::Buffer
        | SettingRow::Region
        | SettingRow::SyncHistory => SettingGroup::Playback,
        SettingRow::SponsorBlock | SettingRow::SkipMode | SettingRow::Category(_) => {
            SettingGroup::SponsorBlock
        }
        SettingRow::LinkPhone => SettingGroup::Phone,
        SettingRow::UpdateYtDlp => SettingGroup::About,
    }
}

/// The groups in order, each with the range of its rows in `rows`.
pub fn setting_groups(rows: &[SettingRow]) -> Vec<(SettingGroup, std::ops::Range<usize>)> {
    let mut out: Vec<(SettingGroup, std::ops::Range<usize>)> = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let g = group_of(*r);
        match out.last_mut() {
            Some((last, range)) if *last == g => range.end = i + 1,
            _ => out.push((g, i..i + 1)),
        }
    }
    out
}

/// The rows of Settings, in order.
pub fn setting_rows(accounts: usize, sponsorblock: bool) -> Vec<SettingRow> {
    let mut v: Vec<SettingRow> = (0..accounts).map(SettingRow::Account).collect();
    v.extend([
        SettingRow::AddAccount,
        SettingRow::Quality,
        SettingRow::Codec,
        SettingRow::Hdr,
        SettingRow::Speed,
        SettingRow::Subtitles,
        SettingRow::SubtitleLanguage,
        SettingRow::Autoplay,
        SettingRow::Buffer,
        SettingRow::Region,
        SettingRow::SyncHistory,
        SettingRow::SponsorBlock,
    ]);
    if sponsorblock {
        v.push(SettingRow::SkipMode);
        v.extend((0..crate::community::CATEGORIES.len()).map(SettingRow::Category));
    }
    v.push(SettingRow::LinkPhone);
    v.push(SettingRow::UpdateYtDlp);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_shown_by_group() {
        let rows = setting_rows(1, true);
        let groups: Vec<SettingGroup> = setting_groups(&rows).iter().map(|(g, _)| *g).collect();
        assert_eq!(
            groups,
            [
                SettingGroup::Accounts,
                SettingGroup::Video,
                SettingGroup::Playback,
                SettingGroup::SponsorBlock,
                SettingGroup::Phone,
                SettingGroup::About
            ]
        );
    }
}
