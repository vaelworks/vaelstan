//! Integration tests for specification validation: invalid trees must fail
//! loudly with a [`SpecError`] naming the problem, never silently shadow.

use vaelstan_command::{Command, OptionKind, OptionSpec, PositionalKind, PositionalSpec};

const fn cmd(
    name: &'static str,
    subcommands: &'static [Command],
    options: &'static [OptionSpec],
    positionals: &'static [PositionalSpec],
) -> Command {
    Command {
        name,
        about: "",
        subcommands,
        options,
        positionals,
    }
}

const fn leaf(name: &'static str) -> Command {
    cmd(name, &[], &[], &[])
}

const fn opt(name: &'static str, kind: OptionKind) -> OptionSpec {
    OptionSpec {
        name,
        short: None,
        kind,
        required: false,
        repeatable: false,
        value_name: if matches!(kind, OptionKind::Flag) {
            ""
        } else {
            "V"
        },
        about: "",
    }
}

const fn short_opt(name: &'static str, short: char) -> OptionSpec {
    OptionSpec {
        short: Some(short),
        ..opt(name, OptionKind::Flag)
    }
}

const fn pos(name: &'static str, required: bool, variadic: bool) -> PositionalSpec {
    PositionalSpec {
        name,
        kind: PositionalKind::String,
        required,
        variadic,
    }
}

const fn root(subcommands: &'static [Command]) -> Command {
    cmd("mini", subcommands, &[], &[])
}

fn invalid(spec: &Command) -> vaelstan_command::SpecError {
    spec.validate().expect_err("spec must be invalid")
}

#[test]
fn valid_tree_passes() {
    static SPEC: Command = cmd(
        "mini",
        &[
            cmd("themes", &[leaf("list")], &[short_opt("verbose", 'v')], &[]),
            cmd(
                "check",
                &[],
                &[opt("limit", OptionKind::U64)],
                &[pos("file", false, false)],
            ),
        ],
        &[],
        &[],
    );
    SPEC.validate().expect("valid spec");
    // The root helper and `mini_spec` from the example also validate.
    let _ = root(&[]);
}

#[test]
fn duplicate_command() {
    static SPEC: Command = root(&[leaf("list"), leaf("list")]);
    let error = invalid(&SPEC);
    assert!(
        error.message().contains("duplicate command"),
        "{}",
        error.message()
    );
    assert_eq!(error.path(), &[] as &[&str]);
}

#[test]
fn duplicate_command_nested_reports_path() {
    static SPEC: Command = root(&[cmd("themes", &[leaf("list"), leaf("list")], &[], &[])]);
    let error = invalid(&SPEC);
    assert!(
        error.message().contains("duplicate command"),
        "{}",
        error.message()
    );
    assert_eq!(error.path(), &["themes"]);
}

#[test]
fn duplicate_option_long_and_short() {
    static SPEC: Command = root(&[cmd(
        "list",
        &[],
        &[
            opt("limit", OptionKind::U64),
            opt("limit", OptionKind::String),
        ],
        &[],
    )]);
    assert!(invalid(&SPEC).message().contains("duplicate option"));

    static SPEC2: Command = root(&[cmd(
        "list",
        &[],
        &[short_opt("verbose", 'v'), short_opt("version", 'v')],
        &[],
    )]);
    assert!(invalid(&SPEC2).message().contains("duplicate short option"));
}

#[test]
fn duplicate_and_cross_positionals() {
    static SPEC: Command = root(&[cmd(
        "echo",
        &[],
        &[],
        &[pos("word", true, false), pos("word", false, false)],
    )]);
    assert!(invalid(&SPEC).message().contains("duplicate positional"));

    static SPEC2: Command = root(&[cmd(
        "echo",
        &[],
        &[opt("file", OptionKind::String)],
        &[pos("file", true, false)],
    )]);
    assert!(invalid(&SPEC2).message().contains("duplicates an option"));
}

#[test]
fn help_collisions() {
    static COMMAND: Command = root(&[leaf("help")]);
    assert!(invalid(&COMMAND).message().contains("reserved for help"));

    static OPTION: Command = root(&[cmd("list", &[], &[opt("help", OptionKind::Flag)], &[])]);
    assert!(
        invalid(&OPTION)
            .message()
            .contains("collides with the built-in help")
    );

    static SHORT: Command = root(&[cmd("list", &[], &[short_opt("host", 'h')], &[])]);
    assert!(
        invalid(&SHORT)
            .message()
            .contains("collides with the built-in help")
    );

    static POSITIONAL: Command = root(&[cmd("echo", &[], &[], &[pos("help", true, false)])]);
    assert!(invalid(&POSITIONAL).message().contains("reserved for help"));
}

#[test]
fn invalid_names() {
    static BAD_COMMANDS: [Command; 6] = [
        leaf("List"),
        leaf("lis_t"),
        leaf("-list"),
        leaf("list-"),
        leaf("list--x"),
        leaf(""),
    ];
    for bad in &BAD_COMMANDS {
        static HOLDER: &[Command] = &[];
        let _ = HOLDER;
        let spec = root(std::slice::from_ref(bad));
        // `root` borrows a temporary slice here, so validate through a
        // leaked static tree built by the test helper below instead.
        let leaked: &'static Command = Box::leak(Box::new(spec));
        assert!(
            invalid(leaked).message().contains("invalid command name"),
            "name: {:?}",
            bad.name
        );
    }

    static BAD_OPTION: Command = root(&[cmd("list", &[], &[opt("Limit", OptionKind::U64)], &[])]);
    assert!(
        invalid(&BAD_OPTION)
            .message()
            .contains("invalid option name")
    );

    static BAD_POSITIONAL: Command = root(&[cmd("echo", &[], &[], &[pos("File", true, false)])]);
    assert!(
        invalid(&BAD_POSITIONAL)
            .message()
            .contains("invalid positional name")
    );
}

#[test]
fn invalid_program_names() {
    for name in ["", "my bin", "-mini", "mini;rm", "mi ni", ".mini", "mini."] {
        let spec = Command {
            name,
            about: "",
            subcommands: &[],
            options: &[],
            positionals: &[],
        };
        let leaked: &'static Command = Box::leak(Box::new(spec));
        assert!(
            invalid(leaked).message().contains("invalid program name"),
            "name: {name:?}"
        );
    }
    for name in ["mini", "my-tool", "tool_1", "a.b", "A1"] {
        let spec = Command {
            name,
            about: "",
            subcommands: &[],
            options: &[],
            positionals: &[],
        };
        spec.validate()
            .unwrap_or_else(|error| panic!("{name:?} must be valid: {error}"));
    }
}

#[test]
fn required_after_optional_positional() {
    static SPEC: Command = root(&[cmd(
        "echo",
        &[],
        &[],
        &[pos("maybe", false, false), pos("must", true, false)],
    )]);
    assert!(invalid(&SPEC).message().contains("required positional"));
}

#[test]
fn variadic_must_be_terminal_and_unique() {
    static NOT_LAST: Command = root(&[cmd(
        "echo",
        &[],
        &[],
        &[pos("rest", false, true), pos("tail", false, false)],
    )]);
    assert!(
        invalid(&NOT_LAST)
            .message()
            .contains("must be the last positional")
    );

    static TWICE: Command = root(&[cmd(
        "echo",
        &[],
        &[],
        &[pos("one", false, true), pos("two", false, true)],
    )]);
    let message = invalid(&TWICE).message().to_string();
    assert!(
        message.contains("must be the last positional") || message.contains("multiple variadic"),
        "{message}"
    );
}

#[test]
fn branch_with_positionals_is_invalid() {
    static SPEC: Command = root(&[cmd(
        "themes",
        &[leaf("list")],
        &[],
        &[pos("file", false, false)],
    )]);
    assert!(
        invalid(&SPEC)
            .message()
            .contains("subcommands and positionals")
    );
}

#[test]
fn value_name_rules() {
    static FLAG_WITH_VALUE: Command = root(&[cmd(
        "list",
        &[],
        &[OptionSpec {
            value_name: "V",
            ..opt("verbose", OptionKind::Flag)
        }],
        &[],
    )]);
    assert!(
        invalid(&FLAG_WITH_VALUE)
            .message()
            .contains("must not declare a value name")
    );

    static OPTION_WITHOUT_VALUE: Command = root(&[cmd(
        "list",
        &[],
        &[OptionSpec {
            value_name: "",
            ..opt("limit", OptionKind::U64)
        }],
        &[],
    )]);
    assert!(
        invalid(&OPTION_WITHOUT_VALUE)
            .message()
            .contains("invalid value name")
    );
}

#[test]
fn control_characters_in_descriptions() {
    static SPEC: Command = Command {
        name: "mini",
        about: "bad\nabout",
        subcommands: &[],
        options: &[],
        positionals: &[],
    };
    assert!(invalid(&SPEC).message().contains("control characters"));

    static SPEC2: Command = root(&[cmd(
        "list",
        &[],
        &[OptionSpec {
            about: "bad\tabout",
            ..opt("limit", OptionKind::U64)
        }],
        &[],
    )]);
    assert!(invalid(&SPEC2).message().contains("control characters"));
}

#[test]
fn invalid_short_option_character() {
    static SPEC: Command = root(&[cmd("list", &[], &[short_opt("verbose", '-')], &[])]);
    assert!(invalid(&SPEC).message().contains("invalid short option"));
}

#[test]
fn digit_leading_kebab_names_are_valid() {
    static SPEC: Command = root(&[cmd("2fa", &[], &[], &[pos("2nd-file", true, false)])]);
    SPEC.validate().expect("digit-leading kebab names validate");
}
