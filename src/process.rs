//! Reads process and system memory figures from Windows.

use std::{ffi::c_void, io, mem::size_of, ptr::null_mut};
use windows_sys::{
    Wdk::System::{
        SystemInformation::{NtQuerySystemInformation, SystemProcessInformation},
        Threading::NtQueryInformationProcess,
    },
    Win32::{
        Foundation::{CloseHandle, STATUS_INFO_LENGTH_MISMATCH, UNICODE_STRING},
        System::{
            ProcessStatus::{K32GetPerformanceInfo, PERFORMANCE_INFORMATION},
            Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
            WindowsProgramming::SYSTEM_PROCESS_INFORMATION,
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
    pub threads: u32,
    pub handles: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemMemory {
    pub physical_used: u64,
    pub physical_total: u64,
    pub commit_used: u64,
    pub commit_limit: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub processes: Vec<Process>,
    pub system: SystemMemory,
}

pub fn snapshot() -> io::Result<Snapshot> {
    Ok(Snapshot {
        processes: processes()?,
        system: system_memory()?,
    })
}

/// Lists every process with one system call. Unlike opening each process, this
/// includes protected and other users' processes without elevation.
fn processes() -> io::Result<Vec<Process>> {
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
    let mut record = buffer.as_ptr().cast::<u8>();
    loop {
        // SAFETY: Windows filled the buffer with a chain of aligned records, and
        // each image name points into the same buffer.
        let (info, name) = unsafe {
            let info = &*record.cast::<SYSTEM_PROCESS_INFORMATION>();
            (info, unicode_string(&info.ImageName))
        };
        let pid = info.UniqueProcessId as usize as u32;
        // PID 0 is the idle process, which is not a real one.
        if pid != 0 {
            result.push(Process {
                id: ProcessId {
                    pid,
                    created: reserved_i64(&info.Reserved1, 24),
                },
                parent_pid: info.Reserved2 as usize as u32,
                name,
                private_working_set: reserved_i64(&info.Reserved1, 0).max(0) as u64,
                commit: info.PrivatePageCount as u64,
                threads: info.NumberOfThreads,
                handles: info.HandleCount,
            });
        }
        if info.NextEntryOffset == 0 {
            return Ok(result);
        }
        // SAFETY: a non-zero offset leads to the next record in the buffer.
        record = unsafe { record.add(info.NextEntryOffset as usize) };
    }
}

/// `Reserved1` holds WorkingSetPrivateSize at offset 0 and CreateTime at 24. The
/// SDK header leaves them unnamed, but the layout has been stable since Vista.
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

fn system_memory() -> io::Result<SystemMemory> {
    let mut info = PERFORMANCE_INFORMATION::default();
    // SAFETY: info is writable and its true size is passed.
    let ok =
        unsafe { K32GetPerformanceInfo(&mut info, size_of::<PERFORMANCE_INFORMATION>() as u32) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let bytes = |pages: usize| pages as u64 * info.PageSize as u64;
    Ok(SystemMemory {
        physical_used: bytes(info.PhysicalTotal.saturating_sub(info.PhysicalAvailable)),
        physical_total: bytes(info.PhysicalTotal),
        commit_used: bytes(info.CommitTotal),
        commit_limit: bytes(info.CommitLimit),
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

    #[test]
    fn reads_own_command_line() {
        let line = command_line(std::process::id()).unwrap();
        assert!(line.contains("mem_treemap"), "{line}");
    }
}
