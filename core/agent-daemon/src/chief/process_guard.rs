//! Each trusted one-shot process gets an independent OS job. If the daemon dies
//! or unwinds, closing the last job handle also tears down the child.
use super::*;
use std::process::Child;

#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::JobObjects::*,
};
#[cfg(windows)]
pub(super) struct Job(HANDLE);
#[cfg(windows)]
impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: exclusively owned and non-null, acquired once by attach.
        unsafe {
            CloseHandle(self.0);
        }
    }
}
#[cfg(windows)]
pub(super) fn attach(child: &mut Child) -> Result<Job> {
    use std::os::windows::io::AsRawHandle;
    // SAFETY: unnamed, non-inheritable handle. The limits buffer and raw child
    // handle remain valid for the whole synchronous call.
    let result = unsafe {
        let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if h.is_null() {
            None
        } else {
            let job = Job(h);
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags =
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
            limits.BasicLimitInformation.ActiveProcessLimit = 1;
            if SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&limits) as u32,
            ) != 0
                && AssignProcessToJobObject(job.0, child.as_raw_handle()) != 0
            {
                Some(job)
            } else {
                None
            }
        }
    };
    result.ok_or_else(|| {
        let _ = child.kill();
        let _ = child.wait();
        Error::Denied
    })
}
#[cfg(not(windows))]
pub(super) fn attach(child: &mut Child) -> Result<()> {
    let _ = child.kill();
    let _ = child.wait();
    Err(Error::Denied)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    #[test]
    fn releasing_job_reaps_live_worker() {
        // The subprocess invokes only this test and cannot recursively spawn.
        if std::env::var_os("HARNESS_TEST_JOB_CHILD").is_some() {
            println!("worker-alive");
            std::thread::sleep(Duration::from_secs(15));
            return;
        }
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "--nocapture",
                "chief::process_guard::tests::releasing_job_reaps_live_worker",
            ])
            .env("HARNESS_TEST_JOB_CHILD", "1")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let job = attach(&mut child).unwrap();
        use std::io::BufRead;
        let stream = child.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let ready = std::io::BufReader::new(stream)
                .lines()
                .map_while(std::result::Result::ok)
                .any(|s| s.contains("worker-alive"));
            let _ = tx.send(ready);
        });
        assert_eq!(rx.recv_timeout(Duration::from_secs(4)), Ok(true));
        assert!(child.try_wait().unwrap().is_none());
        drop(job);
        let until = std::time::Instant::now() + Duration::from_secs(4);
        loop {
            // Closing the job can report exit code zero. Require a witnessed
            // running worker and actual exit well before its 15 s sleep ends.
            if child.try_wait().unwrap().is_some() {
                return;
            }
            if std::time::Instant::now() >= until {
                let _ = child.kill();
                let _ = child.wait();
                panic!("orphaned worker");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
