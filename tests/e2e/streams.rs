#[path = "routing/fixtures.rs"]
mod fixtures;
#[path = "routing/redirection.rs"]
mod redirection;
#[path = "routing/transparency.rs"]
mod transparency;
use crate::support::{complete_command, create_tab};
use fixtures::{assert_parent, pipe_command, start_runtime};
#[test]
fn redirected_python_flags_and_aliases_preserve_streams_and_exit_status() {
    let (_guard, cwd, parent) = start_runtime("pipeline arguments");
    let created = create_tab(&cwd, parent);
    let script =
        "import sys\nprint('PIPE_STDOUT')\nprint('PIPE_STDERR', file=sys.stderr)\nsys.exit(7)\n";
    for target in ["python -i", "python3"] {
        let command = pipe_command(parent, script, target);
        let result = complete_command(&created.tab_id, &command);
        assert_eq!(result.exit_code, Some(7_i32), "{target}: {result:?}");
        assert!(
            result.stdout.contains("PIPE_STDOUT"),
            "{target}: {result:?}"
        );
        assert!(
            result.stderr.contains("PIPE_STDERR"),
            "{target}: {result:?}"
        );
        assert!(!result.stdout.contains("PIPE_STDERR"));
        assert!(!result.stderr.contains("PIPE_STDOUT"));
        assert_parent(&created.tab_id, parent);
    }
}
#[test]
fn piped_bash_does_not_take_over_the_terminal() {
    let (_guard, cwd, parent) = start_runtime("pipeline shell");
    let created = create_tab(&cwd, parent);
    for target in ["bash", "bash -i"] {
        let command = pipe_command(parent, "printf '%s\\n' 'BASH_PIPE_RAN'\nexit 7\n", target);
        let result = complete_command(&created.tab_id, &command);
        assert_eq!(result.exit_code, Some(7_i32), "{target}: {result:?}");
        assert!(
            result.stdout.contains("BASH_PIPE_RAN"),
            "{target}: {result:?}"
        );
        assert_parent(&created.tab_id, parent);
    }
}
#[cfg(windows)]
#[test]
fn bash_runs_commands_and_scripts_without_a_system_shell() {
    let guard = crate::support::locked_with_env(&[]);
    let cwd = crate::support::temp_dir("embedded bash");
    let mut env = guard.env();
    env.push(("PATH".to_owned(), cwd.to_str().unwrap().to_owned()));
    let tab = crate::support::create_tab_with_env(&cwd, "bash", &env);
    std::fs::write(cwd.join("args.sh"), "printf '%s' \"$1\"; exit 17").unwrap();
    for command in [
        r#"bash -c 'printf "%s" "$1"; exit 17' label 'two words'"#,
        "bash args.sh 'two words'",
        r#"printf 'two words\n' | { read -r input; printf '%s' "$input"; exit 17; }"#,
    ] {
        let result = complete_command(&tab.tab_id, command);
        assert_eq!(result.exit_code, Some(17_i32), "{result:?}");
        assert_eq!(result.stdout.trim(), "two words");
    }
}
