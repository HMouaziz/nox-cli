pub fn v03_template() -> String {
    "version: \"v0.3\"\n".to_string()
        + "name: \"example\"\n"
        + "context:\n"
        + "  repo: \".\"\n"
        + "  worktree: \".nox/worktrees/default\"\n"
        + "steps:\n"
        + "  - id: \"step-1\"\n"
        + "    uses: \"shell\"\n"
        + "    with:\n"
        + "      cmd: [\"echo\", \"hello\"]\n"
}
