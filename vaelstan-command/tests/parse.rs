//! Integration tests for parsing, help, diagnostics, and accessors against
//! the shared rich specification in `common`.

mod common;

use std::ffi::{OsStr, OsString};

use common::{SPEC, os, parsed, parsed_owned};
use vaelstan_command::{Help, Outcome, UsageError, UsageErrorKind, parse, render_help};

fn error_of(args: &[OsString]) -> UsageError {
    match parse(&SPEC, args) {
        Err(error) => error,
        Ok(outcome) => panic!("expected a usage error, got {outcome:?}"),
    }
}

fn help_of(args: &[OsString]) -> Help {
    match parse(&SPEC, args) {
        Ok(Outcome::Help(help)) => help,
        Ok(outcome) => panic!("expected help, got {outcome:?}"),
        Err(error) => panic!("expected help, got error:\n{}", error.render_diagnostic()),
    }
}

#[test]
fn rich_spec_is_valid() {
    SPEC.validate().expect("rich spec validates");
}

#[test]
fn root_no_args_is_missing_command() {
    let error = error_of(&os(&[]));
    assert_eq!(error.kind(), UsageErrorKind::MissingRequired);
    assert_eq!(error.path(), &[] as &[&str]);
    assert_eq!(error.token(), None);
    let diagnostic = error.render_diagnostic();
    assert!(diagnostic.starts_with("error: missing command\nUsage:\n  mini"));
    assert!(diagnostic.contains("list"));
    assert!(diagnostic.contains("themes"));
}

#[test]
fn root_help() {
    for args in [os(&["-h"]), os(&["--help"])] {
        let help = help_of(&args);
        assert_eq!(help.path(), &[] as &[&str]);
        let text = help.render();
        assert!(text.contains("mini \u{2014} test root"), "{text}");
        assert!(
            text.contains("Usage:\n  mini [--config <PATH>] <COMMAND>"),
            "{text}"
        );
        assert!(text.contains("Commands:"));
        assert!(text.contains("-h, --help"));
    }
}

#[test]
fn leaf_help_at_every_depth() {
    let themes = help_of(&os(&["themes", "--help"]));
    assert_eq!(themes.path(), &["themes"]);
    assert!(
        themes
            .render()
            .contains("mini themes [--verbose] [--policy <WORD>] <COMMAND>")
    );

    let check = help_of(&os(&["themes", "check", "-h"]));
    assert_eq!(check.path(), &["themes", "check"]);
    assert!(check.render().contains("mini themes check [<file>]"));

    let list = help_of(&os(&["list", "-h"]));
    assert_eq!(list.path(), &["list"]);
    assert!(list.render().contains("--limit <N>"));
}

#[test]
fn help_after_options_is_help() {
    let help = help_of(&os(&["list", "--limit", "3", "--help"]));
    assert_eq!(help.path(), &["list"]);
}

#[test]
fn help_with_trailing_junk_is_an_error() {
    let error = error_of(&os(&["list", "--help", "junk"]));
    assert_eq!(error.kind(), UsageErrorKind::UnexpectedArgument);
    assert_eq!(error.token(), Some(OsStr::new("junk")));

    let error = error_of(&os(&["--help", "list"]));
    assert_eq!(error.kind(), UsageErrorKind::UnexpectedArgument);
    assert_eq!(error.token(), Some(OsStr::new("list")));
}

#[test]
fn help_with_value_is_unknown_argument() {
    let error = error_of(&os(&["--help=x"]));
    assert_eq!(error.kind(), UsageErrorKind::UnknownArgument);
}

#[test]
fn unknown_command_has_no_prefix_or_fuzzy_matching() {
    let error = error_of(&os(&["lis"]));
    assert_eq!(error.kind(), UsageErrorKind::UnknownCommand);
    assert_eq!(error.token(), Some(OsStr::new("lis")));
    let diagnostic = error.render_diagnostic();
    assert!(diagnostic.starts_with("error: unknown command 'lis'\n"));
    // The node’s expected commands are listed instead of a suggestion.
    assert!(diagnostic.contains("Commands:"));
    assert!(diagnostic.contains("themes"));

    let error = error_of(&os(&["themes", "lis"]));
    assert_eq!(error.kind(), UsageErrorKind::UnknownCommand);
    assert_eq!(error.path(), &["themes"]);
}

#[test]
fn unknown_arguments_and_combined_shorts() {
    for args in [
        os(&["list", "--bogus"]),
        os(&["list", "-x"]),
        os(&["list", "-vn"]),
        os(&["list", "-n42"]),
        os(&["list", "-hv"]),
    ] {
        let error = error_of(&args);
        assert_eq!(
            error.kind(),
            UsageErrorKind::UnknownArgument,
            "args: {args:?}"
        );
    }
}

#[test]
fn duplicate_option_and_flag() {
    let error = error_of(&os(&["list", "--limit", "1", "--limit", "2"]));
    assert_eq!(error.kind(), UsageErrorKind::DuplicateArgument);
    assert_eq!(error.argument(), Some("limit"));

    let error = error_of(&os(&["list", "-v", "--verbose"]));
    assert_eq!(error.kind(), UsageErrorKind::DuplicateArgument);
    assert_eq!(error.argument(), Some("verbose"));
}

#[test]
fn repeatable_option_collects_in_order() {
    let parsed = parsed_owned(&SPEC, os(&["list", "--tag", "a", "--tag=b", "--tag", "c"]));
    assert_eq!(parsed.strings("tag"), ["a", "b", "c"]);
    assert_eq!(parsed.count("tag"), 3);
}

#[test]
fn ordered_options_preserve_interleaving_across_names() {
    use vaelstan_command::OptionOccurrenceValue;

    // `--config` is a root (branch) option, `--tag`/`--limit`/`--verbose`
    // are leaf options, and `--output` carries a native path: the ordered
    // view must reproduce command-line order across all of them, including
    // interleaved repeatable occurrences that per-name accessors regroup.
    let parsed = parsed_owned(
        &SPEC,
        os(&[
            "--config",
            "/tmp/cfg",
            "list",
            "--tag",
            "a",
            "--limit",
            "3",
            "--tag=b",
            "-v",
            "--output=/tmp/out",
        ]),
    );
    let ordered: Vec<(&str, OptionOccurrenceValue<'_>)> = parsed
        .ordered_options()
        .iter()
        .map(|occurrence| (occurrence.name(), occurrence.value()))
        .collect();
    assert_eq!(
        ordered,
        [
            (
                "config",
                OptionOccurrenceValue::Path(std::path::Path::new("/tmp/cfg"))
            ),
            ("tag", OptionOccurrenceValue::Text("a")),
            ("limit", OptionOccurrenceValue::U64(3)),
            ("tag", OptionOccurrenceValue::Text("b")),
            ("verbose", OptionOccurrenceValue::Flag),
            (
                "output",
                OptionOccurrenceValue::Path(std::path::Path::new("/tmp/out"))
            ),
        ]
    );
}

#[test]
fn option_forms() {
    for args in [
        os(&["list", "--limit", "42"]),
        os(&["list", "--limit=42"]),
        os(&["list", "-n", "42"]),
        os(&["list", "-n=42"]),
    ] {
        let parsed = parsed(&SPEC, &args);
        assert_eq!(parsed.option_u64("limit"), Some(42), "args: {args:?}");
    }
    let parsed = parsed_owned(&SPEC, os(&["list", "--output=/tmp/x"]));
    assert_eq!(
        parsed.value_path("output").map(|path| path.to_str()),
        Some(Some("/tmp/x"))
    );
    let parsed = parsed_owned(&SPEC, os(&["list", "--output", "/tmp/x"]));
    assert_eq!(
        parsed.value_path("output").map(|path| path.to_str()),
        Some(Some("/tmp/x"))
    );
}

#[test]
fn missing_value() {
    let error = error_of(&os(&["list", "--limit"]));
    assert_eq!(error.kind(), UsageErrorKind::MissingValue);
    assert_eq!(error.argument(), Some("limit"));

    // A following option-like token is not consumed as the value, and the
    // trailing --help does not rescue the parse.
    let error = error_of(&os(&["list", "--limit", "--help"]));
    assert_eq!(error.kind(), UsageErrorKind::MissingValue);

    let error = error_of(&os(&["list", "--offset", "-5"]));
    assert_eq!(error.kind(), UsageErrorKind::MissingValue);

    // The `=` form is the way to pass a value starting with `-`.
    let parsed = parsed_owned(&SPEC, os(&["list", "--offset=-5"]));
    assert_eq!(parsed.option_i64("offset"), Some(-5));
}

#[test]
fn invalid_typed_values() {
    let error = error_of(&os(&["list", "--limit", "abc"]));
    assert_eq!(error.kind(), UsageErrorKind::InvalidValue);
    assert_eq!(error.argument(), Some("limit"));
    assert_eq!(error.token(), Some(OsStr::new("abc")));

    let error = error_of(&os(&["list", "--limit=99999999999999999999999"]));
    assert_eq!(error.kind(), UsageErrorKind::InvalidValue);

    let error = error_of(&os(&["list", "--limit=-1"]));
    assert_eq!(error.kind(), UsageErrorKind::InvalidValue);

    let error = error_of(&os(&["list", "--limit="]));
    assert_eq!(error.kind(), UsageErrorKind::InvalidValue);
    assert_eq!(error.token(), Some(OsStr::new("")));
}

#[test]
fn flag_with_value_is_rejected() {
    let error = error_of(&os(&["list", "--verbose=true"]));
    assert_eq!(error.kind(), UsageErrorKind::UnexpectedValue);
    assert_eq!(error.argument(), Some("verbose"));

    let error = error_of(&os(&["list", "-v=true"]));
    assert_eq!(error.kind(), UsageErrorKind::UnexpectedValue);

    let error = error_of(&os(&["list", "-vv"]));
    assert_eq!(error.kind(), UsageErrorKind::UnknownArgument);
}

#[test]
fn double_dash_escapes_option_parsing() {
    let parsed = parsed_owned(&SPEC, os(&["check", "--", "-h"]));
    assert_eq!(
        parsed.value_path("file").map(|path| path.to_str()),
        Some(Some("-h"))
    );

    let parsed = parsed_owned(&SPEC, os(&["check", "--", "--help"]));
    assert_eq!(
        parsed.value_path("file").map(|path| path.to_str()),
        Some(Some("--help"))
    );

    let error = error_of(&os(&["list", "--", "--help"]));
    assert_eq!(error.kind(), UsageErrorKind::UnexpectedArgument);

    let error = error_of(&os(&["--", "list"]));
    assert_eq!(error.kind(), UsageErrorKind::UnexpectedArgument);
    assert_eq!(error.token(), Some(OsStr::new("list")));
}

#[test]
fn dash_alone_and_empty_are_values() {
    let parsed = parsed_owned(&SPEC, os(&["check", "-"]));
    assert_eq!(
        parsed.value_path("file").map(|path| path.to_str()),
        Some(Some("-"))
    );

    // Empty is a value, not absence: it reaches the caller as a path.
    let parsed = parsed_owned(&SPEC, os(&["check", ""]));
    assert_eq!(
        parsed.value_path("file").map(|path| path.to_str()),
        Some(Some(""))
    );

    // As a command it is simply unknown.
    let error = error_of(&os(&[""]));
    assert_eq!(error.kind(), UsageErrorKind::UnknownCommand);
    assert_eq!(error.token(), Some(OsStr::new("")));
}

#[test]
fn leaf_help_flip_and_escape() {
    // `check -h` is help at the leaf (the intentional flip);
    // `check -- -h` above is the way to name that file.
    let help = help_of(&os(&["check", "-h"]));
    assert_eq!(help.path(), &["check"]);
}

#[test]
fn extra_positionals_are_rejected() {
    let error = error_of(&os(&["check", "one", "two"]));
    assert_eq!(error.kind(), UsageErrorKind::UnexpectedArgument);
    assert_eq!(error.token(), Some(OsStr::new("two")));

    let error = error_of(&os(&["list", "extra"]));
    assert_eq!(error.kind(), UsageErrorKind::UnexpectedArgument);
}

#[test]
fn missing_required_positional() {
    let error = error_of(&os(&["check"]));
    assert_eq!(error.kind(), UsageErrorKind::MissingRequired);
    assert_eq!(error.argument(), Some("file"));
    assert_eq!(error.path(), &["check"]);
    assert!(
        error
            .render_diagnostic()
            .contains("missing required argument '<file>'")
    );

    let error = error_of(&os(&["echo"]));
    assert_eq!(error.kind(), UsageErrorKind::MissingRequired);
    assert_eq!(error.argument(), Some("word"));
}

#[test]
fn variadic_positional_collects_the_rest() {
    let parsed = parsed_owned(&SPEC, os(&["echo", "one", "two", "three"]));
    assert_eq!(parsed.string("word"), Some("one"));
    assert_eq!(parsed.strings("rest"), ["two", "three"]);
    let names: Vec<&str> = parsed
        .positionals()
        .iter()
        .map(|positional| positional.name())
        .collect();
    assert_eq!(names, ["word", "rest", "rest"]);
    assert_eq!(parsed.positionals()[0].string(), Some("one"));
}

#[test]
fn branch_alone_is_missing_command() {
    let error = error_of(&os(&["themes"]));
    assert_eq!(error.kind(), UsageErrorKind::MissingRequired);
    assert_eq!(error.path(), &["themes"]);
    assert_eq!(error.token(), None);
    let diagnostic = error.render_diagnostic();
    assert!(diagnostic.contains("mini themes"));
    assert!(diagnostic.contains("css"));
}

#[test]
fn branch_and_root_options_before_subcommand() {
    let parsed = parsed_owned(
        &SPEC,
        os(&["--config", "cfg.yaml", "themes", "--verbose", "list"]),
    );
    assert_eq!(parsed.path(), &["themes", "list"]);
    assert!(parsed.flag("verbose"));
    assert_eq!(
        parsed.value_path("config").map(|path| path.to_str()),
        Some(Some("cfg.yaml"))
    );

    // The branch flag is not defined at the leaf.
    let error = error_of(&os(&["themes", "list", "--verbose"]));
    assert_eq!(error.kind(), UsageErrorKind::UnknownArgument);
}

#[test]
fn branch_option_value_equal_to_subcommand_name() {
    // The value `list` is consumed by --policy; the following `list` is
    // the subcommand. Completion walkers must mirror this consumption.
    let parsed = parsed_owned(&SPEC, os(&["themes", "--policy", "list", "list"]));
    assert_eq!(parsed.path(), &["themes", "list"]);
    assert_eq!(parsed.string("policy"), Some("list"));

    let parsed = parsed_owned(&SPEC, os(&["themes", "--policy=list", "check"]));
    assert_eq!(parsed.path(), &["themes", "check"]);
    assert_eq!(parsed.string("policy"), Some("list"));

    // Root option value equal to a branch name, then the real branch.
    let parsed = parsed_owned(&SPEC, os(&["--config", "themes", "themes", "css"]));
    assert_eq!(parsed.path(), &["themes", "css"]);
    assert_eq!(
        parsed.value_path("config").map(|path| path.to_str()),
        Some(Some("themes"))
    );
}

#[test]
fn optional_positional_may_be_absent() {
    let parsed = parsed_owned(&SPEC, os(&["themes", "check"]));
    assert_eq!(parsed.path(), &["themes", "check"]);
    assert_eq!(parsed.value_path("file"), None);
}

#[test]
fn accessors_do_not_coerce_between_kinds() {
    let parsed = parsed_owned(&SPEC, os(&["list", "--limit", "5"]));
    assert_eq!(parsed.program(), "mini");
    assert_eq!(parsed.command().name, "list");
    assert_eq!(parsed.string("limit"), None);
    assert_eq!(parsed.value_path("limit"), None);
    assert_eq!(parsed.option_u64("word"), None);
    assert_eq!(parsed.option_i64("limit"), None);
    assert!(!parsed.flag("limit"));
    assert_eq!(parsed.string("missing"), None);
    assert_eq!(parsed.count("missing"), 0);
    assert_eq!(parsed.count("limit"), 1);
}

#[test]
fn path_positional_accessors() {
    let parsed = parsed_owned(&SPEC, os(&["check", "some/path"]));
    assert_eq!(parsed.string("file"), None);
    assert_eq!(
        parsed.value_path("file").map(|path| path.to_str()),
        Some(Some("some/path"))
    );
    let positional = &parsed.positionals()[0];
    assert_eq!(positional.name(), "file");
    assert_eq!(positional.string(), None);
    assert_eq!(
        positional.value_path().map(|path| path.to_str()),
        Some(Some("some/path"))
    );
}

#[test]
fn render_help_free_function() {
    let text = render_help(&SPEC, &["themes", "check"]).expect("known path");
    assert!(text.contains("mini themes check [<file>]"));
    assert!(render_help(&SPEC, &[]).expect("root").contains("Usage:"));
    assert_eq!(render_help(&SPEC, &["bogus"]), None);
    assert_eq!(render_help(&SPEC, &["themes", "bogus"]), None);
}

#[test]
fn renders_are_deterministic() {
    let help = help_of(&os(&["themes", "--help"]));
    assert_eq!(help.render(), help.render());
    let error = error_of(&os(&["themes", "bogus"]));
    assert_eq!(error.render_diagnostic(), error.render_diagnostic());
}

#[test]
fn hostile_tokens_do_not_panic_and_diagnostics_are_sanitised() {
    let long = "a".repeat(300);
    let cases: Vec<Vec<&str>> = vec![
        vec!["bad\nname\u{1b}[31m"],
        vec!["list", &long],
        vec!["list", "--limit", &long],
        vec!["\u{1b}[31m"],
        vec!["check", "\n"],
        vec!["echo", "\r\n\t"],
    ];
    for args in cases {
        let owned = os(&args);
        match parse(&SPEC, &owned) {
            Ok(_) => {}
            Err(error) => {
                let diagnostic = error.render_diagnostic();
                assert!(!diagnostic.contains('\u{1b}'), "{diagnostic:?}");
                assert!(!diagnostic.contains(&"a".repeat(201)), "{diagnostic:?}");
                // Only the diagnostic's own line breaks remain: the
                // structural newlines of a rendered diagnostic are few.
                assert!(diagnostic.matches('\n').count() <= 12, "{diagnostic:?}");
            }
        }
    }

    let error = error_of(&os(&["bad\nname"]));
    let diagnostic = error.render_diagnostic();
    assert!(diagnostic.contains("bad?name"), "{diagnostic:?}");
    assert!(!diagnostic.contains("\nname"), "{diagnostic:?}");
}

#[test]
fn hostile_token_sweep_never_panics() {
    let alphabet = [
        "",
        "-",
        "--",
        "-h",
        "--help",
        "--limit",
        "--limit=1",
        "list",
        "check",
        "themes",
        "\n",
        "-x",
    ];
    for first in alphabet {
        let _ = parse(&SPEC, &os(&[first]));
        for second in alphabet {
            let _ = parse(&SPEC, &os(&[first, second]));
        }
    }
}

#[cfg(unix)]
mod unix_paths {
    use std::ffi::OsString;
    use std::os::unix::ffi::{OsStrExt, OsStringExt};

    use vaelstan_command::{Outcome, UsageErrorKind, parse};

    use super::{SPEC, error_of, os, parsed_owned};

    fn bytes_os(bytes: &[u8]) -> OsString {
        OsString::from_vec(bytes.to_vec())
    }

    #[test]
    fn non_utf8_path_positional_is_preserved() {
        let args = vec![OsString::from("check"), bytes_os(&[0x2f, 0xff])];
        let parsed = parsed_owned(&SPEC, args);
        let path = parsed.value_path("file").expect("path positional");
        assert_eq!(path.as_os_str().as_bytes(), &[0x2f, 0xff]);
    }

    #[test]
    fn non_utf8_string_positional_is_invalid_utf8() {
        let args = vec![OsString::from("echo"), bytes_os(&[0xff])];
        let error = error_of(&args);
        assert_eq!(error.kind(), UsageErrorKind::InvalidUtf8);
        assert_eq!(error.argument(), Some("word"));
    }

    #[test]
    fn non_utf8_in_command_position_is_invalid_utf8() {
        let error = error_of(&[bytes_os(&[0xff])]);
        assert_eq!(error.kind(), UsageErrorKind::InvalidUtf8);
        assert_eq!(error.path(), &[] as &[&str]);

        let args = vec![OsString::from("themes"), bytes_os(&[0xff])];
        let error = error_of(&args);
        assert_eq!(error.kind(), UsageErrorKind::InvalidUtf8);
        assert_eq!(error.path(), &["themes"]);
    }

    #[test]
    fn non_utf8_option_token_is_invalid_utf8() {
        let mut token = b"--".to_vec();
        token.push(0xff);
        let args = vec![OsString::from("list"), bytes_os(&token)];
        let error = error_of(&args);
        assert_eq!(error.kind(), UsageErrorKind::InvalidUtf8);
        assert_eq!(error.path(), &["list"]);
    }

    #[test]
    fn non_utf8_path_option_separate_and_assigned_forms() {
        let args = vec![
            OsString::from("list"),
            OsString::from("--output"),
            bytes_os(&[0xff]),
        ];
        let parsed = parsed_owned(&SPEC, args);
        assert_eq!(
            parsed
                .value_path("output")
                .map(|path| path.as_os_str().as_bytes()),
            Some(&[0xff][..])
        );

        let mut token = b"--output=".to_vec();
        token.push(0xfe);
        let args = vec![OsString::from("list"), bytes_os(&token)];
        let parsed = parsed_owned(&SPEC, args);
        assert_eq!(
            parsed
                .value_path("output")
                .map(|path| path.as_os_str().as_bytes()),
            Some(&[0xfe][..])
        );
    }

    #[test]
    fn non_utf8_string_option_value_is_invalid_utf8() {
        let args = vec![
            OsString::from("list"),
            OsString::from("--tag"),
            bytes_os(&[0xff]),
        ];
        let error = error_of(&args);
        assert_eq!(error.kind(), UsageErrorKind::InvalidUtf8);
        assert_eq!(error.argument(), Some("tag"));
    }

    #[test]
    fn non_utf8_after_double_dash_is_a_path_value() {
        let args = vec![
            OsString::from("check"),
            OsString::from("--"),
            bytes_os(&[0x2d, 0xff]),
        ];
        match parse(&SPEC, &args) {
            Ok(Outcome::Parsed(parsed)) => {
                let path = parsed.value_path("file").expect("path positional");
                assert_eq!(path.as_os_str().as_bytes(), &[0x2d, 0xff]);
            }
            other => panic!("expected parsed path, got {other:?}"),
        }
        let _ = os(&["check"]);
    }
}
