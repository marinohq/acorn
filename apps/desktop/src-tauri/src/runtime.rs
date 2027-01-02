//! The threads that carry sessions, files and the page's commands.

/// Commands such as a sync or the unlocking stay on their thread until they are done. With one
/// thread per core, as Tokio has it, an old computer's only one would be taken and typing stood
/// still. Threads with nothing to do cost next to nothing.
const AT_LEAST: usize = 4;

/// Before anything else uses Tauri's runtime: it can be chosen only once.
pub(crate) fn start() {
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    match build(cores) {
        // For as long as the program runs.
        Ok(runtime) => tauri::async_runtime::set(Box::leak(Box::new(runtime)).handle().clone()),
        Err(e) => tracing::warn!(error = %e, "using Tauri's own threads"),
    }
}

fn build(cores: usize) -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(cores.max(AT_LEAST))
        .enable_all()
        .build()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    /// A sync folder on a drive that hangs, on a computer with one core.
    #[test]
    fn a_command_that_hangs_leaves_room_for_sessions() {
        let runtime = super::build(1).unwrap();
        let (free, hangs) = std::sync::mpsc::channel::<()>();
        let (begun, hanging) = std::sync::mpsc::channel();
        runtime.spawn(async move {
            let _ = begun.send(());
            let _ = hangs.recv();
        });
        hanging.recv().unwrap();
        let (done, typed) = std::sync::mpsc::channel();
        runtime.spawn(async move {
            tokio::time::sleep(Duration::from_millis(5)).await;
            let _ = done.send(());
        });
        let answer = typed.recv_timeout(Duration::from_secs(30));
        drop(free);
        assert!(answer.is_ok(), "nothing else ran while a command hung");
    }
}
