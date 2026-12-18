use hot_engine_runtime::{
    ResourceLimits, DEFAULT_INSTANCE_LIMIT, DEFAULT_MEMORY_LIMIT_BYTES,
    DEFAULT_OUTPUT_LIMIT_BYTES, DEFAULT_TABLE_ELEMENTS_LIMIT, DEFAULT_TABLE_LIMIT,
};

// --------------------------------------------------
// 默认值
// --------------------------------------------------

#[test]
fn test_default_limits_match_documented_values() {
    let limits = ResourceLimits::default();

    assert_eq!(limits.memory_bytes(), DEFAULT_MEMORY_LIMIT_BYTES);
    assert_eq!(limits.instances(), DEFAULT_INSTANCE_LIMIT);
    assert_eq!(limits.table_elements(), DEFAULT_TABLE_ELEMENTS_LIMIT);
    assert_eq!(limits.tables(), DEFAULT_TABLE_LIMIT);
    assert_eq!(limits.output_bytes(), DEFAULT_OUTPUT_LIMIT_BYTES);
}

#[test]
fn test_new_equals_default() {
    assert_eq!(ResourceLimits::new(), ResourceLimits::default());
}

// --------------------------------------------------
// 覆盖
// --------------------------------------------------

#[test]
fn test_override_each_dimension() {
    let limits = ResourceLimits::new()
        .with_memory_bytes(1024)
        .unwrap()
        .with_instances(2)
        .unwrap()
        .with_table_elements(64)
        .unwrap()
        .with_tables(3)
        .unwrap()
        .with_output_bytes(512)
        .unwrap();

    assert_eq!(limits.memory_bytes(), 1024);
    assert_eq!(limits.instances(), 2);
    assert_eq!(limits.table_elements(), 64);
    assert_eq!(limits.tables(), 3);
    assert_eq!(limits.output_bytes(), 512);
}

#[test]
fn test_zero_values_are_rejected() {
    assert!(ResourceLimits::new().with_memory_bytes(0).is_err());
    assert!(ResourceLimits::new().with_instances(0).is_err());
    assert!(ResourceLimits::new().with_table_elements(0).is_err());
    assert!(ResourceLimits::new().with_tables(0).is_err());
    assert!(ResourceLimits::new().with_output_bytes(0).is_err());
}

#[test]
fn test_rejection_message_names_the_dimension() {
    let error = ResourceLimits::new().with_output_bytes(0).unwrap_err();

    assert!(
        error.to_string().contains("output_bytes"),
        "error must name the offending dimension, got: {error}"
    );
}

// --------------------------------------------------
// 输出长度校验
// --------------------------------------------------

#[test]
fn test_output_length_within_limit_is_accepted() {
    let limits = ResourceLimits::new().with_output_bytes(1024).unwrap();

    assert_eq!(limits.check_output_length(0).unwrap(), 0);
    assert_eq!(limits.check_output_length(1024).unwrap(), 1024);
}

#[test]
fn test_output_length_over_limit_is_rejected() {
    let limits = ResourceLimits::new().with_output_bytes(1024).unwrap();

    let error = limits.check_output_length(1025).unwrap_err();

    assert!(
        error.to_string().contains("exceeds"),
        "error must explain the limit, got: {error}"
    );
}

#[test]
fn test_negative_output_length_is_rejected() {
    let limits = ResourceLimits::new();

    let error = limits.check_output_length(-1).unwrap_err();

    assert!(
        error.to_string().contains("negative"),
        "error must explain the negative length, got: {error}"
    );
}

#[test]
fn test_huge_output_length_is_rejected_before_allocation() {
    let limits = ResourceLimits::new();

    // 4 GiB：若先分配再校验，宿主会直接 OOM。
    let error = limits.check_output_length(4 * 1024 * 1024 * 1024).unwrap_err();

    assert!(error.to_string().contains("exceeds"));
}

// --------------------------------------------------
// 文本输出
// --------------------------------------------------

#[test]
fn test_to_text_contains_every_dimension() {
    let text = ResourceLimits::new().to_text();

    assert!(text.contains("memory"));
    assert!(text.contains("instances"));
    assert!(text.contains("table elements"));
    assert!(text.contains("tables"));
    assert!(text.contains("output"));
}
