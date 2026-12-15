use crate::app_error::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Auto,
    Manual,
}

impl Level {
    pub const ALL: [Level; 2] = [Level::Auto, Level::Manual];

    pub fn from_pinned(pinned: bool) -> Level {
        if pinned { Level::Manual } else { Level::Auto }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Level::Auto => "auto",
            Level::Manual => "manual",
        }
    }

    pub fn parse(value: &str) -> Result<Level> {
        Level::ALL
            .into_iter()
            .find(|level| level.as_str() == value)
            .ok_or_else(|| format!("unsupported GPU performance level '{value}'").into())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    ResetRange,
    FixedFrequency(u32),
}

pub fn command_for_level(level: Level, manual_clock: u32) -> Command {
    match level {
        Level::Auto => Command::ResetRange,
        Level::Manual => Command::FixedFrequency(manual_clock),
    }
}

pub fn command_for_manual_clock(manual_clock: u32, level: Level) -> Option<Command> {
    (level == Level::Manual).then_some(Command::FixedFrequency(manual_clock))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    pub level: Level,
    pub manual_clock: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Changes {
    pub level: bool,
    pub manual_clock: bool,
}

pub fn changes(previous: State, current: State) -> Changes {
    Changes {
        level: previous.level != current.level,
        manual_clock: previous.manual_clock != current.manual_clock,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pinned_clock_reads_as_manual() {
        assert_eq!(Level::from_pinned(true), Level::Manual);
        assert_eq!(Level::from_pinned(false), Level::Auto);
    }

    #[test]
    fn levels_use_steamos_manager_names() {
        let names: Vec<&str> = Level::ALL.iter().map(|level| level.as_str()).collect();

        assert_eq!(names, ["auto", "manual"]);
    }

    #[test]
    fn level_names_parse_back() {
        assert_eq!(Level::parse("auto").unwrap(), Level::Auto);
        assert_eq!(Level::parse("manual").unwrap(), Level::Manual);
    }

    #[test]
    fn unsupported_level_is_refused() {
        let err = Level::parse("high").unwrap_err();

        assert!(err.to_string().contains("high"));
    }

    #[test]
    fn auto_resets_the_range() {
        assert_eq!(command_for_level(Level::Auto, 1500), Command::ResetRange);
    }

    #[test]
    fn manual_fixes_the_saved_clock() {
        assert_eq!(
            command_for_level(Level::Manual, 1500),
            Command::FixedFrequency(1500)
        );
    }

    #[test]
    fn a_new_clock_applies_at_once_in_manual() {
        assert_eq!(
            command_for_manual_clock(1200, Level::Manual),
            Some(Command::FixedFrequency(1200))
        );
    }

    #[test]
    fn a_new_clock_waits_in_auto() {
        assert_eq!(command_for_manual_clock(1200, Level::Auto), None);
    }

    #[test]
    fn changes_name_only_what_changed() {
        let before = State {
            level: Level::Auto,
            manual_clock: 1850,
        };
        let pinned = State {
            level: Level::Manual,
            ..before
        };
        let moved = State {
            manual_clock: 1500,
            ..before
        };

        assert_eq!(
            changes(before, before),
            Changes {
                level: false,
                manual_clock: false
            }
        );
        assert_eq!(
            changes(before, pinned),
            Changes {
                level: true,
                manual_clock: false
            }
        );
        assert_eq!(
            changes(before, moved),
            Changes {
                level: false,
                manual_clock: true
            }
        );
    }
}
