use crate::app_error::Result;
use crate::governor::Governor;
use crate::steamos;
use log::{error, info};
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;
use zbus::blocking::connection::Builder as ConnectionBuilder;
use zbus::fdo;

const SERVICE_NAME: &str = "com.cyanskillfish.Governor";
const OBJECT_PATH: &str = "/com/cyanskillfish/Governor";
const INTERFACE_NAME: &str = "com.cyanskillfish.Governor.PerformanceMode";
const TEST_MODE_INTERFACE_NAME: &str = "com.cyanskillfish.Governor.TestMode";
const RANGE_INTERFACE_NAME: &str = "com.cyanskillfish.Governor.Range";
const CURRENT_RANGE_OBJECT_PATH: &str = "/com/cyanskillfish/Governor/Range/Current";
const ALLOWED_RANGE_OBJECT_PATH: &str = "/com/cyanskillfish/Governor/Range/Allowed";
const INITIAL_RANGE_OBJECT_PATH: &str = "/com/cyanskillfish/Governor/Range/Initial";
const STEAMOS_OBJECT_PATH: &str = "/com/cyanskillfish/Governor/SteamOSManager";
const STEAMOS_INTERFACE_NAME: &str = "com.steampowered.SteamOSManager1.GpuPerformanceLevel1";
const STEAMOS_WATCH_INTERVAL: Duration = Duration::from_millis(250);
const SERVICE_RETRY_INTERVAL: Duration = Duration::from_secs(5);

struct PerformanceModeIface {
    state: Arc<Mutex<Governor>>,
}

struct CurrentRangeIface {
    state: Arc<Mutex<Governor>>,
}

#[derive(Clone, Copy)]
enum RangeKind {
    Allowed,
    Initial,
}

struct ReadOnlyRangeIface {
    state: Arc<Mutex<Governor>>,
    kind: RangeKind,
}

struct TestModeIface {
    state: Arc<Mutex<Governor>>,
}

struct SteamosGpuIface {
    state: Arc<Mutex<Governor>>,
}

impl SteamosGpuIface {
    fn with_state<R>(&self, f: impl FnOnce(&Governor) -> R) -> R {
        let state = self.state.lock().expect("D-Bus state lock poisoned");
        f(&state)
    }

    fn with_state_mut(
        &self,
        f: impl FnOnce(&mut Governor) -> crate::app_error::Result<()>,
    ) -> zbus::Result<()> {
        let mut gov = self.state.lock().map_err(|_| {
            zbus::Error::FDO(Box::new(fdo::Error::Failed("state lock poisoned".into())))
        })?;
        f(&mut gov)
            .map_err(|err| zbus::Error::FDO(Box::new(fdo::Error::InvalidArgs(err.to_string()))))
    }
}

#[zbus::interface(name = "com.steampowered.SteamOSManager1.GpuPerformanceLevel1")]
impl SteamosGpuIface {
    #[zbus(property(emits_changed_signal = "const"))]
    fn available_gpu_performance_levels(&self) -> Vec<String> {
        steamos::Level::ALL
            .iter()
            .map(|level| level.as_str().to_string())
            .collect()
    }

    #[zbus(property)]
    fn gpu_performance_level(&self) -> String {
        self.with_state(|state| state.steamos_state().level.as_str().to_string())
    }

    #[zbus(property)]
    fn set_gpu_performance_level(&self, level: &str) -> zbus::Result<()> {
        self.with_state_mut(|gov| gov.apply_steamos_level(steamos::Level::parse(level)?))
    }

    #[zbus(property)]
    fn manual_gpu_clock(&self) -> u32 {
        self.with_state(|state| state.steamos_state().manual_clock)
    }

    #[zbus(property)]
    fn set_manual_gpu_clock(&self, clock: u32) -> zbus::Result<()> {
        self.with_state_mut(|gov| gov.apply_manual_clock(clock))
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn manual_gpu_clock_min(&self) -> u32 {
        self.with_state(|state| *state.safe_range().start())
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn manual_gpu_clock_max(&self) -> u32 {
        self.with_state(|state| *state.safe_range().end())
    }
}

#[zbus::interface(name = "com.cyanskillfish.Governor.PerformanceMode")]
impl PerformanceModeIface {
    fn set_fixed_frequency(&self, frequency: u32) -> fdo::Result<()> {
        let mut gov = self
            .state
            .lock()
            .map_err(|_| fdo::Error::Failed("state lock poisoned".into()))?;
        gov.apply_fixed_frequency_command(frequency)
            .map_err(|err| fdo::Error::InvalidArgs(err.to_string()))?;
        Ok(())
    }

    fn set_range(&self, min: u32, max: u32) -> fdo::Result<()> {
        let mut gov = self
            .state
            .lock()
            .map_err(|_| fdo::Error::Failed("state lock poisoned".into()))?;
        gov.apply_range_command(min, max)
            .map_err(|err| fdo::Error::InvalidArgs(err.to_string()))?;
        Ok(())
    }

    fn set_load_target(&self, min: f64, max: f64) -> fdo::Result<()> {
        let mut gov = self
            .state
            .lock()
            .map_err(|_| fdo::Error::Failed("state lock poisoned".into()))?;
        gov.apply_load_target_command(min, max)
            .map_err(|err| fdo::Error::InvalidArgs(err.to_string()))?;
        Ok(())
    }

    fn set_temperature_thresholds(&self, throttling: u32, recovery: u32) -> fdo::Result<()> {
        let mut gov = self
            .state
            .lock()
            .map_err(|_| fdo::Error::Failed("state lock poisoned".into()))?;
        gov.apply_temperature_thresholds_command(throttling, recovery)
            .map_err(|err| fdo::Error::InvalidArgs(err.to_string()))?;
        Ok(())
    }

    fn set_parameters(
        &self,
        min_freq: u32,
        max_freq: u32,
        load_min: f64,
        load_max: f64,
        throttling_temp: u32,
        recovery_temp: u32,
    ) -> fdo::Result<()> {
        let mut gov = self
            .state
            .lock()
            .map_err(|_| fdo::Error::Failed("state lock poisoned".into()))?;
        gov.apply_parameters_command(
            min_freq,
            max_freq,
            load_min,
            load_max,
            throttling_temp,
            recovery_temp,
        )
        .map_err(|err| fdo::Error::Failed(err.to_string()))?;
        Ok(())
    }

    #[zbus(property)]
    fn set_load_target_min(&self, value: f64) -> zbus::Result<()> {
        let mut gov = self.state.lock().map_err(|_| {
            zbus::Error::FDO(Box::new(fdo::Error::Failed("state lock poisoned".into())))
        })?;
        let current_max = gov.load_target().1;
        gov.apply_load_target_command(value, current_max)
            .map_err(|err| zbus::Error::FDO(Box::new(fdo::Error::InvalidArgs(err.to_string()))))
    }

    #[zbus(property)]
    fn load_target_min(&self) -> f64 {
        self.state
            .lock()
            .map(|state| state.load_target().0)
            .unwrap_or(0.0)
    }

    #[zbus(property)]
    fn set_load_target_max(&self, value: f64) -> zbus::Result<()> {
        let mut gov = self.state.lock().map_err(|_| {
            zbus::Error::FDO(Box::new(fdo::Error::Failed("state lock poisoned".into())))
        })?;
        let current_min = gov.load_target().0;
        gov.apply_load_target_command(current_min, value)
            .map_err(|err| zbus::Error::FDO(Box::new(fdo::Error::InvalidArgs(err.to_string()))))
    }

    #[zbus(property)]
    fn load_target_max(&self) -> f64 {
        self.state
            .lock()
            .map(|state| state.load_target().1)
            .unwrap_or(1.0)
    }

    #[zbus(property)]
    fn set_temperature_throttling(&self, value: u32) -> zbus::Result<()> {
        let mut gov = self.state.lock().map_err(|_| {
            zbus::Error::FDO(Box::new(fdo::Error::Failed("state lock poisoned".into())))
        })?;
        let current_recovery = gov.temperature_thresholds().1;
        gov.apply_temperature_thresholds_command(value, current_recovery.unwrap_or(0))
            .map_err(|err| zbus::Error::FDO(Box::new(fdo::Error::Failed(err.to_string()))))?;
        Ok(())
    }

    #[zbus(property)]
    fn temperature_throttling(&self) -> u32 {
        self.state
            .lock()
            .map(|state| state.temperature_thresholds().0.unwrap_or(0))
            .unwrap_or(0)
    }

    #[zbus(property)]
    fn set_temperature_recovery(&self, value: u32) -> zbus::Result<()> {
        let mut gov = self.state.lock().map_err(|_| {
            zbus::Error::FDO(Box::new(fdo::Error::Failed("state lock poisoned".into())))
        })?;
        let current_throttling = gov.temperature_thresholds().0;
        gov.apply_temperature_thresholds_command(current_throttling.unwrap_or(0), value)
            .map_err(|err| zbus::Error::FDO(Box::new(fdo::Error::Failed(err.to_string()))))
    }

    #[zbus(property)]
    fn temperature_recovery(&self) -> u32 {
        self.state
            .lock()
            .map(|state| state.temperature_thresholds().1.unwrap_or(0))
            .unwrap_or(0)
    }

    #[zbus(property)]
    fn enabled(&self) -> bool {
        self.state
            .lock()
            .map(|state| state.performance_mode_enabled())
            .unwrap_or(false)
    }

    #[zbus(property)]
    fn set_enabled(&self, value: bool) -> zbus::Result<()> {
        let mut gov = self.state.lock().map_err(|_| {
            zbus::Error::FDO(Box::new(fdo::Error::Failed("state lock poisoned".into())))
        })?;
        gov.apply_enable_performance_mode_command(value);
        Ok(())
    }
}

#[zbus::interface(name = "com.cyanskillfish.Governor.TestMode")]
impl TestModeIface {
    fn set_test_mode(&self, frequency: u32, voltage: u32) -> fdo::Result<()> {
        let mut gov = self
            .state
            .lock()
            .map_err(|_| fdo::Error::Failed("state lock poisoned".into()))?;
        gov.apply_test_mode_command(frequency, voltage)
            .map_err(|err| fdo::Error::Failed(err.to_string()))?;
        Ok(())
    }
}

#[zbus::interface(name = "com.cyanskillfish.Governor.Range")]
impl CurrentRangeIface {
    #[zbus(property)]
    fn min(&self) -> u32 {
        self.with_state(|state| state.current_range().0)
    }

    #[zbus(property)]
    fn set_min(&self, value: u32) -> zbus::Result<()> {
        let current_max = self.with_state(|state| state.current_range().1);
        let mut gov = self.state.lock().map_err(|_| {
            zbus::Error::FDO(Box::new(fdo::Error::Failed("state lock poisoned".into())))
        })?;
        gov.apply_range_command(value, current_max)
            .map_err(|err| zbus::Error::FDO(Box::new(fdo::Error::InvalidArgs(err.to_string()))))?;
        Ok(())
    }

    #[zbus(property)]
    fn max(&self) -> u32 {
        self.with_state(|state| state.current_range().1)
    }

    #[zbus(property)]
    fn set_max(&self, value: u32) -> zbus::Result<()> {
        let current_min = self.with_state(|state| state.current_range().0);
        let mut gov = self.state.lock().map_err(|_| {
            zbus::Error::FDO(Box::new(fdo::Error::Failed("state lock poisoned".into())))
        })?;
        gov.apply_range_command(current_min, value)
            .map_err(|err| zbus::Error::FDO(Box::new(fdo::Error::InvalidArgs(err.to_string()))))?;
        Ok(())
    }
}

#[zbus::interface(name = "com.cyanskillfish.Governor.Range")]
impl ReadOnlyRangeIface {
    #[zbus(property)]
    fn min(&self) -> u32 {
        self.with_state(|state| match self.kind {
            RangeKind::Allowed => state.allowed_range().0,
            RangeKind::Initial => *state.startup_initial_range().start(),
        })
    }

    #[zbus(property)]
    fn max(&self) -> u32 {
        self.with_state(|state| match self.kind {
            RangeKind::Allowed => state.allowed_range().1,
            RangeKind::Initial => *state.startup_initial_range().end(),
        })
    }
}

impl CurrentRangeIface {
    fn with_state<R>(&self, f: impl FnOnce(&Governor) -> R) -> R {
        let state = self.state.lock().expect("D-Bus state lock poisoned");
        f(&state)
    }
}

impl ReadOnlyRangeIface {
    fn with_state<R>(&self, f: impl FnOnce(&Governor) -> R) -> R {
        let state = self.state.lock().expect("D-Bus state lock poisoned");
        f(&state)
    }
}

/// D-Bus service handler
pub struct DbusService;

impl DbusService {
    /// Start the D-Bus service in a background thread
    pub fn start(state: Arc<Mutex<Governor>>, steamos_manager: bool) -> Result<()> {
        std::thread::spawn(move || {
            retry_until_ok(
                || Self::run_service(Arc::clone(&state), steamos_manager),
                |err| {
                    error!(
                        "D-Bus service error, trying again in {} s: {err}",
                        SERVICE_RETRY_INTERVAL.as_secs()
                    );
                    std::thread::sleep(SERVICE_RETRY_INTERVAL);
                },
            );
        });

        info!("D-Bus service thread started");
        Ok(())
    }

    fn run_service(state: Arc<Mutex<Governor>>, steamos_manager: bool) -> Result<()> {
        let perf_iface = PerformanceModeIface {
            state: state.clone(),
        };
        let current_range_iface = CurrentRangeIface {
            state: state.clone(),
        };
        let allowed_range_iface = ReadOnlyRangeIface {
            state: state.clone(),
            kind: RangeKind::Allowed,
        };
        let initial_range_iface = ReadOnlyRangeIface {
            state: state.clone(),
            kind: RangeKind::Initial,
        };
        let test_iface = TestModeIface {
            state: state.clone(),
        };

        let builder = ConnectionBuilder::system()
            .map_err(|err| format!("failed to create D-Bus system connection: {err}"))?
            .name(SERVICE_NAME)
            .map_err(|err| format!("failed to request D-Bus name {SERVICE_NAME}: {err}"))?
            .serve_at(OBJECT_PATH, perf_iface)
            .map_err(|err| {
                format!("failed to export D-Bus object {OBJECT_PATH} ({INTERFACE_NAME}): {err}")
            })?
            .serve_at(CURRENT_RANGE_OBJECT_PATH, current_range_iface)
            .map_err(|err| {
                format!(
                    "failed to export D-Bus object {CURRENT_RANGE_OBJECT_PATH} ({RANGE_INTERFACE_NAME}): {err}"
                )
            })?
            .serve_at(ALLOWED_RANGE_OBJECT_PATH, allowed_range_iface)
            .map_err(|err| {
                format!(
                    "failed to export D-Bus object {ALLOWED_RANGE_OBJECT_PATH} ({RANGE_INTERFACE_NAME}): {err}"
                )
            })?
            .serve_at(INITIAL_RANGE_OBJECT_PATH, initial_range_iface)
            .map_err(|err| {
                format!(
                    "failed to export D-Bus object {INITIAL_RANGE_OBJECT_PATH} ({RANGE_INTERFACE_NAME}): {err}"
                )
            })?
            .serve_at(OBJECT_PATH, test_iface)
            .map_err(|err| {
                format!("failed to export D-Bus object {OBJECT_PATH} ({TEST_MODE_INTERFACE_NAME}): {err}")
            })?;
        let builder = if steamos_manager {
            builder
                .serve_at(
                    STEAMOS_OBJECT_PATH,
                    SteamosGpuIface {
                        state: state.clone(),
                    },
                )
                .map_err(|err| {
                    format!(
                        "failed to export D-Bus object {STEAMOS_OBJECT_PATH} ({STEAMOS_INTERFACE_NAME}): {err}"
                    )
                })?
        } else {
            builder
        };
        let connection = builder
            .build()
            .map_err(|err| format!("failed to finalize D-Bus connection: {err}"))?;

        info!(
            "D-Bus performance mode service ready: {} {} {}",
            SERVICE_NAME, OBJECT_PATH, INTERFACE_NAME
        );
        info!(
            "D-Bus test mode service ready: {} {} {}",
            SERVICE_NAME, OBJECT_PATH, TEST_MODE_INTERFACE_NAME
        );
        info!(
            "D-Bus current range service ready: {} {} {}",
            SERVICE_NAME, CURRENT_RANGE_OBJECT_PATH, RANGE_INTERFACE_NAME
        );
        info!(
            "D-Bus allowed range service ready: {} {} {}",
            SERVICE_NAME, ALLOWED_RANGE_OBJECT_PATH, RANGE_INTERFACE_NAME
        );
        info!(
            "D-Bus initial range service ready: {} {} {}",
            SERVICE_NAME, INITIAL_RANGE_OBJECT_PATH, RANGE_INTERFACE_NAME
        );
        if let Ok(state) = state.lock() {
            let (load_min, load_max) = state.load_target();
            let (throttling, recovery) = state.temperature_thresholds();
            info!(
                "D-Bus exposed load target min/max: {:.2}/{:.2}, temperature throttling/recovery: {}/{}",
                load_min,
                load_max,
                throttling.unwrap_or(0),
                recovery.unwrap_or(0)
            );
        }

        if !steamos_manager {
            info!("D-Bus SteamOS Manager interface disabled in configuration");
            loop {
                std::thread::park();
            }
        }

        info!(
            "D-Bus SteamOS Manager service ready: {} {} {}",
            SERVICE_NAME, STEAMOS_OBJECT_PATH, STEAMOS_INTERFACE_NAME
        );
        Self::watch_steamos_state(&connection, &state)
    }

    fn watch_steamos_state(
        connection: &zbus::blocking::Connection,
        state: &Arc<Mutex<Governor>>,
    ) -> Result<()> {
        let iface = connection
            .object_server()
            .interface::<_, SteamosGpuIface>(STEAMOS_OBJECT_PATH)
            .map_err(|err| format!("failed to find {STEAMOS_INTERFACE_NAME}: {err}"))?;
        let read_state = || {
            state
                .lock()
                .map(|gov| gov.steamos_state())
                .map_err(|_| "state lock poisoned".to_string())
        };
        let mut previous = read_state()?;
        let state_path = steamos::state_path(std::env::var("RUNTIME_DIRECTORY").ok().as_deref());
        loop {
            std::thread::sleep(STEAMOS_WATCH_INTERVAL);
            let current = read_state()?;
            let changes = steamos::changes(previous, current);
            previous = current;
            if (changes.level || changes.manual_clock)
                && let Some(path) = &state_path
                && let Err(err) = steamos::save(path, current)
            {
                error!("failed to save the SteamOS Manager state: {err}");
            }
            let emitter = iface.signal_emitter();
            let iface = iface.get();
            zbus::block_on(async {
                if changes.level
                    && let Err(err) = iface.gpu_performance_level_changed(emitter).await
                {
                    error!("failed to signal GpuPerformanceLevel change: {err}");
                }
                if changes.manual_clock
                    && let Err(err) = iface.manual_gpu_clock_changed(emitter).await
                {
                    error!("failed to signal ManualGpuClock change: {err}");
                }
            });
        }
    }
}

fn retry_until_ok<E>(
    mut attempt: impl FnMut() -> std::result::Result<(), E>,
    mut on_error: impl FnMut(E),
) {
    while let Err(err) = attempt() {
        on_error(err);
    }
}

#[cfg(test)]
mod tests {
    use super::retry_until_ok;

    #[test]
    fn a_failing_service_is_tried_again_until_it_runs() {
        let mut attempts = 0;
        let mut errors = Vec::new();

        retry_until_ok(
            || {
                attempts += 1;
                if attempts < 3 { Err(attempts) } else { Ok(()) }
            },
            |err| errors.push(err),
        );

        assert_eq!(attempts, 3);
        assert_eq!(errors, vec![1, 2]);
    }
}
