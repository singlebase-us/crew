//! 人读输出的表格（L3，PLAN §1）：按终端显示宽度补齐每一列，末列不补空格。
//!
//! CLI 各子命令的列表和 `crew brief` 共用这里，中文头衔（宽字符占 2 列）和英文混排时列才对得齐；
//! `--json` 与 `crew serve` 的响应不经过这里。

pub use crate::infra::width::width;

/// 列与列之间空两格。
const SEP: &str = "  ";

/// 表格的一行：单元格，加上紧跟在它下面的附加行（`crew brief` 的分支、任务、报告）。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Row {
    cells: Vec<String>,
    notes: Vec<String>,
}

/// 一张左对齐的文本表格。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Table {
    rows: Vec<Row>,
}

impl Table {
    pub fn new() -> Self {
        Self::default()
    }

    /// 追加一行。各行可以有不同的列数，缺的列按空串算。
    pub fn push(&mut self, row: impl IntoIterator<Item = String>) {
        self.push_with_notes(row, std::iter::empty());
    }

    /// 追加一行，并带上渲染在它下面（自已带缩进）的附加行。
    pub fn push_with_notes(
        &mut self,
        row: impl IntoIterator<Item = String>,
        notes: impl IntoIterator<Item = String>,
    ) {
        self.rows.push(Row {
            cells: row.into_iter().collect(),
            notes: notes.into_iter().collect(),
        });
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// 渲染成多行文本，每行以 `\n` 结尾。最后一列不补空格，所以行尾没有空白；
    /// 中间的空列照样占着位置，后面的列仍然对齐。
    pub fn render(&self) -> String {
        let widths = self.widths();
        let mut out = String::new();
        for row in &self.rows {
            let last = row.cells.len().saturating_sub(1);
            for (i, cell) in row.cells.iter().enumerate() {
                if i > 0 {
                    out.push_str(SEP);
                }
                out.push_str(cell);
                if i < last {
                    out.extend(std::iter::repeat_n(
                        ' ',
                        widths[i].saturating_sub(width(cell)),
                    ));
                }
            }
            out.push('\n');
            for note in &row.notes {
                out.push_str(note);
                out.push('\n');
            }
        }
        out
    }

    /// 每一列的显示宽度：该列所有单元格里最宽的一个。
    fn widths(&self) -> Vec<usize> {
        let mut widths: Vec<usize> = Vec::new();
        for row in &self.rows {
            for (i, cell) in row.cells.iter().enumerate() {
                let w = width(cell);
                match widths.get_mut(i) {
                    Some(slot) => *slot = (*slot).max(w),
                    None => widths.push(w),
                }
            }
        }
        widths
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(cells: &[&str]) -> Vec<String> {
        cells.iter().map(|c| (*c).to_owned()).collect()
    }

    #[test]
    fn render_aligns_mixed_width_columns() {
        let mut table = Table::new();
        table.push(row(&["fe-dev", "前端工程师", "pi", "1"]));
        table.push(row(&["junior-be", "初级后端", "claude", "38"]));
        assert_eq!(
            table.render(),
            "fe-dev     前端工程师  pi      1\n\
             junior-be  初级后端    claude  38\n"
        );
    }

    #[test]
    fn render_keeps_empty_columns_in_place() {
        let mut table = Table::new();
        table.push(row(&["t1", "", "ready"]));
        table.push(row(&["t22", "x", "ready"]));
        assert_eq!(table.render(), "t1      ready\nt22  x  ready\n");
    }

    #[test]
    fn render_does_not_pad_the_last_column() {
        let mut table = Table::new();
        table.push(row(&["a", "long tail"]));
        table.push(row(&["bbbb", "x"]));
        assert_eq!(table.render(), "a     long tail\nbbbb  x\n");
        for line in table.render().lines() {
            assert_eq!(line, line.trim_end());
        }
    }

    #[test]
    fn render_puts_notes_under_their_row() {
        let mut table = Table::new();
        table.push_with_notes(row(&["a", "x"]), [String::from("    task: t.md")]);
        table.push(row(&["bb", "y"]));
        assert_eq!(table.render(), "a   x\n    task: t.md\nbb  y\n");
    }

    #[test]
    fn render_of_no_rows_is_empty() {
        assert!(Table::new().is_empty());
        assert_eq!(Table::new().render(), "");
    }
}
