//! `bin\nuzky.exe` of the Windows installer: a terminal does not wait for `nuzky-app.exe`, which is made for a window, so
//! this small program starts it as `nuzky-app cli`, waits and passes on how it ended. It has a folder of its own, as the
//! one of the app holds FFmpeg's libraries, which other programs would find on `PATH`.

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    match run() {
        Ok(code) => std::process::exit(code),
        Err(error) => {
            eprintln!("Error: Nuzky could not start: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(windows)]
fn run() -> std::io::Result<i32> {
    use std::os::windows::io::AsRawHandle;
    use std::process::Command;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
    };

    let here = std::env::current_exe()?;
    let app = here.ancestors().nth(2).unwrap_or(&here).join("nuzky-app.exe");
    let mut nuzky = Command::new(app).arg("cli").args(std::env::args_os().skip(1)).spawn()?;
    // Whoever ends this program, such as a script that waited too long, ends Nuzky with it.
    // SAFETY: the structure is the one this class of information takes, and the job's handle stays open until the end.
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        );
        AssignProcessToJobObject(job, nuzky.as_raw_handle());
    }
    Ok(nuzky.wait()?.code().unwrap_or(1))
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Only Nuzky's Windows installer has this program.");
}
