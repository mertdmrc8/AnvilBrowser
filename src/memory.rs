use std::collections::{HashMap, HashSet, VecDeque};

const MIB: u64 = 1024 * 1024;

/// Measures total working-set RAM (in rounded MiB) across `root_pids` and all
/// descendant processes in the Windows process tree.
#[cfg(windows)]
pub fn measure_browser_tree_ram_mb(root_pids: &[u32]) -> u64 {
    if root_pids.is_empty() {
        return 0;
    }
    let Some(edges) = snapshot_process_edges() else {
        return 0;
    };
    let pids = collect_descendant_pids(root_pids, &edges);
    if pids.is_empty() {
        return 0;
    }

    let mut total_bytes: u64 = 0;
    for pid in pids {
        total_bytes = total_bytes.saturating_add(process_working_set_bytes(pid));
    }
    bytes_to_mb_rounded(total_bytes)
}

#[cfg(not(windows))]
pub fn measure_browser_tree_ram_mb(_root_pids: &[u32]) -> u64 {
    0
}

#[inline]
#[allow(dead_code)]
fn bytes_to_mb_rounded(total_bytes: u64) -> u64 {
    total_bytes.saturating_add(MIB / 2) / MIB
}

/// Walks `(pid, parent_pid)` edges starting from `root_pids` using cycle-safe,
/// deduplicated BFS. PID `0` (System Idle Process) is always ignored.
pub(crate) fn collect_descendant_pids(root_pids: &[u32], edges: &[(u32, u32)]) -> Vec<u32> {
    let mut children_by_parent: HashMap<u32, Vec<u32>> = HashMap::new();
    for &(pid, parent_pid) in edges {
        if pid == 0 {
            continue;
        }
        children_by_parent.entry(parent_pid).or_default().push(pid);
    }

    let mut visited: HashSet<u32> = HashSet::new();
    let mut queue: VecDeque<u32> = VecDeque::new();
    let mut result: Vec<u32> = Vec::new();

    for &root in root_pids {
        if root != 0 && visited.insert(root) {
            queue.push_back(root);
        }
    }

    while let Some(pid) = queue.pop_front() {
        result.push(pid);
        if let Some(children) = children_by_parent.get(&pid) {
            for &child in children {
                if child != 0 && visited.insert(child) {
                    queue.push_back(child);
                }
            }
        }
    }

    result
}

#[cfg(windows)]
mod win {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
    };

    struct OwnedHandle(HANDLE);

    impl OwnedHandle {
        fn new(handle: HANDLE) -> Option<Self> {
            if handle.is_invalid() || handle.0.is_null() {
                None
            } else {
                Some(Self(handle))
            }
        }
    }

    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            if !self.0.is_invalid() && !self.0.0.is_null() {
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    pub(super) fn snapshot_process_edges() -> Option<Vec<(u32, u32)>> {
        let raw_snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.ok()?;
        let snapshot = OwnedHandle::new(raw_snapshot)?;

        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if unsafe { Process32FirstW(snapshot.0, &mut entry) }.is_err() {
            return Some(Vec::new());
        }

        let mut edges = Vec::new();
        loop {
            edges.push((entry.th32ProcessID, entry.th32ParentProcessID));
            if unsafe { Process32NextW(snapshot.0, &mut entry) }.is_err() {
                break;
            }
        }
        Some(edges)
    }

    pub(super) fn process_working_set_bytes(pid: u32) -> u64 {
        let Ok(raw_handle) =
            (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, false, pid) })
        else {
            return 0;
        };
        let Some(handle) = OwnedHandle::new(raw_handle) else {
            return 0;
        };

        let mut counters = PROCESS_MEMORY_COUNTERS {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            ..Default::default()
        };
        let ok = unsafe { K32GetProcessMemoryInfo(handle.0, &mut counters, counters.cb) };
        if ok.as_bool() {
            counters.WorkingSetSize as u64
        } else {
            0
        }
    }
}

#[cfg(windows)]
use win::{process_working_set_bytes, snapshot_process_edges};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_invalid_pids_return_zero_without_panicking() {
        assert_eq!(measure_browser_tree_ram_mb(&[]), 0);
        assert_eq!(measure_browser_tree_ram_mb(&[u32::MAX]), 0);
        assert_eq!(measure_browser_tree_ram_mb(&[0]), 0);
    }

    #[test]
    fn current_process_reports_nonzero_ram() {
        let mb = measure_browser_tree_ram_mb(&[std::process::id()]);
        assert!(mb > 0, "expected current process RAM > 0 MB, got {mb}");
    }

    #[test]
    fn collect_descendant_pids_handles_cycles_duplicates_and_zero_pid() {
        let edges = vec![
            (2, 1),
            (1, 2),
            (3, 2),
            (4, 1),
            (5, 3),
            (5, 4),
            (9, 9),
            (0, 1),
            (10, 0),
        ];
        let mut got = collect_descendant_pids(&[1, 1, 9, 0], &edges);
        got.sort_unstable();
        assert_eq!(got, vec![1, 2, 3, 4, 5, 9]);
    }

    #[test]
    fn bytes_to_mb_rounded_rounds_cleanly() {
        assert_eq!(bytes_to_mb_rounded(0), 0);
        assert_eq!(bytes_to_mb_rounded(512 * 1024 - 1), 0);
        assert_eq!(bytes_to_mb_rounded(512 * 1024), 1);
        assert_eq!(bytes_to_mb_rounded(3 * 1024 * 1024), 3);
        assert_eq!(bytes_to_mb_rounded(u64::MAX), u64::MAX / MIB);
    }
}
