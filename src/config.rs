use serde::{Deserialize, Serialize};

/// Edge node configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// Unique node identifier.
    pub node_id: String,
    /// PLATO server URL.
    pub plato_url: String,
    /// HTTP server bind address.
    pub bind_addr: String,
    /// HTTP server port.
    pub port: u16,
    /// PLATO sync interval in seconds.
    pub sync_interval_secs: u64,
    /// VM max steps.
    pub max_steps: u64,
    /// VM max time in seconds.
    pub max_time_secs: f64,
    /// VM max stack depth.
    pub max_stack_depth: usize,
    /// Sensor batch size.
    pub batch_size: usize,
    /// Violation policy: "log_and_continue" or "halt".
    pub violation_policy: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            node_id: format!("edge-{}", hostname_or_default()),
            plato_url: "http://localhost:8080".into(),
            bind_addr: "0.0.0.0".into(),
            port: 9090,
            sync_interval_secs: 300,
            max_steps: 1_000_000,
            max_time_secs: 30.0,
            max_stack_depth: 1024,
            batch_size: 64,
            violation_policy: "log_and_continue".into(),
        }
    }
}

impl Config {
    /// Load config from environment variables (FLUX_ prefix).
    pub fn load_from_env() -> Self {
        let mut config = Config::default();
        if let Ok(v) = std::env::var("FLUX_NODE_ID") {
            config.node_id = v;
        }
        if let Ok(v) = std::env::var("FLUX_PLATO_URL") {
            config.plato_url = v;
        }
        if let Ok(v) = std::env::var("FLUX_BIND_ADDR") {
            config.bind_addr = v;
        }
        number("FLUX_PORT", &mut config.port);
        number("FLUX_SYNC_INTERVAL", &mut config.sync_interval_secs);
        number("FLUX_MAX_STEPS", &mut config.max_steps);
        let default_time = config.max_time_secs;
        number("FLUX_MAX_TIME_SECS", &mut config.max_time_secs);
        // `Duration::from_secs_f64` panics on negative, NaN or huge values.
        if !(0.0..=1e9).contains(&config.max_time_secs) {
            tracing::warn!("FLUX_MAX_TIME_SECS out of range, using {default_time}");
            config.max_time_secs = default_time;
        }
        number("FLUX_MAX_STACK_DEPTH", &mut config.max_stack_depth);
        number("FLUX_BATCH_SIZE", &mut config.batch_size);
        if let Ok(v) = std::env::var("FLUX_VIOLATION_POLICY") {
            config.violation_policy = match v.to_ascii_lowercase().as_str() {
                "log_and_continue" => "log_and_continue".into(),
                "halt" => "halt".into(),
                _ => {
                    tracing::warn!("unknown FLUX_VIOLATION_POLICY, using halt");
                    "halt".into()
                }
            };
        }
        config
    }

    /// Load config: tries environment variables (with defaults).
    pub fn load() -> Self {
        Config::load_from_env()
    }
}

/// Read a number from the environment. A bad one is reported, not used.
fn number<T: std::str::FromStr>(name: &str, value: &mut T) {
    if let Ok(text) = std::env::var(name) {
        match text.parse() {
            Ok(parsed) => *value = parsed,
            Err(_) => tracing::warn!("{name} is not a valid number, using the default"),
        }
    }
}

fn hostname_or_default() -> String {
    std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("HOST"))
        .unwrap_or_else(|_| "unknown".into())
}
