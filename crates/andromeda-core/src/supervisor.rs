use std::fs;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use crate::error::{AndromedaError, Result};
use crate::resources::sample_emulator_processes;

/// Supervises a spawned emulator process tree so dying or dropping guarantees
/// cleanup of emulator + qemu + netsimd child processes.
pub struct ProcessGuard {
    child: Child,
    #[cfg(windows)]
    job: Option<JobHandle>,
}

#[cfg(windows)]
struct JobHandle(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
unsafe impl Send for JobHandle {}

#[cfg(windows)]
impl Drop for JobHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(self.0);
            }
        }
    }
}

/// Prevents Windows from flashing a console window when spawning CLI tools
/// (`adb`, `emulator`, `avdmanager`) from a detached/GUI parent process.
pub fn hide_console_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

impl ProcessGuard {
    pub fn spawn_supervised(mut cmd: Command, stdout_log: &Path, stderr_log: &Path) -> Result<Self> {
        hide_console_window(&mut cmd);
        let out_file = fs::File::create(stdout_log)?;
        let err_file = fs::File::create(stderr_log)?;
        cmd.stdout(Stdio::from(out_file));
        cmd.stderr(Stdio::from(err_file));

        let child = cmd.spawn().map_err(|e| {
            AndromedaError::Process(format!("Failed spawning process: {e}"))
        })?;

        #[cfg(windows)]
        let job = attach_to_kill_on_close_job(&child)?;

        Ok(Self {
            child,
            #[cfg(windows)]
            job,
        })
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn try_wait(&mut self) -> Result<Option<std::process::ExitStatus>> {
        Ok(self.child.try_wait()?)
    }

    pub fn terminate(&mut self) -> Result<()> {
        #[cfg(windows)]
        if let Some(job) = self.job.take() {
            unsafe {
                windows_sys::Win32::System::JobObjects::TerminateJobObject(job.0, 1);
            }
            drop(job);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        Ok(())
    }
}

impl Drop for ProcessGuard {
    fn drop(&mut self) {
        let _ = self.terminate();
    }
}

#[cfg(windows)]
fn attach_to_kill_on_close_job(child: &Child) -> Result<Option<JobHandle>> {
    use std::mem::size_of;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };

    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return Err(AndromedaError::Process(format!(
                "CreateJobObjectW failed: {}",
                std::io::Error::last_os_error()
            )));
        }

        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;

        if SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&mut info as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        ) == 0
        {
            let err = std::io::Error::last_os_error();
            windows_sys::Win32::Foundation::CloseHandle(job);
            return Err(AndromedaError::Process(format!(
                "SetInformationJobObject failed: {err}"
            )));
        }

        let proc_handle = child.as_raw_handle() as windows_sys::Win32::Foundation::HANDLE;
        if AssignProcessToJobObject(job, proc_handle) == 0 {
            let err = std::io::Error::last_os_error();
            windows_sys::Win32::Foundation::CloseHandle(job);
            return Err(AndromedaError::Process(format!(
                "AssignProcessToJobObject failed: {err}"
            )));
        }

        Ok(Some(JobHandle(job)))
    }
}

/// Clears stale AVD `.lock` files only when no emulator/QEMU processes are running.
pub fn clear_stale_avd_locks(avd_dir: &Path) -> Result<usize> {
    if !sample_emulator_processes()?.is_empty() {
        return Ok(0);
    }
    let mut removed = 0usize;
    let Ok(entries) = fs::read_dir(avd_dir) else {
        return Ok(0);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.ends_with(".lock") {
            if path.is_dir() {
                if fs::remove_dir_all(&path).is_ok() {
                    removed += 1;
                }
            } else if fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
    }
    Ok(removed)
}

