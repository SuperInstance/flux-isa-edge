//! Bad settings from the environment. One test, as the environment is shared.

use flux_isa_edge::config::Config;

#[test]
fn bad_settings_fail_safe() {
    std::env::set_var("FLUX_MAX_TIME_SECS", "-1");
    std::env::set_var("FLUX_VIOLATION_POLICY", "Halt");
    let config = Config::load();
    assert_eq!(config.max_time_secs, 30.0);
    assert_eq!(config.violation_policy, "halt");
    std::env::set_var("FLUX_VIOLATION_POLICY", "stop-please");
    assert_eq!(Config::load().violation_policy, "halt");
    std::env::set_var("FLUX_MAX_TIME_SECS", "1e300");
    assert_eq!(Config::load().max_time_secs, 30.0);
}
