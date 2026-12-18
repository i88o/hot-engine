use std::time::Duration;

use hot_engine::{
    detect_anomaly, detect_anomaly_default, plugin_id_of, recommend_all, recommend_all_valid,
    recommend_fuel, recommend_fuel_default, validate_recommendation, CallStatsSnapshot,
    FuelRecommendation, DEFAULT_FUEL_ANOMALY_FACTOR, DEFAULT_FUEL_HEADROOM,
};

fn snapshot(plugin_id: &str, total_fuel: u64, measured_calls: u64) -> CallStatsSnapshot {
    CallStatsSnapshot {
        plugin_id: plugin_id.to_string(),
        total_calls: measured_calls,
        successful_calls: measured_calls,
        failed_calls: 0,
        total_duration: Duration::from_millis(measured_calls),
        total_fuel,
        measured_calls,
        last_call_at: None,
        last_error: None,
    }
}

// --------------------------------------------------
// 建议预算
// --------------------------------------------------

#[test]
fn test_recommendation_uses_average_times_headroom() {
    let stats = snapshot("a", 1_000, 10);

    let recommendation = recommend_fuel_default(&stats).unwrap();

    assert_eq!(recommendation.average_fuel, 100);
    assert_eq!(recommendation.sample_calls, 10);
    assert_eq!(
        recommendation.suggested_fuel,
        (100.0 * DEFAULT_FUEL_HEADROOM).ceil() as u64
    );
    assert_eq!(recommendation.headroom, recommendation.suggested_fuel - 100);
}

#[test]
fn test_custom_headroom_is_applied() {
    let stats = snapshot("a", 1_000, 10);

    let recommendation = recommend_fuel(&stats, 3.0).unwrap();

    assert_eq!(recommendation.suggested_fuel, 300);
}

#[test]
fn test_invalid_headroom_falls_back_to_default() {
    let stats = snapshot("a", 1_000, 10);

    let recommendation = recommend_fuel(&stats, 0.5).unwrap();

    assert_eq!(
        recommendation.suggested_fuel,
        (100.0 * DEFAULT_FUEL_HEADROOM).ceil() as u64
    );
}

#[test]
fn test_no_samples_yields_no_recommendation() {
    let stats = snapshot("a", 0, 0);

    assert!(recommend_fuel_default(&stats).is_none());
}

#[test]
fn test_zero_average_yields_no_recommendation() {
    let stats = snapshot("a", 0, 5);

    assert!(recommend_fuel_default(&stats).is_none());
}

#[test]
fn test_recommendation_converts_to_budget() {
    let stats = snapshot("a", 1_000, 10);

    let budget = recommend_fuel_default(&stats).unwrap().to_budget().unwrap();

    assert_eq!(budget.max_fuel(), Some(200));
}

#[test]
fn test_recommendation_text_mentions_numbers() {
    let stats = snapshot("a", 1_000, 10);

    let text = recommend_fuel_default(&stats).unwrap().to_text();

    assert!(text.contains("'a'"));
    assert!(text.contains("100"));
    assert!(text.contains("200"));
}

// --------------------------------------------------
// 校验
// --------------------------------------------------

#[test]
fn test_zero_recommendation_is_invalid() {
    let recommendation = FuelRecommendation {
        plugin_id: "a".to_string(),
        sample_calls: 1,
        average_fuel: 0,
        suggested_fuel: 0,
        headroom: 0,
    };

    assert!(validate_recommendation(&recommendation).is_err());
}

#[test]
fn test_positive_recommendation_is_valid() {
    let stats = snapshot("a", 1_000, 10);

    let recommendation = recommend_fuel_default(&stats).unwrap();

    assert!(validate_recommendation(&recommendation).is_ok());
}

// --------------------------------------------------
// 异常检测
// --------------------------------------------------

#[test]
fn test_normal_consumption_is_not_anomalous() {
    let stats = snapshot("a", 1_000, 10);

    assert!(detect_anomaly_default(&stats, 150).is_none());
}

#[test]
fn test_spike_is_detected() {
    let stats = snapshot("a", 1_000, 10);

    let anomaly = detect_anomaly_default(&stats, 1_000).unwrap();

    assert_eq!(anomaly.average_fuel, 100);
    assert_eq!(anomaly.observed_fuel, 1_000);
    assert_eq!(anomaly.factor, 10);
}

#[test]
fn test_threshold_boundary_is_not_anomalous() {
    let stats = snapshot("a", 1_000, 10);

    let boundary = (100.0 * DEFAULT_FUEL_ANOMALY_FACTOR) as u64;

    assert!(detect_anomaly_default(&stats, boundary).is_none());
    assert!(detect_anomaly_default(&stats, boundary + 1).is_some());
}

#[test]
fn test_custom_factor_is_applied() {
    let stats = snapshot("a", 1_000, 10);

    assert!(detect_anomaly(&stats, 250, 2.0).is_some());
    assert!(detect_anomaly(&stats, 250, 10.0).is_none());
}

#[test]
fn test_anomaly_without_samples_is_skipped() {
    let stats = snapshot("a", 0, 0);

    assert!(detect_anomaly_default(&stats, 1_000_000).is_none());
}

#[test]
fn test_anomaly_text_mentions_factor() {
    let stats = snapshot("a", 1_000, 10);

    let text = detect_anomaly_default(&stats, 1_000).unwrap().to_text();

    assert!(text.contains("'a'"));
    assert!(text.contains("10x"));
}

// --------------------------------------------------
// 批量
// --------------------------------------------------

#[test]
fn test_recommend_all_skips_plugins_without_samples() {
    let snapshots = vec![
        snapshot("a", 1_000, 10),
        snapshot("b", 0, 0),
        snapshot("c", 500, 5),
    ];

    let recommendations = recommend_all(&snapshots);

    assert_eq!(recommendations.len(), 2);
    assert_eq!(recommendations[0].plugin_id, "a");
    assert_eq!(recommendations[1].plugin_id, "c");
}

#[test]
fn test_recommend_all_valid_filters_invalid_entries() {
    let snapshots = vec![snapshot("a", 1_000, 10), snapshot("b", 0, 3)];

    let recommendations = recommend_all_valid(&snapshots);

    assert_eq!(recommendations.len(), 1);
    assert_eq!(recommendations[0].plugin_id, "a");
}

#[test]
fn test_plugin_id_of_round_trips() {
    let stats = snapshot("coupon", 1_000, 10);

    let recommendation = recommend_fuel_default(&stats).unwrap();

    assert_eq!(plugin_id_of(&recommendation).as_str(), "coupon");
}
