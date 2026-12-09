use std::fs;

const PARENT_FIELD: usize = 1;
const START_TIME_FIELD: usize = 19;
const LINEAGE_STEPS: usize = 32;
const INIT: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ProcessStat {
    pub parent: u32,
    pub started: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Ancestor {
    pub pid: u32,
    pub started: u64,
}

#[must_use]
pub(crate) fn of(pid: u32) -> Option<ProcessStat> {
    parsed(&fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
}

#[must_use]
pub(crate) fn parsed(stat: &str) -> Option<ProcessStat> {
    let (_, after_name) = stat.rsplit_once(')')?;
    let fields: Vec<&str> = after_name.split_whitespace().collect();
    Some(ProcessStat {
        parent: fields.get(PARENT_FIELD)?.parse().ok()?,
        started: fields.get(START_TIME_FIELD)?.parse().ok()?,
    })
}

#[cfg(test)]
#[must_use]
pub(crate) fn lineage(pid: u32) -> Vec<Ancestor> {
    lineage_by(Vec::new(), pid, of)
}

#[must_use]
pub(crate) fn lineage_above(child: Ancestor, parent: u32) -> Vec<Ancestor> {
    lineage_by(vec![child], parent, of)
}

fn lineage_by(
    mut line: Vec<Ancestor>,
    pid: u32,
    stat_of: impl Fn(u32) -> Option<ProcessStat>,
) -> Vec<Ancestor> {
    let mut pid = pid;
    for _ in 0..LINEAGE_STEPS {
        if pid <= INIT {
            break;
        }
        let Some(stat) = stat_of(pid) else {
            break;
        };
        if line
            .last()
            .is_some_and(|child| stat.started > child.started)
        {
            break;
        }
        line.push(Ancestor {
            pid,
            started: stat.started,
        });
        pid = stat.parent;
    }
    line
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn the_parent_and_start_time_are_read_past_a_name_with_brackets_and_spaces() {
        let stat = "4242 (a) b (c) S 17 4242 4242 0 -1 4194560 120 0 0 0 1 2 0 0 20 0 1 0 \
                    987654 1000 200";
        assert_eq!(
            parsed(stat),
            Some(ProcessStat {
                parent: 17,
                started: 987_654,
            })
        );
    }

    #[test]
    fn this_process_has_a_parent_and_keeps_its_start_time() {
        let mine = of(std::process::id()).unwrap();
        assert_eq!(of(std::process::id()), Some(mine));
        assert_eq!(
            mine.parent,
            rustix::process::getppid()
                .map_or(0, |parent| parent.as_raw_nonzero().get().cast_unsigned())
        );
    }

    fn tree(processes: &[(u32, u32, u64)]) -> impl Fn(u32) -> Option<ProcessStat> {
        let by_pid: HashMap<u32, ProcessStat> = processes
            .iter()
            .map(|&(pid, parent, started)| (pid, ProcessStat { parent, started }))
            .collect();
        move |pid| by_pid.get(&pid).copied()
    }

    fn pids(line: &[Ancestor]) -> Vec<u32> {
        line.iter().map(|ancestor| ancestor.pid).collect()
    }

    #[test]
    fn a_lineage_runs_from_the_process_up_to_before_init() {
        let processes = tree(&[(50, 1, 5), (100, 50, 10), (101, 100, 11)]);
        let line = lineage_by(Vec::new(), 101, &processes);
        assert_eq!(pids(&line), [101, 100, 50]);
        assert_eq!(line[1].started, 10);
    }

    #[test]
    fn a_parent_younger_than_its_child_is_a_reused_pid_and_ends_the_lineage() {
        let processes = tree(&[(50, 1, 5), (100, 50, 99), (101, 100, 11)]);
        assert_eq!(pids(&lineage_by(Vec::new(), 101, &processes)), [101]);
    }

    #[test]
    fn a_lineage_above_a_gone_child_starts_with_it_and_skips_a_younger_parent() {
        let child = Ancestor {
            pid: 101,
            started: 11,
        };
        let processes = tree(&[(50, 1, 5), (100, 50, 10)]);
        assert_eq!(
            pids(&lineage_by(vec![child], 100, &processes)),
            [101, 100, 50]
        );
        let reused = tree(&[(100, 1, 40)]);
        assert_eq!(pids(&lineage_by(vec![child], 100, &reused)), [101]);
    }

    #[test]
    fn a_vanished_or_looping_parent_ends_the_lineage() {
        assert_eq!(
            pids(&lineage_by(Vec::new(), 101, tree(&[(101, 100, 11)]))),
            [101]
        );
        let looping = lineage_by(Vec::new(), 7, tree(&[(7, 8, 1), (8, 7, 1)]));
        assert!(looping.len() <= LINEAGE_STEPS);
        assert!(lineage_by(Vec::new(), 4242, tree(&[])).is_empty());
    }

    #[test]
    fn a_cut_line_says_nothing() {
        assert_eq!(parsed("4242 (a) S 17"), None);
        assert_eq!(parsed("no brackets"), None);
    }
}
