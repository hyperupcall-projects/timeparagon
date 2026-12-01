//! The small icons in the bottom-left corner of a calendar block that say
//! what else it holds: a page for connected notes, then a pin for a location.
//!
//! Every place that draws blocks (the desktop grid, the dock, the phone's
//! grids and its home-screen widget) draws them from the paths here, so they
//! look the same everywhere. Each is outlined on a 24-unit grid with round,
//! 2-unit strokes, and written as SVG path data using only absolute `M`, `L`,
//! `Q`, `C` and `Z`, so that every renderer can read it with [`steps`].

/// The side of one icon, in logical pixels.
pub const SIZE: f32 = 12.0;
/// The side of one icon where text is smaller too.
pub const SIZE_COMPACT: f32 = 11.0;
/// The space between two icons side by side.
pub const GAP: f32 = 3.0;
/// The space between the icons and the bottom of the block.
pub const BOTTOM: f32 = 4.0;
/// The least space kept between a block's text and the icons below it.
pub const CLEARANCE: f32 = 1.0;
/// The units the paths are drawn in, across one icon.
pub const GRID: f32 = 24.0;
/// The width of an icon's strokes, in grid units.
pub const STROKE: f32 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
	/// Notes are connected to it.
	Note,
	/// It has a location.
	Location,
}

impl Mark {
	/// What the icon is called where it is written down, as for the widget.
	pub fn name(self) -> &'static str {
		match self {
			Self::Note => "note",
			Self::Location => "location",
		}
	}

	/// The icon's outline, as SVG path data on the 24-unit grid.
	pub fn path(self) -> &'static str {
		match self {
			// A page with its top-right corner folded over, and two lines of
			// writing.
			Self::Note => concat!(
				"M14.5 2.5 L6.5 2.5 Q4.5 2.5 4.5 4.5 L4.5 19.5 Q4.5 21.5 6.5 21.5 ",
				"L17.5 21.5 Q19.5 21.5 19.5 19.5 L19.5 7.5 Z ",
				"M14.5 2.5 L14.5 7.5 L19.5 7.5 ",
				"M8.5 12.5 L15.5 12.5 M8.5 16.5 L13 16.5",
			),
			// A map pin: a round head narrowing to a point, with a hole. The
			// curves are quarter circles' cubic approximations.
			Self::Location => concat!(
				"M12 21.5 C8 17.5 4.5 13.5 4.5 9.5 C4.5 5.358 7.858 2 12 2 ",
				"C16.142 2 19.5 5.358 19.5 9.5 C19.5 13.5 16 17.5 12 21.5 Z ",
				"M14.5 9.5 C14.5 10.881 13.381 12 12 12 C10.619 12 9.5 10.881 9.5 9.5 ",
				"C9.5 8.119 10.619 7 12 7 C13.381 7 14.5 8.119 14.5 9.5 Z",
			),
		}
	}
}

/// The icons a block shows, in the order they are drawn from its corner.
pub fn marks(note: bool, location: bool) -> impl Iterator<Item = Mark> {
	[(note, Mark::Note), (location, Mark::Location)]
		.into_iter()
		.filter_map(|(shown, mark)| shown.then_some(mark))
}

/// One step along an icon's outline, in grid units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
	Move(f32, f32),
	Line(f32, f32),
	/// A quadratic curve: its control point, then where it ends.
	Quad([f32; 2], [f32; 2]),
	/// A cubic curve: its two control points, then where it ends.
	Cubic([f32; 2], [f32; 2], [f32; 2]),
	Close,
}

/// Reads path data written with absolute `M`, `L`, `Q`, `C` and `Z`.
/// Anything else is skipped, which the paths here never need.
pub fn steps(path: &str) -> Vec<Step> {
	let mut steps = Vec::new();
	let mut tokens = path.split_whitespace().peekable();
	let mut numbers = Vec::new();
	while let Some(token) = tokens.next() {
		let (command, first) = token.split_at(1);
		numbers.clear();
		numbers.extend(first.parse::<f32>().ok());
		while let Some(number) = tokens.peek().and_then(|next| next.parse::<f32>().ok()) {
			numbers.push(number);
			tokens.next();
		}
		let n = &numbers;
		match (command, n.len()) {
			("M", 2) => steps.push(Step::Move(n[0], n[1])),
			("L", 2) => steps.push(Step::Line(n[0], n[1])),
			("Q", 4) => steps.push(Step::Quad([n[0], n[1]], [n[2], n[3]])),
			("C", 6) => steps.push(Step::Cubic([n[0], n[1]], [n[2], n[3]], [n[4], n[5]])),
			("Z", 0) => steps.push(Step::Close),
			_ => {}
		}
	}
	steps
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn every_path_reads_back_in_full_and_stays_on_the_grid() {
		for mark in [Mark::Note, Mark::Location] {
			let path = mark.path();
			let steps = steps(path);
			let commands = path.chars().filter(char::is_ascii_alphabetic).count();
			assert_eq!(steps.len(), commands, "{mark:?}");
			let inside = |x: f32, y: f32| (0.0..=GRID).contains(&x) && (0.0..=GRID).contains(&y);
			for step in steps {
				let points: Vec<[f32; 2]> = match step {
					Step::Move(x, y) | Step::Line(x, y) => vec![[x, y]],
					Step::Quad(a, b) => vec![a, b],
					Step::Cubic(a, b, c) => vec![a, b, c],
					Step::Close => Vec::new(),
				};
				assert!(points.iter().all(|[x, y]| inside(*x, *y)), "{mark:?}");
			}
		}
	}

	#[test]
	fn a_note_comes_before_a_location() {
		assert_eq!(
			marks(true, true).collect::<Vec<_>>(),
			[Mark::Note, Mark::Location]
		);
		assert_eq!(marks(false, true).collect::<Vec<_>>(), [Mark::Location]);
		assert_eq!(marks(false, false).count(), 0);
	}
}
