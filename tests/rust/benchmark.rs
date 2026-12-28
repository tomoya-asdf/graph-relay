//! 本番 CLI と共通モックのプロセス起動時間を含めて測定する。
use super::App;
use grelay_core::{J, obj};
use std::{collections::BTreeSet, io::Read, process::Stdio, time::Instant};

pub fn run(app: &App, n: usize) {
    app.ok(&["auth", "login", "--device-code"]);
    for mode in ["direct", "host"] {
        let begin = Instant::now();
        let (server, start) = if mode == "host" {
            let info = app.ok(&["host", "start"]);
            (info["pid"].n().unwrap(), begin.elapsed().as_micros() as u64)
        } else {
            (0, 0)
        };
        let mut workers = BTreeSet::new();
        let mut samples = Vec::with_capacity(n + 1);
        #[cfg(windows)]
        let (mut cpu, mut peak) = (0u64, 0u64);
        for index in 0..=n {
            let begin = Instant::now();
            let mut proc = app
                .cmd()
                .args(["get", "/me", "--mode", mode])
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            assert!(proc.wait().unwrap().success());
            samples.push(begin.elapsed().as_micros() as u64);
            let mut out = String::new();
            proc.stdout
                .take()
                .unwrap()
                .read_to_string(&mut out)
                .unwrap();
            if index > 0 {
                workers.insert(J::parse(&out).unwrap()["pid"].n().unwrap());
                #[cfg(windows)]
                {
                    let (us, bytes) = windows::metrics(&proc);
                    cpu += us;
                    peak = peak.max(bytes);
                }
            }
        }
        let first = samples.remove(0);
        samples.sort_unstable();
        let report = obj!("mode"=>mode,"n"=>n as u64,"hostStartUs"=>start,"coldUs"=>first,
            "averageUs"=>samples.iter().sum::<u64>()/n as u64,"medianUs"=>(samples[(n-1)/2]+samples[n/2])/2,
            "p95Us"=>samples[(95*n).div_ceil(100)-1],"workerCount"=>workers.len() as u64);
        #[cfg(windows)]
        let report = {
            let mut report = report;
            report.set("cliCpuTotalUs", cpu);
            report.set("cliPeakBytes", peak);
            let resident = if server == 0 {
                0
            } else {
                windows::resident(server) + windows::resident(*workers.first().unwrap())
            };
            report.set("residentBytes", resident);
            report
        };
        #[cfg(not(windows))]
        let _ = server;
        println!("{report}");
    }
}

#[cfg(windows)]
mod windows {
    use std::{os::windows::io::AsRawHandle, process::Child};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, FILETIME, HANDLE},
        System::{
            ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ},
        },
    };

    fn memory(handle: HANDLE) -> PROCESS_MEMORY_COUNTERS {
        let mut counters = PROCESS_MEMORY_COUNTERS::default();
        // 呼び出し元が所有するハンドルは読み取り中有効。構造体サイズは対象 CPU に合わせる。
        let ok = unsafe {
            GetProcessMemoryInfo(
                handle,
                &mut counters,
                size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            )
        };
        assert_ne!(ok, 0, "{}", std::io::Error::last_os_error());
        counters
    }
    pub fn resident(pid: u64) -> u64 {
        let handle =
            unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid as u32) };
        assert!(!handle.is_null());
        let bytes = memory(handle).WorkingSetSize;
        unsafe { CloseHandle(handle) };
        bytes as u64
    }
    pub fn metrics(child: &Child) -> (u64, u64) {
        let handle = child.as_raw_handle();
        let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
        let ok = unsafe { GetProcessTimes(handle, &mut start, &mut end, &mut kernel, &mut user) };
        assert_ne!(ok, 0);
        let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
        (
            (ticks(kernel) + ticks(user)) / 10,
            memory(handle).PeakWorkingSetSize as u64,
        )
    }
}
