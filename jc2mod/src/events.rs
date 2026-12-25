//! What happens in the world, told once and heard by everyone it concerns (fame, nemeses, Mother Base, the subtitles).
//! `faction` is the other side's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Struck { who: u32 },
    Grabbed { who: u32, faction: i32 },
    KnockedOut { who: u32, faction: i32, quiet: bool },
    Killed { who: u32, faction: i32, quiet: bool },
    Surrendered { who: u32, faction: i32 },
    Talked { who: u32, faction: i32, told: bool },
    Extracted { who: u32, faction: i32 },
    Spotted, Escaped,
    Died,
    BaseTaken { place: u32 },
    Cargo { place: u32 },
    NemesisBeaten { rank: u32 },
    Rush,
    /// An officer's documents are in his hands.
    Papers,
    /// Mother Base was attacked, and held or not.
    Raid { held: bool },
}
