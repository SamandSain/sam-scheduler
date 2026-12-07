use crate::{ACCOUNT, DISPLAY_NAME, SERVICE_NAME};
use std::{ffi::OsString, path::Path, sync::{OnceLock, mpsc::{self, Receiver}}, time::Duration};
use windows_service::{
    define_windows_service,
    service::{
        ServiceAccess, ServiceAction, ServiceActionType, ServiceControl, ServiceControlAccept, ServiceErrorControl,
        ServiceExitCode, ServiceFailureActions, ServiceFailureResetPeriod, ServiceInfo, ServiceStartType, ServiceState,
        ServiceStatus, ServiceType,
    },
    service_control_handler::{self, ServiceControlHandlerResult},
    service_dispatcher,
    service_manager::{ServiceManager, ServiceManagerAccess},
};

const TYPE: ServiceType = ServiceType::OWN_PROCESS;

fn plain(action: &str, error: windows_service::Error) -> String {
    let detail = match &error {
        windows_service::Error::Winapi(io) => io.to_string(),
        other => other.to_string(),
    };
    format!("Windows would not {action}: {detail}. Run this command from a Command Prompt or PowerShell opened with Run as administrator.")
}

fn manager(access: ServiceManagerAccess, action: &str) -> Result<ServiceManager, String> {
    ServiceManager::local_computer(None::<&str>, access).map_err(|e| plain(action, e))
}

/// Installs the service: automatic start, restarts after a failure (after one minute, three times, the count starting
/// over after a day without one). `arguments` follow the program name when the service starts.
pub fn install(exe: &Path, arguments: &[OsString]) -> Result<String, String> {
    let manager = manager(ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE, "open the service list")?;
    let info = ServiceInfo {
        name: OsString::from(SERVICE_NAME),
        display_name: OsString::from(DISPLAY_NAME),
        service_type: TYPE,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: exe.to_path_buf(),
        launch_arguments: arguments.to_vec(),
        dependencies: vec![],
        account_name: Some(OsString::from(ACCOUNT)),
        account_password: None,
    };
    let service = manager.create_service(&info, ServiceAccess::CHANGE_CONFIG | ServiceAccess::QUERY_STATUS | ServiceAccess::START)
.map_err(|e| match e {
            windows_service::Error::Winapi(ref io) if io.raw_os_error() == Some(1073) =>
                format!("The service {SERVICE_NAME} is already installed. Remove it first with sam-server uninstall-service if you mean to install it again."),
            e => plain("install the service", e),
        })?;
    service.set_description("The SAM Scheduler shared server: shared projects, accounts, access and backups for the schedulers' desktops.")
.map_err(|e| plain("set the service's description", e))?;
    let restart = ServiceAction { action_type: ServiceActionType::Restart, delay: Duration::from_secs(60) };
    service.update_failure_actions(ServiceFailureActions {
        reset_period: ServiceFailureResetPeriod::After(Duration::from_secs(86_400)),
        reboot_msg: None,
        command: None,
        actions: Some(vec![restart.clone(), restart.clone(), restart]),
    }).map_err(|e| plain("set the service to restart after a failure", e))?;
    service.set_failure_actions_on_non_crash_failures(true).map_err(|e| plain("set the service to restart after a failure", e))?;
    Ok(format!("Installed the service \"{DISPLAY_NAME}\" (name {SERVICE_NAME}), starting automatically with Windows, running as {ACCOUNT}. It is not started yet: start it with  sc.exe start {SERVICE_NAME}  or from the Services window."))
}

/// Stops the service when it runs and removes it.
pub fn uninstall() -> Result<String, String> {
    let manager = manager(ServiceManagerAccess::CONNECT, "open the service list")?;
    let service = manager.open_service(SERVICE_NAME, ServiceAccess::QUERY_STATUS | ServiceAccess::STOP | ServiceAccess::DELETE)
.map_err(|e| match e {
            windows_service::Error::Winapi(ref io) if io.raw_os_error() == Some(1060) => format!("The service {SERVICE_NAME} is not installed. Nothing was changed."),
            e => plain("open the service", e),
        })?;
    let mut note = String::new();
    if service.query_status().map_err(|e| plain("read the service's state", e))?.current_state != ServiceState::Stopped {
        let _ = service.stop();
        for _ in 0..40 {
            if service.query_status().map(|s| s.current_state == ServiceState::Stopped).unwrap_or(true) { break; }
            std::thread::sleep(Duration::from_millis(500));
        }
        note.push_str("Stopped the service. ");
    }
    service.delete().map_err(|e| plain("remove the service", e))?;
    Ok(format!("{note}Removed the service \"{DISPLAY_NAME}\". Its settings file, logs and backups were not touched."))
}

/// A sentence about the installed service's state.
pub fn status() -> Result<String, String> {
    let manager = manager(ServiceManagerAccess::CONNECT, "open the service list")?;
    let service = match manager.open_service(SERVICE_NAME, ServiceAccess::QUERY_STATUS) {
        Ok(service) => service,
        Err(windows_service::Error::Winapi(io)) if io.raw_os_error() == Some(1060) => return Ok(format!("The service {SERVICE_NAME} is not installed. Install it with sam-server install-service.")),
        Err(e) => return Err(plain("open the service", e)),
    };
    let state = service.query_status().map_err(|e| plain("read the service's state", e))?.current_state;
    let word = match state {
        ServiceState::Running => "running",
        ServiceState::Stopped => "stopped",
        ServiceState::StartPending => "starting",
        ServiceState::StopPending => "stopping",
        ServiceState::PausePending | ServiceState::Paused | ServiceState::ContinuePending => "paused",
    };
    Ok(format!("The service \"{DISPLAY_NAME}\" (name {SERVICE_NAME}) is installed and {word}."))
}

static BODY: OnceLock<fn(Receiver<()>) -> u32> = OnceLock::new();

define_windows_service!(ffi_service_main, service_main);

fn service_main(_arguments: Vec<OsString>) {
    let Some(body) = BODY.get().copied() else { return };
    let (stop, stopped) = mpsc::channel::<()>();
    let handler = move |event| match event {
        ServiceControl::Stop | ServiceControl::Shutdown => { let _ = stop.send(()); ServiceControlHandlerResult::NoError }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    };
    let Ok(status) = service_control_handler::register(SERVICE_NAME, handler) else { return };
    let report = |state: ServiceState, accepted: ServiceControlAccept, code: ServiceExitCode| {
        let _ = status.set_service_status(ServiceStatus {
            service_type: TYPE, current_state: state, controls_accepted: accepted, exit_code: code,
            checkpoint: 0, wait_hint: Duration::default(), process_id: None,
        });
    };
    report(ServiceState::Running, ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN, ServiceExitCode::Win32(0));
    let code = body(stopped);
    let exit = if code == 0 { ServiceExitCode::Win32(0) } else { ServiceExitCode::ServiceSpecific(code) };
    report(ServiceState::Stopped, ServiceControlAccept::empty(), exit);
}

/// Hands the process to the Windows service manager. `body` runs the server and returns when it receives a message on
/// the channel (the service was told to stop) or when the server ends by itself; its result is the service's exit code.
pub fn run(body: fn(Receiver<()>) -> u32) -> Result<(), String> {
    let _ = BODY.set(body);
    service_dispatcher::start(SERVICE_NAME, ffi_service_main).map_err(|error| format!(
        "This command is what Windows runs when it starts the service; it cannot be run by hand from a prompt ({error}). To run the server by hand use sam-server serve; to install the service use sam-server install-service."))
}
