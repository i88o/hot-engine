//! Text and byte formatting helpers: truncation, one-line collapse, byte sizes,
//! percentages and durations.

pub const KIB: f64 = 1024.0;
pub const MIB: f64 = 1024.0 * 1024.0;
pub const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

pub fn truncate_chars(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_string();
    }

    if max_chars <= 3 {
        return value.chars().take(max_chars).collect();
    }

    let mut output: String = value.chars().take(max_chars - 3).collect();

    output.push_str("...");

    output
}

pub fn one_line(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut last_was_space = false;

    for character in value.chars() {
        if character.is_whitespace() {
            if !last_was_space && !output.is_empty() {
                output.push(' ');
                last_was_space = true;
            }
        } else {
            output.push(character);
            last_was_space = false;
        }
    }

    output.trim_end().to_string()
}

pub fn bytes_text(bytes: u64) -> String {
    let value = bytes as f64;

    if value >= GIB {
        format!("{:.2} GiB", value / GIB)
    } else if value >= MIB {
        format!("{:.2} MiB", value / MIB)
    } else if value >= KIB {
        format!("{:.2} KiB", value / KIB)
    } else {
        format!("{} B", bytes)
    }
}

pub fn plural(count: usize, singular: &str, plural_form: &str) -> String {
    if count == 1 {
        format!("{} {}", count, singular)
    } else {
        format!("{} {}", count, plural_form)
    }
}

pub fn join_limited(items: &[String], max_items: usize, separator: &str) -> String {
    if items.is_empty() {
        return String::new();
    }

    if max_items == 0 || items.len() <= max_items {
        return items.join(separator);
    }

    let head: Vec<String> = items.iter().take(max_items).cloned().collect();

    format!(
        "{}{}(+{} more)",
        head.join(separator),
        separator,
        items.len() - max_items
    )
}

pub fn indent(text: &str, spaces: usize) -> String {
    let padding = " ".repeat(spaces);

    text.lines()
        .map(|line| {
            if line.is_empty() {
                String::new()
            } else {
                format!("{}{}", padding, line)
            }
        })
        .collect::<Vec<String>>()
        .join("\n")
}

pub fn percent_text(value: f64) -> String {
    format!("{:.2}%", value * 100.0)
}

pub fn duration_ms_text(millis: u64) -> String {
    if millis < 1_000 {
        format!("{}ms", millis)
    } else if millis < 60_000 {
        format!("{:.2}s", millis as f64 / 1_000.0)
    } else {
        format!(
            "{}m{}s",
            millis / 60_000,
            (millis % 60_000) / 1_000
        )
    }
}
