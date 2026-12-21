use std::{
    io,
    process::{Child, ExitStatus},
    time::Duration,
};

/// Reap this child within the caller's budget. The caller owns timeout cleanup.
/// On Unix a process-wide SIGCHLD handler can be replaced or the signal blocked,
/// leaving an already exited Git process holding up every checkout read.
#[cfg(unix)]
pub(crate) fn wait_for_exit(
    child: &mut Child,
    timeout: Duration,
) -> io::Result<Option<ExitStatus>> {
    drop(child.stdin.take());
    let start = std::time::Instant::now();
    let mut delay = Duration::from_millis(1);
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        let remaining = timeout.saturating_sub(start.elapsed());
        if remaining.is_zero() {
            return Ok(None);
        }
        std::thread::sleep(delay.min(remaining));
        delay = (delay * 2).min(Duration::from_millis(20));
    }
}

#[cfg(windows)]
pub(crate) fn wait_for_exit(
    child: &mut Child,
    timeout: Duration,
) -> io::Result<Option<ExitStatus>> {
    use wait_timeout::ChildExt as _;
    child.wait_timeout(timeout)
}
