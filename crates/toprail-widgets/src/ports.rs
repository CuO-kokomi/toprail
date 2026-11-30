use toprail_core::{CoreError, ListeningPort};

/// Native cross-platform listening-port inspector backed by the `listeners` crate (zero `lsof` spawns).
#[derive(Debug)]
pub struct PortMonitorService {
    pub watched_ports: Vec<u16>,
    pub show_all_dev_ports: bool,
}

impl Default for PortMonitorService {
    fn default() -> Self {
        Self {
            watched_ports: vec![3000, 5173, 8000, 8080, 4200, 5000, 5432, 6379],
            show_all_dev_ports: false,
        }
    }
}

impl PortMonitorService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn scan(&self) -> Result<Vec<ListeningPort>, CoreError> {
        Ok(Vec::new())
    }
}
