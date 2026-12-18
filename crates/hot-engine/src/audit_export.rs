//! Export audit events to JSON Lines, a JSON array or CSV. Includes JSON and CSV
//! escaping helpers.

use std::fmt::Write as _;

use crate::audit::EngineEvent;
use crate::clock::rfc3339;

#[derive(Debug, Clone)]
pub struct AuditExporter {
    include_detail: bool,
}

impl AuditExporter {
    pub fn new() -> Self {
        Self {
            include_detail: true,
        }
    }

    pub fn without_detail() -> Self {
        Self {
            include_detail: false,
        }
    }

    pub fn include_detail(&self) -> bool {
        self.include_detail
    }

    pub fn to_jsonl(&self, events: &[EngineEvent]) -> String {
        let mut output = String::new();

        for event in events {
            let _ = writeln!(output, "{}", self.event_to_json(event));
        }

        output
    }

    pub fn to_json_array(&self, events: &[EngineEvent]) -> String {
        let mut output = String::from("[");

        for (index, event) in events.iter().enumerate() {
            if index > 0 {
                output.push(',');
            }

            output.push_str(&self.event_to_json(event));
        }

        output.push(']');

        output
    }

    pub fn event_to_json(&self, event: &EngineEvent) -> String {
        let mut output = String::new();

        let _ = write!(
            output,
            "{{\"sequence\":{},\"kind\":\"{}\",\"plugin\":\"{}\",\"at\":\"{}\"",
            event.sequence,
            escape_json(event.kind.as_str()),
            escape_json(&event.plugin_id),
            rfc3339(event.at)
        );

        if self.include_detail {
            match &event.detail {
                Some(detail) => {
                    let _ = write!(output, ",\"detail\":\"{}\"", escape_json(detail));
                }
                None => {
                    let _ = write!(output, ",\"detail\":null");
                }
            }
        }

        output.push('}');

        output
    }

    pub fn to_csv(&self, events: &[EngineEvent]) -> String {
        let mut output = String::from("sequence,kind,plugin,detail,at\n");

        for event in events {
            let detail = if self.include_detail {
                event.detail.clone().unwrap_or_default()
            } else {
                String::new()
            };

            let _ = writeln!(
                output,
                "{},{},{},{},{}",
                event.sequence,
                escape_csv(event.kind.as_str()),
                escape_csv(&event.plugin_id),
                escape_csv(&detail),
                rfc3339(event.at)
            );
        }

        output
    }

    pub fn summary_line(&self, events: &[EngineEvent]) -> String {
        let failures = events.iter().filter(|event| event.kind.is_failure()).count();

        format!(
            "audit events={} failures={} first_sequence={} last_sequence={}",
            events.len(),
            failures,
            events.first().map(|event| event.sequence).unwrap_or(0),
            events.last().map(|event| event.sequence).unwrap_or(0)
        )
    }
}

impl Default for AuditExporter {
    fn default() -> Self {
        Self::new()
    }
}

pub fn escape_json(value: &str) -> String {
    let mut output = String::with_capacity(value.len());

    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            character if (character as u32) < 0x20 => {
                let _ = write!(output, "\\u{:04x}", character as u32);
            }
            character => output.push(character),
        }
    }

    output
}

pub fn escape_csv(value: &str) -> String {
    if value.contains(',') || value.contains('"') || value.contains('\n') || value.contains('\r') {
        let escaped = value.replace('"', "\"\"");
        return format!("\"{}\"", escaped);
    }

    value.to_string()
}
