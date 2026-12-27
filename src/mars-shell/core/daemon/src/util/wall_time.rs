use std::fmt;
use std::str::FromStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct WallTime {
    pub hour: u8,
    pub minute: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotAWallTime;

impl FromStr for WallTime {
    type Err = NotAWallTime;

    fn from_str(text: &str) -> Result<WallTime, NotAWallTime> {
        let (hour, minute) = text.split_once(':').ok_or(NotAWallTime)?;
        let two_digits = |part: &str| {
            (part.len() == 2 && part.bytes().all(|byte| byte.is_ascii_digit()))
                .then(|| part.parse::<u8>().ok())
                .flatten()
        };
        let (Some(hour), Some(minute)) = (two_digits(hour), two_digits(minute)) else {
            return Err(NotAWallTime);
        };
        if hour > 23 || minute > 59 {
            return Err(NotAWallTime);
        }
        Ok(WallTime { hour, minute })
    }
}

impl fmt::Display for WallTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}", self.hour, self.minute)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wall_time_is_two_digits_each_side_and_reads_back() {
        for (text, hour, minute) in [("00:00", 0, 0), ("23:59", 23, 59), ("07:30", 7, 30)] {
            let read: WallTime = text.parse().expect("a wall time");
            assert_eq!(read, WallTime { hour, minute });
            assert_eq!(read.to_string(), text);
        }
        for wrong in ["7:00", "07-00", "24:00", "12:60", "12:0", "", "+1:00"] {
            assert_eq!(wrong.parse::<WallTime>(), Err(NotAWallTime), "{wrong}");
        }
    }
}
