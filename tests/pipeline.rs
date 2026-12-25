//! The sensor pipeline checks every reading.

use flux_isa_edge::sensor::pipeline::{Pipeline, PipelineConfig, PipelineResult, ViolationPolicy};
use flux_isa_edge::sensor::sonar::{SonarConfig, SonarSensor};
use flux_isa_edge::sensor::SensorSource;
use flux_isa_edge::vm::ExecutionLimits;
use std::time::Duration;
use tokio::sync::mpsc;

/// Gives the same batch every time.
struct Fixed(Vec<f64>);

impl SensorSource for Fixed {
    fn read_sensor_data(&mut self) -> Vec<f64> {
        self.0.clone()
    }
    fn sensor_name(&self) -> &str {
        "fixed"
    }
}

/// Run the sonar validation program over these readings for a short while.
async fn sonar(readings: &[f64], policy: ViolationPolicy) -> Vec<PipelineResult> {
    let program = SonarSensor::compile_validation(&SonarConfig::default());
    let config = PipelineConfig {
        batch_size: readings.len(),
        violation_policy: policy,
        ..Default::default()
    };
    let pipeline = Pipeline::new(
        Fixed(readings.to_vec()),
        program,
        config,
        ExecutionLimits::default(),
    );
    let (tx, mut rx) = mpsc::channel(1024);
    let (stop, stopped) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(pipeline.run(tx, stopped));
    tokio::time::sleep(Duration::from_millis(100)).await;
    let _ = stop.send(true);
    task.await.unwrap();
    let mut results = Vec::new();
    while let Ok(r) = rx.try_recv() {
        results.push(r);
    }
    assert!(!results.is_empty());
    results
}

#[tokio::test]
async fn good_readings_pass() {
    for r in sonar(&[1.0, 50.0, 199.0], ViolationPolicy::LogAndContinue).await {
        assert!(r.passed, "{:?}", r.execution.error);
        assert_eq!(r.execution.constraint_checks, 6);
    }
}

#[tokio::test]
async fn one_broken_reading_anywhere_fails_the_batch() {
    for bad in [f64::NAN, f64::INFINITY, -5.0, 1000.0] {
        for at in 0..3 {
            let mut readings = [50.0; 3];
            readings[at] = bad;
            for r in sonar(&readings, ViolationPolicy::LogAndContinue).await {
                assert!(!r.passed, "{bad} at {at} passed");
            }
        }
    }
}

#[tokio::test]
async fn the_halt_policy_halts() {
    let results = sonar(&[f64::NAN], ViolationPolicy::Halt).await;
    assert_eq!(results.len(), 1);
}
