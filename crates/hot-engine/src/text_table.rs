//! Plain text table renderer with column alignment and truncation.

use hot_engine_api::{HotEngineError, Result};

pub const DEFAULT_COLUMN_WIDTH: usize = 48;

#[derive(Debug, Clone)]
pub struct TextTable {
    headers: Vec<String>,
    rows: Vec<Vec<String>>,
    column_width: usize,
}

impl TextTable {
    pub fn new(headers: Vec<String>) -> Result<Self> {
        if headers.is_empty() {
            return Err(HotEngineError::Configuration(
                "text table must have at least one header".to_string(),
            ));
        }

        if headers.iter().any(|header| header.trim().is_empty()) {
            return Err(HotEngineError::Configuration(
                "text table headers must not be empty".to_string(),
            ));
        }

        Ok(Self {
            headers,
            rows: Vec::new(),
            column_width: DEFAULT_COLUMN_WIDTH,
        })
    }

    pub fn with_column_width(mut self, width: usize) -> Result<Self> {
        if width == 0 {
            return Err(HotEngineError::Configuration(
                "text table column width must be greater than zero".to_string(),
            ));
        }

        self.column_width = width;

        Ok(self)
    }

    pub fn column_count(&self) -> usize {
        self.headers.len()
    }

    pub fn push_row(&mut self, row: Vec<String>) -> Result<()> {
        if row.len() != self.headers.len() {
            return Err(HotEngineError::Configuration(format!(
                "text table row has {} cells but {} headers exist",
                row.len(),
                self.headers.len()
            )));
        }

        self.rows.push(
            row.into_iter()
                .map(|cell| truncate(&cell, self.column_width))
                .collect(),
        );

        Ok(())
    }

    pub fn push_row_of(&mut self, cells: &[&str]) -> Result<()> {
        self.push_row(cells.iter().map(|cell| cell.to_string()).collect())
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn clear(&mut self) {
        self.rows.clear();
    }

    pub fn to_text(&self) -> String {
        let mut widths: Vec<usize> = self.headers.iter().map(|header| display_width(header)).collect();

        for row in &self.rows {
            for (index, cell) in row.iter().enumerate() {
                let width = display_width(cell);

                if width > widths[index] {
                    widths[index] = width;
                }
            }
        }

        let mut lines: Vec<String> = Vec::with_capacity(self.rows.len() + 3);

        lines.push(self.render_row(&self.headers, &widths));

        let separator: Vec<String> = widths.iter().map(|width| "-".repeat(*width)).collect();

        lines.push(separator.join("-+-"));

        for row in &self.rows {
            lines.push(self.render_row(row, &widths));
        }

        lines.join("\n")
    }

    fn render_row(&self, cells: &[String], widths: &[usize]) -> String {
        let mut rendered: Vec<String> = Vec::with_capacity(cells.len());

        for (index, cell) in cells.iter().enumerate() {
            let padding = widths[index].saturating_sub(display_width(cell));

            rendered.push(format!("{}{}", cell, " ".repeat(padding)));
        }

        rendered.join(" | ")
    }
}

fn display_width(value: &str) -> usize {
    value.chars().count()
}

fn truncate(value: &str, max_width: usize) -> String {
    if display_width(value) <= max_width {
        return value.to_string();
    }

    let mut output: String = value.chars().take(max_width.saturating_sub(3)).collect();

    output.push_str("...");

    output
}
