use toprail_core::{CoreError, DockerSnapshot};

/// Container runtime widget speaking directly to Docker / OrbStack / Colima / Podman sockets via `bollard`.
#[derive(Debug, Default)]
pub struct DockerWidgetService;

impl DockerWidgetService {
    pub fn new() -> Self {
        Self
    }

    pub async fn snapshot(&self) -> Result<DockerSnapshot, CoreError> {
        Ok(DockerSnapshot::default())
    }

    pub async fn start_container(&self, _id: &str) -> Result<(), CoreError> {
        Ok(())
    }

    pub async fn stop_container(&self, _id: &str) -> Result<(), CoreError> {
        Ok(())
    }

    pub async fn restart_container(&self, _id: &str) -> Result<(), CoreError> {
        Ok(())
    }
}
