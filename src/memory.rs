use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{mpsc, Arc};

const MIB: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RamBreakdown {
    pub total_mb: u64,
    pub main_mb: u64,
    pub webview_mb: u64,
    pub process_count: usize,
}

/// Measures physical Private Working Set RAM (falling back to WorkingSetSize on older Windows)
/// across `root_pids` and all validated descendant processes in the Windows process tree.
#[cfg(windows)]
pub fn measure_browser_tree_breakdown(root_pids: &[u32]) -> RamBreakdown {
    if root_pids.is_empty() {
        return RamBreakdown::default();
    }
    let Some(edges) = snapshot_process_edges() else {
        return RamBreakdown::default();
    };
    let candidates = collect_descendant_pids(root_pids, &edges);
    if candidates.is_empty() {
        return RamBreakdown::default();
    }

    let mut creation_times: HashMap<u32, u64> = HashMap::with_capacity(candidates.len());
    let mut usage_bytes: HashMap<u32, u64> = HashMap::with_capacity(candidates.len());
    for pid in candidates {
        let info = query_process_info(pid);
        if let Some(created) = info.creation_time {
            creation_times.insert(pid, created);
        }
        usage_bytes.insert(pid, info.bytes);
    }

    let validated = collect_descendant_pids_with_times(root_pids, &edges, &creation_times);
    let main_pid = std::process::id();
    let mut main_bytes = 0u64;
    let mut webview_bytes = 0u64;
    let mut total_bytes = 0u64;
    for &pid in &validated {
        let b = usage_bytes.get(&pid).copied().unwrap_or(0);
        total_bytes = total_bytes.saturating_add(b);
        if pid == main_pid {
            main_bytes = main_bytes.saturating_add(b);
        } else {
            webview_bytes = webview_bytes.saturating_add(b);
        }
    }

    RamBreakdown {
        total_mb: bytes_to_mb_rounded(total_bytes),
        main_mb: bytes_to_mb_rounded(main_bytes),
        webview_mb: bytes_to_mb_rounded(webview_bytes),
        process_count: validated.len(),
    }
}

#[cfg(not(windows))]
pub fn measure_browser_tree_breakdown(_root_pids: &[u32]) -> RamBreakdown {
    RamBreakdown::default()
}

/// Measures total physical Private Working Set RAM (rounded MiB) across `root_pids` and all
/// validated descendant processes in the Windows process tree.
pub fn measure_browser_tree_ram_mb(root_pids: &[u32]) -> u64 {
    measure_browser_tree_breakdown(root_pids).total_mb
}

/// Lightweight single-thread background RAM monitor that wakes on demand via channel and never
/// blocks the Win32 UI thread.
pub struct AsyncRamMonitor {
    request_tx: Option<mpsc::Sender<Vec<u32>>>,
    result_rx: mpsc::Receiver<RamBreakdown>,
    _worker: Option<std::thread::JoinHandle<()>>,
}

impl AsyncRamMonitor {
    pub fn new(wake_ui: Arc<dyn Fn() + Send + Sync>) -> Self {
        let (request_tx, request_rx) = mpsc::channel::<Vec<u32>>();
        let (result_tx, result_rx) = mpsc::channel::<RamBreakdown>();
        let worker = std::thread::Builder::new()
            .name("anvil-ram-monitor".to_string())
            .spawn(move || {
                while let Ok(mut root_pids) = request_rx.recv() {
                    // Coalesce bursty requests so only the latest PID set is measured.
                    while let Ok(newer) = request_rx.try_recv() {
                        root_pids = newer;
                    }
                    let breakdown = measure_browser_tree_breakdown(&root_pids);
                    if result_tx.send(breakdown).is_err() {
                        break;
                    }
                    wake_ui();
                }
            })
            .ok();
        Self {
            request_tx: Some(request_tx),
            result_rx,
            _worker: worker,
        }
    }

    pub fn request(&self, root_pids: Vec<u32>) {
        if let Some(ref tx) = self.request_tx {
            let _ = tx.send(root_pids);
        }
    }

    pub fn try_recv(&self) -> Option<RamBreakdown> {
        let mut latest = None;
        while let Ok(item) = self.result_rx.try_recv() {
            latest = Some(item);
        }
        latest
    }
}

impl Drop for AsyncRamMonitor {
    fn drop(&mut self) {
        // Signal worker exit by closing the channel without blocking UI shutdown on join().
        self.request_tx.take();
        self._worker.take();
    }
}

#[inline]
#[allow(dead_code)]
fn bytes_to_mb_rounded(total_bytes: u64) -> u64 {
    total_bytes.saturating_add(MIB / 2) / MIB
}

/// Walks `(pid, parent_pid)` edges starting from `root_pids` using cycle-safe,
/// deduplicated BFS. PID `0` (System Idle Process) is always ignored.
#[allow(dead_code)]
pub(crate) fn collect_descendant_pids(root_pids: &[u32], edges: &[(u32, u32)]) -> Vec<u32> {
    let empty_times = HashMap::new();
    collect_descendant_pids_with_times(root_pids, edges, &empty_times)
}

/// Cycle-safe, deduplicated BFS over `(pid, parent_pid)` edges that skips `parent -> child`
/// links when both creation times are known and `child_creation < parent_creation` (PID reuse).
pub(crate) fn collect_descendant_pids_with_times(
    root_pids: &[u32],
    edges: &[(u32, u32)],
    creation_times: &HashMap<u32, u64>,
) -> Vec<u32> {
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
        let parent_time = creation_times.get(&pid).copied();
        if let Some(children) = children_by_parent.get(&pid) {
            for &child in children {
                if child == 0 {
                    continue;
                }
                if let (Some(pt), Some(&ct)) = (parent_time, creation_times.get(&child)) {
                    if ct < pt {
                        continue;
                    }
                }
                if visited.insert(child) {
                    queue.push_back(child);
                }
            }
        }
    }

    result
}

#[cfg(windows)]
mod win {
    use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX, PROCESS_MEMORY_COUNTERS_EX2,
    };
    use windows::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    pub(super) struct ProcessInfo {
        pub(super) bytes: u64,
        pub(super) creation_time: Option<u64>,
    }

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

    pub(super) fn query_process_info(pid: u32) -> ProcessInfo {
        let Ok(raw_handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
        else {
            return ProcessInfo {
                bytes: 0,
                creation_time: None,
            };
        };
        let Some(handle) = OwnedHandle::new(raw_handle) else {
            return ProcessInfo {
                bytes: 0,
                creation_time: None,
            };
        };

        let creation_time = {
            let mut created = FILETIME::default();
            let mut exit = FILETIME::default();
            let mut kernel = FILETIME::default();
            let mut user = FILETIME::default();
            if unsafe {
                GetProcessTimes(handle.0, &mut created, &mut exit, &mut kernel, &mut user)
            }
            .is_ok()
            {
                Some(((created.dwHighDateTime as u64) << 32) | (created.dwLowDateTime as u64))
            } else {
                None
            }
        };

        let mut counters_v2 = PROCESS_MEMORY_COUNTERS_EX2 {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
            ..Default::default()
        };
        let ok_v2 = unsafe {
            K32GetProcessMemoryInfo(
                handle.0,
                (&mut counters_v2 as *mut PROCESS_MEMORY_COUNTERS_EX2).cast(),
                counters_v2.cb,
            )
        };
        let bytes = if ok_v2.as_bool() {
            let private_ws = counters_v2.PrivateWorkingSetSize as u64;
            if private_ws > 0 {
                private_ws
            } else {
                counters_v2.WorkingSetSize as u64
            }
        } else {
            let mut counters_ex = PROCESS_MEMORY_COUNTERS_EX {
                cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
                ..Default::default()
            };
            let ok_ex = unsafe {
                K32GetProcessMemoryInfo(
                    handle.0,
                    (&mut counters_ex as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
                    counters_ex.cb,
                )
            };
            if ok_ex.as_bool() {
                counters_ex.WorkingSetSize as u64
            } else {
                0
            }
        };

        ProcessInfo {
            bytes,
            creation_time,
        }
    }
}

#[cfg(windows)]
use win::{query_process_info, snapshot_process_edges};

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
        let my_pid = std::process::id();
        let mb = measure_browser_tree_ram_mb(&[my_pid]);
        assert!(mb > 0, "expected current process RAM > 0 MB, got {mb}");
        let breakdown = measure_browser_tree_breakdown(&[my_pid]);
        assert!(
            breakdown.total_mb > 0,
            "expected breakdown total RAM > 0 MB, got {}",
            breakdown.total_mb
        );
        assert!(
            breakdown.total_mb.abs_diff(mb) <= 16,
            "expected breakdown total RAM ({}) within 16 MB of {mb}",
            breakdown.total_mb
        );
        assert!(breakdown.main_mb > 0);
        assert!(breakdown.process_count >= 1);
        assert_eq!(
            measure_browser_tree_breakdown(&[]),
            RamBreakdown::default()
        );
    }

    #[test]
    fn async_ram_monitor_reports_breakdown_and_fires_wake() {
        let (wake_tx, wake_rx) = mpsc::channel();
        let monitor = AsyncRamMonitor::new(Arc::new(move || {
            let _ = wake_tx.send(());
        }));
        monitor.request(vec![std::process::id()]);
        wake_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("RAM monitor should wake caller");
        let breakdown = monitor
            .try_recv()
            .expect("RAM monitor should deliver breakdown");
        assert!(breakdown.total_mb > 0);
        assert!(breakdown.main_mb > 0);
        assert!(breakdown.process_count >= 1);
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
    fn collect_descendant_pids_with_times_rejects_recycled_parent_pid_subtrees() {
        let edges = vec![(2, 1), (3, 2), (4, 1), (5, 4)];
        let mut times = HashMap::new();
        times.insert(1, 100);
        times.insert(2, 99); // Older than parent PID 1 -> recycled PID, skip subtree (2, 3)
        times.insert(3, 150);
        times.insert(4, 100); // Equal creation time -> allowed
        // PID 5 creation time unavailable -> gracefully allowed

        let mut got = collect_descendant_pids_with_times(&[1], &edges, &times);
        got.sort_unstable();
        assert_eq!(got, vec![1, 4, 5]);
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
