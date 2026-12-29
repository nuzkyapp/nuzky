//! What to do with a project that two devices have, from what each has now and what both had when they last agreed.
//! Nothing is ever decided from a project being absent alone: one goes to the Trash here only when the person deleted it
//! there and it is still as they last saw it here.

use serde::{Deserialize, Serialize};

/// The project's hashes on both when they last agreed. Two versions of Nuzky may write the same cut differently, so
/// each side is compared with its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agreed {
    pub mine: String,
    pub theirs: String,
}

/// What the person did with a project they no longer want here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Removed {
    /// It stays on the other devices, and is only listed here.
    Here,
    Everywhere,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side<'a> {
    Absent,
    /// Deleted there by the person.
    Deleted,
    /// Not to be touched now: an AI edits it, or only a newer Nuzky reads it.
    Busy,
    Has(&'a str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Nothing,
    /// Both have the same: remember it.
    Agree,
    /// Take theirs over ours, or as a new project.
    Get,
    /// Give them ours over theirs, or as a new project.
    Put,
    /// Both changed it; the person chooses.
    Clash,
    TrashHere,
    TrashThere,
    /// Nobody has it any more.
    Forget,
}

pub fn step(mine: Side, theirs: Side, agreed: Option<&Agreed>, removed: Option<Removed>) -> Step {
    use Side::{Absent, Busy, Deleted, Has};
    match (mine, theirs) {
        (Busy, _) | (_, Busy) => Step::Nothing,
        (Absent | Deleted, Absent | Deleted) if agreed.is_some() || removed.is_some() => Step::Forget,
        (Absent | Deleted, Absent | Deleted) => Step::Nothing,
        (Absent | Deleted, Has(theirs)) => match (removed, agreed) {
            (Some(Removed::Everywhere), Some(agreed)) if agreed.theirs == theirs => Step::TrashThere,
            (Some(Removed::Here), _) | (Some(Removed::Everywhere), None) => Step::Nothing,
            _ => Step::Get,
        },
        (Has(mine), Deleted) if agreed.is_some_and(|agreed| agreed.mine == mine) => Step::TrashHere,
        (Has(_), Absent | Deleted) => Step::Put,
        (Has(mine), Has(theirs)) => {
            let Some(agreed) = agreed else { return if mine == theirs { Step::Agree } else { Step::Clash } };
            match (agreed.mine == mine, agreed.theirs == theirs) {
                (true, true) => Step::Nothing,
                _ if mine == theirs => Step::Agree,
                (true, false) => Step::Get,
                (false, true) => Step::Put,
                (false, false) => Step::Clash,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Side::{Absent, Busy, Deleted, Has};

    #[test]
    fn a_change_on_one_side_goes_over_and_none_is_ever_lost() {
        let agreed = Agreed { mine: "a".into(), theirs: "A".into() };
        let known = |mine, theirs| step(mine, theirs, Some(&agreed), None);
        assert_eq!(known(Has("a"), Has("A")), Step::Nothing);
        assert_eq!(known(Has("a"), Has("B")), Step::Get);
        assert_eq!(known(Has("b"), Has("A")), Step::Put);
        assert_eq!(known(Has("b"), Has("B")), Step::Clash);
        assert_eq!(known(Has("same"), Has("same")), Step::Agree);
        assert_eq!(step(Has("b"), Has("B"), None, None), Step::Clash);
        assert_eq!(known(Busy, Has("B")), Step::Nothing);
        assert_eq!(known(Has("b"), Busy), Step::Nothing);

        // Deleted there: it goes here too, unless it was changed here since; merely absent, it goes back.
        assert_eq!(known(Has("a"), Deleted), Step::TrashHere);
        assert_eq!(known(Has("b"), Deleted), Step::Put);
        assert_eq!(known(Has("a"), Absent), Step::Put);
        assert_eq!(step(Has("a"), Deleted, None, None), Step::Put);

        // Deleted here for everybody: it goes there too, unless it was changed there since.
        let removed = |theirs, how| step(Absent, theirs, Some(&agreed), Some(how));
        assert_eq!(removed(Has("A"), Removed::Everywhere), Step::TrashThere);
        assert_eq!(removed(Has("B"), Removed::Everywhere), Step::Get);
        assert_eq!(removed(Has("B"), Removed::Here), Step::Nothing);
        assert_eq!(removed(Absent, Removed::Everywhere), Step::Forget);
        assert_eq!(step(Absent, Has("A"), None, None), Step::Get);
    }
}
