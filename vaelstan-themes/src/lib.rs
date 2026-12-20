//! Shared Astra v1 theme definitions for vaelstan.
//!
//! The twenty-two built-in (core) themes are stored as strict
//! schema-version-1 JSON files in `src/builtins/`, embedded directly with
//! `include_str!`, and parsed into the typed [`Theme`] API. Every theme is
//! validated against the contrast matrix, the dark/light luminance split,
//! the house-purple invariant, and the zero-cyan/teal/sky hue ban documented
//! in this crate's README before it can be used. [`generate_css`] renders a
//! deterministic CSS custom-property sheet from validated themes.
//!
//! An additive extension pack of thirty more themes lives in
//! `src/builtins/pack/` under the same schema and validation. Its compact
//! delivery sheet ([`generate_pack_css`]) is a separate generated artifact
//! that must be inlined immediately after the core sheet: it carries only
//! named theme blocks (no bare-`:root` system fallbacks, no duplicated fixed
//! font/radius/border lines), inheriting those from the core sheet. Each
//! sheet stays within its own 4,096-byte gzip budget (level 9), and the two
//! sheets together stay within 8,192 bytes. The core sheet remains complete
//! for the core registry on its own; the pack is opt-in extension.
//!
//! One registry ([`ThemeGroup`] plus the built-in registry entries) drives
//! every generated surface: the CSS sheet carries the bare-`:root` system
//! fallback pair, [`generate_picker_json`] emits the grouped appearance
//! picker metadata (labels, groups, order, named swatches, the system
//! fallback pair, and the legacy v1-skin migration table), and
//! [`generate_prepaint_js`] emits the before-paint startup script mapping
//! stored preferences to `data-vael-theme` / `data-theme` pairs. Consumers
//! must not hand-copy those lists.
//!
//! `system` is a consumer-side preference, never a theme ID: it is rejected
//! as an [`ThemeId`] and never emitted as a
//! `data-vael-theme="system"` selector. The bare `:root` fallback in the
//! generated CSS implements the system preference without scripting.

#![warn(missing_docs)]

use std::fmt::{self, Display, Write as _};
use std::str::FromStr;

use serde::Deserialize;

/// The only supported theme JSON schema version.
pub const SCHEMA_VERSION: u32 = 1;

/// Maximum accepted theme JSON input size in bytes (strict bound).
pub const MAX_THEME_JSON_BYTES: usize = 64 * 1024;

/// Canvas relative-luminance split between dark and light modes.
pub const MODE_LUMINANCE_THRESHOLD: f64 = 0.179;

/// House purple for dark themes.
pub const HOUSE_PURPLE_DARK: Color = Color::new(0xC0, 0x84, 0xFC);

/// House purple for light themes.
pub const HOUSE_PURPLE_LIGHT: Color = Color::new(0x6D, 0x28, 0xD9);

/// Dark theme the `system` preference resolves to (bare-`:root` fallback).
pub const SYSTEM_DARK_ID: &str = "obsidian-amethyst";

/// Light theme the `system` preference resolves to (bare-`:root` fallback).
pub const SYSTEM_LIGHT_ID: &str = "alabaster-amethyst";

/// Browser-storage key the prepaint script and web consumers share for the
/// stored whole-theme preference (format v2: one theme ID or `system`).
/// The generated picker metadata repeats it so web code never hard-copies
/// it. This supersedes [`LEGACY_THEME_PREFERENCE_STORAGE_KEY`]: consumers
/// that read the preference through this constant switch to the v2 key and
/// must apply the v1 migration from [`LEGACY_SKIN_MIGRATION`] (see
/// [`resolve_whole_theme_preference`]) instead of expecting v1 values here.
pub const THEME_PREFERENCE_STORAGE_KEY: &str = "vaelstan:sample-workspace:theme-preference:v2";

/// Legacy v1 browser-storage key for the colour-theme preference, read
/// only by the v1-to-v2 migration in the generated prepaint script and by
/// [`resolve_whole_theme_preference`]. New code must use
/// [`THEME_PREFERENCE_STORAGE_KEY`].
pub const LEGACY_THEME_PREFERENCE_STORAGE_KEY: &str =
    "vaelstan:sample-workspace:theme-preference:v1";

/// Browser-storage key of the browser-local personal-settings JSON whose
/// legacy `skin` field the v1-to-v2 migration reads. The generated picker
/// metadata repeats it so web code never hard-copies it. Migration reads
/// this object but never rewrites it: profile, avatar, density, and motion
/// fields are preserved untouched.
pub const PERSONAL_SETTINGS_STORAGE_KEY: &str = "vaelstan:sample-workspace:personal-settings:v1";

/// Legacy v1 skin ID to whole-theme ID migration table, in registry order.
///
/// Each retired independent skin maps to the whole theme that now carries
/// its identity and bespoke palette. The legacy `professional` skin has no
/// entry: it preserves the stored v1 colour preference (or `system`)
/// instead of migrating. High-contrast precedence is handled by
/// [`resolve_whole_theme_preference`], not by this table.
pub const LEGACY_SKIN_MIGRATION: [(&str, &str); 6] = [
    ("winter-yuletide", "winter-yuletide"),
    ("halloween", "halloween"),
    ("st-patricks", "st-patricks"),
    ("spring-easter", "spring-easter"),
    ("storybook", "storybook"),
    ("pixel-chronicle", "pixel-chronicle"),
];

/// Version of the generated picker metadata document.
pub const PICKER_METADATA_VERSION: u32 = 2;

/// The complete v1 public color-token table, in declaration order.
pub const TOKEN_NAMES: [&str; 31] = [
    "--vael-bg-canvas",
    "--vael-bg-surface",
    "--vael-bg-elevated",
    "--vael-bg-sunken",
    "--vael-bg-scrim",
    "--vael-border-subtle",
    "--vael-border-default",
    "--vael-border-strong",
    "--vael-text-primary",
    "--vael-text-secondary",
    "--vael-text-muted",
    "--vael-accent-solid",
    "--vael-accent-hover",
    "--vael-accent-text",
    "--vael-accent-tint",
    "--vael-text-on-accent",
    "--vael-focus-ring",
    "--vael-house-purple",
    "--vael-status-success",
    "--vael-status-success-tint",
    "--vael-status-warn",
    "--vael-status-warn-tint",
    "--vael-status-danger",
    "--vael-status-danger-tint",
    "--vael-status-info",
    "--vael-status-info-tint",
    "--vael-chart-1",
    "--vael-chart-2",
    "--vael-chart-3",
    "--vael-chart-4",
    "--vael-chart-5",
];

const FONT_SANS_LINE: &str = "\"IBM Plex Sans\", ui-sans-serif, system-ui, sans-serif";
const FONT_MONO_LINE: &str = "\"JetBrains Mono\", ui-monospace, SFMono-Regular, monospace";

/// A validated theme identifier: safe kebab-case, never `system`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ThemeId(String);

impl ThemeId {
    /// Validate `value` as a theme ID.
    ///
    /// Rules: 1–64 bytes, starts with a lowercase ASCII letter, contains only
    /// lowercase ASCII letters, digits, and single hyphens, never ends with a
    /// hyphen, and is never the reserved preference name `system`.
    pub fn new(value: &str) -> Result<Self, ThemeError> {
        if value == "system" {
            return Err(ThemeError::ReservedSystemId);
        }
        let reason = validate_kebab(value);
        match reason {
            None => Ok(Self(value.to_owned())),
            Some(reason) => Err(ThemeError::InvalidId { reason }),
        }
    }

    /// The ID as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Display for ThemeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for ThemeId {
    type Err = ThemeError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::new(s)
    }
}

fn validate_kebab(value: &str) -> Option<&'static str> {
    if value.is_empty() {
        return Some("theme id must not be empty");
    }
    if value.len() > 64 {
        return Some("theme id must be at most 64 bytes");
    }
    let mut chars = value.chars();
    match chars.next() {
        Some(c) if c.is_ascii_lowercase() => {}
        _ => return Some("theme id must start with a lowercase ASCII letter"),
    }
    let mut prev_hyphen = false;
    for c in chars {
        if !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
            return Some("theme id may only contain lowercase ASCII letters, digits, and hyphens");
        }
        if c == '-' && prev_hyphen {
            return Some("theme id must not contain consecutive hyphens");
        }
        prev_hyphen = c == '-';
    }
    if value.ends_with('-') {
        return Some("theme id must not end with a hyphen");
    }
    None
}

/// Whether a theme is dark or light.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThemeMode {
    /// Dark theme: canvas luminance below [`MODE_LUMINANCE_THRESHOLD`].
    Dark,
    /// Light theme: canvas luminance at or above [`MODE_LUMINANCE_THRESHOLD`].
    Light,
}

impl ThemeMode {
    /// Parse `dark` or `light`; anything else (including `system`) fails.
    pub fn parse(value: &str) -> Result<Self, ThemeError> {
        match value {
            "dark" => Ok(Self::Dark),
            "light" => Ok(Self::Light),
            _ => Err(ThemeError::InvalidMode {
                reason: "mode must be \"dark\" or \"light\"",
            }),
        }
    }

    /// The canonical string form: `dark` or `light`.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }
}

impl Display for ThemeMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ThemeMode {
    type Err = ThemeError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

/// Picker group for a built-in theme, in display order.
///
/// Groups are metadata only: they never change a theme's tokens, mode, or
/// CSS selector. The appearance picker renders one section per group in
/// [`THEME_GROUPS`] order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThemeGroup {
    /// VaelJS Zen Garden adaptations (Jades).
    VaelJs,
    /// Bright cobalt pair.
    Bright,
    /// Muted silver and slate/crème pairs.
    Muted,
    /// Classic amethyst signature pair (also the `system` fallback pair).
    Classic,
    /// High-contrast pair (7.0:1 thresholds, `2px` borders).
    Contrast,
    /// Expressive whole themes (bespoke palettes; one choice owns colour).
    Expressive,
}

impl ThemeGroup {
    /// Stable machine ID used in generated picker metadata.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::VaelJs => "vaeljs",
            Self::Bright => "bright",
            Self::Muted => "muted",
            Self::Classic => "classic",
            Self::Contrast => "contrast",
            Self::Expressive => "expressive",
        }
    }

    /// Human-readable section label for the appearance picker.
    pub fn label(&self) -> &'static str {
        match self {
            Self::VaelJs => "VaelJS",
            Self::Bright => "Bright",
            Self::Muted => "Muted",
            Self::Classic => "Classic",
            Self::Contrast => "Contrast",
            Self::Expressive => "Expressive",
        }
    }

    /// Display order of the group (lower first).
    pub fn order(&self) -> u16 {
        match self {
            Self::VaelJs => 0,
            Self::Bright => 1,
            Self::Muted => 2,
            Self::Classic => 3,
            Self::Contrast => 4,
            Self::Expressive => 5,
        }
    }
}

/// Every picker group, in display order.
pub const THEME_GROUPS: [ThemeGroup; 6] = [
    ThemeGroup::VaelJs,
    ThemeGroup::Bright,
    ThemeGroup::Muted,
    ThemeGroup::Classic,
    ThemeGroup::Contrast,
    ThemeGroup::Expressive,
];

/// One named swatch in generated picker metadata.
///
/// Swatches are taken verbatim from the theme's own tokens (`Canvas` is
/// `--vael-bg-canvas`, `Surface` is `--vael-bg-surface`, `Accent` is
/// `--vael-accent-solid`); the two extra `system` swatches name the dark and
/// light fallback canvases explicitly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PickerSwatch {
    name: &'static str,
    value: Color,
}

impl PickerSwatch {
    /// Swatch name as shown to consumers (for example `Canvas`).
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// Swatch color, copied from the theme token it names.
    pub fn value(&self) -> Color {
        self.value
    }
}

/// One real theme in generated picker metadata (never `system`).
///
/// `order` is the display position inside its [`ThemeGroup`]; picker order
/// overall is group order first, then this field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerEntry {
    id: ThemeId,
    label: &'static str,
    mode: ThemeMode,
    group: ThemeGroup,
    order: u16,
    swatches: Vec<PickerSwatch>,
}

impl PickerEntry {
    /// The theme ID.
    pub fn id(&self) -> &ThemeId {
        &self.id
    }

    /// Human-readable picker label.
    pub fn label(&self) -> &'static str {
        self.label
    }

    /// The theme mode.
    pub fn mode(&self) -> ThemeMode {
        self.mode
    }

    /// The picker group the theme is listed under.
    pub fn group(&self) -> ThemeGroup {
        self.group
    }

    /// Display order inside the group (lower first).
    pub fn order(&self) -> u16 {
        self.order
    }

    /// Named swatches taken from this theme's tokens.
    pub fn swatches(&self) -> &[PickerSwatch] {
        &self.swatches
    }
}

/// An sRGB color with 8-bit channels, stored as validated `#RRGGBB` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Color {
    /// Red channel, 0–255.
    pub r: u8,
    /// Green channel, 0–255.
    pub g: u8,
    /// Blue channel, 0–255.
    pub b: u8,
}

impl Color {
    /// Create a color from 8-bit channels.
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Parse a `#RRGGBB` hex color (case-insensitive).
    ///
    /// Everything else — named colors, 3/4/8-digit hex, `rgb()`/`hsl()`/
    /// `oklch()`, `var()`, surrounding whitespace, or embedded CSS syntax —
    /// is rejected so a value can never break out of its declaration.
    pub fn parse(value: &str) -> Result<Self, ThemeError> {
        Self::parse_token(None, value)
    }

    fn parse_token(token: Option<&'static str>, value: &str) -> Result<Self, ThemeError> {
        let invalid = |reason: &'static str| ThemeError::InvalidColor { token, reason };
        let bytes = value.as_bytes();
        if bytes.len() != 7 || bytes.first() != Some(&b'#') {
            return Err(invalid("color must be a #RRGGBB hex value"));
        }
        let digit = |byte: u8| -> Result<u8, ThemeError> {
            match byte {
                b'0'..=b'9' => Ok(byte - b'0'),
                b'a'..=b'f' => Ok(byte - b'a' + 10),
                b'A'..=b'F' => Ok(byte - b'A' + 10),
                _ => Err(invalid("color must be a #RRGGBB hex value")),
            }
        };
        let pair = |i: usize| -> Result<u8, ThemeError> {
            Ok(digit(bytes[i])? * 16 + digit(bytes[i + 1])?)
        };
        Ok(Self::new(pair(1)?, pair(3)?, pair(5)?))
    }

    fn linearized(&self) -> (f64, f64, f64) {
        fn linearize(channel: u8) -> f64 {
            let c = f64::from(channel) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        (linearize(self.r), linearize(self.g), linearize(self.b))
    }

    /// WCAG relative luminance, in `0.0..=1.0`.
    pub fn relative_luminance(&self) -> f64 {
        let (r, g, b) = self.linearized();
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    /// WCAG contrast ratio against `other`, in `1.0..=21.0`. Symmetric.
    pub fn contrast_ratio(&self, other: &Self) -> f64 {
        let a = self.relative_luminance();
        let b = other.relative_luminance();
        let (hi, lo) = if a >= b { (a, b) } else { (b, a) };
        (hi + 0.05) / (lo + 0.05)
    }

    /// Convert to HSL: hue in degrees `[0, 360)`, saturation and lightness in
    /// `[0, 1]`. Achromatic colors report hue `0` and saturation `0`.
    pub fn to_hsl(&self) -> Hsl {
        let r = f64::from(self.r) / 255.0;
        let g = f64::from(self.g) / 255.0;
        let b = f64::from(self.b) / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let lightness = (max + min) / 2.0;
        let delta = max - min;
        if delta == 0.0 {
            return Hsl {
                hue_degrees: 0.0,
                saturation: 0.0,
                lightness,
            };
        }
        let saturation = if lightness > 0.5 {
            delta / (2.0 - max - min)
        } else {
            delta / (max + min)
        };
        let mut hue = if max == r {
            ((g - b) / delta) % 6.0
        } else if max == g {
            (b - r) / delta + 2.0
        } else {
            (r - g) / delta + 4.0
        };
        hue *= 60.0;
        if hue < 0.0 {
            hue += 360.0;
        }
        Hsl {
            hue_degrees: hue,
            saturation,
            lightness,
        }
    }

    /// Convert to OKLCH: lightness in `[0, 1]`, chroma ≥ 0, hue in degrees
    /// `[0, 360)`.
    pub fn to_oklch(&self) -> Oklch {
        let (r, g, b) = self.linearized();
        let l = 0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b;
        let m = 0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b;
        let s = 0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b;
        let l_root = l.cbrt();
        let m_root = m.cbrt();
        let s_root = s.cbrt();
        let lightness = 0.2104542553 * l_root + 0.7936177850 * m_root - 0.0040720468 * s_root;
        let a = 1.9779984951 * l_root - 2.4285922050 * m_root + 0.4505937099 * s_root;
        let b_component = 0.0259040371 * l_root + 0.7827717662 * m_root - 0.8086757660 * s_root;
        let chroma = a.hypot(b_component);
        let mut hue = b_component.atan2(a).to_degrees();
        if hue < 0.0 {
            hue += 360.0;
        }
        Oklch {
            lightness,
            chroma,
            hue_degrees: hue,
        }
    }
}

impl Display for Color {
    /// Formats as uppercase `#RRGGBB`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

impl FromStr for Color {
    type Err = ThemeError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

/// A color expressed in HSL space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hsl {
    /// Hue in degrees, `[0, 360)`.
    pub hue_degrees: f64,
    /// Saturation, `[0, 1]`.
    pub saturation: f64,
    /// Lightness, `[0, 1]`.
    pub lightness: f64,
}

/// A color expressed in OKLCH space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklch {
    /// Perceptual lightness, `[0, 1]`.
    pub lightness: f64,
    /// Chroma, ≥ 0.
    pub chroma: f64,
    /// Hue in degrees, `[0, 360)`.
    pub hue_degrees: f64,
}

/// The 31 flat `--vael-*` color tokens of a theme, in table order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeTokens {
    /// `--vael-bg-canvas`: page / app shell background.
    pub bg_canvas: Color,
    /// `--vael-bg-surface`: cards, nav bars, sidebars, primary containers.
    pub bg_surface: Color,
    /// `--vael-bg-elevated`: popovers, hover rows, raised panels.
    pub bg_elevated: Color,
    /// `--vael-bg-sunken`: code blocks, inset logs, sunken inputs.
    pub bg_sunken: Color,
    /// `--vael-bg-scrim`: modal backdrop scrim.
    pub bg_scrim: Color,
    /// `--vael-border-subtle`: hairline dividers inside surfaces.
    pub border_subtle: Color,
    /// `--vael-border-default`: standard card, input, and sidebar borders.
    pub border_default: Color,
    /// `--vael-border-strong`: active control borders (interactive boundary).
    pub border_strong: Color,
    /// `--vael-text-primary`: headings and primary body copy.
    pub text_primary: Color,
    /// `--vael-text-secondary`: body subcopy and secondary labels.
    pub text_secondary: Color,
    /// `--vael-text-muted`: captions, metadata, placeholders.
    pub text_muted: Color,
    /// `--vael-accent-solid`: primary action fill.
    pub accent_solid: Color,
    /// `--vael-accent-hover`: primary action hover fill.
    pub accent_hover: Color,
    /// `--vael-accent-text`: prose links and inline accent text.
    pub accent_text: Color,
    /// `--vael-accent-tint`: selected nav item and subtle badge fill.
    pub accent_tint: Color,
    /// `--vael-text-on-accent`: foreground inside the accent fill.
    pub text_on_accent: Color,
    /// `--vael-focus-ring`: `:focus-visible` outline color.
    pub focus_ring: Color,
    /// `--vael-house-purple`: house badge purple (exact per mode).
    pub house_purple: Color,
    /// `--vael-status-success`: success foreground.
    pub status_success: Color,
    /// `--vael-status-success-tint`: success tint surface.
    pub status_success_tint: Color,
    /// `--vael-status-warn`: warning foreground.
    pub status_warn: Color,
    /// `--vael-status-warn-tint`: warning tint surface.
    pub status_warn_tint: Color,
    /// `--vael-status-danger`: danger foreground.
    pub status_danger: Color,
    /// `--vael-status-danger-tint`: danger tint surface.
    pub status_danger_tint: Color,
    /// `--vael-status-info`: informational foreground.
    pub status_info: Color,
    /// `--vael-status-info-tint`: info tint surface.
    pub status_info_tint: Color,
    /// `--vael-chart-1`: chart series 1 (amber role).
    pub chart_1: Color,
    /// `--vael-chart-2`: chart series 2 (green role).
    pub chart_2: Color,
    /// `--vael-chart-3`: chart series 3 (indigo role).
    pub chart_3: Color,
    /// `--vael-chart-4`: chart series 4 (rose role).
    pub chart_4: Color,
    /// `--vael-chart-5`: chart series 5 (purple role).
    pub chart_5: Color,
}

impl ThemeTokens {
    /// Look up a token by its full `--vael-*` name.
    pub fn by_name(&self, name: &str) -> Option<Color> {
        Some(match name {
            "--vael-bg-canvas" => self.bg_canvas,
            "--vael-bg-surface" => self.bg_surface,
            "--vael-bg-elevated" => self.bg_elevated,
            "--vael-bg-sunken" => self.bg_sunken,
            "--vael-bg-scrim" => self.bg_scrim,
            "--vael-border-subtle" => self.border_subtle,
            "--vael-border-default" => self.border_default,
            "--vael-border-strong" => self.border_strong,
            "--vael-text-primary" => self.text_primary,
            "--vael-text-secondary" => self.text_secondary,
            "--vael-text-muted" => self.text_muted,
            "--vael-accent-solid" => self.accent_solid,
            "--vael-accent-hover" => self.accent_hover,
            "--vael-accent-text" => self.accent_text,
            "--vael-accent-tint" => self.accent_tint,
            "--vael-text-on-accent" => self.text_on_accent,
            "--vael-focus-ring" => self.focus_ring,
            "--vael-house-purple" => self.house_purple,
            "--vael-status-success" => self.status_success,
            "--vael-status-success-tint" => self.status_success_tint,
            "--vael-status-warn" => self.status_warn,
            "--vael-status-warn-tint" => self.status_warn_tint,
            "--vael-status-danger" => self.status_danger,
            "--vael-status-danger-tint" => self.status_danger_tint,
            "--vael-status-info" => self.status_info,
            "--vael-status-info-tint" => self.status_info_tint,
            "--vael-chart-1" => self.chart_1,
            "--vael-chart-2" => self.chart_2,
            "--vael-chart-3" => self.chart_3,
            "--vael-chart-4" => self.chart_4,
            "--vael-chart-5" => self.chart_5,
            _ => return None,
        })
    }

    /// Iterate every `(token name, color)` pair in table order.
    pub fn iter(&self) -> impl Iterator<Item = (&'static str, Color)> {
        TOKEN_NAMES
            .into_iter()
            .filter_map(move |name| self.by_name(name).map(|color| (name, color)))
    }
}

/// A fully validated theme: ID, mode, and the complete token set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    id: ThemeId,
    mode: ThemeMode,
    tokens: ThemeTokens,
}

impl Theme {
    /// Build and validate a theme from typed parts.
    pub fn new(id: ThemeId, mode: ThemeMode, tokens: ThemeTokens) -> Result<Self, ThemeError> {
        let theme = Self { id, mode, tokens };
        theme.validate()?;
        Ok(theme)
    }

    /// Strictly parse and validate a schema-version-1 theme JSON document.
    ///
    /// Missing or extra fields (top level and inside `tokens`), duplicate
    /// fields, an unsupported `schema_version`, an unsafe `id` or `mode`, and
    /// any value that is not a `#RRGGBB` color are rejected. Input larger
    /// than [`MAX_THEME_JSON_BYTES`] is rejected before parsing.
    pub fn from_json_str(input: &str) -> Result<Self, ThemeError> {
        if input.len() > MAX_THEME_JSON_BYTES {
            return Err(ThemeError::TooLarge { bytes: input.len() });
        }
        let raw: RawTheme =
            serde_json::from_str(input).map_err(|error| ThemeError::InvalidJson {
                message: sanitize_message(&error.to_string()),
            })?;
        match raw.schema_version.as_u64() {
            Some(version) if version == u64::from(SCHEMA_VERSION) => {}
            Some(version) => {
                return Err(ThemeError::UnsupportedSchemaVersion { version });
            }
            None => {
                return Err(ThemeError::InvalidJson {
                    message: "schema_version must be the number 1".to_owned(),
                });
            }
        }
        let id = ThemeId::new(&raw.id)?;
        let mode = ThemeMode::parse(&raw.mode)?;
        let parse = |token: &'static str, value: &str| Color::parse_token(Some(token), value);
        let tokens = ThemeTokens {
            bg_canvas: parse("--vael-bg-canvas", &raw.tokens.bg_canvas)?,
            bg_surface: parse("--vael-bg-surface", &raw.tokens.bg_surface)?,
            bg_elevated: parse("--vael-bg-elevated", &raw.tokens.bg_elevated)?,
            bg_sunken: parse("--vael-bg-sunken", &raw.tokens.bg_sunken)?,
            bg_scrim: parse("--vael-bg-scrim", &raw.tokens.bg_scrim)?,
            border_subtle: parse("--vael-border-subtle", &raw.tokens.border_subtle)?,
            border_default: parse("--vael-border-default", &raw.tokens.border_default)?,
            border_strong: parse("--vael-border-strong", &raw.tokens.border_strong)?,
            text_primary: parse("--vael-text-primary", &raw.tokens.text_primary)?,
            text_secondary: parse("--vael-text-secondary", &raw.tokens.text_secondary)?,
            text_muted: parse("--vael-text-muted", &raw.tokens.text_muted)?,
            accent_solid: parse("--vael-accent-solid", &raw.tokens.accent_solid)?,
            accent_hover: parse("--vael-accent-hover", &raw.tokens.accent_hover)?,
            accent_text: parse("--vael-accent-text", &raw.tokens.accent_text)?,
            accent_tint: parse("--vael-accent-tint", &raw.tokens.accent_tint)?,
            text_on_accent: parse("--vael-text-on-accent", &raw.tokens.text_on_accent)?,
            focus_ring: parse("--vael-focus-ring", &raw.tokens.focus_ring)?,
            house_purple: parse("--vael-house-purple", &raw.tokens.house_purple)?,
            status_success: parse("--vael-status-success", &raw.tokens.status_success)?,
            status_success_tint: parse(
                "--vael-status-success-tint",
                &raw.tokens.status_success_tint,
            )?,
            status_warn: parse("--vael-status-warn", &raw.tokens.status_warn)?,
            status_warn_tint: parse("--vael-status-warn-tint", &raw.tokens.status_warn_tint)?,
            status_danger: parse("--vael-status-danger", &raw.tokens.status_danger)?,
            status_danger_tint: parse("--vael-status-danger-tint", &raw.tokens.status_danger_tint)?,
            status_info: parse("--vael-status-info", &raw.tokens.status_info)?,
            status_info_tint: parse("--vael-status-info-tint", &raw.tokens.status_info_tint)?,
            chart_1: parse("--vael-chart-1", &raw.tokens.chart_1)?,
            chart_2: parse("--vael-chart-2", &raw.tokens.chart_2)?,
            chart_3: parse("--vael-chart-3", &raw.tokens.chart_3)?,
            chart_4: parse("--vael-chart-4", &raw.tokens.chart_4)?,
            chart_5: parse("--vael-chart-5", &raw.tokens.chart_5)?,
        };
        Self::new(id, mode, tokens)
    }

    /// Serialize to canonical schema-version-1 JSON (fixed field order,
    /// uppercase `#RRGGBB` colors, trailing newline). Round-trips through
    /// [`Theme::from_json_str`].
    pub fn to_json_string(&self) -> String {
        let mut out = String::with_capacity(1024);
        let _ = writeln!(out, "{{");
        let _ = writeln!(out, "  \"schema_version\": {SCHEMA_VERSION},");
        let _ = writeln!(out, "  \"id\": \"{}\",", self.id.as_str());
        let _ = writeln!(out, "  \"mode\": \"{}\",", self.mode.as_str());
        let _ = writeln!(out, "  \"tokens\": {{");
        let mut pairs = self.tokens.iter().peekable();
        while let Some((name, color)) = pairs.next() {
            let comma = if pairs.peek().is_some() { "," } else { "" };
            let _ = writeln!(out, "    \"{name}\": \"{color}\"{comma}");
        }
        let _ = writeln!(out, "  }}");
        let _ = writeln!(out, "}}");
        out
    }

    /// The theme ID.
    pub fn id(&self) -> &ThemeId {
        &self.id
    }

    /// The theme mode.
    pub fn mode(&self) -> ThemeMode {
        self.mode
    }

    /// The complete token set.
    pub fn tokens(&self) -> &ThemeTokens {
        &self.tokens
    }

    /// Look up one token by its full `--vael-*` name.
    pub fn token(&self, name: &str) -> Option<Color> {
        self.tokens.by_name(name)
    }

    /// Whether this theme belongs to the high-contrast family (ID starts
    /// with `high-contrast-`). High-contrast themes use the stricter 7.0:1
    /// text/status thresholds and `2px` borders in generated CSS.
    pub fn is_high_contrast(&self) -> bool {
        self.id.as_str().starts_with("high-contrast-")
    }

    /// Validate against the full matrix: mode luminance split, exact
    /// house purple, zero-cyan hue ban, and every contrast requirement.
    pub fn validate(&self) -> Result<(), ThemeError> {
        let canvas_luminance = self.tokens.bg_canvas.relative_luminance();
        let mode_ok = match self.mode {
            ThemeMode::Dark => canvas_luminance < MODE_LUMINANCE_THRESHOLD,
            ThemeMode::Light => canvas_luminance >= MODE_LUMINANCE_THRESHOLD,
        };
        if !mode_ok {
            return Err(ThemeError::ModeLuminance {
                mode: self.mode,
                luminance: canvas_luminance,
            });
        }

        let expected_house = match self.mode {
            ThemeMode::Dark => HOUSE_PURPLE_DARK,
            ThemeMode::Light => HOUSE_PURPLE_LIGHT,
        };
        if self.tokens.house_purple != expected_house {
            return Err(ThemeError::InvalidHousePurple {
                expected: expected_house,
                actual: self.tokens.house_purple,
            });
        }

        for (token, color) in self.tokens.iter() {
            let hsl = color.to_hsl();
            if hsl.saturation >= 0.15 && (165.0..=205.0).contains(&hsl.hue_degrees) {
                return Err(ThemeError::BannedHue {
                    token,
                    space: "HSL",
                    hue_degrees: hsl.hue_degrees,
                });
            }
            let oklch = color.to_oklch();
            if oklch.chroma >= 0.05 && (172.0..=238.0).contains(&oklch.hue_degrees) {
                return Err(ThemeError::BannedHue {
                    token,
                    space: "OKLCH",
                    hue_degrees: oklch.hue_degrees,
                });
            }
        }

        let text_threshold = if self.is_high_contrast() { 7.0 } else { 4.5 };
        let surfaces: [(&'static str, Color); 4] = [
            ("--vael-bg-canvas", self.tokens.bg_canvas),
            ("--vael-bg-surface", self.tokens.bg_surface),
            ("--vael-bg-elevated", self.tokens.bg_elevated),
            ("--vael-bg-sunken", self.tokens.bg_sunken),
        ];

        for foreground in [
            "--vael-text-primary",
            "--vael-text-secondary",
            "--vael-text-muted",
        ] {
            let color = self.token(foreground).expect("token table is complete");
            for (surface, surface_color) in surfaces {
                require_contrast(foreground, color, surface, surface_color, text_threshold)?;
            }
        }

        for (foreground, background) in [
            ("--vael-status-success", "--vael-status-success-tint"),
            ("--vael-status-warn", "--vael-status-warn-tint"),
            ("--vael-status-danger", "--vael-status-danger-tint"),
            ("--vael-status-info", "--vael-status-info-tint"),
        ] {
            require_contrast(
                foreground,
                self.token(foreground).expect("token table is complete"),
                background,
                self.token(background).expect("token table is complete"),
                text_threshold,
            )?;
        }

        for background in ["--vael-accent-solid", "--vael-accent-hover"] {
            require_contrast(
                "--vael-text-on-accent",
                self.tokens.text_on_accent,
                background,
                self.token(background).expect("token table is complete"),
                5.0,
            )?;
        }

        for (surface, surface_color) in surfaces {
            require_contrast(
                "--vael-accent-text",
                self.tokens.accent_text,
                surface,
                surface_color,
                5.0,
            )?;
            require_contrast(
                "--vael-focus-ring",
                self.tokens.focus_ring,
                surface,
                surface_color,
                3.0,
            )?;
            require_contrast(
                "--vael-border-strong",
                self.tokens.border_strong,
                surface,
                surface_color,
                3.0,
            )?;
        }

        Ok(())
    }
}

fn require_contrast(
    foreground: &'static str,
    foreground_color: Color,
    background: &'static str,
    background_color: Color,
    required: f64,
) -> Result<(), ThemeError> {
    let ratio = foreground_color.contrast_ratio(&background_color);
    if ratio < required {
        return Err(ThemeError::Contrast {
            foreground,
            background,
            ratio,
            required,
        });
    }
    Ok(())
}

fn sanitize_message(message: &str) -> String {
    message
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(200)
        .collect()
}

/// Errors returned by theme parsing, validation, and CSS generation.
///
/// Variants are stable and contextual: they name the schema field or token at
/// fault and never echo raw user input values (beyond safe numbers and the
/// already-validated colors).
#[derive(Debug)]
pub enum ThemeError {
    /// Input exceeded [`MAX_THEME_JSON_BYTES`].
    TooLarge {
        /// Actual input size in bytes.
        bytes: usize,
    },
    /// Input was not well-formed schema JSON (missing/extra/duplicate fields
    /// or malformed JSON). The message is sanitized and truncated.
    InvalidJson {
        /// Sanitized parser message.
        message: String,
    },
    /// `schema_version` was a number other than 1.
    UnsupportedSchemaVersion {
        /// The version found in the input.
        version: u64,
    },
    /// The theme ID violated the safe kebab-case rules.
    InvalidId {
        /// Why the ID was rejected.
        reason: &'static str,
    },
    /// The reserved preference name `system` was used as a theme ID.
    ReservedSystemId,
    /// The mode was neither `dark` nor `light`.
    InvalidMode {
        /// Why the mode was rejected.
        reason: &'static str,
    },
    /// A token (or standalone color) was not a safe `#RRGGBB` value.
    InvalidColor {
        /// Token name when known; the offending value is never included.
        token: Option<&'static str>,
        /// Why the value was rejected.
        reason: &'static str,
    },
    /// `--vael-house-purple` did not match the exact per-mode house value.
    InvalidHousePurple {
        /// Required house purple for the theme mode.
        expected: Color,
        /// House purple found in the theme.
        actual: Color,
    },
    /// A color fell into the banned cyan/teal/sky hue range.
    BannedHue {
        /// Token carrying the banned color.
        token: &'static str,
        /// Color space that detected the hue (`HSL` or `OKLCH`).
        space: &'static str,
        /// Hue in degrees.
        hue_degrees: f64,
    },
    /// A contrast-matrix requirement failed.
    Contrast {
        /// Foreground token name.
        foreground: &'static str,
        /// Background token name.
        background: &'static str,
        /// Measured contrast ratio.
        ratio: f64,
        /// Required minimum ratio.
        required: f64,
    },
    /// Canvas luminance disagreed with the declared mode.
    ModeLuminance {
        /// Declared mode.
        mode: ThemeMode,
        /// Measured canvas relative luminance.
        luminance: f64,
    },
    /// Two themes shared one ID in a CSS theme set.
    DuplicateThemeId {
        /// The duplicated ID.
        id: ThemeId,
    },
    /// CSS generation was given no themes.
    EmptyThemeSet,
    /// CSS generation needs at least one dark and one light fallback theme.
    MissingFallback {
        /// Mode with no fallback theme.
        mode: ThemeMode,
    },
    /// The checked-in generated sheet no longer matches the JSON sources.
    CssDrift,
    /// The checked-in picker metadata no longer matches the JSON sources.
    PickerDrift,
    /// The checked-in prepaint script no longer matches the JSON sources.
    PrepaintDrift,
    /// The checked-in pack CSS sheet no longer matches the pack JSON sources.
    PackCssDrift,
    /// The checked-in extended picker metadata no longer matches the JSON sources.
    AllPickerDrift,
    /// The checked-in extended prepaint script no longer matches the JSON sources.
    AllPrepaintDrift,
    /// The picker registry does not cover exactly the built-in themes.
    RegistryMismatch {
        /// Why the registry and the built-in set disagree.
        reason: &'static str,
    },
}

impl Display for ThemeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { bytes } => {
                write!(f, "theme JSON is {bytes} bytes, exceeding the {MAX_THEME_JSON_BYTES}-byte limit")
            }
            Self::InvalidJson { message } => write!(f, "invalid theme JSON: {message}"),
            Self::UnsupportedSchemaVersion { version } => {
                write!(f, "unsupported schema_version {version}: expected {SCHEMA_VERSION}")
            }
            Self::InvalidId { reason } => write!(f, "invalid theme id: {reason}"),
            Self::ReservedSystemId => {
                f.write_str("theme id \"system\" is reserved for the system preference")
            }
            Self::InvalidMode { reason } => write!(f, "invalid mode: {reason}"),
            Self::InvalidColor { token, reason } => match token {
                Some(token) => write!(f, "invalid color for {token}: {reason}"),
                None => write!(f, "invalid color: {reason}"),
            },
            Self::InvalidHousePurple { expected, actual } => write!(
                f,
                "invalid --vael-house-purple: expected {expected}, found {actual}"
            ),
            Self::BannedHue {
                token,
                space,
                hue_degrees,
            } => write!(
                f,
                "banned cyan/teal/sky hue for {token}: {space} hue {hue_degrees:.1} degrees is forbidden"
            ),
            Self::Contrast {
                foreground,
                background,
                ratio,
                required,
            } => write!(
                f,
                "contrast failure: {foreground} on {background} is {ratio:.2}:1, required >= {required:.1}:1"
            ),
            Self::ModeLuminance { mode, luminance } => write!(
                f,
                "canvas luminance {luminance:.4} does not match mode {mode}: dark must be below {MODE_LUMINANCE_THRESHOLD} and light at or above it"
            ),
            Self::DuplicateThemeId { id } => write!(f, "duplicate theme id \"{id}\""),
            Self::EmptyThemeSet => f.write_str("no themes provided for CSS generation"),
            Self::MissingFallback { mode } => {
                write!(f, "CSS generation requires a {mode} fallback theme")
            }
            Self::CssDrift => f.write_str(
                "generated CSS drift: src/builtins/generated.css does not match the CSS generated from the builtin JSON",
            ),
            Self::PickerDrift => f.write_str(
                "generated picker drift: src/builtins/picker.json does not match the picker metadata generated from the builtin JSON",
            ),
            Self::PrepaintDrift => f.write_str(
                "generated prepaint drift: src/builtins/prepaint.js does not match the prepaint script generated from the builtin JSON",
            ),
            Self::PackCssDrift => f.write_str(
                "generated pack CSS drift: src/builtins/pack.css does not match the CSS generated from the pack JSON",
            ),
            Self::AllPickerDrift => f.write_str(
                "generated extended picker drift: src/builtins/picker-extended.json does not match the picker metadata generated from core plus pack JSON",
            ),
            Self::AllPrepaintDrift => f.write_str(
                "generated extended prepaint drift: src/builtins/prepaint-extended.js does not match the prepaint script generated from core plus pack JSON",
            ),
            Self::RegistryMismatch { reason } => {
                write!(f, "picker registry mismatch: {reason}")
            }
        }
    }
}

impl std::error::Error for ThemeError {}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTheme {
    schema_version: serde_json::Value,
    id: String,
    mode: String,
    tokens: RawTokens,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTokens {
    #[serde(rename = "--vael-bg-canvas")]
    bg_canvas: String,
    #[serde(rename = "--vael-bg-surface")]
    bg_surface: String,
    #[serde(rename = "--vael-bg-elevated")]
    bg_elevated: String,
    #[serde(rename = "--vael-bg-sunken")]
    bg_sunken: String,
    #[serde(rename = "--vael-bg-scrim")]
    bg_scrim: String,
    #[serde(rename = "--vael-border-subtle")]
    border_subtle: String,
    #[serde(rename = "--vael-border-default")]
    border_default: String,
    #[serde(rename = "--vael-border-strong")]
    border_strong: String,
    #[serde(rename = "--vael-text-primary")]
    text_primary: String,
    #[serde(rename = "--vael-text-secondary")]
    text_secondary: String,
    #[serde(rename = "--vael-text-muted")]
    text_muted: String,
    #[serde(rename = "--vael-accent-solid")]
    accent_solid: String,
    #[serde(rename = "--vael-accent-hover")]
    accent_hover: String,
    #[serde(rename = "--vael-accent-text")]
    accent_text: String,
    #[serde(rename = "--vael-accent-tint")]
    accent_tint: String,
    #[serde(rename = "--vael-text-on-accent")]
    text_on_accent: String,
    #[serde(rename = "--vael-focus-ring")]
    focus_ring: String,
    #[serde(rename = "--vael-house-purple")]
    house_purple: String,
    #[serde(rename = "--vael-status-success")]
    status_success: String,
    #[serde(rename = "--vael-status-success-tint")]
    status_success_tint: String,
    #[serde(rename = "--vael-status-warn")]
    status_warn: String,
    #[serde(rename = "--vael-status-warn-tint")]
    status_warn_tint: String,
    #[serde(rename = "--vael-status-danger")]
    status_danger: String,
    #[serde(rename = "--vael-status-danger-tint")]
    status_danger_tint: String,
    #[serde(rename = "--vael-status-info")]
    status_info: String,
    #[serde(rename = "--vael-status-info-tint")]
    status_info_tint: String,
    #[serde(rename = "--vael-chart-1")]
    chart_1: String,
    #[serde(rename = "--vael-chart-2")]
    chart_2: String,
    #[serde(rename = "--vael-chart-3")]
    chart_3: String,
    #[serde(rename = "--vael-chart-4")]
    chart_4: String,
    #[serde(rename = "--vael-chart-5")]
    chart_5: String,
}

const OBSIDIAN_AMETHYST_JSON: &str = include_str!("builtins/obsidian-amethyst.json");
const ALABASTER_AMETHYST_JSON: &str = include_str!("builtins/alabaster-amethyst.json");
const HIGH_CONTRAST_DARK_JSON: &str = include_str!("builtins/high-contrast-dark.json");
const HIGH_CONTRAST_LIGHT_JSON: &str = include_str!("builtins/high-contrast-light.json");
const SHADES_OF_JADE_JSON: &str = include_str!("builtins/shades-of-jade.json");
const OSAKA_JADE_JSON: &str = include_str!("builtins/osaka-jade.json");
const JADE_CITADEL_JSON: &str = include_str!("builtins/jade-citadel.json");
const JADE_SCROLL_JSON: &str = include_str!("builtins/jade-scroll.json");
const OBSIDIAN_SILVER_JSON: &str = include_str!("builtins/obsidian-silver.json");
const ALABASTER_SILVER_JSON: &str = include_str!("builtins/alabaster-silver.json");
const OBSIDIAN_SLATE_JSON: &str = include_str!("builtins/obsidian-slate.json");
const ALABASTER_CREME_JSON: &str = include_str!("builtins/alabaster-creme.json");
const MIDNIGHT_COBALT_JSON: &str = include_str!("builtins/midnight-cobalt.json");
const ALABASTER_COBALT_JSON: &str = include_str!("builtins/alabaster-cobalt.json");
const WINTER_YULETIDE_JSON: &str = include_str!("builtins/winter-yuletide.json");
const HALLOWEEN_JSON: &str = include_str!("builtins/halloween.json");
const ST_PATRICKS_JSON: &str = include_str!("builtins/st-patricks.json");
const SPRING_EASTER_JSON: &str = include_str!("builtins/spring-easter.json");
const STORYBOOK_JSON: &str = include_str!("builtins/storybook.json");
const PIXEL_CHRONICLE_JSON: &str = include_str!("builtins/pixel-chronicle.json");
const VERCEL_JSON: &str = include_str!("builtins/vercel.json");
const FANTASY_CHRISTMAS_JSON: &str = include_str!("builtins/fantasy-christmas.json");
const PACK_BASIC_BLACK_JSON: &str = include_str!("builtins/pack/basic-black.json");
const PACK_BASIC_WHITE_JSON: &str = include_str!("builtins/pack/basic-white.json");
const PACK_CATPPUCCIN_FRAPPE_JSON: &str = include_str!("builtins/pack/catppuccin-frappe.json");
const PACK_CATPPUCCIN_LATTE_JSON: &str = include_str!("builtins/pack/catppuccin-latte.json");
const PACK_CATPPUCCIN_MACCHIATO_JSON: &str =
    include_str!("builtins/pack/catppuccin-macchiato.json");
const PACK_CATPPUCCIN_MOCHA_JSON: &str = include_str!("builtins/pack/catppuccin-mocha.json");
const PACK_OMARCHY_ANDURIL_BLUECHIP_JSON: &str =
    include_str!("builtins/pack/omarchy-anduril-bluechip.json");
const PACK_OMARCHY_ETHEREAL_JSON: &str = include_str!("builtins/pack/omarchy-ethereal.json");
const PACK_OMARCHY_EVERFOREST_JSON: &str = include_str!("builtins/pack/omarchy-everforest.json");
const PACK_OMARCHY_FLEXOKI_LIGHT_JSON: &str =
    include_str!("builtins/pack/omarchy-flexoki-light.json");
const PACK_OMARCHY_GRUVBOX_JSON: &str = include_str!("builtins/pack/omarchy-gruvbox.json");
const PACK_OMARCHY_HACKERMAN_JSON: &str = include_str!("builtins/pack/omarchy-hackerman.json");
const PACK_OMARCHY_JADE_HORSE_JSON: &str = include_str!("builtins/pack/omarchy-jade-horse.json");
const PACK_OMARCHY_KANAGAWA_JSON: &str = include_str!("builtins/pack/omarchy-kanagawa.json");
const PACK_OMARCHY_LAST_HORIZON_JSON: &str =
    include_str!("builtins/pack/omarchy-last-horizon.json");
const PACK_OMARCHY_LUMON_JSON: &str = include_str!("builtins/pack/omarchy-lumon.json");
const PACK_OMARCHY_LUPINE_JSON: &str = include_str!("builtins/pack/omarchy-lupine.json");
const PACK_OMARCHY_MATTE_BLACK_JSON: &str = include_str!("builtins/pack/omarchy-matte-black.json");
const PACK_OMARCHY_MIASMA_JSON: &str = include_str!("builtins/pack/omarchy-miasma.json");
const PACK_OMARCHY_NORD_JSON: &str = include_str!("builtins/pack/omarchy-nord.json");
const PACK_OMARCHY_RETRO_82_JSON: &str = include_str!("builtins/pack/omarchy-retro-82.json");
const PACK_OMARCHY_RISTRETTO_JSON: &str = include_str!("builtins/pack/omarchy-ristretto.json");
const PACK_OMARCHY_ROSE_PINE_JSON: &str = include_str!("builtins/pack/omarchy-rose-pine.json");
const PACK_OMARCHY_SOLITUDE_JSON: &str = include_str!("builtins/pack/omarchy-solitude.json");
const PACK_OMARCHY_STARSHIP_JSON: &str = include_str!("builtins/pack/omarchy-starship.json");
const PACK_OMARCHY_TOKYO_NIGHT_JSON: &str = include_str!("builtins/pack/omarchy-tokyo-night.json");
const PACK_OMARCHY_VANTABLACK_JSON: &str = include_str!("builtins/pack/omarchy-vantablack.json");
const PACK_OMARCHY_WHITE_JSON: &str = include_str!("builtins/pack/omarchy-white.json");
const PACK_VERCEL_LIGHT_JSON: &str = include_str!("builtins/pack/vercel-light.json");
const PACK_WHITE_CHRISTMAS_JSON: &str = include_str!("builtins/pack/white-christmas.json");
const GENERATED_CSS: &str = include_str!("builtins/generated.css");
const PICKER_JSON: &str = include_str!("builtins/picker.json");
const PACK_CSS: &str = include_str!("builtins/pack.css");
const ALL_PICKER_JSON: &str = include_str!("builtins/picker-extended.json");
const ALL_PREPAINT_JS: &str = include_str!("builtins/prepaint-extended.js");
const PREPAINT_JS: &str = include_str!("builtins/prepaint.js");

const BUILTIN_JSON_SOURCES: [&str; 22] = [
    OBSIDIAN_AMETHYST_JSON,
    ALABASTER_AMETHYST_JSON,
    HIGH_CONTRAST_DARK_JSON,
    HIGH_CONTRAST_LIGHT_JSON,
    SHADES_OF_JADE_JSON,
    OSAKA_JADE_JSON,
    JADE_CITADEL_JSON,
    JADE_SCROLL_JSON,
    OBSIDIAN_SILVER_JSON,
    ALABASTER_SILVER_JSON,
    OBSIDIAN_SLATE_JSON,
    ALABASTER_CREME_JSON,
    MIDNIGHT_COBALT_JSON,
    ALABASTER_COBALT_JSON,
    WINTER_YULETIDE_JSON,
    HALLOWEEN_JSON,
    ST_PATRICKS_JSON,
    SPRING_EASTER_JSON,
    STORYBOOK_JSON,
    PIXEL_CHRONICLE_JSON,
    VERCEL_JSON,
    FANTASY_CHRISTMAS_JSON,
];

const PACK_JSON_SOURCES: [&str; 30] = [
    PACK_BASIC_BLACK_JSON,
    PACK_BASIC_WHITE_JSON,
    PACK_CATPPUCCIN_FRAPPE_JSON,
    PACK_CATPPUCCIN_LATTE_JSON,
    PACK_CATPPUCCIN_MACCHIATO_JSON,
    PACK_CATPPUCCIN_MOCHA_JSON,
    PACK_OMARCHY_ANDURIL_BLUECHIP_JSON,
    PACK_OMARCHY_ETHEREAL_JSON,
    PACK_OMARCHY_EVERFOREST_JSON,
    PACK_OMARCHY_FLEXOKI_LIGHT_JSON,
    PACK_OMARCHY_GRUVBOX_JSON,
    PACK_OMARCHY_HACKERMAN_JSON,
    PACK_OMARCHY_JADE_HORSE_JSON,
    PACK_OMARCHY_KANAGAWA_JSON,
    PACK_OMARCHY_LAST_HORIZON_JSON,
    PACK_OMARCHY_LUMON_JSON,
    PACK_OMARCHY_LUPINE_JSON,
    PACK_OMARCHY_MATTE_BLACK_JSON,
    PACK_OMARCHY_MIASMA_JSON,
    PACK_OMARCHY_NORD_JSON,
    PACK_OMARCHY_RETRO_82_JSON,
    PACK_OMARCHY_RISTRETTO_JSON,
    PACK_OMARCHY_ROSE_PINE_JSON,
    PACK_OMARCHY_SOLITUDE_JSON,
    PACK_OMARCHY_STARSHIP_JSON,
    PACK_OMARCHY_TOKYO_NIGHT_JSON,
    PACK_OMARCHY_VANTABLACK_JSON,
    PACK_OMARCHY_WHITE_JSON,
    PACK_VERCEL_LIGHT_JSON,
    PACK_WHITE_CHRISTMAS_JSON,
];

/// Static picker metadata for one built-in theme.
///
/// This registry is the single source for picker labels, groups, and order;
/// token values and modes always come from the theme JSON files, never from
/// here.
#[derive(Debug, Clone, Copy)]
struct RegistryEntry {
    id: &'static str,
    label: &'static str,
    group: ThemeGroup,
    order: u16,
}

const BUILTIN_REGISTRY: &[RegistryEntry] = &[
    RegistryEntry {
        id: "shades-of-jade",
        label: "Shades of Jade",
        group: ThemeGroup::VaelJs,
        order: 0,
    },
    RegistryEntry {
        id: "osaka-jade",
        label: "Osaka Jade",
        group: ThemeGroup::VaelJs,
        order: 1,
    },
    RegistryEntry {
        id: "jade-citadel",
        label: "Jade Citadel",
        group: ThemeGroup::VaelJs,
        order: 2,
    },
    RegistryEntry {
        id: "jade-scroll",
        label: "Jade Scroll",
        group: ThemeGroup::VaelJs,
        order: 3,
    },
    RegistryEntry {
        id: "midnight-cobalt",
        label: "Midnight Cobalt",
        group: ThemeGroup::Bright,
        order: 0,
    },
    RegistryEntry {
        id: "alabaster-cobalt",
        label: "Alabaster Cobalt",
        group: ThemeGroup::Bright,
        order: 1,
    },
    RegistryEntry {
        id: "obsidian-silver",
        label: "Obsidian Silver",
        group: ThemeGroup::Muted,
        order: 0,
    },
    RegistryEntry {
        id: "alabaster-silver",
        label: "Alabaster Silver",
        group: ThemeGroup::Muted,
        order: 1,
    },
    RegistryEntry {
        id: "obsidian-slate",
        label: "Obsidian Slate",
        group: ThemeGroup::Muted,
        order: 2,
    },
    RegistryEntry {
        id: "alabaster-creme",
        label: "Alabaster Crème",
        group: ThemeGroup::Muted,
        order: 3,
    },
    RegistryEntry {
        id: "obsidian-amethyst",
        label: "Obsidian Amethyst",
        group: ThemeGroup::Classic,
        order: 0,
    },
    RegistryEntry {
        id: "alabaster-amethyst",
        label: "Alabaster Amethyst",
        group: ThemeGroup::Classic,
        order: 1,
    },
    RegistryEntry {
        id: "vercel",
        label: "Vercel",
        group: ThemeGroup::Classic,
        order: 2,
    },
    RegistryEntry {
        id: "high-contrast-dark",
        label: "High Contrast Dark",
        group: ThemeGroup::Contrast,
        order: 0,
    },
    RegistryEntry {
        id: "high-contrast-light",
        label: "High Contrast Light",
        group: ThemeGroup::Contrast,
        order: 1,
    },
    RegistryEntry {
        id: "winter-yuletide",
        label: "Christmas",
        group: ThemeGroup::Expressive,
        order: 0,
    },
    RegistryEntry {
        id: "halloween",
        label: "Halloween",
        group: ThemeGroup::Expressive,
        order: 1,
    },
    RegistryEntry {
        id: "st-patricks",
        label: "St Patrick's",
        group: ThemeGroup::Expressive,
        order: 2,
    },
    RegistryEntry {
        id: "spring-easter",
        label: "Easter",
        group: ThemeGroup::Expressive,
        order: 3,
    },
    RegistryEntry {
        id: "storybook",
        label: "Storybook",
        group: ThemeGroup::Expressive,
        order: 4,
    },
    RegistryEntry {
        id: "fantasy-christmas",
        label: "Fantasy Christmas",
        group: ThemeGroup::Expressive,
        order: 6,
    },
    RegistryEntry {
        id: "pixel-chronicle",
        label: "Pixel Chronicle",
        group: ThemeGroup::Expressive,
        order: 5,
    },
];

const PACK_REGISTRY: &[RegistryEntry] = &[
    RegistryEntry {
        id: "basic-black",
        label: "Basic Black",
        group: ThemeGroup::Bright,
        order: 3,
    },
    RegistryEntry {
        id: "basic-white",
        label: "Basic White",
        group: ThemeGroup::Bright,
        order: 2,
    },
    RegistryEntry {
        id: "catppuccin-frappe",
        label: "Catppuccin Frappé",
        group: ThemeGroup::Muted,
        order: 6,
    },
    RegistryEntry {
        id: "catppuccin-latte",
        label: "Catppuccin Latte",
        group: ThemeGroup::Muted,
        order: 5,
    },
    RegistryEntry {
        id: "catppuccin-macchiato",
        label: "Catppuccin Macchiato",
        group: ThemeGroup::Muted,
        order: 7,
    },
    RegistryEntry {
        id: "catppuccin-mocha",
        label: "Catppuccin Mocha",
        group: ThemeGroup::Muted,
        order: 4,
    },
    RegistryEntry {
        id: "omarchy-anduril-bluechip",
        label: "Anduril Bluechip · Omarchy",
        group: ThemeGroup::Bright,
        order: 6,
    },
    RegistryEntry {
        id: "omarchy-ethereal",
        label: "Ethereal · Omarchy",
        group: ThemeGroup::Muted,
        order: 8,
    },
    RegistryEntry {
        id: "omarchy-everforest",
        label: "Everforest · Omarchy",
        group: ThemeGroup::Muted,
        order: 19,
    },
    RegistryEntry {
        id: "omarchy-flexoki-light",
        label: "Flexoki Light · Omarchy",
        group: ThemeGroup::Muted,
        order: 9,
    },
    RegistryEntry {
        id: "omarchy-gruvbox",
        label: "Gruvbox · Omarchy",
        group: ThemeGroup::Muted,
        order: 10,
    },
    RegistryEntry {
        id: "omarchy-hackerman",
        label: "Hackerman · Omarchy",
        group: ThemeGroup::Bright,
        order: 7,
    },
    RegistryEntry {
        id: "omarchy-jade-horse",
        label: "Jade Horse · Omarchy",
        group: ThemeGroup::Muted,
        order: 18,
    },
    RegistryEntry {
        id: "omarchy-kanagawa",
        label: "Kanagawa · Omarchy",
        group: ThemeGroup::Muted,
        order: 11,
    },
    RegistryEntry {
        id: "omarchy-last-horizon",
        label: "Last Horizon · Omarchy",
        group: ThemeGroup::Muted,
        order: 12,
    },
    RegistryEntry {
        id: "omarchy-lumon",
        label: "Lumon · Omarchy",
        group: ThemeGroup::Bright,
        order: 8,
    },
    RegistryEntry {
        id: "omarchy-lupine",
        label: "Lupine · Omarchy",
        group: ThemeGroup::Muted,
        order: 17,
    },
    RegistryEntry {
        id: "omarchy-matte-black",
        label: "Matte Black · Omarchy",
        group: ThemeGroup::Classic,
        order: 4,
    },
    RegistryEntry {
        id: "omarchy-miasma",
        label: "Miasma · Omarchy",
        group: ThemeGroup::Muted,
        order: 20,
    },
    RegistryEntry {
        id: "omarchy-nord",
        label: "Nord · Omarchy",
        group: ThemeGroup::Muted,
        order: 13,
    },
    RegistryEntry {
        id: "omarchy-retro-82",
        label: "Retro 82 · Omarchy",
        group: ThemeGroup::Muted,
        order: 21,
    },
    RegistryEntry {
        id: "omarchy-ristretto",
        label: "Ristretto · Omarchy",
        group: ThemeGroup::Muted,
        order: 14,
    },
    RegistryEntry {
        id: "omarchy-rose-pine",
        label: "Rose Pine · Omarchy",
        group: ThemeGroup::Muted,
        order: 15,
    },
    RegistryEntry {
        id: "omarchy-solitude",
        label: "Solitude · Omarchy",
        group: ThemeGroup::Muted,
        order: 16,
    },
    RegistryEntry {
        id: "omarchy-starship",
        label: "Starship · Omarchy",
        group: ThemeGroup::Bright,
        order: 5,
    },
    RegistryEntry {
        id: "omarchy-tokyo-night",
        label: "Tokyo Night · Omarchy",
        group: ThemeGroup::Bright,
        order: 4,
    },
    RegistryEntry {
        id: "omarchy-vantablack",
        label: "Vantablack · Omarchy",
        group: ThemeGroup::Classic,
        order: 5,
    },
    RegistryEntry {
        id: "omarchy-white",
        label: "White · Omarchy",
        group: ThemeGroup::Bright,
        order: 9,
    },
    RegistryEntry {
        id: "vercel-light",
        label: "Vercel Light",
        group: ThemeGroup::Classic,
        order: 3,
    },
    RegistryEntry {
        id: "white-christmas",
        label: "White Christmas",
        group: ThemeGroup::Expressive,
        order: 8,
    },
];

/// Parse and validate the twenty-two embedded built-in themes, sorted by ID.
pub fn builtin_themes() -> Result<Vec<Theme>, ThemeError> {
    let mut themes = Vec::with_capacity(BUILTIN_JSON_SOURCES.len());
    for source in BUILTIN_JSON_SOURCES {
        themes.push(Theme::from_json_str(source)?);
    }
    themes.sort_by(|a, b| a.id().cmp(b.id()));
    Ok(themes)
}

/// Parse and validate the thirty embedded pack themes, sorted by ID.
///
/// The pack is the additive extension set in `src/builtins/pack/`: the same
/// strict schema v1 and validation as the core built-ins, but a separate
/// registry with no overlap with [`builtin_themes`]. Its delivery sheet is
/// [`generate_pack_css`], which must be inlined after the core sheet.
pub fn pack_themes() -> Result<Vec<Theme>, ThemeError> {
    let mut themes = Vec::with_capacity(PACK_JSON_SOURCES.len());
    for source in PACK_JSON_SOURCES {
        themes.push(Theme::from_json_str(source)?);
    }
    themes.sort_by(|a, b| a.id().cmp(b.id()));
    Ok(themes)
}

/// Parse and validate all fifty-two themes (core plus pack), sorted by ID.
///
/// Core themes and pack themes have disjoint ID sets, so the combined set is
/// the extended registry the full picker and prepaint artifacts are generated
/// from. The `system` fallback pair remains the core pair
/// ([`SYSTEM_DARK_ID`] / [`SYSTEM_LIGHT_ID`]).
pub fn all_themes() -> Result<Vec<Theme>, ThemeError> {
    let mut themes = builtin_themes()?;
    themes.extend(pack_themes()?);
    themes.sort_by(|a, b| a.id().cmp(b.id()));
    Ok(themes)
}

/// The extended picker registry: core entries followed by pack entries.
fn extended_registry() -> Vec<RegistryEntry> {
    BUILTIN_REGISTRY
        .iter()
        .chain(PACK_REGISTRY)
        .copied()
        .collect()
}

fn registry_entry<'a>(
    themes: &'a [Theme],
    registry: &[RegistryEntry],
) -> Result<Vec<(RegistryEntry, &'a Theme)>, ThemeError> {
    if themes.len() != registry.len() {
        return Err(ThemeError::RegistryMismatch {
            reason: "the registry and the theme set have different sizes",
        });
    }
    let mut pairs = Vec::with_capacity(registry.len());
    for entry in registry {
        let theme = themes
            .iter()
            .find(|theme| theme.id().as_str() == entry.id)
            .ok_or(ThemeError::RegistryMismatch {
                reason: "a registry entry has no matching theme",
            })?;
        pairs.push((*entry, theme));
    }
    // Every provided theme must be claimed by the registry exactly once.
    for theme in themes {
        if !registry.iter().any(|entry| entry.id == theme.id().as_str()) {
            return Err(ThemeError::RegistryMismatch {
                reason: "a theme has no registry entry",
            });
        }
    }
    Ok(pairs)
}

fn picker_entries_for(
    themes: &[Theme],
    registry: &[RegistryEntry],
) -> Result<Vec<PickerEntry>, ThemeError> {
    let mut entries: Vec<PickerEntry> = registry_entry(themes, registry)?
        .into_iter()
        .map(|(entry, theme)| PickerEntry {
            id: theme.id().clone(),
            label: entry.label,
            mode: theme.mode(),
            group: entry.group,
            order: entry.order,
            swatches: vec![
                PickerSwatch {
                    name: "Canvas",
                    value: theme.tokens().bg_canvas,
                },
                PickerSwatch {
                    name: "Surface",
                    value: theme.tokens().bg_surface,
                },
                PickerSwatch {
                    name: "Accent",
                    value: theme.tokens().accent_solid,
                },
            ],
        })
        .collect();
    entries.sort_by(|a, b| {
        (a.group().order(), a.order(), a.id().as_str()).cmp(&(
            b.group().order(),
            b.order(),
            b.id().as_str(),
        ))
    });
    Ok(entries)
}

/// A whole-theme preference resolved from stored values: one named theme,
/// or the `system` preference (no `data-vael-theme` attribute).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WholeThemePreference<'a> {
    /// A named built-in theme ID.
    Theme(&'a str),
    /// The `system` preference, resolved by the stylesheet fallback pair.
    System,
}

/// Resolve the effective whole-theme preference from stored values.
///
/// Precedence, in order:
///
/// 1. A present v2 value ([`THEME_PREFERENCE_STORAGE_KEY`]) always wins,
///    including an explicit `system` choice: a valid theme ID resolves to
///    that theme, and `system` or any other present-but-invalid value
///    resolves to [`WholeThemePreference::System`] without consulting
///    legacy data, so a retired skin can never be reapplied after
///    migration.
/// 2. With no v2 value, a valid high-contrast legacy v1 theme wins over a
///    legacy skin: high contrast is an explicit accessibility choice and
///    is retained even though its skin pairing is lost.
/// 3. Otherwise a valid non-`professional` legacy skin migrates through
///    [`LEGACY_SKIN_MIGRATION`] to its whole theme, even when a valid v1
///    colour preference is also present, because it preserves the explicit
///    decorative choice.
/// 4. Otherwise the legacy v1 colour preference is preserved: a valid
///    theme ID resolves to that theme, and `system`, missing, or invalid
///    values resolve to [`WholeThemePreference::System`].
///
/// `legacy_skin` is the `skin` field of the personal-settings JSON
/// ([`PERSONAL_SETTINGS_STORAGE_KEY`]); missing, malformed, `professional`,
/// or unknown values fall through to step 4. The generated prepaint script
/// implements these same rules and writes the resolved value to the v2 key
/// (best-effort) when no v2 value was present, before first paint.
///
/// # Examples
///
/// ```rust
/// use vaelstan_themes::{
///     WholeThemePreference, builtin_themes, resolve_whole_theme_preference,
/// };
///
/// let themes = builtin_themes().expect("built-ins");
/// // Legacy skin migrates even though an old colour was stored.
/// assert_eq!(
///     resolve_whole_theme_preference(&themes, None, Some("obsidian-amethyst"), Some("halloween")),
///     WholeThemePreference::Theme("halloween")
/// );
/// // An explicit v2 `system` choice blocks any stale legacy skin.
/// assert_eq!(
///     resolve_whole_theme_preference(&themes, Some("system"), None, Some("halloween")),
///     WholeThemePreference::System
/// );
/// ```
pub fn resolve_whole_theme_preference<'a>(
    themes: &[Theme],
    stored_v2: Option<&'a str>,
    legacy_theme: Option<&'a str>,
    legacy_skin: Option<&str>,
) -> WholeThemePreference<'a> {
    let valid_theme = |id: &str| themes.iter().any(|theme| theme.id().as_str() == id);
    if let Some(value) = stored_v2 {
        return if value != "system" && valid_theme(value) {
            WholeThemePreference::Theme(value)
        } else {
            WholeThemePreference::System
        };
    }
    if let Some(value) = legacy_theme {
        let high_contrast = themes
            .iter()
            .find(|theme| theme.id().as_str() == value)
            .is_some_and(Theme::is_high_contrast);
        if high_contrast {
            return WholeThemePreference::Theme(value);
        }
    }
    if let Some(skin) = legacy_skin
        && let Some((_, theme_id)) = LEGACY_SKIN_MIGRATION
            .iter()
            .find(|(legacy_skin_id, _)| *legacy_skin_id == skin)
        && valid_theme(theme_id)
    {
        return WholeThemePreference::Theme(theme_id);
    }
    match legacy_theme {
        Some(value) if value != "system" && valid_theme(value) => {
            WholeThemePreference::Theme(value)
        }
        _ => WholeThemePreference::System,
    }
}

/// Picker metadata for the built-in themes, in picker display order.
///
/// Labels, groups, and order come from the single built-in registry; modes
/// and swatches come from the validated theme tokens. Fails with
/// [`ThemeError::RegistryMismatch`] if a built-in JSON file is added or
/// removed without a matching registry entry.
pub fn builtin_picker_entries() -> Result<Vec<PickerEntry>, ThemeError> {
    picker_entries_for(&builtin_themes()?, BUILTIN_REGISTRY)
}

/// The checked-in generated CSS sheet, exactly as embedded. Compare it
/// against [`generate_css`] of [`builtin_themes`] with
/// [`check_builtin_css_parity`] to detect drift.
pub fn embedded_css_snapshot() -> &'static str {
    GENERATED_CSS
}

/// Fail with [`ThemeError::CssDrift`] unless the checked-in generated sheet
/// matches the CSS generated from the embedded JSON built-ins.
pub fn check_builtin_css_parity() -> Result<(), ThemeError> {
    let generated = generate_css(&builtin_themes()?)?;
    if generated != GENERATED_CSS {
        return Err(ThemeError::CssDrift);
    }
    Ok(())
}

/// The checked-in generated picker metadata, exactly as embedded.
pub fn embedded_picker_snapshot() -> &'static str {
    PICKER_JSON
}

/// The checked-in generated prepaint script, exactly as embedded.
pub fn embedded_prepaint_snapshot() -> &'static str {
    PREPAINT_JS
}

/// Fail unless every checked-in generated artifact (CSS sheet, picker
/// metadata, prepaint script) matches what the registry and the embedded
/// JSON built-ins generate.
pub fn check_builtin_generated_parity() -> Result<(), ThemeError> {
    let themes = builtin_themes()?;
    if generate_css(&themes)? != GENERATED_CSS {
        return Err(ThemeError::CssDrift);
    }
    if generate_picker_json(&themes)? != PICKER_JSON {
        return Err(ThemeError::PickerDrift);
    }
    if generate_prepaint_js(&themes)? != PREPAINT_JS {
        return Err(ThemeError::PrepaintDrift);
    }
    Ok(())
}

/// Render the deterministic pack delivery sheet for the pack theme set.
///
/// Layout: a generated-file header comment, then one
/// `:root[data-vael-theme="<id>"][data-theme="<mode>"]` block per pack theme
/// in ID order, each setting `color-scheme` and all 31 color tokens in table
/// order — the same block shape as the core sheet, with no bare-`:root`
/// system-fallback blocks, no `@media` block, and no fixed
/// font/radius/border-width lines. **`themes` must be exactly the pack set**
/// (see [`pack_themes`]); any other set (including the empty set, which
/// fails with [`ThemeError::EmptyThemeSet`]) fails with
/// [`ThemeError::RegistryMismatch`].
///
/// Core-sheet dependency: this sheet is an *extension* of the core sheet,
/// never a standalone replacement. Inline it immediately after
/// [`generate_css`] output (both before first paint). Pack themes inherit
/// the fixed font/radius/border-width lines and the bare-`:root` /
/// `prefers-color-scheme` system fallbacks from the core sheet; pack
/// selectors use exact pack IDs and modes, so they never match core themes,
/// unknown IDs, wrong-mode attributes, or a bare `system` preference.
///
/// Output depends only on the validated pack themes: no timestamps, no
/// input ordering. The border-width line follows the same rule as the core
/// sheet (emitted only when a theme's high-contrast width differs from a
/// fallback's), evaluated against the core fallback pair.
pub fn generate_pack_css(themes: &[Theme]) -> Result<String, ThemeError> {
    if themes.is_empty() {
        return Err(ThemeError::EmptyThemeSet);
    }
    for theme in themes {
        theme.validate()?;
    }
    // Exact-set gate: the pack registry must claim every provided theme.
    registry_entry(themes, PACK_REGISTRY)?;
    let builtins = builtin_themes()?;
    let dark_fallback = builtins
        .iter()
        .find(|theme| theme.id().as_str() == SYSTEM_DARK_ID)
        .ok_or(ThemeError::MissingFallback {
            mode: ThemeMode::Dark,
        })?;
    let light_fallback = builtins
        .iter()
        .find(|theme| theme.id().as_str() == SYSTEM_LIGHT_ID)
        .ok_or(ThemeError::MissingFallback {
            mode: ThemeMode::Light,
        })?;
    let mut sorted: Vec<&Theme> = themes.iter().collect();
    sorted.sort_by(|a, b| a.id().cmp(b.id()));
    let mut out = String::with_capacity(8192);
    out.push_str("/* vaelstan pack: generated from src/builtins/pack/*.json by vaelstan-themes; do not edit. Inline after the core sheet. */\n");
    for theme in &sorted {
        let selector = format!(
            ":root[data-vael-theme=\"{}\"][data-theme=\"{}\"]",
            theme.id().as_str(),
            theme.mode().as_str()
        );
        push_theme_block(
            &mut out,
            &selector,
            theme,
            "",
            false,
            dark_fallback.is_high_contrast(),
            light_fallback.is_high_contrast(),
        );
    }
    Ok(out)
}

/// The checked-in generated pack sheet, exactly as embedded. Compare it
/// against [`generate_pack_css`] of [`pack_themes`] with
/// [`check_pack_css_parity`] to detect drift.
pub fn embedded_pack_css_snapshot() -> &'static str {
    PACK_CSS
}

/// Fail with [`ThemeError::PackCssDrift`] unless the checked-in pack sheet
/// matches the CSS generated from the embedded pack JSON.
pub fn check_pack_css_parity() -> Result<(), ThemeError> {
    if generate_pack_css(&pack_themes()?)? != PACK_CSS {
        return Err(ThemeError::PackCssDrift);
    }
    Ok(())
}

/// The checked-in extended picker metadata, exactly as embedded.
pub fn embedded_all_picker_snapshot() -> &'static str {
    ALL_PICKER_JSON
}

/// The checked-in extended prepaint script, exactly as embedded.
pub fn embedded_all_prepaint_snapshot() -> &'static str {
    ALL_PREPAINT_JS
}

/// Fail unless every checked-in generated artifact matches its generator:
/// the core set (CSS sheet, picker metadata, prepaint script) **and** the
/// extended set (pack CSS sheet, extended picker metadata, extended
/// prepaint script). This is the full-parity gate for the two-sheet
/// delivery; [`check_builtin_generated_parity`] remains the core-only gate.
pub fn check_all_generated_parity() -> Result<(), ThemeError> {
    check_builtin_generated_parity()?;
    check_pack_css_parity()?;
    let themes = all_themes()?;
    if generate_all_picker_json(&themes)? != ALL_PICKER_JSON {
        return Err(ThemeError::AllPickerDrift);
    }
    if generate_all_prepaint_js(&themes)? != ALL_PREPAINT_JS {
        return Err(ThemeError::AllPrepaintDrift);
    }
    Ok(())
}

fn json_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out
}

fn push_picker_swatch(out: &mut String, indent: &str, name: &str, value: Color, last: bool) {
    let comma = if last { "" } else { "," };
    let _ = writeln!(
        out,
        "{indent}{{\"name\": \"{}\", \"value\": \"{}\"}}{comma}",
        json_escape(name),
        value
    );
}

/// Render deterministic picker metadata JSON for the built-in theme set.
///
/// The document is the single metadata source for appearance pickers: it
/// carries the metadata version, the shared v2 storage key and the legacy
/// v1 keys, the `system` fallback pair ([`SYSTEM_DARK_ID`] /
/// [`SYSTEM_LIGHT_ID`]), the legacy-skin migration table
/// ([`LEGACY_SKIN_MIGRATION`]) with the high-contrast theme IDs that take
/// precedence over it, the groups in display order, the prepaint mode map,
/// and one entry per preference —
/// `system` first (mode and group `null`, fallback-pair swatches), then the
/// themes in picker order with named canvas/surface/accent swatches taken
/// from their tokens. `themes` must be exactly the built-in set (see
/// [`builtin_themes`]); anything else fails with
/// [`ThemeError::RegistryMismatch`].
pub fn generate_picker_json(themes: &[Theme]) -> Result<String, ThemeError> {
    generate_picker_json_with(themes, BUILTIN_REGISTRY)
}

/// Render deterministic picker metadata JSON for the extended (core plus
/// pack) theme set.
///
/// Identical in shape to [`generate_picker_json`], but `themes` must be
/// exactly the combined set (see [`all_themes`]): one entry per preference
/// (`system` first, then the fifty-two themes in picker order, core and
/// pack entries interleaved by group order). The `system` fallback pair and
/// migration table are unchanged. Anything else fails with
/// [`ThemeError::RegistryMismatch`].
pub fn generate_all_picker_json(themes: &[Theme]) -> Result<String, ThemeError> {
    generate_picker_json_with(themes, &extended_registry())
}

fn generate_picker_json_with(
    themes: &[Theme],
    registry: &[RegistryEntry],
) -> Result<String, ThemeError> {
    for theme in themes {
        theme.validate()?;
    }
    let entries = picker_entries_for(themes, registry)?;
    let dark_fallback = themes
        .iter()
        .find(|theme| theme.id().as_str() == SYSTEM_DARK_ID)
        .ok_or(ThemeError::MissingFallback {
            mode: ThemeMode::Dark,
        })?;
    let light_fallback = themes
        .iter()
        .find(|theme| theme.id().as_str() == SYSTEM_LIGHT_ID)
        .ok_or(ThemeError::MissingFallback {
            mode: ThemeMode::Light,
        })?;

    let mut out = String::with_capacity(8192);
    out.push_str("{\n");
    let _ = writeln!(out, "  \"version\": {PICKER_METADATA_VERSION},");
    let _ = writeln!(
        out,
        "  \"storageKey\": \"{}\",",
        json_escape(THEME_PREFERENCE_STORAGE_KEY)
    );
    let _ = writeln!(
        out,
        "  \"legacyStorageKey\": \"{}\",",
        json_escape(LEGACY_THEME_PREFERENCE_STORAGE_KEY)
    );
    let _ = writeln!(
        out,
        "  \"personalSettingsStorageKey\": \"{}\",",
        json_escape(PERSONAL_SETTINGS_STORAGE_KEY)
    );
    out.push_str("  \"system\": {\n");
    let _ = writeln!(out, "    \"preference\": \"system\",");
    let _ = writeln!(out, "    \"dark\": \"{SYSTEM_DARK_ID}\",");
    let _ = writeln!(out, "    \"light\": \"{SYSTEM_LIGHT_ID}\"");
    out.push_str("  },\n");
    out.push_str("  \"migration\": {\n");
    out.push_str("    \"legacySkins\": {\n");
    for (index, (skin, theme_id)) in LEGACY_SKIN_MIGRATION.iter().enumerate() {
        let comma = if index + 1 == LEGACY_SKIN_MIGRATION.len() {
            ""
        } else {
            ","
        };
        let _ = writeln!(
            out,
            "      \"{}\": \"{}\"{comma}",
            json_escape(skin),
            json_escape(theme_id)
        );
    }
    out.push_str("    },\n");
    let mut contrast_ids: Vec<&str> = themes
        .iter()
        .filter(|theme| theme.is_high_contrast())
        .map(|theme| theme.id().as_str())
        .collect();
    contrast_ids.sort_unstable();
    out.push_str("    \"highContrastThemeIds\": [");
    for (index, id) in contrast_ids.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        let _ = write!(out, "\"{}\"", json_escape(id));
    }
    let _ = writeln!(out, "]");
    out.push_str("  },\n");
    out.push_str("  \"groups\": [\n");
    for (index, group) in THEME_GROUPS.iter().enumerate() {
        let comma = if index + 1 == THEME_GROUPS.len() {
            ""
        } else {
            ","
        };
        let _ = writeln!(
            out,
            "    {{\"id\": \"{}\", \"label\": \"{}\", \"order\": {}}}{comma}",
            group.as_str(),
            json_escape(group.label()),
            group.order()
        );
    }
    out.push_str("  ],\n");
    out.push_str("  \"prepaintModes\": {\n");
    let mut by_id: Vec<&Theme> = themes.iter().collect();
    by_id.sort_by(|a, b| a.id().cmp(b.id()));
    for (index, theme) in by_id.iter().enumerate() {
        let comma = if index + 1 == by_id.len() { "" } else { "," };
        let _ = writeln!(
            out,
            "    \"{}\": \"{}\"{comma}",
            theme.id().as_str(),
            theme.mode().as_str()
        );
    }
    out.push_str("  },\n");
    out.push_str("  \"themes\": [\n");
    out.push_str("    {\n");
    out.push_str("      \"id\": \"system\",\n");
    out.push_str("      \"label\": \"System\",\n");
    out.push_str("      \"mode\": null,\n");
    out.push_str("      \"group\": null,\n");
    out.push_str("      \"order\": -1,\n");
    out.push_str("      \"swatches\": [\n");
    push_picker_swatch(
        &mut out,
        "        ",
        "Dark canvas",
        dark_fallback.tokens().bg_canvas,
        false,
    );
    push_picker_swatch(
        &mut out,
        "        ",
        "Light canvas",
        light_fallback.tokens().bg_canvas,
        false,
    );
    push_picker_swatch(
        &mut out,
        "        ",
        "Accent",
        dark_fallback.tokens().accent_solid,
        true,
    );
    out.push_str("      ]\n");
    out.push_str("    },\n");
    for (index, entry) in entries.iter().enumerate() {
        let comma = if index + 1 == entries.len() { "" } else { "," };
        out.push_str("    {\n");
        let _ = writeln!(out, "      \"id\": \"{}\",", entry.id().as_str());
        let _ = writeln!(out, "      \"label\": \"{}\",", json_escape(entry.label()));
        let _ = writeln!(out, "      \"mode\": \"{}\",", entry.mode().as_str());
        let _ = writeln!(out, "      \"group\": \"{}\",", entry.group().as_str());
        let _ = writeln!(out, "      \"order\": {},", entry.order());
        out.push_str("      \"swatches\": [\n");
        for (swatch_index, swatch) in entry.swatches().iter().enumerate() {
            push_picker_swatch(
                &mut out,
                "        ",
                swatch.name(),
                swatch.value(),
                swatch_index + 1 == entry.swatches().len(),
            );
        }
        out.push_str("      ]\n");
        let _ = writeln!(out, "    }}{comma}");
    }
    out.push_str("  ]\n");
    out.push_str("}\n");
    Ok(out)
}

/// Render the deterministic before-paint startup script for a theme set.
///
/// The script (no `<script>` tags; inline it verbatim) reads the stored
/// v2 preference under [`THEME_PREFERENCE_STORAGE_KEY`] and, for a named
/// theme, sets `data-vael-theme` and `data-theme` on the root element
/// before first paint. `system` and unknown values set nothing, so the
/// stylesheet's bare-`:root` fallback resolves them. When no v2 value is
/// present it first migrates legacy v1 data — the colour preference under
/// [`LEGACY_THEME_PREFERENCE_STORAGE_KEY`] and the `skin` field of the
/// personal-settings JSON under [`PERSONAL_SETTINGS_STORAGE_KEY`] —
/// following exactly the precedence of [`resolve_whole_theme_preference`]
/// (explicit v2 choice wins, then high-contrast legacy, then legacy skin
/// via [`LEGACY_SKIN_MIGRATION`], then the legacy colour or `system`), and
/// writes the resolved value to the v2 key best-effort before applying it,
/// so a denied or failed write never blocks paint and migration is simply
/// retried on the next load. Legacy keys are read, never rewritten. The
/// mode map is sorted by theme ID and is generated from the same themes as
/// the picker metadata — web templates must inline this output, never a
/// hand-copied map.
pub fn generate_prepaint_js(themes: &[Theme]) -> Result<String, ThemeError> {
    generate_prepaint_js_for(themes)
}

/// Render the deterministic before-paint startup script for the extended
/// (core plus pack) theme set.
///
/// Identical in shape and migration behavior to [`generate_prepaint_js`],
/// but `themes` must be exactly the combined set (see [`all_themes`]) so the
/// mode map covers every core and pack ID; anything else fails with
/// [`ThemeError::RegistryMismatch`]. Prefer this script when both sheets are
/// inlined, since a core-only script would leave pack preferences unresolved
/// (system fallback) before first paint.
pub fn generate_all_prepaint_js(themes: &[Theme]) -> Result<String, ThemeError> {
    registry_entry(themes, &extended_registry())?;
    generate_prepaint_js_for(themes)
}

fn generate_prepaint_js_for(themes: &[Theme]) -> Result<String, ThemeError> {
    if themes.is_empty() {
        return Err(ThemeError::EmptyThemeSet);
    }
    for theme in themes {
        theme.validate()?;
    }
    let mut sorted: Vec<&Theme> = themes.iter().collect();
    sorted.sort_by(|a, b| a.id().cmp(b.id()));
    for pair in sorted.windows(2) {
        if pair[0].id() == pair[1].id() {
            return Err(ThemeError::DuplicateThemeId {
                id: pair[0].id().clone(),
            });
        }
    }
    let mut modes = String::with_capacity(sorted.len() * 32);
    for (index, theme) in sorted.iter().enumerate() {
        if index > 0 {
            modes.push_str(", ");
        }
        let _ = write!(
            modes,
            "\"{}\": \"{}\"",
            theme.id().as_str(),
            theme.mode().as_str()
        );
    }
    let mut skins: Vec<(&str, &str)> = LEGACY_SKIN_MIGRATION.to_vec();
    skins.sort_unstable();
    let mut skin_map = String::with_capacity(skins.len() * 32);
    for (index, (skin, theme_id)) in skins.iter().enumerate() {
        if index > 0 {
            skin_map.push_str(", ");
        }
        let _ = write!(skin_map, "\"{skin}\": \"{theme_id}\"");
    }
    let mut out = String::with_capacity(modes.len() + skin_map.len() + 1024);
    out.push_str("// Generated by vaelstan-themes from the theme registry; do not edit.\n");
    out.push_str("(function () {\n");
    // Own-property membership only: stored values are untrusted input and
    // must never resolve through Object.prototype (`toString`, `__proto__`).
    out.push_str(
        "  function has(map, key) { return Object.prototype.hasOwnProperty.call(map, key); }\n",
    );
    let _ = writeln!(out, "  var modes = {{{modes}}};");
    let _ = writeln!(out, "  var skinThemes = {{{skin_map}}};");
    out.push_str("  try {\n");
    let _ = writeln!(
        out,
        "    var preference = localStorage.getItem('{THEME_PREFERENCE_STORAGE_KEY}');"
    );
    out.push_str("    if (preference === null) {\n");
    let _ = writeln!(
        out,
        "      var legacyTheme = localStorage.getItem('{LEGACY_THEME_PREFERENCE_STORAGE_KEY}');"
    );
    out.push_str("      var legacySkin = null;\n");
    out.push_str("      try {\n");
    let _ = writeln!(
        out,
        "        var settings = JSON.parse(localStorage.getItem('{PERSONAL_SETTINGS_STORAGE_KEY}'));"
    );
    out.push_str("        if (settings && typeof settings.skin === 'string') {\n");
    out.push_str("          legacySkin = settings.skin;\n");
    out.push_str("        }\n");
    out.push_str("      } catch {}\n");
    out.push_str(
        "      if (legacyTheme && legacyTheme.indexOf('high-contrast-') === 0 && has(modes, legacyTheme)) {\n",
    );
    out.push_str("        preference = legacyTheme;\n");
    out.push_str(
        "      } else if (legacySkin && has(skinThemes, legacySkin) && has(modes, skinThemes[legacySkin])) {\n",
    );
    out.push_str("        preference = skinThemes[legacySkin];\n");
    out.push_str(
        "      } else if (legacyTheme && (legacyTheme === 'system' || has(modes, legacyTheme))) {\n",
    );
    out.push_str("        preference = legacyTheme;\n");
    out.push_str("      } else {\n");
    out.push_str("        preference = 'system';\n");
    out.push_str("      }\n");
    out.push_str("      try {\n");
    let _ = writeln!(
        out,
        "        localStorage.setItem('{THEME_PREFERENCE_STORAGE_KEY}', preference);"
    );
    out.push_str("      } catch {}\n");
    out.push_str("    }\n");
    out.push_str("    if (preference && preference !== 'system' && has(modes, preference)) {\n");
    out.push_str("      document.documentElement.setAttribute('data-vael-theme', preference);\n");
    out.push_str("      document.documentElement.setAttribute('data-theme', modes[preference]);\n");
    out.push_str("    }\n");
    out.push_str("  } catch {}\n");
    out.push_str("})();\n");
    Ok(out)
}

/// Render validated themes as a deterministic CSS sheet.
///
/// Layout: a bare `:root` block carrying the dark fallback (the built-ins'
/// `obsidian-amethyst` when present, otherwise the first dark theme by ID),
/// a `@media (prefers-color-scheme: light)` bare `:root` block carrying the
/// light fallback (`alabaster-amethyst` when present, otherwise the first
/// light theme by ID), then one
/// `:root[data-vael-theme="<id>"][data-theme="<mode>"]` block per theme in
/// ID order. Every block sets `color-scheme`, all 31 color tokens in table
/// order, and the fixed font/radius/border structure tokens (straight
/// `0px` radii; `2px` borders for high-contrast IDs, `1px` otherwise).
/// Output depends only on the
/// validated themes: no timestamps, no input ordering.
pub fn generate_css(themes: &[Theme]) -> Result<String, ThemeError> {
    if themes.is_empty() {
        return Err(ThemeError::EmptyThemeSet);
    }
    for theme in themes {
        theme.validate()?;
    }
    let mut sorted: Vec<&Theme> = themes.iter().collect();
    sorted.sort_by(|a, b| a.id().cmp(b.id()));
    for pair in sorted.windows(2) {
        if pair[0].id() == pair[1].id() {
            return Err(ThemeError::DuplicateThemeId {
                id: pair[0].id().clone(),
            });
        }
    }

    let pick_fallback = |mode: ThemeMode, preferred_id: &str| -> Result<&Theme, ThemeError> {
        sorted
            .iter()
            .find(|theme| theme.id().as_str() == preferred_id && theme.mode() == mode)
            .or_else(|| sorted.iter().find(|theme| theme.mode() == mode))
            .copied()
            .ok_or(ThemeError::MissingFallback { mode })
    };
    let dark_fallback = pick_fallback(ThemeMode::Dark, SYSTEM_DARK_ID)?;
    let light_fallback = pick_fallback(ThemeMode::Light, SYSTEM_LIGHT_ID)?;

    let mut out = String::with_capacity(4096);
    out.push_str(
        "/* vaelstan: generated from src/builtins/*.json by vaelstan-themes; do not edit. */\n",
    );
    push_theme_block(
        &mut out,
        ":root",
        dark_fallback,
        "",
        true,
        dark_fallback.is_high_contrast(),
        light_fallback.is_high_contrast(),
    );
    out.push_str("@media (prefers-color-scheme: light) {\n");
    push_theme_block(
        &mut out,
        ":root",
        light_fallback,
        "  ",
        false,
        dark_fallback.is_high_contrast(),
        light_fallback.is_high_contrast(),
    );
    out.push_str("}\n");
    for theme in &sorted {
        let selector = format!(
            ":root[data-vael-theme=\"{}\"][data-theme=\"{}\"]",
            theme.id().as_str(),
            theme.mode().as_str()
        );
        push_theme_block(
            &mut out,
            &selector,
            theme,
            "",
            false,
            dark_fallback.is_high_contrast(),
            light_fallback.is_high_contrast(),
        );
    }
    Ok(out)
}

fn push_theme_block(
    out: &mut String,
    selector: &str,
    theme: &Theme,
    indent: &str,
    full: bool,
    dark_high_contrast: bool,
    light_high_contrast: bool,
) {
    let line = |out: &mut String, text: &str| {
        out.push_str(indent);
        out.push_str("  ");
        out.push_str(text);
        out.push('\n');
    };
    out.push_str(indent);
    out.push_str(selector);
    out.push_str(" {\n");
    line(out, &format!("color-scheme: {};", theme.mode().as_str()));
    for (name, color) in theme.tokens().iter() {
        line(out, &format!("{name}: {color};"));
    }
    // Layer 0 compaction (22 themes): the fixed font/radius/border-style/
    // skin-tier lines are theme-independent, so only the bare-:root dark
    // block emits them and every other block inherits the identical
    // values. Border width is the one theme-dependent fixed line: a block
    // emits it whenever its own width differs from either fallback's,
    // so named themes override BOTH possible inherited widths even when
    // the dark and light fallbacks disagree (either direction).
    if full {
        line(out, &format!("--vael-font-sans: {FONT_SANS_LINE};"));
        line(out, &format!("--vael-font-mono: {FONT_MONO_LINE};"));
        line(out, &format!("--vael-font-display: {FONT_SANS_LINE};"));
        line(out, "--vael-radius-sm: 0px;");
        line(out, "--vael-radius-md: 0px;");
        line(out, "--vael-radius-lg: 0px;");
        let border_width = if theme.is_high_contrast() {
            "2px"
        } else {
            "1px"
        };
        line(out, &format!("--vael-border-width: {border_width};"));
        line(out, "--vael-border-style: solid;");
        line(out, "--vael-skin-tier: minimal;");
    } else if theme.is_high_contrast() != dark_high_contrast
        || theme.is_high_contrast() != light_high_contrast
    {
        let border_width = if theme.is_high_contrast() {
            "2px"
        } else {
            "1px"
        };
        line(out, &format!("--vael-border-width: {border_width};"));
    }
    out.push_str(indent);
    out.push_str("}\n");
}
