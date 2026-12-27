//! Reads process and system figures from Windows.

use std::{collections::HashMap, ffi::c_void, io, mem::size_of, ptr::null_mut};
use windows_sys::{
    Wdk::System::{
        SystemInformation::{NtQuerySystemInformation, SystemProcessInformation},
        Threading::NtQueryInformationProcess,
    },
    Win32::{
        Foundation::{CloseHandle, STATUS_INFO_LENGTH_MISMATCH, UNICODE_STRING},
        System::{
            ProcessStatus::{K32GetPerformanceInfo, PERFORMANCE_INFORMATION},
            Threading::{
                ALL_PROCESSOR_GROUPS, GetActiveProcessorCount, OpenProcess,
                PROCESS_QUERY_LIMITED_INFORMATION,
            },
            WindowsProgramming::{QueryUnbiasedInterruptTime, SYSTEM_PROCESS_INFORMATION},
        },
    },
};

/// Identifies one process for its lifetime. Windows reuses PIDs, so the
/// creation time is part of the identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProcessId {
    pub created: i64,
    pub pid: u32,
}

#[derive(Clone, Debug)]
pub struct Process {
    pub id: ProcessId,
    pub parent_pid: u32,
    pub name: String,
    /// Physical memory that only this process uses. Task Manager's "Memory" column.
    pub private_working_set: u64,
    /// Private memory promised to the process, in RAM or in the page file.
    pub commit: u64,
    /// Processor time used since the process started, in units of 100 ns.
    pub cpu_time: u64,
    /// Share of the PC's processors between the last two readings, out of `ALL_CPU`.
    pub cpu: u64,
    pub threads: u32,
    pub handles: u32,
}

/// Every processor fully busy.
pub const ALL_CPU: u64 = 1_000_000;

#[derive(Clone, Copy, Debug, Default)]
pub struct System {
    pub physical_used: u64,
    pub physical_total: u64,
    pub commit_used: u64,
    pub commit_limit: u64,
    /// Share of the processors in use, out of `ALL_CPU`. Needs two readings.
    pub cpu: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub processes: Vec<Process>,
    pub system: System,
    /// Time that the PC has been awake, in units of 100 ns.
    clock: u64,
    /// Processor time spent idle, over all processors, in units of 100 ns.
    idle_time: u64,
}

impl Snapshot {
    /// Works out how busy the processors have been since an earlier reading.
    pub fn measure_cpu(&mut self, earlier: &Snapshot, processors: u32) {
        let capacity = self.clock.saturating_sub(earlier.clock) * processors as u64;
        if earlier.processes.is_empty() || capacity == 0 {
            return;
        }
        let share = |now: u64, before: u64| {
            let used = now.saturating_sub(before) as u128;
            (used * ALL_CPU as u128 / capacity as u128).min(ALL_CPU as u128) as u64
        };
        let before: HashMap<ProcessId, u64> = earlier
            .processes
            .iter()
            .map(|p| (p.id, p.cpu_time))
            .collect();
        for p in &mut self.processes {
            // A process missing from the earlier reading has started since.
            p.cpu = share(p.cpu_time, before.get(&p.id).copied().unwrap_or(0));
        }
        self.system.cpu = Some(ALL_CPU - share(self.idle_time, earlier.idle_time));
    }
}

pub fn snapshot() -> io::Result<Snapshot> {
    let (processes, idle_time) = processes()?;
    let mut clock = 0;
    // SAFETY: clock is writable.
    if unsafe { QueryUnbiasedInterruptTime(&mut clock) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Snapshot {
        processes,
        system: system_memory()?,
        clock,
        idle_time,
    })
}

/// The number of logical processors.
pub fn processors() -> u32 {
    // SAFETY: the call takes no pointers.
    unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) }
}

/// Lists every process, and the idle time, with one system call. Unlike opening each process, this
/// includes protected and other users' processes without elevation.
fn processes() -> io::Result<(Vec<Process>, u64)> {
    // u64 elements keep the buffer aligned for the records.
    let mut buffer = vec![0u64; 128 * 1024];
    loop {
        let bytes = buffer.len() * size_of::<u64>();
        let mut needed = 0;
        // SAFETY: the buffer is writable for the length given.
        let status = unsafe {
            NtQuerySystemInformation(
                SystemProcessInformation,
                buffer.as_mut_ptr().cast(),
                bytes as u32,
                &mut needed,
            )
        };
        if status == STATUS_INFO_LENGTH_MISMATCH {
            // Leave room for processes that start before the next call.
            let target = (needed as usize).max(bytes) + 256 * 1024;
            buffer.resize(target.div_ceil(size_of::<u64>()), 0);
            continue;
        }
        if status < 0 {
            return Err(io::Error::other(format!(
                "NtQuerySystemInformation failed: {status:#010x}"
            )));
        }
        break;
    }

    let mut result = Vec::with_capacity(512);
    let mut idle_time = 0;
    let mut record = buffer.as_ptr().cast::<u8>();
    loop {
        // SAFETY: Windows filled the buffer with a chain of aligned records, and
        // each image name points into the same buffer.
        let (info, name) = unsafe {
            let info = &*record.cast::<SYSTEM_PROCESS_INFORMATION>();
            (info, unicode_string(&info.ImageName))
        };
        let pid = info.UniqueProcessId as usize as u32;
        let reserved = |offset| reserved_i64(&info.Reserved1, offset);
        let cpu_time = (reserved(32) + reserved(40)).max(0) as u64;
        // PID 0 is not a real process. It counts the time that processors are idle.
        if pid == 0 {
            idle_time = cpu_time;
        } else {
            result.push(Process {
                id: ProcessId {
                    pid,
                    created: reserved(24),
                },
                parent_pid: info.Reserved2 as usize as u32,
                name,
                private_working_set: reserved(0).max(0) as u64,
                commit: info.PrivatePageCount as u64,
                cpu_time,
                cpu: 0,
                threads: info.NumberOfThreads,
                handles: info.HandleCount,
            });
        }
        if info.NextEntryOffset == 0 {
            return Ok((result, idle_time));
        }
        // SAFETY: a non-zero offset leads to the next record in the buffer.
        record = unsafe { record.add(info.NextEntryOffset as usize) };
    }
}

/// `Reserved1` holds WorkingSetPrivateSize at offset 0, CreateTime at 24, UserTime
/// at 32 and KernelTime at 40. The SDK header leaves them unnamed, but the layout
/// has been stable since Vista.
fn reserved_i64(reserved: &[u8; 48], offset: usize) -> i64 {
    i64::from_ne_bytes(reserved[offset..offset + 8].try_into().unwrap())
}

/// # Safety
/// `Buffer` must be null or valid for `Length` bytes.
unsafe fn unicode_string(s: &UNICODE_STRING) -> String {
    if s.Buffer.is_null() {
        return String::new();
    }
    let units = unsafe { std::slice::from_raw_parts(s.Buffer, s.Length as usize / 2) };
    String::from_utf16_lossy(units)
}

fn system_memory() -> io::Result<System> {
    let mut info = PERFORMANCE_INFORMATION::default();
    // SAFETY: info is writable and its true size is passed.
    let ok =
        unsafe { K32GetPerformanceInfo(&mut info, size_of::<PERFORMANCE_INFORMATION>() as u32) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let bytes = |pages: usize| pages as u64 * info.PageSize as u64;
    Ok(System {
        physical_used: bytes(info.PhysicalTotal.saturating_sub(info.PhysicalAvailable)),
        physical_total: bytes(info.PhysicalTotal),
        commit_used: bytes(info.CommitTotal),
        commit_limit: bytes(info.CommitLimit),
        cpu: None,
    })
}

/// The command line of a running process, or None if Windows denies access.
pub fn command_line(pid: u32) -> Option<String> {
    const PROCESS_COMMAND_LINE_INFORMATION: i32 = 60;
    // SAFETY: the handle is checked and closed. The buffer is aligned, writable
    // for the length given, and holds a UNICODE_STRING that points into itself.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        // The longest UNICODE_STRING is 64 KB, plus its header.
        let mut buffer = vec![0u64; 8 * 1024 + 16];
        let status = NtQueryInformationProcess(
            process,
            PROCESS_COMMAND_LINE_INFORMATION,
            buffer.as_mut_ptr().cast::<c_void>(),
            (buffer.len() * size_of::<u64>()) as u32,
            null_mut(),
        );
        CloseHandle(process);
        let text = (status >= 0).then(|| unicode_string(&*buffer.as_ptr().cast()))?;
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_contains_this_process() {
        let ballast = vec![1u8; 64 << 20];
        let snapshot = snapshot().unwrap();
        let me = snapshot
            .processes
            .iter()
            .find(|p| p.id.pid == std::process::id())
            .expect("this process is listed");
        let exe = std::env::current_exe().unwrap();
        assert_eq!(me.name, exe.file_name().unwrap().to_string_lossy());
        assert!(me.private_working_set >= ballast.len() as u64);
        assert!(me.commit >= ballast.len() as u64);
        assert!(me.id.created > 0 && me.threads > 0);
        assert!(snapshot.processes.iter().any(|p| p.id.pid == me.parent_pid));

        let total: u64 = snapshot
            .processes
            .iter()
            .map(|p| p.private_working_set)
            .sum();
        assert!(total < snapshot.system.physical_total);
    }

    fn reading(clock: u64, idle_time: u64, used: &[(u32, u64)]) -> Snapshot {
        let process = |&(pid, cpu_time): &(u32, u64)| Process {
            id: ProcessId { created: 1, pid },
            parent_pid: 0,
            name: String::new(),
            private_working_set: 0,
            commit: 0,
            cpu_time,
            cpu: 0,
            threads: 1,
            handles: 1,
        };
        Snapshot {
            processes: used.iter().map(process).collect(),
            clock,
            idle_time,
            ..Default::default()
        }
    }

    #[test]
    fn cpu_is_the_share_of_all_processors_between_readings() {
        let first = reading(1_000, 5_000, &[(1, 900), (2, 50)]);
        // 4 processors for 100 units of time can do 400 units of work.
        let mut second = reading(1_100, 5_200, &[(1, 1_000), (2, 50), (3, 40)]);
        second.measure_cpu(&first, 4);
        let shares: Vec<u64> = second.processes.iter().map(|p| p.cpu).collect();
        assert_eq!(shares, [250_000, 0, 100_000]);
        assert_eq!(second.system.cpu, Some(500_000));
    }

    #[test]
    fn cpu_needs_two_readings() {
        let mut first = reading(1_000, 5_000, &[(1, 900)]);
        first.measure_cpu(&Snapshot::default(), 4);
        assert_eq!((first.processes[0].cpu, first.system.cpu), (0, None));
        let mut again = first.clone();
        again.measure_cpu(&first, 4);
        assert_eq!(again.system.cpu, None);
    }

    #[test]
    fn measures_its_own_cpu_use() {
        let first = snapshot().unwrap();
        let start = std::time::Instant::now();
        while start.elapsed().as_millis() < 400 {
            std::hint::black_box(start);
        }
        let mut second = snapshot().unwrap();
        second.measure_cpu(&first, processors());
        let me = std::process::id();
        let me = second.processes.iter().find(|p| p.id.pid == me).unwrap();
        let one_processor = ALL_CPU / processors() as u64;
        assert!(me.cpu > one_processor / 4, "{} of {one_processor}", me.cpu);
        assert!(second.system.cpu.unwrap() >= me.cpu / 2);
    }

    #[test]
    fn reads_own_command_line() {
        let line = command_line(std::process::id()).unwrap();
        assert!(line.contains("process_treemap"), "{line}");
    }
}
