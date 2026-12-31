use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Direction of an SFTP file transfer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferDirection {
    Upload,
    Download,
    /// From one server to another. `local_path` holds the path on the first.
    Between,
}

/// Lifecycle state of a transfer job.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum TransferState {
    Queued,
    Running,
    Completed,
    Cancelled,
    Failed { message: String },
}

/// Snapshot of a single transfer job for UI display.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferJob {
    pub id: Uuid,
    pub direction: TransferDirection,
    pub local_path: PathBuf,
    pub remote_path: String,
    pub bytes_transferred: u64,
    pub total_bytes: Option<u64>,
    pub state: TransferState,
}

struct JobEntry {
    job: TransferJob,
    cancel: Arc<AtomicBool>,
}

/// In-memory transfer queue with progress updates and per-job cancellation.
#[derive(Clone, Default)]
pub struct TransferQueue {
    jobs: Arc<RwLock<BTreeMap<Uuid, JobEntry>>>,
}

impl TransferQueue {
    /// Create an empty transfer queue.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Enqueue a new transfer job and return its ID + cancellation flag.
    #[must_use]
    pub fn enqueue(
        &self,
        direction: TransferDirection,
        local_path: PathBuf,
        remote_path: String,
        total_bytes: Option<u64>,
    ) -> (Uuid, Arc<AtomicBool>) {
        let id = Uuid::now_v7();
        let cancel = Arc::new(AtomicBool::new(false));
        let job = TransferJob {
            id,
            direction,
            local_path,
            remote_path,
            bytes_transferred: 0,
            total_bytes,
            state: TransferState::Queued,
        };
        if let Ok(mut map) = self.jobs.write() {
            map.insert(
                id,
                JobEntry {
                    job,
                    cancel: Arc::clone(&cancel),
                },
            );
        }
        (id, cancel)
    }

    /// Mark a job as running.
    pub fn mark_running(&self, id: Uuid) {
        if let Ok(mut map) = self.jobs.write()
            && let Some(entry) = map.get_mut(&id)
        {
            entry.job.state = TransferState::Running;
        }
    }

    /// Update transferred byte progress for a job.
    pub fn update_progress(&self, id: Uuid, bytes_transferred: u64, total_bytes: Option<u64>) {
        if let Ok(mut map) = self.jobs.write()
            && let Some(entry) = map.get_mut(&id)
        {
            entry.job.bytes_transferred = bytes_transferred;
            if total_bytes.is_some() {
                entry.job.total_bytes = total_bytes;
            }
        }
    }

    /// Mark a job completed.
    pub fn mark_completed(&self, id: Uuid) {
        if let Ok(mut map) = self.jobs.write()
            && let Some(entry) = map.get_mut(&id)
        {
            entry.job.state = TransferState::Completed;
        }
    }

    /// Mark a job failed with a secret-free error message.
    pub fn mark_failed(&self, id: Uuid, message: String) {
        if let Ok(mut map) = self.jobs.write()
            && let Some(entry) = map.get_mut(&id)
        {
            entry.job.state = TransferState::Failed { message };
        }
    }

    /// Request cancellation of a job.
    pub fn cancel(&self, id: Uuid) -> bool {
        if let Ok(mut map) = self.jobs.write()
            && let Some(entry) = map.get_mut(&id)
        {
            entry.cancel.store(true, Ordering::Relaxed);
            entry.job.state = TransferState::Cancelled;
            return true;
        }
        false
    }

    /// List all jobs in chronological order.
    #[must_use]
    pub fn list(&self) -> Vec<TransferJob> {
        self.jobs
            .read()
            .map(|m| m.values().map(|e| e.job.clone()).collect())
            .unwrap_or_default()
    }

    /// Remove completed, failed, and cancelled jobs from the queue.
    pub fn clear_finished(&self) {
        if let Ok(mut map) = self.jobs.write() {
            map.retain(|_, e| {
                matches!(e.job.state, TransferState::Queued | TransferState::Running)
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_lifecycle_and_cancellation() {
        let q = TransferQueue::new();
        let (id, cancel) = q.enqueue(
            TransferDirection::Upload,
            PathBuf::from("/tmp/a.bin"),
            "/home/user/a.bin".into(),
            Some(1024),
        );
        assert_eq!(q.list().len(), 1);
        q.mark_running(id);
        q.update_progress(id, 512, Some(1024));
        assert_eq!(q.list()[0].bytes_transferred, 512);

        assert!(q.cancel(id));
        assert!(cancel.load(Ordering::Relaxed));
        assert_eq!(q.list()[0].state, TransferState::Cancelled);

        q.clear_finished();
        assert!(q.list().is_empty());
    }
}
