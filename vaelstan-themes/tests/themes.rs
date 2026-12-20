use std::io::Write as _;

use flate2::Compression;
use flate2::write::GzEncoder;
use vaelstan_themes::{
    Color, LEGACY_SKIN_MIGRATION, LEGACY_THEME_PREFERENCE_STORAGE_KEY, MODE_LUMINANCE_THRESHOLD,
    PERSONAL_SETTINGS_STORAGE_KEY, SYSTEM_DARK_ID, SYSTEM_LIGHT_ID, THEME_GROUPS,
    THEME_PREFERENCE_STORAGE_KEY, TOKEN_NAMES, Theme, ThemeGroup, ThemeId, ThemeMode, ThemeTokens,
    WholeThemePreference, all_themes, builtin_picker_entries, builtin_themes,
    check_all_generated_parity, check_builtin_css_parity, check_builtin_generated_parity,
    check_pack_css_parity, embedded_all_picker_snapshot, embedded_all_prepaint_snapshot,
    embedded_css_snapshot, embedded_pack_css_snapshot, embedded_picker_snapshot,
    embedded_prepaint_snapshot, generate_all_picker_json, generate_all_prepaint_js, generate_css,
    generate_pack_css, generate_picker_json, generate_prepaint_js, pack_themes,
    resolve_whole_theme_preference,
};

fn builtin(id: &str) -> Theme {
    builtin_themes()
        .expect("built-ins parse")
        .into_iter()
        .find(|theme| theme.id().as_str() == id)
        .expect("built-in exists")
}

fn obsidian_json() -> String {
    builtin("obsidian-amethyst").to_json_string()
}

fn surfaces(theme: &Theme) -> [(&str, Color); 4] {
    let tokens = theme.tokens();
    [
        ("--vael-bg-canvas", tokens.bg_canvas),
        ("--vael-bg-surface", tokens.bg_surface),
        ("--vael-bg-elevated", tokens.bg_elevated),
        ("--vael-bg-sunken", tokens.bg_sunken),
    ]
}

fn assert_ratio(theme: &Theme, fg_name: &str, fg: Color, bg_name: &str, bg: Color, min: f64) {
    let ratio = fg.contrast_ratio(&bg);
    assert!(
        ratio >= min,
        "{}: {fg_name} on {bg_name} = {ratio:.2} < {min}",
        theme.id()
    );
}

#[test]
fn builtin_set_is_sorted_complete_and_system_free() {
    let themes = builtin_themes().expect("built-ins parse and validate");
    let ids_modes: Vec<(&str, ThemeMode)> = themes
        .iter()
        .map(|theme| (theme.id().as_str(), theme.mode()))
        .collect();
    assert_eq!(
        ids_modes,
        [
            ("alabaster-amethyst", ThemeMode::Light),
            ("alabaster-cobalt", ThemeMode::Light),
            ("alabaster-creme", ThemeMode::Light),
            ("alabaster-silver", ThemeMode::Light),
            ("fantasy-christmas", ThemeMode::Dark),
            ("halloween", ThemeMode::Dark),
            ("high-contrast-dark", ThemeMode::Dark),
            ("high-contrast-light", ThemeMode::Light),
            ("jade-citadel", ThemeMode::Dark),
            ("jade-scroll", ThemeMode::Light),
            ("midnight-cobalt", ThemeMode::Dark),
            ("obsidian-amethyst", ThemeMode::Dark),
            ("obsidian-silver", ThemeMode::Dark),
            ("obsidian-slate", ThemeMode::Dark),
            ("osaka-jade", ThemeMode::Dark),
            ("pixel-chronicle", ThemeMode::Dark),
            ("shades-of-jade", ThemeMode::Dark),
            ("spring-easter", ThemeMode::Light),
            ("st-patricks", ThemeMode::Light),
            ("storybook", ThemeMode::Dark),
            ("vercel", ThemeMode::Dark),
            ("winter-yuletide", ThemeMode::Dark),
        ]
    );
    assert!(themes.iter().all(|theme| theme.id().as_str() != "system"));
    assert_eq!(TOKEN_NAMES.len(), 31);
    for theme in &themes {
        assert_eq!(theme.tokens().iter().count(), 31);
        assert_eq!(
            theme
                .tokens()
                .iter()
                .map(|(name, _)| name)
                .collect::<Vec<_>>(),
            TOKEN_NAMES.to_vec()
        );
    }
}

#[test]
fn builtin_palettes_meet_the_documented_matrix() {
    for theme in builtin_themes().expect("built-ins parse") {
        let text_min = if theme.is_high_contrast() { 7.0 } else { 4.5 };
        for text_name in [
            "--vael-text-primary",
            "--vael-text-secondary",
            "--vael-text-muted",
        ] {
            let text = theme.token(text_name).expect("token exists");
            for (surface_name, surface) in surfaces(&theme) {
                assert_ratio(&theme, text_name, text, surface_name, surface, text_min);
            }
        }
        for status in ["success", "warn", "danger", "info"] {
            let fg_name = format!("--vael-status-{status}");
            let bg_name = format!("--vael-status-{status}-tint");
            assert_ratio(
                &theme,
                &fg_name,
                theme.token(&fg_name).expect("token exists"),
                &bg_name,
                theme.token(&bg_name).expect("token exists"),
                text_min,
            );
        }
        for accent_name in ["--vael-accent-solid", "--vael-accent-hover"] {
            assert_ratio(
                &theme,
                "--vael-text-on-accent",
                theme.tokens().text_on_accent,
                accent_name,
                theme.token(accent_name).expect("token exists"),
                5.0,
            );
        }
        for (surface_name, surface) in surfaces(&theme) {
            assert_ratio(
                &theme,
                "--vael-accent-text",
                theme.tokens().accent_text,
                surface_name,
                surface,
                5.0,
            );
            assert_ratio(
                &theme,
                "--vael-focus-ring",
                theme.tokens().focus_ring,
                surface_name,
                surface,
                3.0,
            );
            assert_ratio(
                &theme,
                "--vael-border-strong",
                theme.tokens().border_strong,
                surface_name,
                surface,
                3.0,
            );
        }

        let canvas = theme.tokens().bg_canvas.relative_luminance();
        match theme.mode() {
            ThemeMode::Dark => assert!(canvas < MODE_LUMINANCE_THRESHOLD, "{theme:?}"),
            ThemeMode::Light => assert!(canvas >= MODE_LUMINANCE_THRESHOLD, "{theme:?}"),
        }
        let expected_house = match theme.mode() {
            ThemeMode::Dark => "#C084FC",
            ThemeMode::Light => "#6D28D9",
        };
        assert_eq!(theme.tokens().house_purple.to_string(), expected_house);

        for (name, color) in theme.tokens().iter() {
            let hsl = color.to_hsl();
            assert!(
                !(hsl.saturation >= 0.15 && (165.0..=205.0).contains(&hsl.hue_degrees)),
                "{}: {name} {color} HSL {} deg at {:.0}% saturation is banned",
                theme.id(),
                hsl.hue_degrees,
                hsl.saturation * 100.0
            );
            let oklch = color.to_oklch();
            assert!(
                !(oklch.chroma >= 0.05 && (172.0..=238.0).contains(&oklch.hue_degrees)),
                "{}: {name} {color} OKLCH {} deg at {:.3} chroma is banned",
                theme.id(),
                oklch.hue_degrees,
                oklch.chroma
            );
        }
    }
}

#[test]
fn json_round_trip_and_lowercase_hex_normalisation() {
    let theme = builtin("obsidian-amethyst");
    let json = theme.to_json_string();
    for name in TOKEN_NAMES {
        assert!(json.contains(name), "missing {name} in canonical JSON");
    }
    assert_eq!(Theme::from_json_str(&json).expect("round trip"), theme);

    let lowered = obsidian_json().replace("\"#F59E0B\"", "\"#f59e0b\"");
    let parsed = Theme::from_json_str(&lowered).expect("lowercase hex parses");
    assert_eq!(
        parsed.token("--vael-chart-1").expect("token").to_string(),
        "#F59E0B"
    );
}

#[test]
fn strict_json_rejects_shape_violations() {
    let base = obsidian_json();

    let cases: Vec<(String, &str)> = vec![
        (
            base.replace("  \"schema_version\": 1,\n", ""),
            "schema_version",
        ),
        (
            base.replace("\"schema_version\": 1", "\"schema_version\": 2"),
            "unsupported schema_version 2",
        ),
        (
            base.replace(
                "  \"mode\": \"dark\",\n",
                "  \"mode\": \"dark\",\n  \"extra\": true,\n",
            ),
            "extra",
        ),
        (base.replace("  \"mode\": \"dark\",\n", ""), "mode"),
        (
            base.replace("    \"--vael-chart-1\": \"#F59E0B\",\n", ""),
            "chart-1",
        ),
        (
            base.replace(
                "\"--vael-chart-5\": \"#C084FC\"\n",
                "\"--vael-chart-5\": \"#C084FC\",\n    \"--vael-chart-6\": \"#FFFFFF\"\n",
            ),
            "chart-6",
        ),
        (
            base.replace(
                "  \"mode\": \"dark\",\n",
                "  \"mode\": \"dark\",\n  \"mode\": \"dark\",\n",
            ),
            "duplicate",
        ),
        (
            base.replace("\"mode\": \"dark\"", "\"mode\": \"system\""),
            "mode",
        ),
        (
            base.replace("\"mode\": \"dark\"", "\"mode\": \"DIM\""),
            "mode",
        ),
        ("{ not json".to_string(), "invalid theme JSON"),
        (
            base.replace("\"schema_version\": 1", "\"schema_version\": \"1\""),
            "schema_version",
        ),
    ];
    for (input, needle) in cases {
        let error = Theme::from_json_str(&input).expect_err("invalid input must fail");
        assert!(
            error.to_string().contains(needle),
            "error {error} should mention {needle}"
        );
    }
}

#[test]
fn unsafe_ids_modes_and_colors_are_rejected() {
    let base = obsidian_json();

    for bad_id in [
        "system", "System", "BAD", "-bad", "bad_id", "bad--id", "bad-", "", "a b", "b\u{e9}d",
    ] {
        let input = base.replace("\"obsidian-amethyst\"", &format!("\"{bad_id}\""));
        let error = Theme::from_json_str(&input).expect_err("unsafe id must fail");
        let needle = if bad_id == "system" {
            "reserved"
        } else {
            "invalid theme id"
        };
        assert!(error.to_string().contains(needle), "{bad_id}: {error}");
    }
    assert!(ThemeId::new("ok-theme-1").is_ok());
    assert!(ThemeMode::parse("system").is_err());

    for bad_color in [
        "red",
        "#FFF",
        "#00FFFF00",
        "rgb(0, 255, 255)",
        "hsl(180, 100%, 50%)",
        "oklch(0.7 0.15 190)",
        "var(--vael-chart-2)",
        "url(javascript:alert(1))",
        "#F59E0B; } body { display: none; }",
        "#GGGGGG",
        " #F59E0B",
        "#F59E0B ",
        "",
    ] {
        let quoted = format!("\"{bad_color}\"");
        let input = base.replace("\"#F59E0B\"", &quoted);
        let error = Theme::from_json_str(&input).expect_err("unsafe color must fail");
        assert!(
            error.to_string().contains("--vael-chart-1"),
            "{bad_color:?}: {error}"
        );
        if bad_color.len() >= 3 {
            assert!(
                !error.to_string().contains(bad_color),
                "error must not echo the raw value: {error}"
            );
        }
    }
}

#[test]
fn semantic_rules_reject_contrast_mode_house_and_banned_hues() {
    let base = obsidian_json();

    let low_contrast = base.replace("\"#AAAAB8\"", "\"#101012\"");
    let error = Theme::from_json_str(&low_contrast).expect_err("contrast must fail");
    assert!(error.to_string().contains("--vael-text-muted"), "{error}");
    assert!(error.to_string().contains("contrast failure"), "{error}");

    let wrong_mode = base.replace("\"mode\": \"dark\"", "\"mode\": \"light\"");
    let error = Theme::from_json_str(&wrong_mode).expect_err("mode split must fail");
    assert!(error.to_string().contains("luminance"), "{error}");

    let wrong_house = base.replace(
        "\"--vael-house-purple\": \"#C084FC\"",
        "\"--vael-house-purple\": \"#FF0000\"",
    );
    let error = Theme::from_json_str(&wrong_house).expect_err("house purple must fail");
    assert!(error.to_string().contains("house-purple"), "{error}");

    for cyan in ["#00FFFF", "#008080", "#00BFFF"] {
        let input = base.replace("\"#F59E0B\"", &format!("\"{cyan}\""));
        let error = Theme::from_json_str(&input).expect_err("cyan family must fail");
        assert!(
            error.to_string().contains("banned") && error.to_string().contains("--vael-chart-1"),
            "{cyan}: {error}"
        );
    }

    // Emerald (HSL ~160 deg) is explicitly outside the banned range.
    let emerald = base.replace("\"#F59E0B\"", "\"#10B981\"");
    assert!(Theme::from_json_str(&emerald).is_ok());
}

#[test]
fn oversized_input_is_rejected_before_parsing() {
    let mut input = obsidian_json();
    input.push_str(&" ".repeat(70 * 1024));
    let error = Theme::from_json_str(&input).expect_err("oversized input must fail");
    assert!(error.to_string().contains("65536"), "{error}");
}

#[test]
fn theme_new_validates_typed_parts() {
    let theme = builtin("obsidian-amethyst");
    let mut tokens: ThemeTokens = *theme.tokens();
    tokens.house_purple = Color::parse("#FF0000").expect("color");
    let error = Theme::new(theme.id().clone(), theme.mode(), tokens).expect_err("must fail");
    assert!(error.to_string().contains("house-purple"), "{error}");
}

fn block_for<'a>(css: &'a str, selector: &str) -> &'a str {
    let start = css.find(selector).expect("selector present");
    let rest = &css[start..];
    let end = rest.find("\n}\n").expect("block close present") + 3;
    &rest[..end]
}

#[test]
fn generated_css_layout_fallbacks_and_gzip_budget() {
    let themes = builtin_themes().expect("built-ins");
    let css = generate_css(&themes).expect("css generates");
    assert_eq!(css, generate_css(&themes).expect("css regenerates"));

    assert!(css.starts_with("/* vaelstan: generated"));
    assert!(css.ends_with('\n'));
    // Bare root is the dark signature; the media block is the light fallback.
    let bare = block_for(&css, "\n:root {");
    assert!(bare.contains("color-scheme: dark;"), "{bare}");
    assert!(bare.contains("--vael-bg-canvas: #101012;"), "{bare}");
    // Layer 0 compaction: the theme-independent fixed lines live only in
    // the bare-:root block; named blocks inherit them unchanged.
    assert!(
        bare.contains("--vael-font-sans: \"IBM Plex Sans\""),
        "{bare}"
    );
    assert!(
        bare.contains("--vael-font-mono: \"JetBrains Mono\""),
        "{bare}"
    );
    assert!(bare.contains("--vael-radius-sm: 0px;"), "{bare}");
    assert!(bare.contains("--vael-radius-md: 0px;"), "{bare}");
    assert!(bare.contains("--vael-radius-lg: 0px;"), "{bare}");
    assert!(bare.contains("--vael-border-width: 1px;"), "{bare}");
    assert!(
        css.contains("@media (prefers-color-scheme: light) {"),
        "{css}"
    );
    let media_start = css
        .find("@media (prefers-color-scheme: light)")
        .expect("media");
    let media = &css[media_start..];
    assert!(media.contains("--vael-bg-canvas: #F8F8FA;"), "{media}");
    assert!(media.contains("color-scheme: light;"), "{media}");

    for theme in &themes {
        let selector = format!(
            ":root[data-vael-theme=\"{}\"][data-theme=\"{}\"]",
            theme.id(),
            theme.mode()
        );
        let block = block_for(&css, &selector);
        assert!(
            block.contains(&format!("color-scheme: {};", theme.mode())),
            "{block}"
        );
        for name in TOKEN_NAMES {
            assert!(
                block.contains(&format!("{name}: #")),
                "{name} missing in {block}"
            );
        }
        if theme.is_high_contrast() {
            assert!(block.contains("--vael-border-width: 2px;"), "{block}");
        } else {
            assert!(!block.contains("--vael-border-width:"), "{block}");
        }
    }
    let dark_count = themes
        .iter()
        .filter(|theme| theme.mode() == ThemeMode::Dark)
        .count();
    let light_count = themes.len() - dark_count;
    // One extra block per mode is the bare-:root system fallback copy.
    assert_eq!(css.matches("color-scheme: dark;").count(), dark_count + 1);
    assert_eq!(css.matches("color-scheme: light;").count(), light_count + 1);
    assert_eq!(css.matches("--vael-chart-1:").count(), themes.len() + 2);
    assert!(!css.contains("data-vael-theme=\"system\""), "{css}");

    let mut encoder = GzEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(css.as_bytes()).expect("gzip write");
    let gzipped = encoder.finish().expect("gzip finish");
    assert!(
        gzipped.len() <= 4096,
        "generated CSS gzips to {} bytes, over the 4096 budget",
        gzipped.len()
    );
}

#[test]
fn css_parity_and_set_validation() {
    let themes = builtin_themes().expect("built-ins");
    assert_eq!(embedded_css_snapshot(), generate_css(&themes).expect("css"));
    check_builtin_css_parity().expect("no drift");
    assert_eq!(
        embedded_picker_snapshot(),
        generate_picker_json(&themes).expect("picker")
    );
    assert_eq!(
        embedded_prepaint_snapshot(),
        generate_prepaint_js(&themes).expect("prepaint")
    );
    check_builtin_generated_parity().expect("no generated drift");

    assert!(generate_css(&[]).is_err_and(|e| e.to_string().contains("no themes")));

    let duplicate =
        generate_css(&[themes[0].clone(), themes[0].clone()]).expect_err("duplicate ids must fail");
    assert!(duplicate.to_string().contains("duplicate"), "{duplicate}");

    let dark_only = generate_css(&[builtin("obsidian-amethyst")])
        .expect_err("missing light fallback must fail");
    assert!(dark_only.to_string().contains("light"), "{dark_only}");
}

#[test]
fn fallback_selection_matches_mode_not_only_preferred_id() {
    // A light theme borrowing the obsidian-amethyst ID must not become the
    // dark bare-root fallback; the dark fallback is the first dark theme.
    let light = builtin("alabaster-amethyst");
    let borrowed = Theme::new(
        ThemeId::new("obsidian-amethyst").expect("id"),
        ThemeMode::Light,
        *light.tokens(),
    )
    .expect("borrowed-id light theme validates");
    let css = generate_css(&[borrowed, builtin("high-contrast-dark")]).expect("css generates");
    let bare = block_for(&css, "\n:root {");
    assert!(bare.contains("color-scheme: dark;"), "{bare}");
    assert!(bare.contains("--vael-bg-canvas: #000000;"), "{bare}");
    let media = &css[css.find("@media").expect("media")..];
    assert!(media.contains("--vael-bg-canvas: #F8F8FA;"), "{media}");
    // Cascade widths: the dark fallback here is high-contrast-dark (2px),
    // so the light system fallback must re-emit 1px instead of inheriting
    // the fallback's width.
    assert!(bare.contains("--vael-border-width: 2px;"), "{bare}");
    assert!(media.contains("--vael-border-width: 1px;"), "{media}");
    let hc_named = block_for(
        &css,
        ":root[data-vael-theme=\"high-contrast-dark\"][data-theme=\"dark\"]",
    );
    // The HC named theme must still emit 2px: under a light OS the
    // ordinary light fallback (1px) would otherwise win the cascade.
    assert!(hc_named.contains("--vael-border-width: 2px;"), "{hc_named}");
}

#[test]
fn generated_css_border_widths_follow_the_dark_fallback_base() {
    // With a high-contrast dark fallback, ordinary named themes must emit
    // 1px explicitly; with an ordinary fallback they inherit it silently.
    let hc_base = generate_css(&[
        builtin("high-contrast-dark"),
        builtin("alabaster-amethyst"),
        builtin("obsidian-silver"),
    ])
    .expect("css generates");
    let media = &hc_base[hc_base.find("@media").expect("media")..];
    assert!(media.contains("--vael-border-width: 1px;"), "{media}");
    let ordinary = block_for(
        &hc_base,
        ":root[data-vael-theme=\"obsidian-silver\"][data-theme=\"dark\"]",
    );
    assert!(ordinary.contains("--vael-border-width: 1px;"), "{ordinary}");
    let ordinary_light = block_for(
        &hc_base,
        ":root[data-vael-theme=\"alabaster-amethyst\"][data-theme=\"light\"]",
    );
    assert!(
        ordinary_light.contains("--vael-border-width: 1px;"),
        "{ordinary_light}"
    );

    // Built-in set: ordinary dark fallback, so ordinary named blocks omit
    // the width (inherit 1px) and high-contrast blocks emit 2px.
    let themes = builtin_themes().expect("built-ins");
    let css = generate_css(&themes).expect("css generates");
    let ordinary = block_for(
        &css,
        ":root[data-vael-theme=\"obsidian-silver\"][data-theme=\"dark\"]",
    );
    assert!(!ordinary.contains("--vael-border-width:"), "{ordinary}");
    let hc = block_for(
        &css,
        ":root[data-vael-theme=\"high-contrast-light\"][data-theme=\"light\"]",
    );
    assert!(hc.contains("--vael-border-width: 2px;"), "{hc}");
}

/// Effective border width for a named theme under one OS colour scheme,
/// simulating the cascade: bare :root, then the light media block, then
/// the named block (highest specificity), last width present wins.
fn effective_border_width(css: &str, theme_id: &str, os_light: bool) -> &'static str {
    let width_of = |block: &str| -> Option<&'static str> {
        if block.contains("--vael-border-width: 2px;") {
            Some("2px")
        } else if block.contains("--vael-border-width: 1px;") {
            Some("1px")
        } else {
            None
        }
    };
    let bare = block_for(css, "\n:root {");
    let mut width = width_of(bare).expect("bare root emits a width");
    if os_light {
        let media = &css[css.find("@media").expect("media")..];
        let media_block = block_for(media, ":root {");
        if let Some(w) = width_of(media_block) {
            width = w;
        }
    }
    let named = block_for(css, &format!(":root[data-vael-theme=\"{theme_id}\"]"));
    if let Some(w) = width_of(named) {
        width = w;
    }
    width
}

#[test]
fn generated_css_named_widths_override_both_fallbacks() {
    let assert_set = |themes: Vec<Theme>, label: &str| {
        let css = generate_css(&themes).expect("css generates");
        for theme in &themes {
            let expected = if theme.is_high_contrast() {
                "2px"
            } else {
                "1px"
            };
            for os_light in [false, true] {
                assert_eq!(
                    effective_border_width(&css, theme.id().as_str(), os_light),
                    expected,
                    "{label}: {} under {} OS",
                    theme.id(),
                    if os_light { "light" } else { "dark" }
                );
            }
        }
    };
    // Fallbacks agree (ordinary): built-in set.
    assert_set(builtin_themes().expect("built-ins"), "builtin");
    // Dark HC fallback + ordinary light fallback.
    assert_set(
        vec![
            builtin("high-contrast-dark"),
            builtin("alabaster-amethyst"),
            builtin("obsidian-silver"),
        ],
        "dark-hc-base",
    );
    // Ordinary dark fallback + HC light fallback (inverse disagreement).
    assert_set(
        vec![builtin("obsidian-amethyst"), builtin("high-contrast-light")],
        "light-hc-base",
    );
}

#[test]
fn registry_covers_builtins_groups_swatches_and_files() {
    let themes = builtin_themes().expect("built-ins");
    let entries = builtin_picker_entries().expect("picker entries");
    assert_eq!(entries.len(), themes.len());
    assert!(entries.iter().all(|entry| entry.id().as_str() != "system"));

    // Registry IDs are exactly the built-in IDs.
    let mut entry_ids: Vec<&str> = entries.iter().map(|entry| entry.id().as_str()).collect();
    entry_ids.sort_unstable();
    let theme_ids: Vec<&str> = themes.iter().map(|theme| theme.id().as_str()).collect();
    assert_eq!(entry_ids, theme_ids);

    // Picker order is group order, then the per-group order field.
    let order_keys: Vec<(u16, u16)> = entries
        .iter()
        .map(|entry| (entry.group().order(), entry.order()))
        .collect();
    let mut sorted_keys = order_keys.clone();
    sorted_keys.sort_unstable();
    assert_eq!(order_keys, sorted_keys);
    assert_eq!(
        THEME_GROUPS.map(|group| group.as_str()),
        [
            "vaeljs",
            "bright",
            "muted",
            "classic",
            "contrast",
            "expressive"
        ]
    );
    let group_of = |id: &str| {
        entries
            .iter()
            .find(|entry| entry.id().as_str() == id)
            .expect("entry exists")
            .group()
    };
    assert_eq!(group_of("shades-of-jade"), ThemeGroup::VaelJs);
    assert_eq!(group_of("jade-scroll"), ThemeGroup::VaelJs);
    assert_eq!(group_of("midnight-cobalt"), ThemeGroup::Bright);
    assert_eq!(group_of("alabaster-cobalt"), ThemeGroup::Bright);
    assert_eq!(group_of("obsidian-silver"), ThemeGroup::Muted);
    assert_eq!(group_of("obsidian-slate"), ThemeGroup::Muted);
    assert_eq!(group_of("alabaster-creme"), ThemeGroup::Muted);
    assert_eq!(group_of("obsidian-amethyst"), ThemeGroup::Classic);
    assert_eq!(group_of("alabaster-amethyst"), ThemeGroup::Classic);
    assert_eq!(group_of("high-contrast-dark"), ThemeGroup::Contrast);
    for expressive in [
        "winter-yuletide",
        "halloween",
        "st-patricks",
        "spring-easter",
        "storybook",
        "pixel-chronicle",
    ] {
        assert_eq!(group_of(expressive), ThemeGroup::Expressive, "{expressive}");
    }
    let label_of = |id: &str| {
        entries
            .iter()
            .find(|entry| entry.id().as_str() == id)
            .expect("entry exists")
            .label()
    };
    assert_eq!(label_of("winter-yuletide"), "Christmas");
    assert_eq!(label_of("halloween"), "Halloween");
    assert_eq!(label_of("st-patricks"), "St Patrick's");
    assert_eq!(label_of("spring-easter"), "Easter");
    assert_eq!(label_of("storybook"), "Storybook");
    assert_eq!(label_of("pixel-chronicle"), "Pixel Chronicle");

    // Inventory: every builtins/<id>.json file matches an embedded theme.
    let builtins_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/builtins");
    let mut file_ids: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(&builtins_dir).expect("builtins dir reads") {
        let path = entry.expect("dir entry").path();
        if path.extension().is_some_and(|ext| ext == "json")
            && path.file_name().is_some_and(|name| name != "picker.json")
            && path
                .file_name()
                .is_some_and(|name| name != "picker-extended.json")
        {
            file_ids.push(
                path.file_stem()
                    .and_then(|stem| stem.to_str())
                    .expect("file stem is UTF-8")
                    .to_owned(),
            );
        }
    }
    file_ids.sort_unstable();
    assert_eq!(
        file_ids,
        theme_ids
            .iter()
            .map(|id| (*id).to_owned())
            .collect::<Vec<_>>()
    );

    // Named swatches are copied from the theme's own tokens.
    for entry in &entries {
        let theme = themes
            .iter()
            .find(|theme| theme.id() == entry.id())
            .expect("theme exists");
        assert_eq!(entry.mode(), theme.mode());
        assert!(!entry.label().is_empty());
        let swatches = entry.swatches();
        assert_eq!(swatches.len(), 3, "{}", entry.id());
        assert_eq!(swatches[0].name(), "Canvas");
        assert_eq!(swatches[0].value(), theme.tokens().bg_canvas);
        assert_eq!(swatches[1].name(), "Surface");
        assert_eq!(swatches[1].value(), theme.tokens().bg_surface);
        assert_eq!(swatches[2].name(), "Accent");
        assert_eq!(swatches[2].value(), theme.tokens().accent_solid);
    }

    // Non-high-contrast palettes have four distinct surface steps.
    for theme in &themes {
        if theme.is_high_contrast() {
            continue;
        }
        let steps = [
            theme.tokens().bg_canvas,
            theme.tokens().bg_surface,
            theme.tokens().bg_elevated,
            theme.tokens().bg_sunken,
        ];
        let mut distinct = steps.to_vec();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(
            distinct.len(),
            4,
            "{} surfaces are not distinct",
            theme.id()
        );
    }
}

#[test]
fn picker_and_prepaint_generation_are_deterministic_and_complete() {
    let themes = builtin_themes().expect("built-ins");
    let picker = generate_picker_json(&themes).expect("picker generates");
    assert_eq!(
        picker,
        generate_picker_json(&themes).expect("picker regenerates")
    );
    assert!(picker.ends_with('\n'));
    assert!(picker.contains("\"version\": 2"));
    assert!(picker.contains(THEME_PREFERENCE_STORAGE_KEY));
    assert!(picker.contains(LEGACY_THEME_PREFERENCE_STORAGE_KEY));
    assert!(picker.contains(PERSONAL_SETTINGS_STORAGE_KEY));
    assert!(picker.contains("\"migration\""));
    assert!(picker.contains("\"highContrastThemeIds\""));
    assert!(picker.contains("\"high-contrast-dark\""));
    for (skin, theme_id) in LEGACY_SKIN_MIGRATION {
        assert!(
            picker.contains(&format!("\"{skin}\": \"{theme_id}\"")),
            "migration {skin} -> {theme_id}"
        );
    }
    assert!(picker.contains(&format!("\"dark\": \"{SYSTEM_DARK_ID}\"")));
    assert!(picker.contains(&format!("\"light\": \"{SYSTEM_LIGHT_ID}\"")));
    assert!(picker.contains("\"id\": \"system\""));
    for theme in &themes {
        assert!(
            picker.contains(&format!("\"{}\"", theme.id())),
            "{}",
            theme.id()
        );
        assert!(
            picker.contains(&format!(
                "\"{}\": \"{}\"",
                theme.id(),
                theme.mode().as_str()
            )),
            "prepaint mode for {}",
            theme.id()
        );
    }
    for group in THEME_GROUPS {
        assert!(picker.contains(&format!("\"{}\"", group.as_str())));
        assert!(picker.contains(group.label()));
    }

    let prepaint = generate_prepaint_js(&themes).expect("prepaint generates");
    assert_eq!(
        prepaint,
        generate_prepaint_js(&themes).expect("prepaint regenerates")
    );
    assert!(prepaint.starts_with("// Generated by vaelstan-themes"));
    assert!(prepaint.contains(THEME_PREFERENCE_STORAGE_KEY));
    assert!(prepaint.contains(LEGACY_THEME_PREFERENCE_STORAGE_KEY));
    assert!(prepaint.contains(PERSONAL_SETTINGS_STORAGE_KEY));
    assert!(prepaint.contains("skinThemes"));
    // Stored values are untrusted: membership must be own-property only,
    // never an inherited Object.prototype lookup (`toString`, `__proto__`).
    assert!(prepaint.contains("Object.prototype.hasOwnProperty.call"));
    assert!(!prepaint.contains("&& modes["));
    assert!(!prepaint.contains("|| modes["));
    assert!(!prepaint.contains("skinThemes[legacySkin] &&"));
    assert!(prepaint.contains("indexOf('high-contrast-')"));
    assert!(prepaint.contains(&format!(
        "localStorage.setItem('{THEME_PREFERENCE_STORAGE_KEY}', preference)"
    )));
    for (skin, theme_id) in LEGACY_SKIN_MIGRATION {
        assert!(
            prepaint.contains(&format!("\"{skin}\": \"{theme_id}\"")),
            "prepaint skin map {skin}"
        );
    }
    assert!(prepaint.contains("setAttribute('data-vael-theme', preference)"));
    assert!(prepaint.contains("setAttribute('data-theme', modes[preference])"));
    assert!(!prepaint.contains("data-vael-theme=\"system\""));
    for theme in &themes {
        assert!(
            prepaint.contains(&format!(
                "\"{}\": \"{}\"",
                theme.id(),
                theme.mode().as_str()
            )),
            "prepaint mode for {}",
            theme.id()
        );
    }

    // Picker generation requires exactly the registry set.
    let subset = &themes[..themes.len() - 1];
    let error = generate_picker_json(subset).expect_err("subset must fail");
    assert!(error.to_string().contains("registry"), "{error}");
}

#[test]
fn color_math_basics() {
    let black = Color::parse("#000000").expect("black");
    let white = Color::parse("#FFFFFF").expect("white");
    assert!((black.contrast_ratio(&white) - 21.0).abs() < 1e-9);
    assert_eq!(black.relative_luminance(), 0.0);
    assert!((white.relative_luminance() - 1.0).abs() < 1e-9);

    let red = Color::parse("#FF0000").expect("red");
    let hsl = red.to_hsl();
    assert!((hsl.hue_degrees - 0.0).abs() < 1e-9);
    assert!((hsl.saturation - 1.0).abs() < 1e-9);

    let oklch = white.to_oklch();
    assert!((oklch.lightness - 1.0).abs() < 0.01, "{oklch:?}");
    assert!(oklch.chroma < 0.01, "{oklch:?}");
}

#[test]
fn whole_theme_migration_precedence_table() {
    let themes = builtin_themes().expect("built-ins");
    fn resolve_pref<'a>(
        themes: &'a [Theme],
        v2: Option<&'a str>,
        legacy: Option<&'a str>,
        skin: Option<&str>,
    ) -> WholeThemePreference<'a> {
        resolve_whole_theme_preference(themes, v2, legacy, skin)
    }
    let resolve = |v2, legacy, skin| resolve_pref(&themes, v2, legacy, skin);

    // A present v2 choice always wins, including system and invalid values.
    assert_eq!(
        resolve(
            Some("jade-scroll"),
            Some("obsidian-amethyst"),
            Some("halloween")
        ),
        WholeThemePreference::Theme("jade-scroll")
    );
    assert_eq!(
        resolve(
            Some("system"),
            Some("obsidian-amethyst"),
            Some("winter-yuletide")
        ),
        WholeThemePreference::System
    );
    assert_eq!(
        resolve(Some("not-a-theme"), Some("halloween"), Some("halloween")),
        WholeThemePreference::System
    );
    assert_eq!(
        resolve(Some(""), None, Some("storybook")),
        WholeThemePreference::System
    );

    // High contrast beats a legacy skin (accessibility choice retained).
    assert_eq!(
        resolve(None, Some("high-contrast-dark"), Some("halloween")),
        WholeThemePreference::Theme("high-contrast-dark")
    );
    assert_eq!(
        resolve(None, Some("high-contrast-light"), Some("winter-yuletide")),
        WholeThemePreference::Theme("high-contrast-light")
    );

    // Every legacy skin migrates to its whole theme, overriding old colour.
    for (skin, theme_id) in LEGACY_SKIN_MIGRATION {
        assert_eq!(
            resolve(None, Some("obsidian-amethyst"), Some(skin)),
            WholeThemePreference::Theme(theme_id),
            "skin {skin}"
        );
        assert_eq!(
            resolve(None, None, Some(skin)),
            WholeThemePreference::Theme(theme_id),
            "skin-only {skin}"
        );
        assert_eq!(
            resolve(None, Some("system"), Some(skin)),
            WholeThemePreference::Theme(theme_id),
            "skin-over-system {skin}"
        );
    }

    // Professional, missing, or unknown skins preserve the legacy colour.
    assert_eq!(
        resolve(None, Some("alabaster-cobalt"), Some("professional")),
        WholeThemePreference::Theme("alabaster-cobalt")
    );
    assert_eq!(
        resolve(None, Some("alabaster-cobalt"), None),
        WholeThemePreference::Theme("alabaster-cobalt")
    );
    assert_eq!(
        resolve(None, Some("alabaster-cobalt"), Some("bogus-skin")),
        WholeThemePreference::Theme("alabaster-cobalt")
    );

    // System, missing, and invalid legacy colours resolve to system.
    assert_eq!(
        resolve(None, Some("system"), Some("professional")),
        WholeThemePreference::System
    );
    assert_eq!(resolve(None, None, None), WholeThemePreference::System);
    assert_eq!(
        resolve(None, Some("bogus"), Some("bogus-skin")),
        WholeThemePreference::System
    );
}

#[test]
fn expressive_palettes_are_bespoke_and_distinct() {
    let themes = builtin_themes().expect("built-ins");
    let expressive_ids = [
        "winter-yuletide",
        "halloween",
        "st-patricks",
        "spring-easter",
        "storybook",
        "pixel-chronicle",
    ];
    let expressive: Vec<&Theme> = expressive_ids
        .iter()
        .map(|id| {
            themes
                .iter()
                .find(|theme| theme.id().as_str() == *id)
                .expect("expressive built-in")
        })
        .collect();
    assert_eq!(expressive.len(), 6);

    // Canvases and accent fills are pairwise distinct within the six and
    // do not reuse any pre-existing built-in canvas.
    let mut canvases: Vec<Color> = expressive.iter().map(|t| t.tokens().bg_canvas).collect();
    canvases.sort_unstable();
    canvases.dedup();
    assert_eq!(canvases.len(), 6, "expressive canvases must be distinct");
    let mut accents: Vec<Color> = expressive.iter().map(|t| t.tokens().accent_solid).collect();
    accents.sort_unstable();
    accents.dedup();
    assert_eq!(accents.len(), 6, "expressive accents must be distinct");
    for theme in &expressive {
        assert!(
            !themes
                .iter()
                .filter(|other| !expressive_ids.contains(&other.id().as_str()))
                .any(|other| other.tokens().bg_canvas == theme.tokens().bg_canvas),
            "{} reuses an existing canvas",
            theme.id()
        );
        assert!(
            !theme.is_high_contrast(),
            "{} must not be high-contrast",
            theme.id()
        );
        assert_eq!(theme.tokens().iter().count(), 31);
    }
    assert_eq!(builtin("winter-yuletide").mode(), ThemeMode::Dark);
    assert_eq!(builtin("halloween").mode(), ThemeMode::Dark);
    assert_eq!(builtin("st-patricks").mode(), ThemeMode::Light);
    assert_eq!(builtin("spring-easter").mode(), ThemeMode::Light);
    // Storybook was re-tokened as a dark midnight-indigo theme (same ID);
    // the legacy skin migration still resolves to it (see migration tests).
    assert_eq!(builtin("storybook").mode(), ThemeMode::Dark);
    assert_eq!(builtin("pixel-chronicle").mode(), ThemeMode::Dark);
}

fn gzipped_len(css: &str) -> usize {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(css.as_bytes()).expect("gzip write");
    encoder.finish().expect("gzip finish").len()
}

fn named_selectors(css: &str) -> Vec<String> {
    css.split("[data-vael-theme=\"")
        .skip(1)
        .map(|rest| rest.split('"').next().expect("selector id").to_owned())
        .collect()
}

#[test]
fn pack_set_is_additive_and_disjoint() {
    let core = builtin_themes().expect("core");
    let pack = pack_themes().expect("pack");
    let all = all_themes().expect("all");
    assert_eq!(core.len(), 22);
    assert_eq!(pack.len(), 30);
    assert_eq!(all.len(), 52);
    let core_ids: std::collections::HashSet<&str> = core.iter().map(|t| t.id().as_str()).collect();
    for theme in &pack {
        assert!(
            !core_ids.contains(theme.id().as_str()),
            "pack id duplicated in core: {}",
            theme.id()
        );
        assert!(
            !theme.is_high_contrast(),
            "pack theme {} must not be high-contrast",
            theme.id()
        );
        assert_eq!(theme.tokens().iter().count(), 31);
    }
    // Combined set is sorted and covers exactly core + pack.
    let mut ids: Vec<&str> = all.iter().map(|t| t.id().as_str()).collect();
    let sorted = {
        let mut v = ids.clone();
        v.sort_unstable();
        v
    };
    assert_eq!(ids, sorted);
    ids.retain(|id| core_ids.contains(id));
    assert_eq!(ids.len(), 22);
}

#[test]
fn pack_css_layout_budgets_and_cascade_cases() {
    let pack = pack_themes().expect("pack");
    let css = generate_pack_css(&pack).expect("pack css generates");
    assert_eq!(css, generate_pack_css(&pack).expect("pack css regenerates"));
    assert_eq!(css, embedded_pack_css_snapshot());
    check_pack_css_parity().expect("no pack drift");

    // Two-sheet budget: each sheet <= 4096 gzipped (flate2 best), sum <= 8192.
    let core_css = generate_css(&builtin_themes().expect("core")).expect("core css");
    let core_gz = gzipped_len(&core_css);
    let pack_gz = gzipped_len(&css);
    assert!(core_gz <= 4096, "core sheet gzips to {core_gz}, over 4096");
    assert!(pack_gz <= 4096, "pack sheet gzips to {pack_gz}, over 4096");
    assert!(
        core_gz + pack_gz <= 8192,
        "both sheets gzip to {}, over 8192 combined",
        core_gz + pack_gz
    );

    // Cascade safety: the pack sheet carries no bare-:root or media fallback
    // blocks (those live only in the core sheet), so a bare `system`
    // preference is untouched by the pack. Every [data-theme=...] attribute
    // selector is paired with an exact pack ID selector in the same block:
    // unknown IDs, wrong modes, and data-theme alone match nothing.
    assert!(
        !css.contains("\n:root {"),
        "pack must not redefine bare :root"
    );
    assert!(!css.contains("@media"), "pack must not redefine fallbacks");
    assert!(!css.contains("data-vael-theme=\"system\""));
    assert_eq!(
        css.matches("[data-theme=").count(),
        css.matches("[data-vael-theme=").count(),
        "every pack mode selector must be paired with an exact ID selector"
    );
    for theme in &pack {
        let selector = format!(
            ":root[data-vael-theme=\"{}\"][data-theme=\"{}\"]",
            theme.id(),
            theme.mode()
        );
        assert_eq!(
            css.matches(&selector).count(),
            1,
            "{selector} must appear exactly once"
        );
        let block = block_for(&css, &selector);
        for name in TOKEN_NAMES {
            assert!(
                block.contains(&format!("{name}: #")),
                "{name} missing in {selector}"
            );
        }
        // Ordinary (non-high-contrast) pack themes inherit the core 1px
        // border width; the pack sheet never emits border-width of its own.
        assert!(!block.contains("--vael-border-width:"), "{selector}");
    }
    assert!(
        !css.contains("--vael-border-width:"),
        "pack inherits border width from core"
    );

    // No selector is defined in both sheets.
    let core_ids: std::collections::HashSet<String> =
        named_selectors(&core_css).into_iter().collect();
    for id in named_selectors(&css) {
        assert!(
            !core_ids.contains(&id),
            "selector {id} duplicated across sheets"
        );
    }
}

#[test]
fn pack_css_requires_exact_pack_set() {
    let pack = pack_themes().expect("pack");
    assert!(
        generate_pack_css(&[]).is_err_and(|e| e.to_string().contains("no themes")),
        "empty set must fail as empty"
    );
    let subset = &pack[..pack.len() - 1];
    assert!(
        generate_pack_css(subset).is_err_and(|e| e.to_string().contains("mismatch")),
        "subset must fail as registry mismatch"
    );
    let mut superset = pack.clone();
    superset.push(builtin("vercel"));
    assert!(
        generate_pack_css(&superset).is_err_and(|e| e.to_string().contains("mismatch")),
        "core+pack set must fail as registry mismatch"
    );
}

#[test]
fn extended_picker_and_prepaint_cover_all_52() {
    let all = all_themes().expect("all");
    let picker = generate_all_picker_json(&all).expect("extended picker");
    assert_eq!(picker, embedded_all_picker_snapshot());
    let prepaint = generate_all_prepaint_js(&all).expect("extended prepaint");
    assert_eq!(prepaint, embedded_all_prepaint_snapshot());
    check_all_generated_parity().expect("core + pack + extended parity");

    // Every ID present exactly once as a picker entry; storybook is dark.
    for theme in &all {
        let needle = format!("\"id\": \"{}\"", theme.id());
        assert_eq!(
            picker.matches(&needle).count(),
            1,
            "{needle} must appear once"
        );
    }
    assert!(
        picker.contains("\"storybook\": \"dark\""),
        "storybook prepaint mode must be dark"
    );
    assert!(prepaint.contains("\"storybook\": \"dark\""));
    // Fallback pair unchanged in the extended metadata.
    assert!(picker.contains("\"dark\": \"obsidian-amethyst\""));
    assert!(picker.contains("\"light\": \"alabaster-amethyst\""));
    assert!(!picker.contains("\"id\": \"system\",\n      \"label\": \"Vercel\""));

    // Wrong sets fail as registry mismatch on both extended generators.
    let core = builtin_themes().expect("core");
    assert!(generate_all_picker_json(&core).is_err_and(|e| e.to_string().contains("mismatch")));
    assert!(generate_all_prepaint_js(&core).is_err_and(|e| e.to_string().contains("mismatch")));
    assert!(generate_all_picker_json(&pack_themes().expect("pack")).is_err());
}

#[test]
fn pack_files_match_embedded_pack_themes() {
    let pack_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/builtins/pack");
    let mut file_ids: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(&pack_dir).expect("pack dir reads") {
        let path = entry.expect("dir entry").path();
        if path.extension().is_some_and(|ext| ext == "json") {
            file_ids.push(
                path.file_stem()
                    .and_then(|stem| stem.to_str())
                    .expect("file stem is UTF-8")
                    .to_owned(),
            );
        }
    }
    file_ids.sort_unstable();
    let theme_ids: Vec<String> = pack_themes()
        .expect("pack")
        .iter()
        .map(|t| t.id().as_str().to_owned())
        .collect();
    assert_eq!(file_ids, theme_ids);
}
