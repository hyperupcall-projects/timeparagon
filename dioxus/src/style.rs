//! The stylesheet: `assets/day.css`, under the variables it is written in.
//!
//! The values come from `timeparagon_core::theme`, the same place the iced app's
//! widget styles get them, so the two apps cannot drift apart.

use std::fmt::Write;
use std::sync::LazyLock;

use timeparagon_core::Color;
use timeparagon_core::calendar::colors;
use timeparagon_core::footer;
use timeparagon_core::more_menu::PHONE_ROWS;
use timeparagon_core::theme::{self as look, Elevation, Scheme};

use crate::css_color;

const LAYOUT: &str = include_str!("../assets/day.css");

pub static STYLESHEET: LazyLock<String> =
	LazyLock::new(|| format!("{}{}\n{LAYOUT}", fixed_variables(), scheme_rules(),));

fn shadow(elevation: Elevation, is_dark: bool) -> String {
	format!(
		"0 {}px {}px {}",
		elevation.y,
		elevation.blur,
		css_color(elevation.color(is_dark))
	)
}

fn scheme_variables(scheme: Scheme) -> String {
	let palette = scheme.extended();
	let dark = palette.is_dark;
	let colors: [(&str, Color); 28] = [
		("bg", palette.background.base.color),
		("text", palette.background.base.text),
		("card", palette.background.weakest.color),
		("on-card", palette.background.weakest.text),
		("hover", palette.background.weaker.color),
		("pressed", palette.background.weak.color),
		("hairline", palette.background.neutral.color),
		("edge", palette.background.strong.color),
		("edge-strong", palette.background.stronger.color),
		("muted", palette.secondary.base.color),
		("accent", palette.primary.base.color),
		("on-accent", palette.primary.base.text),
		(
			"accent-edge",
			look::shade(palette.primary.base.color, look::FILLED_EDGE_SHADE),
		),
		(
			"accent-hover",
			look::shade(palette.primary.base.color, look::FILLED_HOVER_SHADE),
		),
		("accent-soft", palette.primary.weak.color),
		(
			"accent-faint",
			look::tint(
				palette.background.weakest.color,
				palette.primary.base.color,
				look::TODAY_TINT,
			),
		),
		(
			"accent-faint-hover",
			look::tint(
				palette.background.weaker.color,
				palette.primary.base.color,
				look::TODAY_HOVER_TINT,
			),
		),
		(
			"accent-faint-pressed",
			look::tint(
				palette.background.weak.color,
				palette.primary.base.color,
				look::TODAY_PRESS_TINT,
			),
		),
		("on-accent-soft", palette.primary.weak.text),
		("danger", palette.danger.base.color),
		("on-danger", palette.danger.base.text),
		(
			"danger-edge",
			look::shade(palette.danger.base.color, look::FILLED_EDGE_SHADE),
		),
		("danger-soft", palette.danger.weak.color),
		("on-danger-soft", palette.danger.weak.text),
		("success", palette.success.base.color),
		("warning", palette.warning.base.color),
		("warning-soft", palette.warning.weak.color),
		("on-warning-soft", palette.warning.weak.text),
	];
	let shadows = [
		("shadow-card", look::CARD),
		("shadow-row", look::ROW),
		("shadow-floating", look::FLOATING),
		("shadow-menu", look::MENU),
		("shadow-button", look::BUTTON),
		("shadow-button-hover", look::BUTTON_HOVERED),
		("shadow-button-press", look::BUTTON_PRESSED),
		("shadow-nav", look::NAV_ACTIVE),
	];

	let mut css = format!("color-scheme: {};", if dark { "dark" } else { "light" });
	for (name, color) in colors {
		let _ = write!(css, "--{name}:{};", css_color(color));
	}
	for (shade, color) in look::life_tree::colors(dark).into_iter().enumerate() {
		let _ = write!(css, "--life-leaf-{shade}:{};", css_color(color));
	}
	for (index, color) in look::settings_sliders::colors(dark).into_iter().enumerate() {
		let _ = write!(css, "--settings-slider-{index}:{};", css_color(color));
	}
	css.push_str(&grid_variables(palette.background.weakest.color));
	for (name, elevation) in shadows {
		let _ = write!(css, "--{name}:{};", shadow(elevation, dark));
	}
	css.push_str(&habit_variables(dark));
	css.push_str(&more_variables(dark));
	let _ = write!(
		css,
		"--footer-logs:{};--footer-multimedia:{};--footer-manual:{};--footer-manual-fill:{};",
		css_color(footer::logs_color(dark)),
		css_color(footer::multimedia_color(dark)),
		css_color(footer::manual_color(dark)),
		css_color(footer::MANUAL_FILL),
	);
	css
}

/// What the day grid lays over its card, already blended the way the
/// desktop draws it (see [`look::over`]): the hour lines, the outer half of an
/// event's edge, and the two offset copies that stand in for its shadow.
fn grid_variables(card: Color) -> String {
	let [(near_y, near_alpha), (far_y, far_alpha)] = look::EVENT_DROPS;
	let far = look::over(card, Color::BLACK.scale_alpha(far_alpha));
	let near = look::over(far, Color::BLACK.scale_alpha(near_alpha));
	format!(
		"--hour-line:{};--event-edge-out:{};--shadow-event:0 {near_y}px 0 {},0 {far_y}px 0 {};",
		css_color(look::over(card, look::HOUR_LINE)),
		css_color(look::over(card, look::EVENT_EDGE)),
		css_color(near),
		css_color(far),
	)
}

/// Each More tile's color for one scheme, and the ink drawn on it.
fn more_variables(dark: bool) -> String {
	let mut css = String::new();
	for item in PHONE_ROWS.iter().flat_map(|row| row.iter()) {
		let color = item.color(dark);
		let slug = item.slug();
		let _ = write!(
			css,
			"--more-{slug}:{};--more-ink-{slug}:{};",
			css_color(color),
			css_color(colors::on_color(color))
		);
	}
	css
}

/// Loop's palette and chart grays for one scheme, which the habit screens draw
/// with, as the iced app's charts pick them by whether the theme is dark.
fn habit_variables(dark: bool) -> String {
	let mut css = String::new();
	for index in 0..timeparagon_core::habits::PALETTE_SIZE {
		let color = timeparagon_core::habits::palette_color(index, dark);
		let _ = write!(
			css,
			"--habit-{index}:{};--habit-ink-{index}:{};",
			css_color(color),
			css_color(colors::on_color(color))
		);
	}
	let gray = |light: u8, night: u8| {
		let value = if dark { night } else { light };
		Color::from_rgb8(value, value, value)
	};
	let quiet = gray(0xBD, 0x75);
	for (name, color) in [
		("habit-low", gray(0xE0, 0x42)),
		("habit-medium", gray(0x9E, 0x9E)),
		("habit-quiet", quiet),
		("habit-quiet-ink", colors::on_color(quiet)),
		("habit-day-text", gray(0x75, 0xBD)),
	] {
		let _ = write!(css, "--{name}:{};", css_color(color));
	}
	// Loop's dark theme keeps the page bar black, as a pale color would leave
	// its white text unreadable.
	let _ = write!(css, "--habit-bar-black:{}%;", if dark { 100 } else { 0 });
	css
}

/// What does not change with the theme.
fn fixed_variables() -> String {
	// Each More tile replaces these with its own color.
	let mut css = String::from(":root{--tile:var(--accent);--tile-ink:var(--on-accent);");
	for (name, value) in [
		("radius-card", look::RADIUS_CARD),
		("radius-row", look::RADIUS_ROW),
		("radius-control", look::RADIUS_CONTROL),
		("radius-small", look::RADIUS_SMALL),
		("event-radius", look::EVENT_RADIUS),
		("event-pad-left", look::BLOCK_PADDING),
		("event-pad-right", look::BLOCK_PADDING_RIGHT),
		("needle-radius", look::NEEDLE_RADIUS),
		("gutter", look::GUTTER),
		("action-inset", look::BLOCK_ACTION_INSET),
		("action-radius", look::BLOCK_ACTION_RADIUS),
		("record-width", look::HABIT_RECORD_WIDTH),
		("sleep-timer-width", look::SLEEP_TIMER_WIDTH),
	] {
		let _ = write!(css, "--{name}:{value}px;");
	}
	// Each event supplies its corners; a gesture temporarily overrides them.
	// `initial` leaves the fallback to the event's own corners active.
	css.push_str("--event-corners:var(--event-radius);--gesture-corners:initial;");
	// The desktop's panel footer is 26px; a finger gets a little more.
	css.push_str("--footer-height:30px;");
	// What a time block, habit or night leaves to its label beside its button.
	let _ = write!(
		css,
		"--action-share:{:.1}%;",
		(1.0 - look::TIME_BLOCK_LABEL_SHARE) * 100.0
	);
	for (name, color) in [
		("scrim", look::SCRIM),
		("event-edge", look::EVENT_EDGE),
		("travel-edge", look::over(colors::TRAVEL, look::TRAVEL_EDGE)),
		("needle", colors::NEEDLE),
		("alarm", colors::ALARM),
		("gutter-text", colors::GUTTER_TEXT),
		("pending-border", look::PENDING_BORDER),
	] {
		let _ = write!(css, "--{name}:{};", css_color(color));
	}
	let _ = write!(css, "--shadow-chip:{};", shadow(look::EVENT_CHIP, false));
	// Each event on the grid sets these for its own color (see `event_colors`);
	// a gesture's preview, which has none, falls back to the plain overlays.
	let _ = write!(
		css,
		"--ev-edge:var(--event-edge);--ev-time:currentColor;--ev-filled:{};--ev-action:{action};--ev-action-filled:{action};--ev-action-edge:var(--event-edge);--filled-share:0;--action-width:var(--action-share);",
		css_color(look::BLOCK_FILLED),
		action = css_color(look::BLOCK_ACTION),
	);
	// A habit's own color and the ink on it, which each habit sets for itself,
	// and a streak's length against the longest, which each bar sets.
	css.push_str("--hc:var(--accent);--hc-ink:var(--on-accent);--share:1;");
	css.push_str("}\n");
	css
}

/// One rule per theme. The two `system` choices start on their light scheme
/// and take the dark one when the operating system asks for it.
fn scheme_rules() -> String {
	let rule = |selector: &str, scheme| format!("{selector}{{{}}}\n", scheme_variables(scheme));
	format!(
		"{}{}{}{}{}{}@media (prefers-color-scheme: dark){{\n{}{}}}\n",
		rule(
			":root:not([data-theme]),:root[data-theme=\"system\"]",
			Scheme::Light
		),
		rule(
			":root[data-theme=\"system-high-contrast\"]",
			Scheme::LightHighContrast
		),
		rule(":root[data-theme=\"light\"]", Scheme::Light),
		rule(
			":root[data-theme=\"light-high-contrast\"]",
			Scheme::LightHighContrast
		),
		rule(":root[data-theme=\"dark\"]", Scheme::Dark),
		rule(
			":root[data-theme=\"dark-high-contrast\"]",
			Scheme::DarkHighContrast
		),
		rule(
			":root:not([data-theme]),:root[data-theme=\"system\"]",
			Scheme::Dark
		),
		rule(
			":root[data-theme=\"system-high-contrast\"]",
			Scheme::DarkHighContrast
		),
	)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn every_variable_the_layout_uses_is_defined_by_every_theme() {
		let mut used: Vec<&str> = LAYOUT
			.split("var(--")
			.skip(1)
			.map(|rest| rest.split([')', ',']).next().unwrap())
			.collect();
		used.sort_unstable();
		used.dedup();
		assert!(!used.is_empty());

		let fixed = fixed_variables();
		for scheme in Scheme::ALL {
			let variables = scheme_variables(scheme);
			for name in &used {
				let declared = format!("--{name}:");
				assert!(
					variables.contains(&declared) || fixed.contains(&declared),
					"{name} is not defined for {}",
					scheme.name()
				);
			}
		}
	}

	#[test]
	fn the_light_high_contrast_theme_matches_the_desktop_palette() {
		let css = scheme_variables(Scheme::LightHighContrast);
		assert!(css.contains("--card:rgba(250, 250, 250, 1.00);"), "{css}");
		assert!(css.contains("--edge:rgba(100, 100, 100, 1.00);"), "{css}");
		let light = scheme_variables(Scheme::Light);
		let accent = light
			.split("--accent:")
			.nth(1)
			.unwrap()
			.split(';')
			.next()
			.unwrap();
		assert!(css.contains(&format!("--accent:{accent};")), "{css}");
	}

	#[test]
	fn every_saved_theme_name_has_a_rule() {
		let rules = scheme_rules();
		for theme in crate::day::Theme::ALL {
			assert!(
				rules.contains(&format!("[data-theme=\"{}\"]", theme.name())),
				"{}",
				theme.name()
			);
		}
	}
}
