//! Roblox processes: listing them, ending them, and reading how they ended.

use super::ffi::{from_wide, last_error, own};
use super::window;
use crate::backend::{Priority, ProcessInfo};
use crate::error::{Action, BackendError};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::process::Child;
use std::time::Duration;
use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, ERROR_NO_MORE_FILES, FILETIME, HANDLE,
    WAIT_OBJECT_0,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows_sys::Win32::System::Threading::{
    BELOW_NORMAL_PRIORITY_CLASS, GetExitCodeProcess, GetProcessTimes, NORMAL_PRIORITY_CLASS,
    OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION,
    PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, QueryFullProcessImageNameW, SetPriorityClass,
    TerminateProcess, WaitForSingleObject,
};
use windows_sys::core::BOOL;

pub const PLAYER: &str = "RobloxPlayerBeta.exe";
/// The Microsoft Store build, which shares its name with other Store apps.
const STORE_PLAYER: &str = "Windows10Universal.exe";

struct Tracked {
    handle: OwnedHandle,
    path: String,
    /// The last scan already left it out, so its exit code has been read by now.
    left_out: bool,
}

/// Keeps a handle to every client it knows. That keeps the exit code readable after the end, and
/// stops Windows from giving the process id to another program meanwhile.
#[derive(Default)]
pub struct Processes {
    tracked: HashMap<u32, Tracked>,
}

impl Processes {
    pub fn scan(&mut self) -> Result<Vec<ProcessInfo>, BackendError> {
        self.scan_for(&[PLAYER, STORE_PLAYER])
    }

    fn scan_for(&mut self, names: &[&str]) -> Result<Vec<ProcessInfo>, BackendError> {
        let mut found: Vec<ProcessInfo> = Vec::new();
        for (pid, name) in running()? {
            if names.iter().any(|wanted| name.eq_ignore_ascii_case(wanted)) {
                found.extend(self.inspect(pid, name));
            }
        }
        self.tracked.retain(|pid, process| {
            let listed = found.iter().any(|client| client.pid == *pid);
            let done = process.left_out;
            process.left_out = !listed && has_ended(&process.handle);
            !done
        });

        if !found.is_empty() {
            let pids: Vec<u32> = found.iter().map(|client| client.pid).collect();
            let windows = window::of(&pids);
            for client in &mut found {
                let main = windows
                    .iter()
                    .filter(|window| window.pid == client.pid)
                    .max_by_key(|window| window.title.to_ascii_lowercase().contains("roblox"));
                if let Some(main) = main {
                    client.window = Some(main.handle);
                    client.title.clone_from(&main.title);
                }
            }
        }
        Ok(found)
    }

    fn inspect(&mut self, pid: u32, name: String) -> Option<ProcessInfo> {
        if let Entry::Vacant(slot) = self.tracked.entry(pid) {
            match open(pid, PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION) {
                Ok(handle) => {
                    let path = image_path(&handle);
                    if !is_roblox(&name, &path) {
                        return None;
                    }
                    slot.insert(Tracked {
                        handle,
                        path,
                        left_out: false,
                    });
                }
                Err(ERROR_INVALID_PARAMETER) => return None,
                // Runs as administrator or for someone else, so Windows shows nothing but the name.
                Err(_) => {
                    return is_roblox(&name, "").then(|| ProcessInfo {
                        pid,
                        name,
                        ..ProcessInfo::default()
                    });
                }
            }
        }
        let process = self.tracked.get(&pid)?;
        if has_ended(&process.handle) {
            return None;
        }
        let (cpu_time, uptime) = times(&process.handle).unzip();
        Some(ProcessInfo {
            pid,
            name,
            path: process.path.clone(),
            memory: memory(&process.handle),
            cpu_time,
            uptime: uptime.flatten(),
            ..ProcessInfo::default()
        })
    }

    /// Follows a process we started ourselves, and returns its id.
    pub fn track(&mut self, child: Child) -> u32 {
        let pid = child.id();
        let handle = OwnedHandle::from(child);
        let process = Tracked {
            path: image_path(&handle),
            handle,
            left_out: false,
        };
        self.tracked.insert(pid, process);
        pid
    }

    /// Readable from the moment a process ends until the second scan after that.
    pub fn exit_code(&self, pid: u32) -> Option<u32> {
        let process = self.tracked.get(&pid)?;
        if !has_ended(&process.handle) {
            return None;
        }
        let mut code = 0;
        // SAFETY: the handle is open and allows queries.
        let read = unsafe { GetExitCodeProcess(process.handle.as_raw_handle(), &mut code) };
        (read != 0).then_some(code)
    }

    pub fn kill(&self, pid: u32) -> Result<(), BackendError> {
        self.change(pid, Action::CloseClient, PROCESS_TERMINATE, |process| {
            // SAFETY: the handle is open and allows this.
            unsafe { TerminateProcess(process, 1) }
        })
    }

    pub fn set_priority(&self, pid: u32, priority: Priority) -> Result<(), BackendError> {
        let class = match priority {
            Priority::Normal => NORMAL_PRIORITY_CLASS,
            Priority::BelowNormal => BELOW_NORMAL_PRIORITY_CLASS,
        };
        self.change(
            pid,
            Action::ChangePriority,
            PROCESS_SET_INFORMATION,
            |process| {
                // SAFETY: the handle is open and allows this.
                unsafe { SetPriorityClass(process, class) }
            },
        )
    }

    fn change(
        &self,
        pid: u32,
        action: Action,
        access: PROCESS_ACCESS_RIGHTS,
        call: impl FnOnce(HANDLE) -> BOOL,
    ) -> Result<(), BackendError> {
        let known = self.tracked.get(&pid);
        if known.is_some_and(|process| has_ended(&process.handle)) {
            return Err(BackendError::ProcessGone);
        }
        let process = open(pid, access).map_err(|code| match code {
            ERROR_INVALID_PARAMETER => BackendError::ProcessGone,
            code => BackendError::Os { action, code },
        })?;
        if call(process.as_raw_handle()) != 0 {
            return Ok(());
        }
        Err(match last_error() {
            // We just got this very access, so only a process on its way out can deny it.
            ERROR_ACCESS_DENIED => BackendError::ProcessGone,
            code => BackendError::Os { action, code },
        })
    }
}

/// Without a readable path the Store build can't be told apart, and closing the wrong app would be
/// worse than missing a client.
fn is_roblox(name: &str, path: &str) -> bool {
    !name.eq_ignore_ascii_case(STORE_PLAYER) || path.to_ascii_lowercase().contains("roblox")
}

/// The id and name of every process on this PC.
fn running() -> Result<Vec<(u32, String)>, BackendError> {
    let failed = |code| BackendError::Os {
        action: Action::ListProcesses,
        code,
    };
    // SAFETY: no pointers involved, and the handle is new.
    let snapshot =
        unsafe { own(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)) }.map_err(failed)?;
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut processes = Vec::new();
    // SAFETY: the handle is open, and `entry` says how large it is.
    let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) };
    while more != 0 {
        processes.push((entry.th32ProcessID, from_wide(&entry.szExeFile)));
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) };
    }
    // Half a list would make running clients look closed.
    match last_error() {
        ERROR_NO_MORE_FILES => Ok(processes),
        code => Err(failed(code)),
    }
}

fn open(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> Result<OwnedHandle, u32> {
    // SAFETY: no pointers involved, and the handle is new.
    unsafe { own(OpenProcess(access, 0, pid)) }
}

fn has_ended(process: &OwnedHandle) -> bool {
    // SAFETY: the handle is open, and waiting for zero milliseconds only looks.
    unsafe { WaitForSingleObject(process.as_raw_handle(), 0) == WAIT_OBJECT_0 }
}

/// Empty when Windows won't say.
fn image_path(process: &OwnedHandle) -> String {
    let mut path = vec![0; 32_768];
    let mut length = path.len() as u32;
    // SAFETY: the handle is open, and `length` is the size of the buffer.
    let read = unsafe {
        QueryFullProcessImageNameW(process.as_raw_handle(), 0, path.as_mut_ptr(), &mut length)
    };
    if read == 0 {
        return String::new();
    }
    from_wide(&path)
}

fn memory(process: &OwnedHandle) -> Option<u64> {
    let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let mut counters = PROCESS_MEMORY_COUNTERS::default();
    // SAFETY: the handle is open, and `size` is the size of `counters`.
    let read = unsafe { GetProcessMemoryInfo(process.as_raw_handle(), &mut counters, size) };
    (read != 0).then_some(counters.WorkingSetSize as u64)
}

/// Processor time used so far, and time since the start. The second is unknown when the clock was
/// set back since then.
fn times(process: &OwnedHandle) -> Option<(Duration, Option<Duration>)> {
    let [mut created, mut ended, mut kernel, mut user, mut now] = [FILETIME::default(); 5];
    // SAFETY: the handle is open, and the times outlive the call.
    let read = unsafe {
        GetProcessTimes(
            process.as_raw_handle(),
            &mut created,
            &mut ended,
            &mut kernel,
            &mut user,
        )
    };
    if read == 0 {
        return None;
    }
    // SAFETY: `now` outlives the call.
    unsafe { GetSystemTimePreciseAsFileTime(&mut now) };
    let uptime = ticks(now).checked_sub(ticks(created)).map(span);
    Some((span(ticks(kernel) + ticks(user)), uptime))
}

fn ticks(time: FILETIME) -> u64 {
    u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
}

/// A tick is 100 nanoseconds.
fn span(ticks: u64) -> Duration {
    Duration::from_nanos(ticks * 100)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};
    use std::thread;
    use std::time::Instant;
    use windows_sys::Win32::System::Threading::{CREATE_NO_WINDOW, GetPriorityClass};

    const PATIENCE: Duration = Duration::from_secs(20);

    /// A console program without a console, so nothing shows up on screen.
    fn hidden(program: &str, args: &[&str]) -> Child {
        let system = std::env::var_os("SystemRoot").expect("Windows sets it");
        let program = PathBuf::from(system).join("System32").join(program);
        Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .unwrap()
    }

    fn eventually<T>(mut look: impl FnMut() -> Option<T>) -> T {
        let started = Instant::now();
        loop {
            if let Some(found) = look() {
                return found;
            }
            assert!(started.elapsed() < PATIENCE, "it never happened");
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Stands in for a client: it runs until it is ended, and this process owns it.
    struct Stand(Child);

    impl Stand {
        const NAMES: &[&str] = &["ping.exe"];

        fn new() -> Self {
            Stand(hidden("ping.exe", &["-n", "120", "127.0.0.1"]))
        }

        fn pid(&self) -> u32 {
            self.0.id()
        }

        fn scan(&self, processes: &mut Processes) -> Option<ProcessInfo> {
            let found = processes.scan_for(Self::NAMES).unwrap();
            found.into_iter().find(|client| client.pid == self.pid())
        }

        fn wait_for_the_end(&mut self) {
            eventually(|| self.0.try_wait().unwrap());
        }
    }

    impl Drop for Stand {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    fn a_running_process_is_listed_with_its_numbers() {
        let stand = Stand::new();
        let mut processes = Processes::default();
        let client = stand.scan(&mut processes).expect("it runs");
        assert!(client.name.eq_ignore_ascii_case("ping.exe"));
        assert!(
            client
                .path
                .to_ascii_lowercase()
                .ends_with(r"\system32\ping.exe")
        );
        assert!(client.memory.is_some_and(|bytes| bytes > 100_000));
        assert!(client.cpu_time.is_some_and(|time| time < PATIENCE));
        assert!(client.uptime.is_some_and(|time| time < PATIENCE));
        assert_eq!((client.window, client.title.as_str()), (None, ""));
        assert_eq!(processes.exit_code(stand.pid()), None);

        thread::sleep(Duration::from_millis(50));
        let later = stand.scan(&mut processes).expect("it still runs");
        assert!(later.uptime > client.uptime);
    }

    #[test]
    fn an_ended_process_leaves_the_list_and_then_its_exit_code() {
        let mut stand = Stand::new();
        let mut processes = Processes::default();
        assert!(stand.scan(&mut processes).is_some());
        processes.kill(stand.pid()).unwrap();
        stand.wait_for_the_end();
        // Before, right after and long after a scan noticed.
        assert_eq!(processes.exit_code(stand.pid()), Some(1));
        assert_eq!(stand.scan(&mut processes), None);
        assert_eq!(processes.exit_code(stand.pid()), Some(1));
        assert_eq!(processes.kill(stand.pid()), Err(BackendError::ProcessGone));
        assert_eq!(stand.scan(&mut processes), None);
        assert_eq!(processes.exit_code(stand.pid()), None);
        assert!(
            !processes.tracked.contains_key(&stand.pid()),
            "its handle is closed"
        );
    }

    #[test]
    fn a_process_we_never_saw_is_gone_and_not_denied() {
        let mut stand = Stand::new();
        let processes = Processes::default();
        processes.kill(stand.pid()).unwrap();
        stand.wait_for_the_end();
        // `stand` still has a handle, so the process id leads to the ended process.
        let gone = Err(BackendError::ProcessGone);
        assert_eq!(processes.kill(stand.pid()), gone);
        assert_eq!(processes.kill(u32::MAX - 3), gone);
        assert_eq!(processes.set_priority(u32::MAX - 3, Priority::Normal), gone);
        assert_eq!(processes.exit_code(stand.pid()), None);
    }

    #[test]
    fn our_own_launches_keep_their_exit_code_without_a_scan() {
        let mut processes = Processes::default();
        let pid = processes.track(hidden("cmd.exe", &["/c", "ping -n 2 127.0.0.1 & exit 7"]));
        assert_eq!(processes.exit_code(pid), None, "it takes a second");
        assert!(
            processes.tracked[&pid]
                .path
                .to_ascii_lowercase()
                .ends_with("cmd.exe")
        );
        assert_eq!(eventually(|| processes.exit_code(pid)), 7);
        processes.scan_for(&[]).unwrap();
        assert_eq!(processes.exit_code(pid), Some(7));
        processes.scan_for(&[]).unwrap();
        assert_eq!(processes.exit_code(pid), None);
    }

    #[test]
    fn a_crash_code_comes_back_whole() {
        let mut processes = Processes::default();
        let pid = processes.track(hidden("cmd.exe", &["/c", "exit -1073741819"]));
        assert_eq!(eventually(|| processes.exit_code(pid)), 0xC000_0005);
    }

    #[test]
    fn priorities_change_and_change_back() {
        let stand = Stand::new();
        let processes = Processes::default();
        for (priority, class) in [
            (Priority::BelowNormal, BELOW_NORMAL_PRIORITY_CLASS),
            (Priority::Normal, NORMAL_PRIORITY_CLASS),
        ] {
            processes.set_priority(stand.pid(), priority).unwrap();
            // SAFETY: the child is still owned by `stand`, so its handle is open.
            let now = unsafe { GetPriorityClass(stand.0.as_raw_handle()) };
            assert_eq!(now, class);
        }
    }

    #[test]
    fn processes_we_cant_read_are_listed_anyway() {
        // It runs on every Windows, and only administrators may look inside.
        let found = Processes::default().scan_for(&["csrss.exe"]).unwrap();
        assert!(!found.is_empty());
        for process in found.iter().filter(|process| process.path.is_empty()) {
            assert!(process.pid > 0 && !process.name.is_empty());
            let details = (process.memory, process.cpu_time, process.uptime);
            assert_eq!(details, (None, None, None));
        }
    }

    #[test]
    fn a_real_scan_only_finds_roblox() {
        let found = Processes::default().scan().unwrap();
        for client in found {
            let known = [PLAYER, STORE_PLAYER];
            assert!(
                known
                    .iter()
                    .any(|name| client.name.eq_ignore_ascii_case(name))
            );
        }
    }

    #[test]
    fn the_store_build_only_counts_inside_a_roblox_package() {
        let store =
            r"C:\Program Files\WindowsApps\ROBLOXCORPORATION.ROBLOX_2.6_x64\Windows10Universal.exe";
        let other = r"C:\Program Files\WindowsApps\Contoso.Notes_1.0_x64\Windows10Universal.exe";
        assert!(is_roblox("Windows10Universal.exe", store));
        assert!(!is_roblox("Windows10Universal.exe", other));
        assert!(!is_roblox("Windows10Universal.exe", ""));
        assert!(is_roblox("RobloxPlayerBeta.exe", ""));
        assert!(is_roblox(
            "robloxplayerbeta.exe",
            r"D:\Games\Player\RobloxPlayerBeta.exe"
        ));
    }
}
