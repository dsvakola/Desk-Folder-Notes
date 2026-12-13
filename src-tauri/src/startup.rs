//! Start at sign-in through a Task Scheduler "at log on" task. Windows delays programs in the
//! Run registry key for several seconds after sign-in; a log-on task starts at once, so the
//! tray icon appears sooner. The task belongs to the current user and needs no administrator
//! rights. If it cannot be made, the Run entry stays in use.

#[cfg(windows)]
pub use imp::{remove_legacy, remove_logon_task, set_logon_task};

#[cfg(not(windows))]
pub fn set_logon_task(_exe: &std::path::Path, _args: &str) -> bool {
    false
}
#[cfg(not(windows))]
pub fn remove_logon_task() {}
#[cfg(not(windows))]
pub fn remove_legacy() {}

#[cfg(windows)]
mod imp {
    use std::path::Path;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    };
    use windows::Win32::System::TaskScheduler::{
        IExecAction, ILogonTrigger, ITaskService, TASK_ACTION_EXEC, TASK_CREATE_OR_UPDATE,
        TASK_INSTANCES_IGNORE_NEW, TASK_LOGON_INTERACTIVE_TOKEN, TASK_RUNLEVEL_LUA,
        TASK_TRIGGER_LOGON, TaskScheduler,
    };
    use windows::Win32::System::Variant::VARIANT;
    use windows::core::{BSTR, Result};

    const TASK_NAME: &str = "Desk and Folder Notes Start";
    /// Start-up entries made by the program's earlier name.
    const LEGACY_TASK: &str = "Memory Notes Start";
    const LEGACY_RUN_VALUE: &str = "Memory Notes";

    fn user_name() -> String {
        let name = std::env::var("USERNAME").unwrap_or_default();
        match std::env::var("USERDOMAIN") {
            Ok(d) if !d.is_empty() && !name.is_empty() => format!("{d}\\{name}"),
            _ => name,
        }
    }

    /// Runs `f` on its own thread with COM started, and returns its result.
    fn with_com<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Option<T> {
        std::thread::spawn(move || {
            // SAFETY: COM is started and stopped on this thread only.
            unsafe {
                let started = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
                let r = f().ok();
                if started {
                    CoUninitialize();
                }
                r
            }
        })
        .join()
        .ok()
        .flatten()
    }

    /// Creates or updates the at-log-on task that starts `exe` with `args`.
    /// Returns whether the task is in place.
    pub fn set_logon_task(exe: &Path, args: &str) -> bool {
        let exe = exe.display().to_string();
        let args = args.to_string();
        let user = user_name();
        if user.is_empty() {
            return false;
        }
        with_com(move || {
            // SAFETY: plain Task Scheduler COM calls on this thread.
            unsafe {
                let svc: ITaskService =
                    CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
                let none = VARIANT::default();
                svc.Connect(&none, &none, &none, &none)?;
                let folder = svc.GetFolder(&BSTR::from("\\"))?;
                let def = svc.NewTask(0)?;

                let principal = def.Principal()?;
                principal.SetUserId(&BSTR::from(user.as_str()))?;
                principal.SetLogonType(TASK_LOGON_INTERACTIVE_TOKEN)?;
                principal.SetRunLevel(TASK_RUNLEVEL_LUA)?;

                let settings = def.Settings()?;
                settings.SetDisallowStartIfOnBatteries(false.into())?;
                settings.SetStopIfGoingOnBatteries(false.into())?;
                settings.SetStartWhenAvailable(true.into())?;
                settings.SetMultipleInstances(TASK_INSTANCES_IGNORE_NEW)?;
                // No time limit: the program stays in the tray.
                settings.SetExecutionTimeLimit(&BSTR::from("PT0S"))?;

                let trigger = def.Triggers()?.Create(TASK_TRIGGER_LOGON)?;
                let logon: ILogonTrigger = windows::core::Interface::cast(&trigger)?;
                logon.SetUserId(&BSTR::from(user.as_str()))?;

                let action = def.Actions()?.Create(TASK_ACTION_EXEC)?;
                let exec: IExecAction = windows::core::Interface::cast(&action)?;
                exec.SetPath(&BSTR::from(exe.as_str()))?;
                exec.SetArguments(&BSTR::from(args.as_str()))?;

                folder.RegisterTaskDefinition(
                    &BSTR::from(TASK_NAME),
                    &def,
                    TASK_CREATE_OR_UPDATE.0,
                    &VARIANT::from(BSTR::from(user.as_str())),
                    &none,
                    TASK_LOGON_INTERACTIVE_TOKEN,
                    &none,
                )?;
                Ok(true)
            }
        })
        .unwrap_or(false)
    }

    /// Removes the log-on task (nothing happens if there is none).
    pub fn remove_logon_task() {
        delete_task(TASK_NAME);
    }

    /// Removes the start-up task and Run entry of the earlier program name.
    pub fn remove_legacy() {
        delete_task(LEGACY_TASK);
        use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteKeyValueW};
        use windows::core::HSTRING;
        let key = HSTRING::from(r"Software\Microsoft\Windows\CurrentVersion\Run");
        let name = HSTRING::from(LEGACY_RUN_VALUE);
        // SAFETY: both strings stay alive for the call; a missing value is not an error here.
        unsafe {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, &name);
        }
    }

    fn delete_task(name: &'static str) {
        let _ = with_com(move || {
            // SAFETY: plain Task Scheduler COM calls on this thread.
            unsafe {
                let svc: ITaskService =
                    CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
                let none = VARIANT::default();
                svc.Connect(&none, &none, &none, &none)?;
                let folder = svc.GetFolder(&BSTR::from("\\"))?;
                folder.DeleteTask(&BSTR::from(name), 0)?;
                Ok(())
            }
        });
    }
}
