const ZRAM_PREFIX: &str = "/dev/zram";

pub(super) fn active_disk_swap(proc_swaps: &str) -> Option<String> {
    proc_swaps
        .lines()
        .skip(1)
        .filter_map(|line| line.split_whitespace().next())
        .find(|swap| !swap.starts_with(ZRAM_PREFIX))
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str = "Filename\t\t\t\tType\t\tSize\t\tUsed\t\tPriority\n";

    #[test]
    fn zram_is_memory_and_anything_else_is_a_disk() {
        assert_eq!(active_disk_swap(HEADER), None);
        let zram = format!("{HEADER}/dev/zram0 partition 4194300 0 100\n");
        assert_eq!(active_disk_swap(&zram), None);
        let file = format!("{zram}/swap/swapfile file 8388604 0 -2\n");
        assert_eq!(active_disk_swap(&file).as_deref(), Some("/swap/swapfile"));
        let partition = format!("{HEADER}/dev/sda3 partition 2097148 0 -2\n");
        assert_eq!(active_disk_swap(&partition).as_deref(), Some("/dev/sda3"));
    }
}
