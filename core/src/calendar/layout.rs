//! How timed events share a column, the way Google Calendar's day view does.
//!
//! Overlapping events are packed into columns left to right. Each cluster of
//! events that touch each other shares the same column count, so a pair of
//! overlapping meetings each take half the width, matching the web UI. An event
//! then widens into any columns to its right that are free for its whole time.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
	pub start_min: i32,
	pub end_min: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Packed {
	pub column: usize,
	pub columns: usize,
	/// How many columns wide the event is drawn, starting at `column`.
	pub column_span: usize,
}

const WIDEN_MIN_MINUTES: i32 = 30;

/// Assigns columns to timed events.
///
/// `spans` is parallel to the caller's event list; the returned vec is in the
/// same order. Zero-length or inverted spans still get a slot so a malformed
/// event does not vanish from the grid.
pub fn pack(spans: &[Span]) -> Vec<Packed> {
	let n = spans.len();
	if n == 0 {
		return Vec::new();
	}

	let mut order: Vec<usize> = (0..n).collect();
	order.sort_by_key(|&index| (spans[index].start_min, spans[index].end_min));

	let mut column = vec![0usize; n];
	let mut column_end: Vec<i32> = Vec::new();

	for &index in &order {
		let span = normalized(spans[index]);
		let chosen = column_end
			.iter()
			.position(|&end| end <= span.start_min)
			.unwrap_or_else(|| {
				column_end.push(span.start_min);
				column_end.len() - 1
			});

		column[index] = chosen;
		column_end[chosen] = span.end_min;
	}

	// Connected clusters share a column count, so a later non-overlapping
	// event does not force earlier ones to stay skinny.
	let mut columns = vec![1usize; n];
	let mut cluster = Vec::new();
	let mut cluster_end = i32::MIN;

	for &index in &order {
		let span = normalized(spans[index]);
		if cluster.is_empty() || span.start_min < cluster_end {
			cluster.push(index);
			cluster_end = cluster_end.max(span.end_min);
		} else {
			apply_cluster(&cluster, &column, &mut columns);
			cluster.clear();
			cluster.push(index);
			cluster_end = span.end_min;
		}
	}
	apply_cluster(&cluster, &column, &mut columns);

	let mut packed: Vec<_> = (0..n)
		.map(|index| Packed {
			column: column[index],
			columns: columns[index].max(1),
			column_span: 1,
		})
		.collect();
	let normalized_spans: Vec<_> = spans.iter().copied().map(normalized).collect();
	widen_into_free_columns(&normalized_spans, &mut packed);
	packed
}

/// Packs overlaps with lower priorities always to the left of higher ones.
/// Unlike sorting by start time, this also handles a leftmost source starting
/// later than an event it overlaps. Equal-priority events reuse free columns.
/// Each disconnected cluster starts at column zero and gets its own width.
pub fn pack_prioritized(spans: &[Span], priorities: &[usize]) -> Vec<Packed> {
	assert_eq!(spans.len(), priorities.len());
	if priorities.windows(2).all(|pair| pair[0] == pair[1]) {
		return pack(spans);
	}
	let spans: Vec<_> = spans.iter().copied().map(normalized).collect();
	let mut order: Vec<_> = (0..spans.len()).collect();
	order.sort_by_key(|&index| (spans[index].start_min, spans[index].end_min));
	let mut result = vec![
		Packed {
			column: 0,
			columns: 1,
			column_span: 1
		};
		spans.len()
	];
	let mut begin = 0;
	while begin < order.len() {
		let mut end = begin + 1;
		let mut cluster_end = spans[order[begin]].end_min;
		while end < order.len() && spans[order[end]].start_min < cluster_end {
			cluster_end = cluster_end.max(spans[order[end]].end_min);
			end += 1;
		}
		let mut cluster = order[begin..end].to_vec();
		cluster.sort_by_key(|&index| {
			(
				priorities[index],
				spans[index].start_min,
				spans[index].end_min,
			)
		});
		for (position, &index) in cluster.iter().enumerate() {
			let overlaps = |other: usize| {
				spans[other].start_min < spans[index].end_min
					&& spans[index].start_min < spans[other].end_min
			};
			let earlier = &cluster[..position];
			let mut column = earlier
				.iter()
				.copied()
				.filter(|&other| priorities[other] < priorities[index] && overlaps(other))
				.map(|other| result[other].column + 1)
				.max()
				.unwrap_or(0);
			while earlier
				.iter()
				.copied()
				.any(|other| result[other].column == column && overlaps(other))
			{
				column += 1;
			}
			result[index].column = column;
		}
		let columns = cluster
			.iter()
			.map(|&index| result[index].column + 1)
			.max()
			.unwrap_or(1);
		for &index in &cluster {
			result[index].columns = columns;
		}
		begin = end;
	}
	widen_into_free_columns(&spans, &mut result);
	result
}

/// Stretches each event right, up to the nearest column holding an event it
/// overlaps. Left edges stay put, so source order is unaffected. Short events
/// are drawn taller than they last, so they count as lasting at least
/// `WIDEN_MIN_MINUTES` here, which stops a neighbour widening over them.
fn widen_into_free_columns(spans: &[Span], packed: &mut [Packed]) {
	let placed = packed.to_vec();
	let drawn_end = |span: &Span| span.end_min.max(span.start_min + WIDEN_MIN_MINUTES);
	for (index, slot) in packed.iter_mut().enumerate() {
		let limit = spans
			.iter()
			.zip(&placed)
			.filter(|(other, other_slot)| {
				other_slot.column > slot.column
					&& other.start_min < drawn_end(&spans[index])
					&& spans[index].start_min < drawn_end(other)
			})
			.map(|(_, other_slot)| other_slot.column)
			.min()
			.unwrap_or(slot.columns);
		slot.column_span = limit - slot.column;
	}
}

fn apply_cluster(cluster: &[usize], column: &[usize], columns: &mut [usize]) {
	let width = cluster
		.iter()
		.map(|&index| column[index] + 1)
		.max()
		.unwrap_or(1);
	for &index in cluster {
		columns[index] = width;
	}
}

fn normalized(span: Span) -> Span {
	if span.end_min <= span.start_min {
		Span {
			start_min: span.start_min,
			end_min: span.start_min + 15,
		}
	} else {
		span
	}
}

/// Which corners of a placed event meet the edge of another one, directly
/// above or below it. Those corners are drawn square, so back-to-back events
/// read as one continuous strip rather than two pinched-in rounded boxes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Joined {
	pub top_left: bool,
	pub top_right: bool,
	pub bottom_right: bool,
	pub bottom_left: bool,
}

impl Joined {
	/// Each corner's radius: square where it is joined, `radius` elsewhere,
	/// as top left, top right, bottom right, bottom left.
	pub fn radii(self, radius: f32) -> [f32; 4] {
		let corner = |joined: bool| if joined { 0.0 } else { radius };
		[
			corner(self.top_left),
			corner(self.top_right),
			corner(self.bottom_right),
			corner(self.bottom_left),
		]
	}
}

/// Finds the corners where pieces on the grid touch: one ends at the minute
/// the other starts, and the other's columns reach under (or over) that
/// corner. Pieces that overlap, like a trip box drawn over the end of the
/// event before it, are not joined.
/// `spans` and `packed` are parallel, as `pack` takes and returns them.
pub fn joined_corners(spans: &[Span], packed: &[Packed]) -> Vec<Joined> {
	assert_eq!(spans.len(), packed.len());
	// A slot's left and right edges as fractions of the grid, `column /
	// columns`, kept as numerator and denominator so they compare exactly.
	let edges = |slot: &Packed| {
		let columns = slot.columns.max(1);
		(
			(slot.column, columns),
			(slot.column + slot.column_span.max(1), columns),
		)
	};
	let at_or_before = |(a, b): (usize, usize), (c, d): (usize, usize)| a * d <= c * b;
	let before = |(a, b): (usize, usize), (c, d): (usize, usize)| a * d < c * b;
	// Whether `other` covers the point `x`, counting its left edge but not
	// its right one, or its right edge but not its left one.
	let covers_left = |other: &Packed, x| {
		let (left, right) = edges(other);
		at_or_before(left, x) && before(x, right)
	};
	let covers_right = |other: &Packed, x| {
		let (left, right) = edges(other);
		before(left, x) && at_or_before(x, right)
	};

	spans
		.iter()
		.zip(packed)
		.enumerate()
		.map(|(index, (span, slot))| {
			let mut joined = Joined::default();
			if span.end_min <= span.start_min {
				return joined;
			}
			let (left, right) = edges(slot);
			for (other_index, (other, other_slot)) in spans.iter().zip(packed).enumerate() {
				if other_index == index || other.end_min <= other.start_min {
					continue;
				}
				if other.end_min == span.start_min {
					joined.top_left |= covers_left(other_slot, left);
					joined.top_right |= covers_right(other_slot, right);
				}
				if other.start_min == span.end_min {
					joined.bottom_left |= covers_left(other_slot, left);
					joined.bottom_right |= covers_right(other_slot, right);
				}
			}
			joined
		})
		.collect()
}

/// How many minutes a trip's box covers on a grid where a minute is
/// `minute_height` pixels tall. That is its time, unless the box is drawn
/// taller than that so its corners show (or, with no time yet, so its words
/// do). Joining by what is drawn means a short trip's box that runs over the
/// event before it isn't squared against it, as the grid's gestures see it.
pub fn drawn_trip_minutes(minutes: u32, minute_height: f32) -> u32 {
	use crate::theme::{TRAVEL_LABEL_HEIGHT, TRAVEL_MIN_HEIGHT};
	let shortest = if minutes == 0 {
		TRAVEL_LABEL_HEIGHT
	} else {
		TRAVEL_MIN_HEIGHT
	};
	// Allow for rounding, so a box exactly a whole number of minutes tall
	// isn't counted a minute longer.
	let drawn = (shortest / minute_height.max(f32::EPSILON) - 1e-3).ceil();
	minutes.max(drawn.max(0.0) as u32)
}

/// The minutes a trip's box covers: ending at its anchor, or starting there
/// when it hangs below. A trip with no time yet is still drawn, so it counts
/// as lasting a minute.
pub fn travel_span(anchor_min: i32, minutes: u32, below: bool) -> Span {
	let minutes = minutes.max(1) as i32;
	if below {
		Span {
			start_min: anchor_min,
			end_min: anchor_min + minutes,
		}
	} else {
		Span {
			start_min: anchor_min - minutes,
			end_min: anchor_min,
		}
	}
}

/// Minutes from midnight, clamped to a single day so the grid never draws
/// off either end.
pub fn clamp_day(start_min: i32, end_min: i32) -> Option<(i32, i32)> {
	let start = start_min.clamp(0, 24 * 60);
	let end = end_min.clamp(0, 24 * 60);

	if end <= 0 || start >= 24 * 60 || end <= start {
		None
	} else {
		Some((start, end))
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn non_overlapping_events_share_the_full_width() {
		let packed = pack(&[
			Span {
				start_min: 9 * 60,
				end_min: 10 * 60,
			},
			Span {
				start_min: 11 * 60,
				end_min: 12 * 60,
			},
		]);

		assert_eq!(
			packed,
			vec![
				Packed {
					column: 0,
					columns: 1,
					column_span: 1
				},
				Packed {
					column: 0,
					columns: 1,
					column_span: 1
				},
			]
		);
	}

	#[test]
	fn overlapping_events_split_the_row() {
		let packed = pack(&[
			Span {
				start_min: 9 * 60,
				end_min: 11 * 60,
			},
			Span {
				start_min: 10 * 60,
				end_min: 12 * 60,
			},
		]);

		assert_eq!(packed[0].columns, 2);
		assert_eq!(packed[1].columns, 2);
		assert_ne!(packed[0].column, packed[1].column);
	}

	#[test]
	fn a_cluster_does_not_widen_a_later_unrelated_event() {
		let packed = pack(&[
			Span {
				start_min: 9 * 60,
				end_min: 10 * 60,
			},
			Span {
				start_min: 9 * 60 + 30,
				end_min: 10 * 60 + 30,
			},
			Span {
				start_min: 14 * 60,
				end_min: 15 * 60,
			},
		]);

		assert_eq!(packed[0].columns, 2);
		assert_eq!(packed[1].columns, 2);
		assert_eq!(packed[2].columns, 1);
		assert_eq!(packed[2].column, 0);
	}

	#[test]
	fn inverted_spans_still_occupy_a_slot() {
		let packed = pack(&[Span {
			start_min: 60,
			end_min: 60,
		}]);

		assert_eq!(packed[0].columns, 1);
	}

	#[test]
	fn source_priority_beats_start_time_and_unrelated_events_stay_full_width() {
		let spans = [
			Span {
				start_min: 60,
				end_min: 180,
			},
			Span {
				start_min: 90,
				end_min: 150,
			},
			Span {
				start_min: 300,
				end_min: 360,
			},
		];
		let packed = pack_prioritized(&spans, &[2, 0, 1]);
		assert_eq!(
			packed[1],
			Packed {
				column: 0,
				columns: 2,
				column_span: 1
			}
		);
		assert_eq!(
			packed[0],
			Packed {
				column: 1,
				columns: 2,
				column_span: 1
			}
		);
		assert_eq!(
			packed[2],
			Packed {
				column: 0,
				columns: 1,
				column_span: 1
			}
		);
		let reversed = pack_prioritized(&spans, &[0, 2, 1]);
		assert_eq!(reversed[0].column, 0);
		assert_eq!(reversed[1].column, 1);
	}

	#[test]
	fn later_sources_stay_right_of_every_overlapping_track_in_a_source() {
		let spans = [
			Span {
				start_min: 0,
				end_min: 60,
			},
			Span {
				start_min: 30,
				end_min: 120,
			},
			Span {
				start_min: 60,
				end_min: 90,
			},
		];
		let packed = pack_prioritized(&spans, &[0, 0, 1]);
		assert_eq!(packed[0].column, 0);
		assert_eq!(packed[1].column, 1);
		// Column zero is now free, but using it would put this source on the left.
		assert_eq!(packed[2].column, 2);
	}

	#[test]
	fn prioritized_packing_keeps_all_overlaps_separate_and_in_source_order() {
		let spans: Vec<_> = (0..80)
			.map(|i| Span {
				start_min: (i * 37) % 300,
				end_min: (i * 37) % 300 + (i * 19) % 90 + 1,
			})
			.collect();
		let priorities: Vec<_> = (0..80).map(|i| i % 4).collect();
		let packed = pack_prioritized(&spans, &priorities);
		for i in 0..spans.len() {
			assert!(packed[i].column < packed[i].columns);
			for j in 0..spans.len() {
				if i == j
					|| spans[i].start_min >= spans[j].end_min
					|| spans[j].start_min >= spans[i].end_min
				{
					continue;
				}
				assert_ne!(packed[i].column, packed[j].column);
				assert_eq!(packed[i].columns, packed[j].columns);
				// Widened events must never be drawn over an overlapping one.
				let (left, right) = if packed[i].column < packed[j].column {
					(packed[i], packed[j])
				} else {
					(packed[j], packed[i])
				};
				assert!(left.column + left.column_span <= right.column);
				if priorities[i] < priorities[j] {
					assert!(packed[i].column < packed[j].column);
				}
			}
		}
	}

	fn span(start_min: i32, end_min: i32) -> Span {
		Span { start_min, end_min }
	}

	#[test]
	fn a_long_event_widens_up_to_the_first_overlapping_column() {
		let spans = [
			span(0, 105),   // Long event, clear of the short trio below it.
			span(118, 120), // The trio fills columns zero to two.
			span(118, 120),
			span(118, 120),
			span(90, 120),  // Overlaps the long event and the trio: column three.
			span(90, 400),  // Overlaps everything from a later source: column four.
			span(120, 150), // Back in column zero once the trio has ended.
		];
		let packed = pack_prioritized(&spans, &[0, 0, 0, 0, 1, 2, 1]);
		assert!(packed.iter().all(|slot| slot.columns == 5));
		let placed: Vec<_> = packed
			.iter()
			.map(|slot| (slot.column, slot.column_span))
			.collect();
		assert_eq!(
			placed,
			[
				(0, 3),
				(0, 1),
				(1, 1),
				(2, 1),
				(3, 1),
				(4, 1),
				// Column one looks free, but the short event there is drawn
				// taller than it lasts.
				(0, 1),
			]
		);
	}

	#[test]
	fn same_source_events_widen_too() {
		let packed = pack(&[
			span(0, 30),
			span(0, 30),
			span(0, 100),
			span(40, 60), // Back in column zero, with column one free beside it.
		]);
		assert_eq!((packed[3].column, packed[3].column_span), (0, 2));
		assert_eq!((packed[2].column, packed[2].column_span), (2, 1));
	}

	#[test]
	fn back_to_back_events_join_where_they_touch() {
		let spans = [
			span(9 * 60, 10 * 60),
			span(10 * 60, 11 * 60),
			span(12 * 60, 13 * 60),
		];
		let joined = joined_corners(&spans, &pack(&spans));
		let all = Joined {
			top_left: true,
			top_right: true,
			bottom_right: true,
			bottom_left: true,
		};
		assert_eq!(
			joined,
			[
				Joined {
					top_left: false,
					top_right: false,
					..all
				},
				Joined {
					bottom_left: false,
					bottom_right: false,
					..all
				},
				// A gap keeps it apart.
				Joined::default(),
			]
		);
	}

	#[test]
	fn only_the_corners_a_neighbour_reaches_are_joined() {
		// A full-width event over two side by side, and a third under the
		// right one alone.
		let spans = [span(0, 60), span(60, 120), span(60, 120), span(120, 180)];
		let packed = [
			Packed {
				column: 0,
				columns: 1,
				column_span: 1,
			},
			Packed {
				column: 0,
				columns: 2,
				column_span: 1,
			},
			Packed {
				column: 1,
				columns: 2,
				column_span: 1,
			},
			Packed {
				column: 0,
				columns: 1,
				column_span: 1,
			},
		];
		let joined = joined_corners(&spans, &packed);
		// Both its bottom corners have a neighbour under them.
		assert!(joined[0].bottom_left && joined[0].bottom_right);
		// Each half is joined across its whole top and bottom.
		for half in &joined[1..3] {
			assert!(half.top_left && half.top_right);
			assert!(half.bottom_left && half.bottom_right);
		}
		assert!(joined[3].top_left && joined[3].top_right);

		// A narrow event under the middle of a wide one reaches neither of
		// its corners.
		let spans = [span(0, 60), span(60, 120)];
		let packed = [
			Packed {
				column: 0,
				columns: 3,
				column_span: 3,
			},
			Packed {
				column: 1,
				columns: 3,
				column_span: 1,
			},
		];
		let joined = joined_corners(&spans, &packed);
		assert_eq!(joined[0], Joined::default());
		assert!(joined[1].top_left && joined[1].top_right);
	}

	#[test]
	fn a_trip_joins_only_the_events_it_touches() {
		let full = Packed {
			column: 0,
			columns: 1,
			column_span: 1,
		};
		let both = |joined: &Joined, top: bool, bottom: bool| {
			joined.top_left == top
				&& joined.top_right == top
				&& joined.bottom_left == bottom
				&& joined.bottom_right == bottom
		};
		// 8:30 to 9:45, then a 16 minute walk to a 10:00 start. The walk
		// runs a minute into the first event, so only the second joins it.
		let spans = [span(510, 585), span(600, 710), travel_span(600, 16, false)];
		let joined = joined_corners(&spans, &[full; 3]);
		assert!(both(&joined[0], false, false));
		assert!(both(&joined[1], true, false));
		assert!(both(&joined[2], false, true));

		// A walk that exactly fills the gap joins both.
		let spans = [span(510, 584), span(600, 710), travel_span(600, 16, false)];
		let joined = joined_corners(&spans, &[full; 3]);
		assert!(both(&joined[0], false, true));
		assert!(both(&joined[2], true, true));

		// The trip home hangs below the event it follows.
		let spans = [span(1020, 1080), travel_span(1080, 20, true)];
		let joined = joined_corners(&spans, &[full; 2]);
		assert!(both(&joined[0], false, true));
		assert!(both(&joined[1], true, false));
	}

	#[test]
	fn a_trip_covers_the_minutes_its_box_is_drawn_over() {
		use crate::theme::{TRAVEL_LABEL_HEIGHT, TRAVEL_MIN_HEIGHT};
		// A pixel a minute: a two minute walk is drawn as tall as the
		// shortest box, and a long one as long as it takes.
		assert_eq!(drawn_trip_minutes(2, 1.0), TRAVEL_MIN_HEIGHT as u32);
		assert_eq!(drawn_trip_minutes(30, 1.0), 30);
		assert_eq!(drawn_trip_minutes(0, 1.0), TRAVEL_LABEL_HEIGHT as u32);
		// Zoomed in, the walk has room of its own.
		assert_eq!(drawn_trip_minutes(2, 4.0), 2);

		// So a two minute walk that runs over the end of the event before
		// it isn't joined to it, though its time alone would just touch it.
		let full = Packed {
			column: 0,
			columns: 1,
			column_span: 1,
		};
		let spans = [
			span(540, 598),
			span(600, 660),
			travel_span(600, drawn_trip_minutes(2, 1.0), false),
		];
		let joined = joined_corners(&spans, &[full; 3]);
		assert!(!joined[0].bottom_left && !joined[2].top_left);
		assert!(joined[1].top_left && joined[2].bottom_left);
	}

	#[test]
	fn joined_corners_are_square() {
		let joined = Joined {
			top_left: true,
			bottom_right: true,
			..Joined::default()
		};
		assert_eq!(joined.radii(6.0), [0.0, 6.0, 0.0, 6.0]);
	}

	#[test]
	fn events_outside_the_day_are_dropped() {
		assert_eq!(clamp_day(-60, -10), None);
		assert_eq!(clamp_day(24 * 60, 25 * 60), None);
		assert_eq!(clamp_day(-30, 30), Some((0, 30)));
		assert_eq!(clamp_day(23 * 60, 25 * 60), Some((23 * 60, 24 * 60)));
	}
}
