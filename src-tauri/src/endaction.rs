//! What the computer does once the queue is finished.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum EndAction {
    #[default]
    Nothing,
    Sleep,
    Shutdown,
}

/// Seconds left to the user to cancel before the action happens.
pub const DELAY_SECS: u64 = 60;

/// The command that puts the computer to sleep or shuts it down.
pub fn command(action: EndAction) -> Option<(String, Vec<String>)> {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    match action {
        EndAction::Nothing => None,
        // rundll32 SetSuspendState hibernates when hibernation is on; this call always sleeps
        EndAction::Sleep if cfg!(windows) => Some((
            "powershell".into(),
            s(&["-NoProfile", "-Command", "Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.Application]::SetSuspendState('Suspend', $false, $false)"]),
        )),
        EndAction::Shutdown if cfg!(windows) => Some(("shutdown".into(), s(&["/s", "/t", "0"]))),
        EndAction::Sleep => Some(("systemctl".into(), s(&["suspend"]))),
        EndAction::Shutdown => Some(("systemctl".into(), s(&["poweroff"]))),
    }
}

pub fn perform(action: EndAction) -> Result<(), String> {
    let Some((exe, args)) = command(action) else { return Ok(()) };
    crate::probe::command(exe.as_ref()).args(&args).spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_commands() {
        assert_eq!(command(EndAction::Nothing), None);
        let (exe, args) = command(EndAction::Shutdown).unwrap();
        if cfg!(windows) {
            assert_eq!((exe.as_str(), args.join(" ").as_str()), ("shutdown", "/s /t 0"));
            assert!(command(EndAction::Sleep).unwrap().1[2].contains("'Suspend'"));
        }
        assert_eq!(serde_json::from_str::<EndAction>("\"sleep\"").unwrap(), EndAction::Sleep);
    }
}
