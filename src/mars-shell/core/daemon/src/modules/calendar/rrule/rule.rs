use jiff::civil::Date;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Freq {
    Yearly,
    Monthly,
    Weekly,
    Daily,
}

#[derive(Clone, Debug)]
pub(crate) struct Rule {
    pub freq: Freq,
    pub interval: i64,
    pub count: Option<i64>,
    pub wkst: i8,
    pub bymonth: Vec<i8>,
    pub bymonthday: Vec<i8>,
    pub bynmonthday: Vec<i8>,
    pub byyearday: Vec<i16>,
    pub byweekday: Vec<i8>,
    pub bynweekday: Vec<(i8, i32)>,
    pub bysetpos: Vec<i32>,
    pub byhour: Vec<i8>,
    pub byminute: Vec<i8>,
    pub bysecond: Vec<i8>,
}

impl Rule {
    pub(super) fn empty() -> Rule {
        Rule {
            freq: Freq::Daily,
            interval: 1,
            count: None,
            wkst: 0,
            bymonth: vec![],
            bymonthday: vec![],
            bynmonthday: vec![],
            byyearday: vec![],
            byweekday: vec![],
            bynweekday: vec![],
            bysetpos: vec![],
            byhour: vec![],
            byminute: vec![],
            bysecond: vec![],
        }
    }
}

#[must_use]
pub(super) fn weekday(day: Date) -> i8 {
    day.weekday().to_monday_zero_offset()
}
