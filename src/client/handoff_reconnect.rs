use std::io;
use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::ClientError;
use crate::ipc::{connect_local_stream, socket_file_identity, SocketFileIdentity};

/// Longer than the 30 s that the old server waits for a replacement that never connects.
const REPLACEMENT_TIMEOUT: Duration = Duration::from_secs(35);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

pub(super) fn is_handoff(error: &ClientError) -> bool {
    matches!(
        error,
        ClientError::ServerShutdown { reason: Some(reason) }
            if reason == crate::protocol::HANDOFF_SHUTDOWN_REASON
    )
}

/// Waits for the replacement server, then replaces this process with a client from the installed binary.
/// Returns only when it cannot reconnect.
pub(super) fn reconnect(
    socket_path: &Path,
    old_server: &SocketFileIdentity,
    cancelled: &AtomicBool,
) -> io::Error {
    if let Err(error) =
        wait_for_replacement(socket_path, old_server, cancelled, REPLACEMENT_TIMEOUT)
    {
        return error;
    }
    let executable = match crate::platform::launch_executable() {
        Ok(executable) => executable,
        Err(error) => return error,
    };
    let mut command = Command::new(executable);
    // `client` never starts a server, so it cannot compete with the replacement.
    command.arg("client");
    if crate::session::explicit_session_requested() {
        // The new process has no `--session` argument, so inherited socket
        // overrides would take priority over HERDR_SESSION.
        command
            .env_remove(crate::api::SOCKET_PATH_ENV_VAR)
            .env_remove(crate::server::socket_paths::CLIENT_SOCKET_PATH_ENV_VAR);
    }
    command.exec()
}

/// The old server still accepts connections during a handoff, so only a new socket file proves
/// the replacement. A failed handoff can keep the old socket, so a live one is accepted at the timeout.
fn wait_for_replacement(
    socket_path: &Path,
    old_server: &SocketFileIdentity,
    cancelled: &AtomicBool,
    timeout: Duration,
) -> io::Result<()> {
    let deadline = Instant::now() + timeout;
    loop {
        if cancelled.load(Ordering::Acquire) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "reconnect cancelled",
            ));
        }
        let timed_out = Instant::now() >= deadline;
        let replaced =
            socket_file_identity(socket_path).is_ok_and(|identity| identity != *old_server);
        if replaced || timed_out {
            match connect_local_stream(socket_path) {
                Ok(_) => return Ok(()),
                Err(error) if timed_out => return Err(error),
                Err(_) => {}
            }
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    const SHORT: Duration = Duration::from_millis(200);

    fn socket_path(name: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("hr-{}-{name}.sock", std::process::id()));
        let _ = std::fs::remove_file(&path);
        path
    }

    #[test]
    fn waits_until_the_socket_file_is_replaced() {
        let path = socket_path("replaced");
        let _old = UnixListener::bind(&path).unwrap();
        let identity = socket_file_identity(&path).unwrap();
        let replacement_path = path.clone();
        let replacement = std::thread::spawn(move || {
            std::thread::sleep(SHORT);
            std::fs::remove_file(&replacement_path).unwrap();
            UnixListener::bind(&replacement_path).unwrap()
        });

        let started = Instant::now();
        let result = wait_for_replacement(
            &path,
            &identity,
            &AtomicBool::new(false),
            REPLACEMENT_TIMEOUT,
        );

        assert!(result.is_ok());
        assert!(started.elapsed() >= SHORT);
        drop(replacement.join().unwrap());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn accepts_the_old_server_after_a_failed_handoff() {
        let path = socket_path("rolled-back");
        let _old = UnixListener::bind(&path).unwrap();
        let identity = socket_file_identity(&path).unwrap();

        assert!(wait_for_replacement(&path, &identity, &AtomicBool::new(false), SHORT).is_ok());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn fails_when_no_server_returns_or_the_user_cancels() {
        let path = socket_path("gone");
        let old = UnixListener::bind(&path).unwrap();
        let identity = socket_file_identity(&path).unwrap();
        drop(old);
        std::fs::remove_file(&path).unwrap();

        assert!(wait_for_replacement(&path, &identity, &AtomicBool::new(false), SHORT).is_err());
        let cancelled = wait_for_replacement(
            &path,
            &identity,
            &AtomicBool::new(true),
            REPLACEMENT_TIMEOUT,
        );
        assert_eq!(cancelled.unwrap_err().kind(), io::ErrorKind::Interrupted);
    }

    #[test]
    fn only_the_handoff_reason_reconnects() {
        let shutdown = |reason: Option<&str>| ClientError::ServerShutdown {
            reason: reason.map(str::to_owned),
        };
        assert!(is_handoff(&shutdown(Some(
            "live update in progress; reconnect after handoff completes"
        ))));
        assert!(!is_handoff(&shutdown(Some("detached"))));
        assert!(!is_handoff(&shutdown(None)));
    }
}
