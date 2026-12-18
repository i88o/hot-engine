//! fuel 预算闭环：按历史消耗推导默认预算，并对异常消耗给出告警。
//!
//! 有了 fuel 度量之后，默认预算不该再靠拍脑袋填。本模块从
//! [`CallStatsSnapshot`] 的历史数据推导建议预算，并识别单次消耗异常。

use hot_engine_api::{CallBudget, HotEngineError, PluginId, Result};

use crate::CallStatsSnapshot;

/// 默认安全系数：建议预算 = 历史峰值 × 该系数。
pub const DEFAULT_FUEL_HEADROOM: f64 = 2.0;

/// 默认异常倍数：单次消耗超过历史均值该倍数即视为异常。
pub const DEFAULT_FUEL_ANOMALY_FACTOR: f64 = 5.0;

/// 建议预算的推导结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuelRecommendation {
    pub plugin_id: String,
    pub sample_calls: u64,
    pub average_fuel: u64,
    pub suggested_fuel: u64,
    pub headroom: u64,
}

impl FuelRecommendation {
    /// 转换为可直接写入预算表的 [`CallBudget`]。
    pub fn to_budget(&self) -> Result<CallBudget> {
        CallBudget::new().with_fuel(self.suggested_fuel)
    }

    pub fn to_text(&self) -> String {
        format!(
            "plugin '{}': {} measured calls, average {} instructions, suggested budget {} (+{} headroom)",
            self.plugin_id, self.sample_calls, self.average_fuel, self.suggested_fuel, self.headroom
        )
    }
}

/// 单次消耗异常判定结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuelAnomaly {
    pub plugin_id: String,
    pub observed_fuel: u64,
    pub average_fuel: u64,
    pub factor: u64,
}

impl FuelAnomaly {
    pub fn to_text(&self) -> String {
        format!(
            "plugin '{}' consumed {} instructions, {}x its average of {}",
            self.plugin_id, self.observed_fuel, self.factor, self.average_fuel
        )
    }
}

/// 从统计快照推导建议 fuel 预算。
///
/// 样本不足（没有回传过 fuel 的调用）时返回 `None`，避免用空数据给出误导性默认值。
pub fn recommend_fuel(
    snapshot: &CallStatsSnapshot,
    headroom: f64,
) -> Option<FuelRecommendation> {
    let average = snapshot.average_fuel()?;

    if average == 0 {
        return None;
    }

    let factor = if headroom.is_finite() && headroom >= 1.0 {
        headroom
    } else {
        DEFAULT_FUEL_HEADROOM
    };

    let suggested = (average as f64 * factor).ceil();

    let suggested_fuel = if suggested >= u64::MAX as f64 {
        u64::MAX
    } else {
        suggested as u64
    };

    Some(FuelRecommendation {
        plugin_id: snapshot.plugin_id.clone(),
        sample_calls: snapshot.measured_calls,
        average_fuel: average,
        suggested_fuel,
        headroom: suggested_fuel.saturating_sub(average),
    })
}

/// 以默认安全系数推导建议预算。
pub fn recommend_fuel_default(snapshot: &CallStatsSnapshot) -> Option<FuelRecommendation> {
    recommend_fuel(snapshot, DEFAULT_FUEL_HEADROOM)
}

/// 判断单次消耗是否异常。
///
/// 样本不足或历史均值为零时不做判定，避免冷启动阶段误报。
pub fn detect_anomaly(
    snapshot: &CallStatsSnapshot,
    observed_fuel: u64,
    factor: f64,
) -> Option<FuelAnomaly> {
    let average = snapshot.average_fuel()?;

    if average == 0 {
        return None;
    }

    let threshold_factor = if factor.is_finite() && factor >= 1.0 {
        factor
    } else {
        DEFAULT_FUEL_ANOMALY_FACTOR
    };

    let threshold = average as f64 * threshold_factor;

    if (observed_fuel as f64) <= threshold {
        return None;
    }

    Some(FuelAnomaly {
        plugin_id: snapshot.plugin_id.clone(),
        observed_fuel,
        average_fuel: average,
        factor: observed_fuel / average,
    })
}

/// 以默认异常倍数判定。
pub fn detect_anomaly_default(
    snapshot: &CallStatsSnapshot,
    observed_fuel: u64,
) -> Option<FuelAnomaly> {
    detect_anomaly(snapshot, observed_fuel, DEFAULT_FUEL_ANOMALY_FACTOR)
}

/// 校验建议预算是否可用。
pub fn validate_recommendation(recommendation: &FuelRecommendation) -> Result<()> {
    if recommendation.suggested_fuel == 0 {
        return Err(HotEngineError::Configuration(format!(
            "plugin '{}' produced a zero fuel recommendation",
            recommendation.plugin_id
        )));
    }

    Ok(())
}

/// 批量推导：为每个有样本的插件生成建议预算。
pub fn recommend_all(snapshots: &[CallStatsSnapshot]) -> Vec<FuelRecommendation> {
    snapshots
        .iter()
        .filter_map(recommend_fuel_default)
        .collect()
}

/// 批量推导并跳过无效结果。
pub fn recommend_all_valid(snapshots: &[CallStatsSnapshot]) -> Vec<FuelRecommendation> {
    recommend_all(snapshots)
        .into_iter()
        .filter(|recommendation| validate_recommendation(recommendation).is_ok())
        .collect()
}

/// 插件标识辅助：从建议结果取回 PluginId。
pub fn plugin_id_of(recommendation: &FuelRecommendation) -> PluginId {
    PluginId::from(recommendation.plugin_id.as_str())
}
