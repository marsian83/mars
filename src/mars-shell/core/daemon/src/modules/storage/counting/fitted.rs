use super::rows::Row;

const SMALLEST_FACTOR_FOR_SOME: f64 = 1.0 / 3.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Fit {
    some: f64,
    all: f64,
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a disk's size loses nothing a person would see"
)]
fn part(of: u64, whole: u64) -> f64 {
    if whole == 0 {
        1.0
    } else {
        of as f64 / whole as f64
    }
}

impl Fit {
    #[must_use]
    pub(super) fn of(rows: &[(Row, u64)], used: u64) -> Fit {
        let sum_of = |wanted: &dyn Fn(Row) -> bool| -> u64 {
            let sizes = rows.iter().filter(|(row, _)| wanted(*row));
            sizes.map(|(_, bytes)| bytes).sum()
        };
        let exact = sum_of(&is_exact);
        let compressing = sum_of(&Row::compresses);
        let sum = sum_of(&|_| true);
        if sum <= used {
            return Fit {
                some: 1.0,
                all: 1.0,
            };
        }
        let left_for_them = used.saturating_sub(sum - compressing);
        let some = part(left_for_them, compressing);
        if some >= SMALLEST_FACTOR_FOR_SOME && compressing > 0 {
            return Fit { some, all: 1.0 };
        }
        let all = part(used.saturating_sub(exact), sum - exact);
        Fit { some: all, all }
    }

    #[must_use]
    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a disk's size loses nothing a person would see, and the factor is between 0 and 1"
    )]
    pub(super) fn fitted(self, row: Row, bytes: u64) -> u64 {
        let factor = if is_exact(row) {
            1.0
        } else if row.compresses() {
            self.some
        } else {
            self.all
        };
        if factor < 1.0 {
            (bytes as f64 * factor) as u64
        } else {
            bytes
        }
    }
}

fn is_exact(row: Row) -> bool {
    matches!(row, Row::Swap | Row::UnusedSwap | Row::KeptBack)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1_000_000_000;

    fn fitted(rows: &[(Row, u64)], used: u64) -> Vec<u64> {
        let fit = Fit::of(rows, used);
        rows.iter()
            .map(|(row, bytes)| fit.fitted(*row, *bytes))
            .collect()
    }

    #[test]
    fn a_sum_that_fits_is_left_alone() {
        let rows = [(Row::Apps, 20 * GB), (Row::Videos, 30 * GB)];
        assert_eq!(fitted(&rows, 60 * GB), [20 * GB, 30 * GB]);
    }

    #[test]
    fn what_compresses_gives_way_first() {
        let rows = [
            (Row::Apps, 40 * GB),
            (Row::Videos, 30 * GB),
            (Row::Swap, 10 * GB),
        ];
        assert_eq!(fitted(&rows, 60 * GB), [20 * GB, 30 * GB, 10 * GB]);
    }

    #[test]
    fn copies_that_share_their_data_make_everything_smaller() {
        let rows = [(Row::Videos, 90 * GB), (Row::Swap, 10 * GB)];
        assert_eq!(fitted(&rows, 40 * GB), [30 * GB, 10 * GB]);
    }
}
