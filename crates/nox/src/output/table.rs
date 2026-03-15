#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionStatusRow {
    pub session_id: String,
    pub state: String,
    pub branch: String,
    pub worktree_path: String,
}

const HEADERS: [&str; 4] = ["session_id", "state", "branch", "worktree_path"];

pub fn render_session_status_table(rows: &[SessionStatusRow]) -> String {
    let mut widths = [
        HEADERS[0].len(),
        HEADERS[1].len(),
        HEADERS[2].len(),
        HEADERS[3].len(),
    ];

    for row in rows {
        widths[0] = widths[0].max(row.session_id.len());
        widths[1] = widths[1].max(row.state.len());
        widths[2] = widths[2].max(row.branch.len());
        widths[3] = widths[3].max(row.worktree_path.len());
    }

    let mut out = String::new();
    out.push_str(&format_row(&HEADERS, &widths));
    out.push('\n');
    out.push_str(&separator(&widths));
    out.push('\n');
    for row in rows {
        let cols = [
            row.session_id.as_str(),
            row.state.as_str(),
            row.branch.as_str(),
            row.worktree_path.as_str(),
        ];
        out.push_str(&format_row(&cols, &widths));
        out.push('\n');
    }
    out
}

fn format_row(cols: &[&str; 4], widths: &[usize; 4]) -> String {
    format!(
        "{:<w0$} | {:<w1$} | {:<w2$} | {:<w3$}",
        cols[0],
        cols[1],
        cols[2],
        cols[3],
        w0 = widths[0],
        w1 = widths[1],
        w2 = widths[2],
        w3 = widths[3]
    )
}

fn separator(widths: &[usize; 4]) -> String {
    format!(
        "{}-+-{}-+-{}-+-{}",
        "-".repeat(widths[0]),
        "-".repeat(widths[1]),
        "-".repeat(widths[2]),
        "-".repeat(widths[3])
    )
}

#[cfg(test)]
mod tests {
    use super::{render_session_status_table, SessionStatusRow};

    #[test]
    fn table_headers_are_in_locked_order() {
        let rendered = render_session_status_table(&[SessionStatusRow {
            session_id: "ses-a".to_string(),
            state: "active".to_string(),
            branch: "feature/a".to_string(),
            worktree_path: "C:/tmp/a".to_string(),
        }]);

        let header = rendered.lines().next().expect("header");
        assert!(header.starts_with("session_id"), "header={header}");
        assert!(
            header.contains("session_id")
                && header.contains("state")
                && header.contains("branch")
                && header.contains("worktree_path"),
            "header={header}"
        );
        let expected_order = ["session_id", "state", "branch", "worktree_path"];
        let mut positions = Vec::new();
        for col in expected_order {
            positions.push(header.find(col).expect("column"));
        }
        assert!(positions.windows(2).all(|w| w[0] < w[1]), "header={header}");
    }
}
