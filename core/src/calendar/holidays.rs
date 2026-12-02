//! Holidays shown in the compact month pickers.

use chrono::{Datelike, NaiveDate, Weekday};
use iced_core::Color;

pub struct Holiday {
	pub name: &'static str,
	pub category: &'static str,
	pub color: Color,
	pub svg: &'static str,
}

macro_rules! holiday {
	($id:ident, $name:literal, $category:literal, $color:literal, $svg:literal) => {
		static $id: Holiday = Holiday {
			name: $name,
			category: $category,
			color: Color::from_rgb8(($color >> 16) as u8, ($color >> 8) as u8, $color as u8),
			svg: concat!(
				r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">"#,
				$svg,
				"</svg>",
			),
		};
	};
}

holiday!(
	NEW_YEAR,
	"New Year’s Day",
	"Federal holiday",
	0x997021u32,
	r#"<path fill="currentColor" d="M12 1.5l2.4 7.7 7.8 2.8-7.8 2.6-2.4 7.9-2.6-7.9L1.7 12l7.7-2.8z"/>"#
);
holiday!(
	MLK,
	"Birthday of Martin Luther King, Jr.",
	"Federal holiday",
	0x7666A0u32,
	r#"<path fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round" d="M12 17v4m-4 0h8M6 10v1a6 6 0 0012 0v-1"/>
<rect fill="currentColor" x="9" y="2" width="6" height="12" rx="3"/>"#
);
holiday!(
	VALENTINE,
	"Valentine’s Day",
	"Cultural holiday",
	0xC44D76u32,
	r#"<path fill="currentColor" d="M12 21S2 15.1 2 8.9a5.3 5.3 0 0110-2.5 5.3 5.3 0 0110 2.5C22 15.1 12 21 12 21z"/>"#
);
holiday!(
	WASHINGTON,
	"Washington’s Birthday",
	"Federal holiday",
	0x697987u32,
	r#"<path fill="currentColor" d="M12 1 8.5 6l-1 13H5v3h14v-3h-2.5L15.5 6z"/>"#
);
holiday!(
	ST_PATRICK,
	"St. Patrick’s Day",
	"Cultural holiday",
	0x3B9862u32,
	r#"<path fill="currentColor" d="M12 4.2a4 4 0 016.2 4.9 4 4 0 014.2 5.5c-.8 2.6-4.3 3.5-8.3 1.7-.5 2.2-1.7 4.5-3.8 6l-1.4-1.8c1.7-1.2 2.7-2.8 3-4.8-4.1 2.4-8.2 1.9-9.8-.4a4 4 0 013.9-6 4 4 0 016-5.1z"/>"#
);
holiday!(
	EASTER,
	"Easter",
	"Religious holiday",
	0x9B6AC4u32,
	r#"<path fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" d="M19.5 14.1c0 4.5-3.1 7.5-7.5 7.5s-7.5-3-7.5-7.5C4.5 9 8.1 2.4 12 2.4s7.5 6.6 7.5 11.7zM5 12l3.5 3 3.5-3 3.5 3 3.5-3"/>"#
);
holiday!(
	MOTHER,
	"Mother’s Day",
	"Cultural holiday",
	0xBA6688u32,
	r#"<path fill="currentColor" d="M12 2a4 4 0 013.9 3.2 4 4 0 014.4 6 4 4 0 01-3.3 6.7h-.9a4 4 0 01-8.2 0H7a4 4 0 01-3.3-6.7 4 4 0 014.4-6A4 4 0 0112 2zm0 6.5a3.5 3.5 0 100 7 3.5 3.5 0 000-7z" fill-rule="evenodd"/>"#
);
holiday!(
	MEMORIAL,
	"Memorial Day",
	"Federal holiday",
	0x82678Fu32,
	r#"<path fill="currentColor" d="M12 2c2 4.6 5 6.6 5 10a5 5 0 01-10 0c0-2 .8-3.4 2.1-4.8.3 1.1.8 1.8 1.3 2.2C11.5 7.2 12 4.8 12 2zm-8 17h16v3H4z"/>"#
);
holiday!(
	JUNETEENTH,
	"Juneteenth National Independence Day",
	"Federal holiday",
	0xB95454u32,
	r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" d="M12 1.8l2.6 2.4 3.5-.4.7 3.4 3.1 1.6-1.4 3.2 1.4 3.2-3.1 1.6-.7 3.4-3.5-.4-2.6 2.4-2.6-2.4-3.5.4-.7-3.4-3.1-1.6 1.4-3.2-1.4-3.2 3.1-1.6.7-3.4 3.5.4z"/>
<path fill="currentColor" d="M12 6.5l1.7 3.5 3.8.5-2.8 2.7.7 3.8-3.4-1.8-3.4 1.8.7-3.8-2.8-2.7 3.8-.5z"/>"#
);
holiday!(
	FATHER,
	"Father’s Day",
	"Cultural holiday",
	0x4A7BA9u32,
	r#"<path fill="currentColor" d="M8.3 2h7.4l1.4 3.2-2.8 3.4 2.5 9.1L12 22l-4.8-4.3 2.5-9.1-2.8-3.4z"/>"#
);
holiday!(
	INDEPENDENCE,
	"Independence Day",
	"Federal holiday",
	0x4D74A6u32,
	r#"<path fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" d="M12 2v5m0 10v5M2 12h5m10 0h5M4.9 4.9l3.6 3.6m7 7 3.6 3.6m0-14.2-3.6 3.6m-7 7-3.6 3.6"/>"#
);
holiday!(
	LABOR,
	"Labor Day",
	"Federal holiday",
	0xAB721Eu32,
	r#"<path fill="currentColor" d="M10 2h4v8h2V4.2a8 8 0 014 6.8v3H4v-3a8 8 0 014-6.8V10h2z"/>
<rect fill="currentColor" x="2" y="15" width="20" height="4" rx="2"/>"#
);
holiday!(
	COLUMBUS,
	"Columbus Day",
	"Federal holiday",
	0x4B8492u32,
	r#"<path fill="currentColor" d="M11 2h2v2h5l-2 2 2 2h-5v7H4l7-9zm4 8 5 5h-5zM2 17h20l-3.8 4H5.8z"/>"#
);
holiday!(
	HALLOWEEN,
	"Halloween",
	"Cultural holiday",
	0xC66B25u32,
	r#"<path fill="currentColor" fill-rule="evenodd" d="M13 3.9c1-2 2.2-2.9 3.7-2.9l.2 2.2c-1 .3-1.5.9-1.9 1.7 4.4-.8 7 2.9 7 7.5 0 4.8-3.2 8.5-7 8.5-1 0-2-.2-3-.7-1 .5-2 .7-3 .7-3.8 0-7-3.7-7-8.5C2 7.8 5 4 9 4c1 0 2 .2 3 .7zm-5.2 5.5-2.4 3.5h4.8zm8.4 0-2.4 3.5h4.8zM7 15c.9 2 2.8 3 5 3s4.1-1 5-3h-3l-.5 1h-3l-.5-1z"/>"#
);
holiday!(
	VETERANS,
	"Veterans Day",
	"Federal holiday",
	0x697CA2u32,
	r#"<path fill="currentColor" d="M5 2h5l3 7h-4zm9 0h5l-4 7h-1l-2-4z"/>
<circle fill="none" stroke="currentColor" stroke-width="2.3" cx="12" cy="15.5" r="5.5"/>
<path fill="currentColor" d="m12 12.3 1 2 2.2.3-1.6 1.5.4 2.2-2-1-2 1 .4-2.2-1.6-1.5 2.2-.3z"/>"#
);
holiday!(
	THANKSGIVING,
	"Thanksgiving Day",
	"Federal holiday",
	0xB8683Eu32,
	r#"<path fill="currentColor" fill-rule="evenodd" d="M12 2c3.2 0 4.8 2.5 4.6 4.5 2.5-1.1 5.6.7 5.6 3.6 0 2.3-1.2 4.4-3.1 5.8a10 10 0 01-14.2 0 7.4 7.4 0 01-3.1-5.8c0-2.9 3.1-4.7 5.6-3.6C7.2 4.5 8.8 2 12 2zm0 7.7a2.4 2.4 0 00-2.4 2.4v1.1a3.8 3.8 0 104.8 0V12a2.4 2.4 0 00-2.4-2.4zm-3 10h2v2.1H9zm4 0h2v2.1h-2z"/>"#
);
holiday!(
	CHRISTMAS,
	"Christmas Day",
	"Federal holiday",
	0x378566u32,
	r#"<path fill="currentColor" d="m12 1.5 5.2 7h-2.5l5.1 6h-3l4.2 5h-7.5v3h-3v-3H3l4.2-5h-3l5.1-6H6.8z"/>"#
);
holiday!(
	NEW_YEARS_EVE,
	"New Year’s Eve",
	"Cultural holiday",
	0xA17932u32,
	r#"<path fill="currentColor" d="M3 2h8v3c0 3.4-1.5 5.4-3 5.8v8.7h2.8V22H3.2v-2.5H6v-8.7C4.5 10.4 3 8.4 3 5zm10 0h8v3c0 3.4-1.5 5.4-3 5.8v8.7h2.8V22h-7.6v-2.5H16v-8.7c-1.5-.4-3-2.4-3-5.8z"/>"#
);
holiday!(
	INAUGURATION,
	"Inauguration Day",
	"Federal holiday · Washington, D.C., area",
	0x75849Au32,
	r#"<path fill="currentColor" d="M11 2h2v3c3.4.5 5.4 3 5.6 6H21v2H3v-2h2.4c.2-3 2.2-5.5 5.6-6zm-6 13h3v4h2.5v-4h3v4H16v-4h3v4h2v3H3v-3h2z"/>"#
);

/// Holidays on their calendar dates. On a shared date, the first holiday
/// supplies the single icon and the tooltip lists every holiday.
pub fn on(date: NaiveDate) -> impl Iterator<Item = &'static Holiday> + Clone {
	use Weekday::{Mon, Sun, Thu};

	let year = date.year();
	let day = date.day();
	let federal = match (date.month(), day, date.weekday()) {
		(1, 1, _) => Some(&NEW_YEAR),
		(1, 15..=21, Mon) if year >= 1986 => Some(&MLK),
		(2, 15..=21, Mon) => Some(&WASHINGTON),
		(5, 25..=31, Mon) => Some(&MEMORIAL),
		(6, 19, _) if year >= 2021 => Some(&JUNETEENTH),
		(7, 4, _) => Some(&INDEPENDENCE),
		(9, 1..=7, Mon) => Some(&LABOR),
		(10, 8..=14, Mon) => Some(&COLUMBUS),
		(11, 11, _) => Some(&VETERANS),
		(11, 22..=28, Thu) => Some(&THANKSGIVING),
		(12, 25, _) => Some(&CHRISTMAS),
		_ => None,
	};
	let other = match (date.month(), day, date.weekday()) {
		(1, 20, weekday) if weekday != Sun && inauguration_year(year) => Some(&INAUGURATION),
		(1, 21, Mon) if inauguration_year(year) => Some(&INAUGURATION),
		(2, 14, _) => Some(&VALENTINE),
		(3, 17, _) => Some(&ST_PATRICK),
		(3 | 4, _, Sun) if easter(year) == Some(date) => Some(&EASTER),
		(5, 8..=14, Sun) => Some(&MOTHER),
		(6, 15..=21, Sun) => Some(&FATHER),
		(10, 31, _) => Some(&HALLOWEEN),
		(12, 31, _) => Some(&NEW_YEARS_EVE),
		_ => None,
	};
	[federal, other].into_iter().flatten()
}

fn inauguration_year(year: i32) -> bool {
	year > 1965 && year % 4 == 1
}

/// Gregorian Easter using Oudin's algorithm as published by the U.S. Naval Observatory.
/// https://aa.usno.navy.mil/faq/easter
fn easter(year: i32) -> Option<NaiveDate> {
	if year < 1583 {
		return None;
	}
	let century = year / 100;
	let lunar_cycle = year % 19;
	let lunar_correction = (century - 17) / 25;
	let epact =
		(century - century / 4 - (century - lunar_correction) / 3 + 19 * lunar_cycle + 15) % 30;
	let epact =
		epact - (epact / 28) * (1 - (epact / 28) * (29 / (epact + 1)) * ((21 - lunar_cycle) / 11));
	let weekday = (year + year / 4 + epact + 2 - century + century / 4) % 7;
	let offset = epact - weekday;
	let month = 3 + (offset + 40) / 44;
	let day = offset + 28 - 31 * (month / 4);

	NaiveDate::from_ymd_opt(year, month as u32, day as u32)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn names(year: i32, month: u32, day: u32) -> Vec<&'static str> {
		on(NaiveDate::from_ymd_opt(year, month, day).unwrap())
			.map(|holiday| holiday.name)
			.collect()
	}

	#[test]
	fn calendar_dates_in_2027() {
		let dates = [
			(1, 1, &NEW_YEAR),
			(1, 18, &MLK),
			(2, 14, &VALENTINE),
			(2, 15, &WASHINGTON),
			(3, 17, &ST_PATRICK),
			(3, 28, &EASTER),
			(5, 9, &MOTHER),
			(5, 31, &MEMORIAL),
			(6, 19, &JUNETEENTH),
			(6, 20, &FATHER),
			(7, 4, &INDEPENDENCE),
			(9, 6, &LABOR),
			(10, 11, &COLUMBUS),
			(10, 31, &HALLOWEEN),
			(11, 11, &VETERANS),
			(11, 25, &THANKSGIVING),
			(12, 25, &CHRISTMAS),
			(12, 31, &NEW_YEARS_EVE),
		];
		for (month, day, holiday) in dates {
			assert_eq!(names(2027, month, day), [holiday.name]);
		}
		for (month, day) in [(6, 18), (7, 5), (12, 24)] {
			assert!(names(2027, month, day).is_empty());
		}
	}

	#[test]
	fn movable_dates_and_shared_days() {
		assert_eq!(names(2026, 4, 5), [EASTER.name]);
		assert!(names(2026, 3, 28).is_empty());
		assert_eq!(names(2025, 1, 20), [MLK.name, INAUGURATION.name]);
		assert_eq!(names(2029, 1, 20), [INAUGURATION.name]);
		assert!(names(2013, 1, 20).is_empty());
		assert_eq!(names(2013, 1, 21), [MLK.name, INAUGURATION.name]);
		assert_eq!(names(2033, 6, 19), [JUNETEENTH.name, FATHER.name]);
	}
}
