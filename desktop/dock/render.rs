//! Software rendering for the dock: an opaque strip down one edge, and a hover
//! card drawn beside it into the same transparent surface.
//!
//! Everything is laid out in logical pixels and multiplied by the output scale
//! only when it touches the pixmap, so the pointer maths never needs to know
//! about HiDPI.
//!
//! The pixmap is painted in blue-green-red byte order, which is what a
//! `wl_shm` ARGB8888 buffer holds on little-endian machines, so a frame goes
//! to the compositor as a plain copy. tiny-skia treats the channels alike, so
//! the only places that care are where a colour enters: [`paint_for`] and
//! [`text_color`] swap red and blue on the way in.

use std::sync::mpsc;

use cosmic_text::{
	Attrs, Buffer, Color as TextColor, Family, FontSystem, Metrics, Shaping, SwashCache, Weight,
};
use iced::Color;
use tiny_skia::{
	FillRule, FilterQuality, Mask, Paint, PathBuilder, Pattern, Pixmap, Rect, SpreadMode, Stroke,
	Transform,
};

use super::config::DockConfig;
use super::model::{CLICK_HINT, Card, DAY_MINUTES, DayWindow, Join, Overlap, Segment};
use crate::config::DockSide;

/// Shortest a segment is ever drawn, so a five-minute task is still hoverable.
const MIN_SEGMENT_HEIGHT: f32 = 3.0;
/// Space between each button and the day, which holds a rule a pixel in from
/// either side.
const BUTTON_GAP: f32 = 2.0 + DIVIDER;
/// Thickness of the rule between each button and the day.
const DIVIDER: f32 = 1.0;
/// Thickness of the red "now" line.
const NOW_HEIGHT: f32 = 2.0;
/// Past events fade to this opacity.
const PAST_ALPHA: f32 = 0.5;
const CARD_PADDING: f32 = 10.0;
const CARD_RADIUS: f32 = 8.0;
const TITLE_SIZE: f32 = 14.0;
const BODY_SIZE: f32 = 12.0;
const LINE_SPACING: f32 = 1.3;
const BLOCK_GAP: f32 = 4.0;
/// Height of the button on a clicked card that joins its call.
const JOIN_HEIGHT: f32 = 28.0;
/// The blocks a card starts with, its title and its time, which a join button
/// goes under.
const HEADING_BLOCKS: usize = 2;
/// Hour lines are a faint gray.
const HOUR_GRAY: Color = Color {
	r: 0.6,
	g: 0.6,
	b: 0.6,
	a: 0.55,
};
const HOUR_LINE_HEIGHT: f32 = 1.0;
/// Height of each row in a card's list of overlapping events.
const ROW_HEIGHT: f32 = 22.0;
/// Width of the colour dot that starts a row or a tab.
const DOT: f32 = 8.0;
/// Roughly how wide one character is at the body size, used to keep a long
/// title on a single row.
const CHAR_WIDTH: f32 = 7.0;
/// Corner radius of a segment on the strip.
const SEGMENT_RADIUS: f32 = 2.0;
/// The hair of background left between back-to-back segments.
const SEGMENT_INSET: f32 = 0.5;
/// How wide each colour's stripe is where segments overlap, as a share of the
/// strip's thickness, and the range it is kept to.
const STRIPE_SHARE: f32 = 0.5;
const MIN_STRIPE: f32 = 3.0;
const MAX_STRIPE: f32 = 8.0;
/// How much darker each repeat of a colour is drawn in an overlap, so two
/// events from the same calendar still read as two stripes.
const REPEAT_SHADE: f32 = 0.28;
/// Height of the row of tabs, or the dropdown, on a card over an overlap.
const TAB_HEIGHT: f32 = 24.0;
const TAB_GAP: f32 = 4.0;
const TAB_RADIUS: f32 = 5.0;
/// Up to this many overlapping events get a tab each; more get a dropdown.
pub const MAX_TABS: usize = 3;

/// The theme colors the dock paints with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
	/// The day view's background, which also fills the gaps in the strip.
	pub background: Color,
	pub card: Color,
	pub border: Color,
	pub text: Color,
	pub muted: Color,
	pub now: Color,
	pub accent: Color,
}

impl Palette {
	pub fn from_theme(theme: &iced::Theme) -> Self {
		let palette = theme.extended_palette();
		let text = palette.background.base.text;

		Self {
			background: palette.background.base.color,
			card: palette.background.weakest.color,
			border: palette.background.strong.color,
			text,
			muted: Color { a: 0.7, ..text },
			now: palette.danger.base.color,
			accent: palette.primary.base.color,
		}
	}
}

/// Where everything sits on the surface, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
	pub width: f32,
	pub height: f32,
	pub side: DockSide,
	/// The strip's outer rectangle, including its borders.
	pub strip_x: f32,
	pub strip_y: f32,
	pub strip_width: f32,
	pub strip_height: f32,
	/// The part of the strip inside the borders, where events are drawn.
	pub content_x: f32,
	pub content_y: f32,
	pub content_width: f32,
	pub content_height: f32,
	/// Thickness of the strip across its short axis.
	pub thickness: f32,
	/// Space between the strip and the hover card.
	pub gap: f32,
	/// Size of the hover card along its fixed axis: its width beside a
	/// vertical edge, its height beside a horizontal one.
	pub card_size: f32,
	pub border_radius: f32,
	pub border_width: f32,
	pub border_color: Color,
	pub scale: f32,
	/// The stretch of the day laid out between the two buttons.
	pub window: DayWindow,
}

impl Layout {
	pub fn new(config: &DockConfig, width: u32, height: u32, scale: u32) -> Self {
		let width = width as f32;
		let height = height as f32;
		let thickness = config.width as f32;
		let gap = config.popup_gap as f32;

		let (strip_x, strip_y, strip_width, strip_height) = match config.side {
			DockSide::Left => (0.0, 0.0, thickness, height),
			DockSide::Right => (width - thickness, 0.0, thickness, height),
			DockSide::Top => (0.0, 0.0, width, thickness),
			DockSide::Bottom => (0.0, height - thickness, width, thickness),
		};

		// Keep at least one pixel of event area, however thick the border
		// is for the chosen strip width.
		let inset = config.border_inset();
		let border_width = inset;

		let content_x = strip_x + inset;
		let content_y = strip_y + inset;
		let content_width = (strip_width - 2.0 * inset).max(0.0);
		let content_height = (strip_height - 2.0 * inset).max(0.0);

		Self {
			width,
			height,
			side: config.side,
			strip_x,
			strip_y,
			strip_width,
			strip_height,
			content_x,
			content_y,
			content_width,
			content_height,
			thickness,
			gap,
			card_size: config.popup_width as f32,
			border_radius: config.border_radius.min(thickness / 2.0),
			border_width,
			border_color: config.border_color.0,
			scale: scale.max(1) as f32,
			window: DayWindow::WHOLE_DAY,
		}
	}

	/// The same layout, showing only `window` of the day along the strip.
	pub fn with_window(self, window: DayWindow) -> Self {
		Self { window, ..self }
	}

	/// The strip on its own, with its top left corner at the origin: what is
	/// drawn into the strip's layer.
	fn strip_only(self) -> Self {
		Self {
			width: self.strip_width,
			height: self.strip_height,
			strip_x: 0.0,
			strip_y: 0.0,
			content_x: self.content_x - self.strip_x,
			content_y: self.content_y - self.strip_y,
			..self
		}
	}

	/// Whether any of `segment` falls inside the window, and so is drawn.
	pub fn shows(&self, segment: &Segment) -> bool {
		self.window
			.overlaps(segment.start_min as f32, segment.end_min as f32)
	}

	fn vertical(&self) -> bool {
		self.side.is_vertical()
	}

	/// The square back button's side, which is the usable strip thickness.
	fn button_size(&self) -> f32 {
		if self.vertical() {
			self.content_width
		} else {
			self.content_height
		}
	}

	/// Length of the band at the start of the day that holds the back button.
	fn header(&self) -> f32 {
		self.button_size() + BUTTON_GAP
	}

	/// The length of the strip the day is laid out across.
	fn day_length(&self) -> f32 {
		if self.vertical() {
			self.content_height
		} else {
			self.content_width
		}
	}

	fn axis_start(&self) -> f32 {
		if self.vertical() {
			self.content_y
		} else {
			self.content_x
		}
	}

	/// The length of the band between the two buttons, where the window of
	/// the day is laid out.
	fn span(&self) -> f32 {
		(self.day_length() - 2.0 * self.header()).max(1.0)
	}

	/// The distance along the strip at which a minute is drawn.
	pub fn along_of(&self, minute: f32) -> f32 {
		let start = self.axis_start();
		let into = (minute - self.window.start_min) / self.window.length();
		start + self.header() + into * self.span()
	}

	/// The back button: a square at the start of the strip.
	pub fn button_rect(&self) -> (f32, f32, f32, f32) {
		let size = self.button_size();
		if self.vertical() {
			(self.content_x, self.content_y, self.content_width, size)
		} else {
			(self.content_x, self.content_y, size, self.content_height)
		}
	}

	/// The task button at the opposite end of the strip.
	pub fn add_rect(&self) -> (f32, f32, f32, f32) {
		let size = self.button_size();
		if self.vertical() {
			(
				self.content_x,
				self.content_y + self.content_height - size,
				size,
				size,
			)
		} else {
			(
				self.content_x + self.content_width - size,
				self.content_y,
				size,
				size,
			)
		}
	}

	pub fn hit_add(&self, x: f64, y: f64) -> bool {
		{
			let (ax, ay, w, h) = self.add_rect();
			x >= ax as f64 && x < (ax + w) as f64 && y >= ay as f64 && y < (ay + h) as f64
		}
	}

	pub fn hit_button(&self, x: f64, y: f64) -> bool {
		let (left, top, width, height) = self.button_rect();
		let (x, y) = (x as f32, y as f32);
		x >= left && x < left + width && y >= top && y < top + height
	}

	/// The logical rectangle (x, y, width, height) of a segment.
	/// A segment running past either end of the window is cut off there.
	pub fn segment_rect(&self, segment: &Segment) -> (f32, f32, f32, f32) {
		self.span_rect(segment.start_min, segment.end_min)
	}

	/// The logical rectangle of an overlap, cut off like a segment's.
	pub fn overlap_rect(&self, overlap: &Overlap) -> (f32, f32, f32, f32) {
		self.span_rect(overlap.start_min, overlap.end_min)
	}

	fn span_rect(&self, start_min: i32, end_min: i32) -> (f32, f32, f32, f32) {
		let window = self.window;
		let start = self.along_of((start_min as f32).max(window.start_min));
		let end = self.along_of((end_min as f32).min(window.end_min));
		let length = (end - start).max(MIN_SEGMENT_HEIGHT);
		if self.vertical() {
			(self.content_x, start, self.content_width, length)
		} else {
			(start, self.content_y, length, self.content_height)
		}
	}

	/// Where a rectangle on the strip starts along it.
	fn start_of(&self, (x, y, _, _): (f32, f32, f32, f32)) -> f32 {
		if self.vertical() { y } else { x }
	}

	/// `rect` trimmed by `start` and `end` along the strip.
	fn trimmed(
		&self,
		(x, y, w, h): (f32, f32, f32, f32),
		start: f32,
		end: f32,
	) -> (f32, f32, f32, f32) {
		if self.vertical() {
			(x, y + start, w, h - start - end)
		} else {
			(x + start, y, w - start - end, h)
		}
	}

	/// Corner radii, clockwise from the top left, for a rectangle on the
	/// strip rounded by `start` at its start and `end` at its end.
	fn end_radii(&self, start: f32, end: f32) -> [f32; 4] {
		if self.vertical() {
			[start, start, end, end]
		} else {
			[start, end, end, start]
		}
	}

	/// Stripe width for overlaps on this strip.
	fn stripe(&self) -> f32 {
		let thickness = if self.vertical() {
			self.content_width
		} else {
			self.content_height
		};
		(thickness * STRIPE_SHARE).clamp(MIN_STRIPE, MAX_STRIPE)
	}

	/// Whether a pointer position is anywhere on the strip.
	pub fn on_strip(&self, x: f64, y: f64) -> bool {
		let (left, top, width, height) = self.strip_rect();
		let (x, y) = (x as f32, y as f32);
		x >= left && x < left + width && y >= top && y < top + height
	}

	/// How many minutes of the window one logical pixel along the strip holds.
	pub fn minutes_per_pixel(&self) -> f32 {
		self.window.length() / self.span()
	}

	/// The logical strip rectangle, which is also the surface's input region.
	pub fn strip_rect(&self) -> (f32, f32, f32, f32) {
		(
			self.strip_x,
			self.strip_y,
			self.strip_width,
			self.strip_height,
		)
	}

	/// Where the hover card sits when it describes something at `anchor`
	/// along the strip. `height` is the card's wanted height; it is clamped to
	/// the room the surface has for it.
	pub fn card_rect(&self, anchor: f32, height: f32) -> (f32, f32, f32, f32) {
		let width = self.card_size.min(self.width).max(0.0);
		let height = height.min(self.card_room()).max(0.0);

		if self.vertical() {
			let x = match self.side {
				DockSide::Left => self.strip_x + self.strip_width + self.gap,
				_ => self.strip_x - self.gap - width,
			};
			let y = anchor.min(self.height - height).max(0.0);
			(x, y, width, height)
		} else {
			let x = anchor.min(self.width - width).max(0.0);
			let y = match self.side {
				DockSide::Top => self.strip_y + self.strip_height + self.gap,
				_ => self.strip_y - self.gap - height,
			};
			let y = y.min(self.height - height).max(0.0);
			(x, y, width, height)
		}
	}

	/// The part of the surface beside the strip, where cards go, in pixels.
	fn beside_strip(&self) -> PixelRect {
		let (width, height) = self.pixel_size();
		let (width, height) = (width as i32, height as i32);
		let strip = PixelRect::from_logical(self, self.strip_rect(), 0.0);
		let (x, y, w, h) = match self.side {
			DockSide::Left => {
				let x = strip.x + strip.width;
				(x, 0, width - x, height)
			}
			DockSide::Right => (0, 0, strip.x, height),
			DockSide::Top => {
				let y = strip.y + strip.height;
				(0, y, width, height - y)
			}
			DockSide::Bottom => (0, 0, width, strip.y),
		};
		PixelRect {
			x,
			y,
			width: w.max(0),
			height: h.max(0),
		}
	}

	/// How tall a hover card may be on this surface.
	fn card_room(&self) -> f32 {
		if self.vertical() {
			self.height
		} else if self.side == DockSide::Top {
			(self.height - self.strip_height - self.gap).max(0.0)
		} else {
			(self.strip_y - self.gap).max(0.0)
		}
	}

	/// The segment under a pointer position, the topmost when several overlap.
	pub fn hit(&self, segments: &[Segment], x: f64, y: f64) -> Option<usize> {
		let (x, y) = (x as f32, y as f32);
		if x < self.content_x
			|| x >= self.content_x + self.content_width
			|| y < self.content_y
			|| y >= self.content_y + self.content_height
		{
			return None;
		}

		let along = if self.vertical() {
			y - self.content_y
		} else {
			x - self.content_x
		};
		if along < self.header() || along >= self.day_length() - self.header() {
			return None;
		}

		segments.iter().rposition(|segment| {
			if !self.shows(segment) {
				return false;
			}
			let (left, top, width, height) = self.segment_rect(segment);
			x >= left && x < left + width && y >= top && y < top + height
		})
	}

	/// The overlap under a pointer position, if it is over one.
	pub fn hit_overlap(&self, overlaps: &[Overlap], x: f64, y: f64) -> Option<usize> {
		let minute = self.minute_at(x, y)?;
		overlaps.iter().position(|overlap| overlap.contains(minute))
	}

	/// The minute into the day at a pointer position, if it is over the
	/// strip's day band rather than a button.
	pub fn minute_at(&self, x: f64, y: f64) -> Option<f32> {
		let (x, y) = (x as f32, y as f32);
		if x < self.content_x
			|| x >= self.content_x + self.content_width
			|| y < self.content_y
			|| y >= self.content_y + self.content_height
		{
			return None;
		}

		let along = if self.vertical() {
			y - self.content_y
		} else {
			x - self.content_x
		};
		let header = self.header();
		let span = self.span();
		if along < header || along >= header + span {
			return None;
		}
		Some(self.window.start_min + (along - header) / span * self.window.length())
	}

	fn physical(&self, value: f32) -> f32 {
		value * self.scale
	}

	pub fn pixel_size(&self) -> (u32, u32) {
		(
			self.physical(self.width).round().max(1.0) as u32,
			self.physical(self.height).round().max(1.0) as u32,
		)
	}
}

/// Something on a pinned card that takes clicks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
	/// The button that joins the event's call.
	Join,
	/// The tab of the overlapping event at this place, front to back.
	Tab(usize),
	/// The button that opens the list of overlapping events.
	Dropdown,
	/// The overlapping event at this place in that open list.
	Choice(usize),
}

/// A control, and where on the surface the last frame drew it.
pub type Placed = (Control, (f32, f32, f32, f32));

/// What to paint this frame.
pub struct Scene<'a> {
	pub segments: &'a [Segment],
	/// Where segments overlap, which is painted in stripes.
	pub overlaps: &'a [Overlap],
	pub now_minute: Option<f32>,
	pub hovered: Option<usize>,
	/// The overlap under the pointer, outlined and offered as tabs.
	pub hovered_overlap: Option<usize>,
	/// The segment whose full card was left open by a click.
	pub pinned: Option<usize>,
	/// The overlap that card was opened from, whose events it switches
	/// between.
	pub pinned_overlap: Option<usize>,
	/// Whether the pinned card's list of overlapping events is open.
	pub list_open: bool,
	/// Minutes past midnight at which the strip's day begins, which places
	/// the hour lines.
	pub day_offset_min: i32,
	pub hour_lines: bool,
	/// Whether the pointer is on the back button.
	pub button_hovered: bool,
	pub add_hovered: bool,
	/// The pinned card's control under the pointer.
	pub hovered_control: Option<Control>,
	/// What the back button says when hovered.
	pub back_label: &'a str,
	/// Which way the back button's chevron points: toward the screen.
	pub side: DockSide,
	pub palette: Palette,
}

/// Whether the pointer, over `hovered` segment and overlap, is over what is
/// `pinned`: the overlap its card was opened from, or else its segment
/// outside any overlap.
pub fn over_pinned(
	(hovered, hovered_overlap): (Option<usize>, Option<usize>),
	(pinned, pinned_overlap): (Option<usize>, Option<usize>),
) -> bool {
	hovered.is_some()
		&& pinned.is_some()
		&& match pinned_overlap {
			Some(_) => hovered_overlap == pinned_overlap,
			None => hovered_overlap.is_none() && hovered == pinned,
		}
}

/// How many laid-out cards are kept, so hovering back and forth between
/// segments does not shape the same text again.
const CARD_CACHE: usize = 12;

/// A rectangle in surface pixels, as damage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
	pub x: i32,
	pub y: i32,
	pub width: i32,
	pub height: i32,
}

impl PixelRect {
	fn from_logical(layout: &Layout, (x, y, w, h): (f32, f32, f32, f32), grow: f32) -> Self {
		let s = layout.scale;
		let left = (x * s - grow).floor() as i32;
		let top = (y * s - grow).floor() as i32;
		let right = ((x + w) * s + grow).ceil() as i32;
		let bottom = ((y + h) * s + grow).ceil() as i32;
		Self {
			x: left,
			y: top,
			width: right - left,
			height: bottom - top,
		}
	}

	pub fn clamped(self, width: u32, height: u32) -> Self {
		let left = self.x.clamp(0, width as i32);
		let top = self.y.clamp(0, height as i32);
		let right = (self.x + self.width).clamp(left, width as i32);
		let bottom = (self.y + self.height).clamp(top, height as i32);
		Self {
			x: left,
			y: top,
			width: right - left,
			height: bottom - top,
		}
	}
}

/// How many drawn cards are kept, each an image the size of the card.
const CARD_IMAGES: usize = 8;

/// Room left around a card's image for its border's outer edge.
const CARD_MARGIN: f32 = 2.0;

/// A card drawn into an image of its own.
struct CardImage {
	key: ImageKey,
	image: Pixmap,
	/// The card's height in logical pixels, without the margin.
	height: f32,
	/// Where its controls are in the image, in logical pixels.
	controls: Vec<Placed>,
}

/// Everything a drawn card depends on.
#[derive(PartialEq)]
struct ImageKey {
	card: Card,
	tabs: Option<TabsKey>,
	join: Option<(Join, bool)>,
	width: f32,
	/// How tall a card may be, which cuts a long one short.
	room: f32,
	scale: f32,
	palette: Palette,
}

/// What a card's tabs show.
#[derive(PartialEq)]
struct TabsKey {
	items: Vec<(Color, String)>,
	selected: usize,
	interactive: bool,
	open: bool,
	hovered: Option<Control>,
}

impl TabsKey {
	fn new(tabs: &Tabs) -> Self {
		Self {
			items: tabs
				.items
				.iter()
				.map(|&(color, title)| (color, title.to_owned()))
				.collect(),
			selected: tabs.selected,
			interactive: tabs.interactive,
			open: tabs.open,
			// Only a card that takes clicks shows what is under the pointer.
			hovered: tabs.hovered.filter(|_| tabs.interactive),
		}
	}
}

/// What a laid-out card depends on.
#[derive(PartialEq)]
struct CardKey {
	card: Card,
	width: f32,
	scale: f32,
	palette: Palette,
}

type TextSystem = (FontSystem, SwashCache);

/// The font database, built now if the warm-up thread has not delivered it.
fn text_system<'a>(
	text: &'a mut Option<TextSystem>,
	warmup: &mut Option<mpsc::Receiver<TextSystem>>,
) -> &'a mut TextSystem {
	text.get_or_insert_with(|| {
		warmup
			.take()
			.and_then(|loading| loading.recv().ok())
			.unwrap_or_else(|| (FontSystem::new(), SwashCache::new()))
	})
}

/// Loads the system fonts on a thread of their own. Building the font
/// database takes long enough to be felt as lag on the first hover, so it
/// happens while the dock starts instead.
pub fn warm_up_text() -> mpsc::Receiver<TextSystem> {
	let (sender, receiver) = mpsc::channel();
	let _ = std::thread::Builder::new()
		.name("dock-fonts".into())
		.spawn(move || {
			let _ = sender.send((FontSystem::new(), SwashCache::new()));
		});
	receiver
}

/// Owns the font database, which is slow to build and so loaded ahead of time
/// or on first use, and remembers what was last drawn so that a frame only has
/// to redo what changed.
#[derive(Default)]
pub struct Renderer {
	text: Option<TextSystem>,
	warmup: Option<mpsc::Receiver<TextSystem>>,
	cards: Vec<(CardKey, Vec<Block>)>,
	/// Where the last card landed, to be wiped before the next frame.
	last_card: Option<PixelRect>,
	/// Where the last frame drew the pinned card's controls.
	controls: Vec<Placed>,
	/// Cards drawn lately, oldest first.
	images: Vec<CardImage>,
	/// The strip as last drawn, without hover borders, and what it showed.
	strip: Option<(StripKey, Pixmap)>,
	/// What the strip shows whatever the hour, and what it was drawn for.
	frame: Option<(FrameKey, Pixmap)>,
}

impl Renderer {
	pub fn with_warmup(warmup: mpsc::Receiver<TextSystem>) -> Self {
		Self {
			warmup: Some(warmup),
			..Self::default()
		}
	}

	/// Where the last frame drew the pinned card's controls, in logical
	/// pixels, so they can take clicks.
	pub fn controls(&self) -> &[Placed] {
		&self.controls
	}

	/// Where the last frame drew `control`, if it drew it.
	#[cfg(test)]
	pub fn control_rect(&self, control: Control) -> Option<(f32, f32, f32, f32)> {
		self.controls
			.iter()
			.find(|(drawn, _)| *drawn == control)
			.map(|&(_, rect)| rect)
	}

	/// The control the last frame drew under `(x, y)`.
	pub fn hit_control(&self, x: f64, y: f64) -> Option<Control> {
		let (x, y) = (x as f32, y as f32);
		self.controls
			.iter()
			.find(|(_, (left, top, w, h))| x >= *left && x < left + w && y >= *top && y < top + h)
			.map(|(control, _)| *control)
	}

	/// Paints a frame onto `pixmap` and says which parts of it changed.
	///
	/// The pixmap is meant to be kept between frames: only the strip is
	/// repainted and only the old card's patch is cleared, so everything else
	/// stays transparent without being touched.
	pub fn paint(&mut self, layout: &Layout, scene: &Scene, pixmap: &mut Pixmap) -> Vec<PixelRect> {
		let (surface_width, surface_height) = (pixmap.width(), pixmap.height());
		let strip = PixelRect::from_logical(layout, layout.strip_rect(), 0.0);
		// The strip is copied in whole, so it needs no clearing.
		let mut damage = vec![strip];

		if let Some(old) = self.last_card.take() {
			clear_rect(pixmap, old);
			damage.push(old);
		}
		self.controls.clear();

		let palette = &scene.palette;
		// Over what is pinned, the pinned event is the one being looked at,
		// even when another is on top there.
		let pinned_hovered = over_pinned(
			(scene.hovered, scene.hovered_overlap),
			(scene.pinned, scene.pinned_overlap),
		);
		let current = if pinned_hovered {
			scene.pinned
		} else {
			scene.hovered
		};

		// The strip only changes when the day, the view or the clock does, so
		// it is drawn once and copied in. Hovering only adds borders on top.
		let strip_layout = layout.strip_only();
		let key = StripKey::new(strip_layout, scene);
		if !matches!(&self.strip, Some((drawn, _)) if *drawn == key) {
			// Scrolling and zooming move the day, not the frame around it.
			let frame_key = FrameKey {
				layout: strip_layout.with_window(DayWindow::WHOLE_DAY),
				palette: scene.palette,
				button_hovered: scene.button_hovered,
				add_hovered: scene.add_hovered,
			};
			if !matches!(&self.frame, Some((drawn, _)) if *drawn == frame_key) {
				self.frame = paint_frame(&strip_layout, scene).map(|image| (frame_key, image));
			}
			self.strip = self
				.frame
				.as_ref()
				.map(|(_, frame)| (key, paint_strip(&strip_layout, scene, frame)));
		}
		if let Some((_, image)) = &self.strip {
			// The strip sits at whole pixels: the surface and strip sizes are.
			let at = (
				layout.physical(layout.strip_x).round() as i32,
				layout.physical(layout.strip_y).round() as i32,
			);
			blit(pixmap, image, at, strip);
		}
		// A past event being looked at is not faded.
		let lifted = current.filter(|&index| {
			scene
				.segments
				.get(index)
				.is_some_and(|segment| is_past(scene, segment))
		});
		if let Some(index) = lifted {
			lift(pixmap, layout, scene, index);
		}

		// Borders go over the stripes. The hovered event's is drawn last, then
		// the overlap it is being hovered in, inside it.
		for (index, segment) in scene.segments.iter().enumerate() {
			if scene.pinned == Some(index) && current != Some(index) && layout.shows(segment) {
				outline(
					pixmap,
					layout,
					segment_fill_rect(layout, segment),
					SEGMENT_RADIUS,
					palette.accent,
					0.0,
				);
			}
		}
		if let Some(segment) = current.and_then(|index| scene.segments.get(index)) {
			outline(
				pixmap,
				layout,
				segment_fill_rect(layout, segment),
				SEGMENT_RADIUS,
				palette.text,
				0.0,
			);
		}
		let outlined = scene
			.hovered_overlap
			.or(scene.pinned_overlap.filter(|_| scene.hovered.is_none()))
			.and_then(|index| scene.overlaps.get(index));
		if let Some(overlap) = outlined {
			outline(
				pixmap,
				layout,
				layout.overlap_rect(overlap),
				1.0,
				palette.accent,
				1.0,
			);
		}

		let card = if scene.add_hovered {
			let card = Card {
				title: "Add something".into(),
				when: "Manually or from multimedia".into(),
				lines: Vec::new(),
			};
			Some(self.paint_card(
				layout,
				palette,
				&card,
				None,
				None,
				layout.axis_start() + layout.day_length(),
				pixmap,
			))
		} else if scene.button_hovered {
			let card = Card {
				title: scene.back_label.to_owned(),
				when: "Click to switch".to_owned(),
				lines: Vec::new(),
			};
			let anchor = layout.axis_start();
			Some(self.paint_card(layout, palette, &card, None, None, anchor, pixmap))
		} else {
			// Hovering shows the short card, except over what is pinned, which
			// keeps showing everything. With nothing hovered, the pinned card
			// stays.
			let shown = match (scene.hovered, scene.pinned) {
				(Some(_), Some(pinned)) if pinned_hovered => {
					Some((pinned, true, scene.pinned_overlap))
				}
				(Some(hovered), _) => Some((hovered, false, scene.hovered_overlap)),
				(None, Some(pinned)) => Some((pinned, true, scene.pinned_overlap)),
				(None, None) => None,
			};
			shown.and_then(|(index, full, overlap)| {
				let segment = scene.segments.get(index)?;
				let overlap = overlap.and_then(|overlap| scene.overlaps.get(overlap));
				// Over an overlap the card lines up with it, and offers every
				// event in it.
				let anchor = layout.start_of(match overlap {
					Some(overlap) => layout.overlap_rect(overlap),
					None => layout.segment_rect(segment),
				});
				let tabs = overlap.map(|overlap| Tabs {
					items: overlap
						.members
						.iter()
						.filter_map(|&member| scene.segments.get(member))
						.map(|member| (member.color, member.card.title.as_str()))
						.collect(),
					selected: overlap
						.members
						.iter()
						.position(|&member| member == index)
						.unwrap_or(0),
					interactive: full,
					open: full && scene.list_open,
					hovered: scene.hovered_control,
				});
				let mut card = if full {
					segment.full.clone()
				} else {
					segment.card.clone()
				};
				if let Some(tabs) = &tabs
					&& let Some(hint) = card.lines.last_mut().filter(|line| *line == CLICK_HINT)
				{
					*hint = if tabs.items.len() > MAX_TABS {
						"Click, then pick another from the list".to_owned()
					} else {
						"Click, then pick another tab".to_owned()
					};
				}
				// Only the clicked card can be reached, so only it can join.
				let join = segment
					.join
					.as_ref()
					.filter(|_| full)
					.map(|join| (join, scene.hovered_control == Some(Control::Join)));
				Some(self.paint_card(layout, palette, &card, tabs.as_ref(), join, anchor, pixmap))
			})
		};

		if let Some(card) = card {
			damage.push(card);
			self.last_card = Some(card);
		}
		for rect in &mut damage {
			*rect = rect.clamped(surface_width, surface_height);
		}
		damage
	}

	/// Paints a card beside the strip, aligned with `anchor` along the strip,
	/// and returns the patch it covers. `tabs` for the events overlapping
	/// there go along its top. A `join` button, with whether it is hovered,
	/// goes under the title and time, where it is never cut off.
	///
	/// A card is drawn once into an image of its own and copied in after
	/// that, so moving between events does not shape and blend its text
	/// again.
	#[allow(clippy::too_many_arguments)]
	fn paint_card(
		&mut self,
		layout: &Layout,
		palette: &Palette,
		card: &Card,
		tabs: Option<&Tabs>,
		join: Option<(&Join, bool)>,
		anchor: f32,
		pixmap: &mut Pixmap,
	) -> PixelRect {
		let width = layout.card_size.min(layout.width).max(0.0);
		let key = ImageKey {
			card: card.clone(),
			tabs: tabs.map(TabsKey::new),
			join: join.map(|(join, hovered)| (join.clone(), hovered)),
			width,
			room: layout.card_room(),
			scale: layout.scale,
			palette: *palette,
		};
		let found = self.images.iter().position(|image| image.key == key);
		let index = match found {
			Some(index) => index,
			None => {
				let Some((image, height, controls)) =
					self.render_card(layout, palette, card, tabs, join, width)
				else {
					return PixelRect::from_logical(layout, (0.0, 0.0, 0.0, 0.0), 0.0);
				};
				if self.images.len() >= CARD_IMAGES {
					self.images.remove(0);
				}
				self.images.push(CardImage {
					key,
					image,
					height,
					controls,
				});
				self.images.len() - 1
			}
		};
		let card = &self.images[index];

		// At whole pixels, so the image is copied rather than resampled.
		let (x, y, width, height) = layout.card_rect(anchor, card.height);
		let snap = |value: f32| layout.physical(value).round() / layout.scale;
		let (x, y) = (snap(x), snap(y));
		let (left, top) = (x - CARD_MARGIN, y - CARD_MARGIN);
		let at = (
			layout.physical(left).round() as i32,
			layout.physical(top).round() as i32,
		);
		blit(pixmap, &card.image, at, layout.beside_strip());
		self.controls.extend(
			card.controls
				.iter()
				.map(|&(control, (cx, cy, cw, ch))| (control, (cx + left, cy + top, cw, ch))),
		);
		PixelRect::from_logical(layout, (x, y, width, height), 2.0)
	}

	/// Draws a card `width` wide into an image of its own, a margin in from
	/// its top left. Returns the image, the card's height, and where its
	/// controls went in the image.
	#[allow(clippy::type_complexity)]
	fn render_card(
		&mut self,
		layout: &Layout,
		palette: &Palette,
		card: &Card,
		tabs: Option<&Tabs>,
		join: Option<(&Join, bool)>,
		width: f32,
	) -> Option<(Pixmap, f32, Vec<Placed>)> {
		let Self {
			text,
			warmup,
			cards,
			..
		} = self;
		let (font_system, swash) = text_system(text, warmup);

		let inner = (width - 2.0 * CARD_PADDING).max(10.0);
		let key = CardKey {
			card: card.clone(),
			width: inner,
			scale: layout.scale,
			palette: *palette,
		};
		let index = match cards.iter().position(|(cached, _)| *cached == key) {
			Some(index) => index,
			None => {
				let blocks = card_blocks(font_system, layout, palette, card, inner);
				if cards.len() >= CARD_CACHE {
					cards.remove(0);
				}
				cards.push((key, blocks));
				cards.len() - 1
			}
		};
		let blocks = &mut cards[index].1;

		// An open list of the overlapping events takes the place of the
		// details until one is picked.
		let listing = tabs.filter(|tabs| tabs.open);
		let mut parts: Vec<f32> = Vec::new();
		if let Some(tabs) = tabs {
			parts.push(TAB_HEIGHT);
			if tabs.open {
				parts.push(ROW_HEIGHT * tabs.items.len() as f32);
			}
		}
		if listing.is_none() {
			parts.extend(blocks.iter().map(|block| block.height));
			if join.is_some() {
				parts.push(JOIN_HEIGHT);
			}
		}
		let content: f32 =
			parts.iter().sum::<f32>() + BLOCK_GAP * parts.len().saturating_sub(1) as f32;
		let height = content + 2.0 * CARD_PADDING;

		// The card is drawn at its own top left, a margin in for its border.
		let height = height.min(layout.card_room()).max(0.0);
		let rect = (CARD_MARGIN, CARD_MARGIN, width, height);
		let (card_x, card_y, _, _) = rect;
		let s = layout.scale;
		let mut image = Pixmap::new(
			((width + 2.0 * CARD_MARGIN) * s).ceil().max(1.0) as u32,
			((height + 2.0 * CARD_MARGIN) * s).ceil().max(1.0) as u32,
		)?;
		let pixmap = &mut image;
		let mut controls = Vec::new();

		fill_rounded(pixmap, layout, rect, CARD_RADIUS, palette.card, 1.0);
		stroke_rounded(pixmap, layout, rect, CARD_RADIUS, palette.border, 1.0);

		let bottom = card_y + height - CARD_PADDING + 0.5;
		let mut cursor = card_y + CARD_PADDING;
		if let Some(tabs) = tabs {
			let row = (card_x + CARD_PADDING, cursor, inner, TAB_HEIGHT);
			let drawn = paint_tabs(pixmap, layout, font_system, swash, palette, tabs, row);
			cursor += TAB_HEIGHT + BLOCK_GAP;
			if tabs.interactive {
				controls.extend(drawn);
			}
			if tabs.open {
				let list = (card_x + CARD_PADDING, cursor, inner, bottom - cursor);
				controls.extend(paint_choices(
					pixmap,
					layout,
					font_system,
					swash,
					palette,
					tabs,
					list,
				));
				return Some((image, height, controls));
			}
		}
		// The title and the time come first, then the button, then the rest.
		let split = HEADING_BLOCKS.min(blocks.len());
		let (heading, rest) = blocks.split_at_mut(split);
		for block in heading {
			draw_block(
				pixmap,
				layout,
				font_system,
				swash,
				block,
				card_x + CARD_PADDING,
				cursor,
			);
			cursor += block.height + BLOCK_GAP;
		}
		if let Some((join, hovered)) = join
			&& cursor + JOIN_HEIGHT <= bottom
		{
			let button = (card_x + CARD_PADDING, cursor, inner, JOIN_HEIGHT);
			paint_join(
				pixmap,
				layout,
				font_system,
				swash,
				palette,
				&join.label,
				hovered,
				button,
			);
			controls.push((Control::Join, button));
			cursor += JOIN_HEIGHT + BLOCK_GAP;
		}
		for block in rest {
			if cursor + block.height > bottom {
				break;
			}
			draw_block(
				pixmap,
				layout,
				font_system,
				swash,
				block,
				card_x + CARD_PADDING,
				cursor,
			);
			cursor += block.height + BLOCK_GAP;
		}

		Some((image, height, controls))
	}
}

/// One row of a list of events: a highlight under the pointer, the event's
/// colour as a dot, and its title, in bold when `bold`.
fn paint_row(
	pixmap: &mut Pixmap,
	layout: &Layout,
	(font_system, swash, palette): (&mut FontSystem, &mut SwashCache, &Palette),
	(row_x, row_y, row_w, row_h): (f32, f32, f32, f32),
	(color, title, bold): (Color, &str, bool),
	hovered: bool,
	text_width: f32,
) {
	if hovered {
		let row = (row_x, row_y, row_w, row_h);
		fill_rounded(pixmap, layout, row, 4.0, palette.accent, 0.18);
	}

	let dot = DOT.min(row_h);
	fill_rounded(
		pixmap,
		layout,
		(row_x + 4.0, row_y + (row_h - dot) / 2.0, dot, dot),
		dot / 2.0,
		color,
		1.0,
	);

	let text_x = row_x + 4.0 + dot + 6.0;
	let label = row_label(title, text_width);
	let weight = if bold { Weight::BOLD } else { Weight::NORMAL };
	let ink = text_color(palette.text);
	let mut block = text_block(
		font_system,
		layout,
		&label,
		BODY_SIZE,
		weight,
		ink,
		text_width,
	);
	let text_y = row_y + (row_h - block.height) / 2.0;
	draw_block(
		pixmap,
		layout,
		font_system,
		swash,
		&mut block,
		text_x,
		text_y,
	);
}

/// The events overlapping where a card was opened, which it switches between.
struct Tabs<'a> {
	/// Each event's colour and title, front to back.
	items: Vec<(Color, &'a str)>,
	/// The one the card describes.
	selected: usize,
	/// Whether they take clicks, which only a pinned card's do.
	interactive: bool,
	/// Whether the dropdown's list is open.
	open: bool,
	/// The control under the pointer.
	hovered: Option<Control>,
}

/// Paints the row along the top of a card naming every overlapping event: a
/// tab each for a few, a dropdown showing the chosen one for more. Returns
/// where each control went.
fn paint_tabs(
	pixmap: &mut Pixmap,
	layout: &Layout,
	font_system: &mut FontSystem,
	swash: &mut SwashCache,
	palette: &Palette,
	tabs: &Tabs,
	(x, y, width, height): (f32, f32, f32, f32),
) -> Vec<Placed> {
	let count = tabs.items.len();
	let hovered = |control| tabs.interactive && tabs.hovered == Some(control);
	if count > MAX_TABS {
		let Some(&(color, title)) = tabs.items.get(tabs.selected) else {
			return Vec::new();
		};
		let rect = (x, y, width, height);
		let arrow = if tabs.open { "▴" } else { "▾" };
		let note = format!("{} of {count} {arrow}", tabs.selected + 1);
		let state = (true, hovered(Control::Dropdown));
		let text = (font_system, swash, palette);
		paint_chip(
			pixmap,
			layout,
			text,
			rect,
			(color, title),
			state,
			Some(&note),
		);
		return vec![(Control::Dropdown, rect)];
	}

	let gaps = TAB_GAP * count.saturating_sub(1) as f32;
	let tab_width = ((width - gaps) / count.max(1) as f32).max(0.0);
	let mut drawn = Vec::with_capacity(count);
	for (index, &item) in tabs.items.iter().enumerate() {
		let rect = (
			x + index as f32 * (tab_width + TAB_GAP),
			y,
			tab_width,
			height,
		);
		let state = (index == tabs.selected, hovered(Control::Tab(index)));
		let text = (&mut *font_system, &mut *swash, palette);
		paint_chip(pixmap, layout, text, rect, item, state, None);
		drawn.push((Control::Tab(index), rect));
	}
	drawn
}

/// One tab, or the dropdown: a rounded box holding an event's colour as a
/// dot and its title, with a `note` at the far end. The chosen one is tinted
/// with the accent and its title is bold.
fn paint_chip(
	pixmap: &mut Pixmap,
	layout: &Layout,
	(font_system, swash, palette): (&mut FontSystem, &mut SwashCache, &Palette),
	rect: (f32, f32, f32, f32),
	(color, title): (Color, &str),
	(selected, hovered): (bool, bool),
	note: Option<&str>,
) {
	let (x, y, w, h) = rect;
	match (selected, hovered) {
		(true, hovered) => {
			let tint = if hovered { 0.3 } else { 0.18 };
			fill_rounded(pixmap, layout, rect, TAB_RADIUS, palette.accent, tint);
			stroke_rounded(pixmap, layout, rect, TAB_RADIUS, palette.accent, 1.0);
		}
		(false, hovered) => {
			if hovered {
				fill_rounded(pixmap, layout, rect, TAB_RADIUS, palette.text, 0.08);
			}
			stroke_rounded(pixmap, layout, rect, TAB_RADIUS, palette.border, 1.0);
		}
	}

	let dot = DOT.min(h);
	let dot_rect = (x + 6.0, y + (h - dot) / 2.0, dot, dot);
	fill_rounded(pixmap, layout, dot_rect, dot / 2.0, color, 1.0);

	let text_x = x + 6.0 + dot + 5.0;
	let mut right = x + w - 6.0;
	if let Some(note) = note {
		let ink = text_color(palette.muted);
		let mut block = text_block(font_system, layout, note, BODY_SIZE, Weight::NORMAL, ink, w);
		right -= shaped_width(&block, layout);
		let top = y + (h - block.height) / 2.0;
		draw_block(pixmap, layout, font_system, swash, &mut block, right, top);
		right -= 6.0;
	}
	let room = (right - text_x).max(CHAR_WIDTH);
	let label = row_label(title, room);
	let weight = if selected {
		Weight::BOLD
	} else {
		Weight::NORMAL
	};
	let ink = text_color(palette.text);
	let mut block = text_block(font_system, layout, &label, BODY_SIZE, weight, ink, room);
	let top = y + (h - block.height) / 2.0;
	draw_block(pixmap, layout, font_system, swash, &mut block, text_x, top);
}

/// Paints the open dropdown's list of every overlapping event, as far down
/// `area` as there is room, and returns where each row went.
fn paint_choices(
	pixmap: &mut Pixmap,
	layout: &Layout,
	font_system: &mut FontSystem,
	swash: &mut SwashCache,
	palette: &Palette,
	tabs: &Tabs,
	(x, y, width, height): (f32, f32, f32, f32),
) -> Vec<Placed> {
	let mut drawn = Vec::new();
	for (index, &(color, title)) in tabs.items.iter().enumerate() {
		let top = y + ROW_HEIGHT * index as f32;
		if top + ROW_HEIGHT > y + height {
			break;
		}
		let row = (x, top, width, ROW_HEIGHT);
		let hovered = tabs.hovered == Some(Control::Choice(index));
		let text = (&mut *font_system, &mut *swash, palette);
		let entry = (color, title, index == tabs.selected);
		paint_row(
			pixmap,
			layout,
			text,
			row,
			entry,
			hovered,
			width - DOT - 10.0,
		);
		drawn.push((Control::Choice(index), row));
	}
	drawn
}

/// How wide a laid-out block's longest line is, in logical pixels.
fn shaped_width(block: &Block, layout: &Layout) -> f32 {
	block
		.buffer
		.layout_runs()
		.map(|run| run.line_w)
		.fold(0.0, f32::max)
		/ layout.scale
}

/// Whether `segment` is over by the scene's "now".
fn is_past(scene: &Scene, segment: &Segment) -> bool {
	scene
		.now_minute
		.is_some_and(|now| (segment.end_min as f32) < now)
}

/// Everything the strip's frame depends on.
#[derive(PartialEq)]
struct FrameKey {
	layout: Layout,
	palette: Palette,
	button_hovered: bool,
	add_hovered: bool,
}

/// Everything the strip's image depends on, so it is only drawn again when
/// one of them changes.
#[derive(PartialEq)]
struct StripKey {
	layout: Layout,
	segments: Vec<(i32, i32, Color, bool)>,
	overlaps: Vec<Overlap>,
	now_minute: Option<f32>,
	day_offset_min: i32,
	hour_lines: bool,
	button_hovered: bool,
	add_hovered: bool,
	palette: Palette,
}

impl StripKey {
	fn new(layout: Layout, scene: &Scene) -> Self {
		Self {
			layout,
			segments: scene
				.segments
				.iter()
				.map(|s| (s.start_min, s.end_min, s.color, s.completed))
				.collect(),
			overlaps: scene.overlaps.to_vec(),
			now_minute: scene.now_minute,
			day_offset_min: scene.day_offset_min,
			hour_lines: scene.hour_lines,
			button_hovered: scene.button_hovered,
			add_hovered: scene.add_hovered,
			palette: scene.palette,
		}
	}
}

/// Draws what the strip shows whatever the hour, laid out on its own by
/// `layout`: its border, its background and its two buttons, which are kept
/// inside its rounded outline.
fn paint_frame(layout: &Layout, scene: &Scene) -> Option<Pixmap> {
	let (width, height) = layout.pixel_size();
	let mut image = Pixmap::new(width, height)?;
	let pixmap = &mut image;
	// Fill the strip with the border colour, then inset the background.
	let (x, y, w, h) = layout.strip_rect();
	if layout.border_width > 0.0 {
		fill_rounded(
			pixmap,
			layout,
			(x, y, w, h),
			layout.border_radius,
			layout.border_color,
			1.0,
		);
	}
	let content = (
		layout.content_x,
		layout.content_y,
		layout.content_width,
		layout.content_height,
	);
	let radius = (layout.border_radius - layout.border_width).max(0.0);
	fill_rounded(
		pixmap,
		layout,
		content,
		radius,
		scene.palette.background,
		1.0,
	);

	// Controls are square, so they are kept inside the rounded outline.
	let clip = strip_mask(layout);
	paint_button(pixmap, layout, scene, clip.as_ref());
	paint_add(pixmap, layout, scene, clip.as_ref());
	paint_dividers(pixmap, layout, scene, clip.as_ref());
	Some(image)
}

/// Draws the day onto a copy of the strip's `frame`: its events and
/// overlaps, the hour lines and "now". The day runs between the two
/// buttons, so it never covers them.
fn paint_strip(layout: &Layout, scene: &Scene, frame: &Pixmap) -> Pixmap {
	let mut image = frame.clone();
	let pixmap = &mut image;
	for (index, segment) in scene.segments.iter().enumerate() {
		if layout.shows(segment) {
			let rect = segment_fill_rect(layout, segment);
			let alpha = segment_alpha(scene, index, None);
			fill_rounded(pixmap, layout, rect, SEGMENT_RADIUS, segment.color, alpha);
		}
	}
	// Where events overlap, every one of them shows as a stripe.
	for overlap in scene.overlaps {
		paint_overlap(pixmap, layout, scene, overlap, None);
	}
	paint_lines(pixmap, layout, scene, (0.0, DAY_MINUTES as f32));
	image
}

/// Draws the past event at `index` again, unfaded, over the strip's image
/// as `layout` places it: the event, its overlaps, and the lines across it.
fn lift(pixmap: &mut Pixmap, layout: &Layout, scene: &Scene, index: usize) {
	let Some(segment) = scene.segments.get(index) else {
		return;
	};
	if !layout.shows(segment) {
		return;
	}
	// Painted opaque, as it would have been over the background.
	let alpha = segment_alpha(scene, index, Some(index));
	let color = over(scene.palette.background, segment.color, alpha);
	let rect = segment_fill_rect(layout, segment);
	fill_rounded(pixmap, layout, rect, SEGMENT_RADIUS, color, 1.0);
	for overlap in scene.overlaps.iter().filter(|o| o.members.contains(&index)) {
		paint_overlap(pixmap, layout, scene, overlap, Some(index));
	}
	let span = (segment.start_min as f32, segment.end_min as f32);
	paint_lines(pixmap, layout, scene, span);
}

/// How opaque the event at `index` is drawn: faded once it is over, unless
/// it is `lifted` because it is being looked at, and fainter once ticked off.
fn segment_alpha(scene: &Scene, index: usize, lifted: Option<usize>) -> f32 {
	let Some(segment) = scene.segments.get(index) else {
		return 1.0;
	};
	let mut alpha = if is_past(scene, segment) && lifted != Some(index) {
		PAST_ALPHA
	} else {
		1.0
	};
	if segment.completed {
		alpha *= 0.5;
	}
	alpha
}

/// Fills an overlap with stripes of every event in it, with the event at
/// `lifted` unfaded.
fn paint_overlap(
	pixmap: &mut Pixmap,
	layout: &Layout,
	scene: &Scene,
	overlap: &Overlap,
	lifted: Option<usize>,
) {
	let members: Vec<_> = overlap
		.members
		.iter()
		.filter_map(|&index| Some((index, scene.segments.get(index)?)))
		.collect();
	let in_window = layout
		.window
		.overlaps(overlap.start_min as f32, overlap.end_min as f32);
	if members.len() < 2 || !in_window {
		return;
	}
	let background = scene.palette.background;
	let colors: Vec<Color> = members
		.iter()
		.map(|&(index, segment)| {
			over(
				background,
				segment.color,
				segment_alpha(scene, index, lifted),
			)
		})
		.collect();
	// An end where none of the events carry on is the start or end of them
	// all, and looks like a segment's own end.
	let opens = members
		.iter()
		.all(|(_, s)| s.start_min == overlap.start_min);
	let closes = members.iter().all(|(_, s)| s.end_min == overlap.end_min);
	let rect = layout.overlap_rect(overlap);
	let long = rect.2.max(rect.3) > 4.0;
	let hair = |edge: bool| if edge && long { SEGMENT_INSET } else { 0.0 };
	let rect = layout.trimmed(rect, hair(opens), hair(closes));
	let round = |edge: bool| if edge { SEGMENT_RADIUS } else { 0.0 };
	let radii = layout.end_radii(round(opens), round(closes));
	fill_stripes(
		pixmap,
		layout,
		rect,
		radii,
		&distinct(&colors),
		overlap.flipped,
	);
}

/// Draws the hour lines and the "now" line that fall within `span`, in
/// minutes into the day.
fn paint_lines(pixmap: &mut Pixmap, layout: &Layout, scene: &Scene, (from, to): (f32, f32)) {
	let window = layout.window;
	let across = |along: f32, thickness: f32| {
		if layout.side.is_vertical() {
			(layout.content_x, along, layout.content_width, thickness)
		} else {
			(along, layout.content_y, thickness, layout.content_height)
		}
	};
	if scene.hour_lines {
		// The ends of the window are the strip's ends, which need no line.
		let inside = |m: &i32| {
			let m = *m as f32;
			window.start_min < m && m < window.end_min && from <= m && m <= to
		};
		for minute in (1..DAY_MINUTES)
			.filter(|m| (scene.day_offset_min + m) % 60 == 0)
			.filter(inside)
		{
			let along = layout.along_of(minute as f32) - HOUR_LINE_HEIGHT / 2.0;
			fill_rect(
				pixmap,
				layout,
				across(along, HOUR_LINE_HEIGHT),
				HOUR_GRAY,
				1.0,
			);
		}
	}

	if let Some(minute) = scene
		.now_minute
		.filter(|&minute| window.contains(minute) && from <= minute && minute <= to)
	{
		let start = layout.axis_start() + layout.header();
		let end = layout.axis_start() + layout.day_length() - NOW_HEIGHT;
		let along = (layout.along_of(minute) - NOW_HEIGHT / 2.0).clamp(start, end);
		fill_rect(
			pixmap,
			layout,
			across(along, NOW_HEIGHT),
			scene.palette.now,
			1.0,
		);
	}
}

/// Copies `image` into `pixmap` with its top left corner at `(x, y)`,
/// replacing what was there, a row at a time. Only the part `within` is
/// copied.
fn blit(pixmap: &mut Pixmap, image: &Pixmap, (x, y): (i32, i32), within: PixelRect) {
	let within = within.clamped(pixmap.width(), pixmap.height());
	let (image_width, image_height) = (image.width() as i32, image.height() as i32);
	let (left, right) = (
		x.max(within.x),
		(x + image_width).min(within.x + within.width),
	);
	let (top, bottom) = (
		y.max(within.y),
		(y + image_height).min(within.y + within.height),
	);
	if left >= right {
		return;
	}
	let width = pixmap.width() as i32;
	let (stride, image_stride) = (width as usize * 4, image_width as usize * 4);
	let length = (right - left) as usize * 4;
	let from = image.data();
	let to = pixmap.data_mut();
	for row in top..bottom {
		let source = (row - y) as usize * image_stride + (left - x) as usize * 4;
		let target = row as usize * stride + left as usize * 4;
		to[target..target + length].copy_from_slice(&from[source..source + length]);
	}
}

/// The strip's content area, rounded inside its border, as a mask for a
/// layer laid out by `layout`.
fn strip_mask(layout: &Layout) -> Option<Mask> {
	let radius = (layout.border_radius - layout.border_width).max(0.0);
	let content = (
		layout.content_x,
		layout.content_y,
		layout.content_width,
		layout.content_height,
	);
	let path = rounded_path(layout, content, radius)?;
	let (width, height) = layout.pixel_size();
	let mut mask = Mask::new(width, height)?;
	mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
	Some(mask)
}

/// Where a segment is filled: its rectangle less a hair at each end, which
/// keeps back-to-back events from fusing into one bar.
fn segment_fill_rect(layout: &Layout, segment: &Segment) -> (f32, f32, f32, f32) {
	let rect = layout.segment_rect(segment);
	let hair = if rect.2.max(rect.3) > 4.0 {
		SEGMENT_INSET
	} else {
		0.0
	};
	layout.trimmed(rect, hair, hair)
}

/// `color` at `alpha` laid over an opaque `background`, as one opaque colour.
fn over(background: Color, color: Color, alpha: f32) -> Color {
	let a = (color.a * alpha).clamp(0.0, 1.0);
	let mix = |top: f32, bottom: f32| top * a + bottom * (1.0 - a);
	Color::from_rgb(
		mix(color.r, background.r),
		mix(color.g, background.g),
		mix(color.b, background.b),
	)
}

/// The colours with every repeat drawn a little darker than the last, so
/// two events of the same colour still make two stripes.
fn distinct(colors: &[Color]) -> Vec<Color> {
	colors
		.iter()
		.enumerate()
		.map(|(index, &color)| {
			let repeats = colors[..index].iter().filter(|&&c| c == color).count();
			let keep = (1.0 - REPEAT_SHADE).powi(repeats as i32);
			Color::from_rgb(color.r * keep, color.g * keep, color.b * keep)
		})
		.collect()
}

/// Fills `rect` with 45° stripes of `colors` in turn, leaning like `/`, or like
/// `\` when `flipped`. `radii` round its corners, clockwise from the top left.
fn fill_stripes(
	pixmap: &mut Pixmap,
	layout: &Layout,
	rect: (f32, f32, f32, f32),
	radii: [f32; 4],
	colors: &[Color],
	flipped: bool,
) {
	// One period of the stripes, a pixel tall: each colour in turn.
	let band = layout.physical(layout.stripe()).round().max(1.0) as u32;
	let Some(mut period) = Pixmap::new(band * colors.len().max(1) as u32, 1) else {
		return;
	};
	for (index, &color) in colors.iter().enumerate() {
		if let Some(stripe) = Rect::from_xywh((index as u32 * band) as f32, 0.0, band as f32, 1.0) {
			let mut paint = paint_for(color, 1.0);
			paint.anti_alias = false;
			period.fill_rect(stripe, &paint, Transform::identity(), None);
		}
	}
	// Skewing the period sideways by one pixel per row tilts its bands to 45°.
	// The pattern starts at the rectangle, so its stripes move with it.
	let lean = if flipped { 1.0 } else { -1.0 };
	let (x, y) = (layout.physical(rect.0), layout.physical(rect.1));
	let paint = Paint {
		shader: Pattern::new(
			period.as_ref(),
			SpreadMode::Repeat,
			FilterQuality::Bilinear,
			1.0,
			Transform::from_row(1.0, 0.0, lean, 1.0, x, y),
		),
		anti_alias: true,
		..Paint::default()
	};
	fill_corners(pixmap, layout, rect, radii, &paint, None);
}

/// A one-pixel border just inside `rect`, `inset` further in from its edges,
/// so it is not cut off where the rectangle meets the side of the strip.
fn outline(
	pixmap: &mut Pixmap,
	layout: &Layout,
	(x, y, w, h): (f32, f32, f32, f32),
	radius: f32,
	color: Color,
	inset: f32,
) {
	let inside = inset + 0.5;
	if w <= 2.0 * inside || h <= 2.0 * inside {
		return;
	}
	let rect = (x + inside, y + inside, w - 2.0 * inside, h - 2.0 * inside);
	stroke_rounded(pixmap, layout, rect, radius, color, 1.0);
}

/// Copies a patch of the pixmap into a buffer of the same size and stride.
/// Both are already in the same byte order, so this is one copy per row.
pub fn copy_patch(pixmap: &Pixmap, canvas: &mut [u8], patch: PixelRect) {
	let patch = patch.clamped(pixmap.width(), pixmap.height());
	if patch.width == 0 {
		return;
	}
	let stride = pixmap.width() as usize * 4;
	let (start, len) = (patch.x as usize * 4, patch.width as usize * 4);
	let source = pixmap.data();
	for row in patch.y as usize..(patch.y + patch.height) as usize {
		let at = row * stride + start;
		canvas[at..at + len].copy_from_slice(&source[at..at + len]);
	}
}

/// Wipes a patch of the pixmap back to transparent.
fn clear_rect(pixmap: &mut Pixmap, patch: PixelRect) {
	let patch = patch.clamped(pixmap.width(), pixmap.height());
	let stride = pixmap.width() as usize * 4;
	let (start, length) = (patch.x as usize * 4, patch.width as usize * 4);
	let data = pixmap.data_mut();
	for row in patch.y as usize..(patch.y + patch.height) as usize {
		let at = row * stride + start;
		data[at..at + length].fill(0);
	}
}

/// The colours of a button on the strip: none of its own at rest, so its
/// picture sits on the strip like the day does, and the accent under the
/// pointer.
fn button_colors(palette: &Palette, hovered: bool) -> (Option<Color>, Color) {
	if hovered {
		(Some(palette.accent), palette.background)
	} else {
		(None, palette.muted)
	}
}

/// How thick a button's picture is drawn, for a button `size` across.
fn glyph_width(size: f32) -> f32 {
	(size / 7.0).max(1.0)
}

/// Strokes the lines through `points` in `ink`, with rounded ends.
fn stroke_glyph(
	pixmap: &mut Pixmap,
	layout: &Layout,
	lines: &[&[(f32, f32)]],
	ink: Color,
	width: f32,
	clip: Option<&Mask>,
) {
	let s = layout.scale;
	let mut path = PathBuilder::new();
	for line in lines {
		let Some(&(x, y)) = line.first() else {
			continue;
		};
		path.move_to(x * s, y * s);
		for &(x, y) in &line[1..] {
			path.line_to(x * s, y * s);
		}
	}
	if let Some(path) = path.finish() {
		let stroke = Stroke {
			width: width * s,
			line_cap: tiny_skia::LineCap::Round,
			line_join: tiny_skia::LineJoin::Round,
			..Stroke::default()
		};
		pixmap.stroke_path(
			&path,
			&paint_for(ink, 1.0),
			&stroke,
			Transform::identity(),
			clip,
		);
	}
}

/// The rules that set the two buttons apart from the day: one across the
/// strip in the gap after the back button, and one in the gap before the
/// task button.
fn paint_dividers(pixmap: &mut Pixmap, layout: &Layout, scene: &Scene, clip: Option<&Mask>) {
	// Each rule has a pixel of background either side of it.
	let after_back = layout.axis_start() + layout.button_size() + 1.0;
	let before_add =
		layout.axis_start() + layout.day_length() - layout.button_size() - 1.0 - DIVIDER;
	for along in [after_back, before_add] {
		let rect = if layout.vertical() {
			(layout.content_x, along, layout.content_width, DIVIDER)
		} else {
			(along, layout.content_y, DIVIDER, layout.content_height)
		};
		fill_rect_in(pixmap, layout, rect, scene.palette.border, 1.0, clip);
	}
}

/// The task button: a plus, which opens the list of ways to add. `clip`
/// keeps it inside the strip's rounded outline.
fn paint_add(pixmap: &mut Pixmap, layout: &Layout, scene: &Scene, clip: Option<&Mask>) {
	let rect = layout.add_rect();
	let (fill, ink) = button_colors(&scene.palette, scene.add_hovered);
	if let Some(fill) = fill {
		fill_rounded_in(pixmap, layout, rect, 2.0, fill, 1.0, clip);
	}
	let (x, y, w, h) = rect;
	let (centre_x, centre_y) = (x + w / 2.0, y + h / 2.0);
	let reach = w.min(h) * 0.28;
	stroke_glyph(
		pixmap,
		layout,
		&[
			&[(centre_x - reach, centre_y), (centre_x + reach, centre_y)],
			&[(centre_x, centre_y - reach), (centre_x, centre_y + reach)],
		],
		ink,
		glyph_width(w.min(h)),
		clip,
	);
}

/// The back button: a chevron pointing into the screen, toward where the
/// side panel opens. `clip` keeps it inside the strip's rounded outline.
fn paint_button(pixmap: &mut Pixmap, layout: &Layout, scene: &Scene, clip: Option<&Mask>) {
	let rect = layout.button_rect();
	let (fill, ink) = button_colors(&scene.palette, scene.button_hovered);
	if let Some(fill) = fill {
		fill_rounded_in(pixmap, layout, rect, 2.0, fill, 1.0, clip);
	}

	let (x, y, w, h) = rect;
	let reach = w.min(h) * 0.18;
	let (centre_x, centre_y) = (x + w / 2.0, y + h / 2.0);
	let (tip, tail_a, tail_b) = match scene.side {
		DockSide::Left => (
			(centre_x + reach, centre_y),
			(centre_x - reach, centre_y - reach * 2.0),
			(centre_x - reach, centre_y + reach * 2.0),
		),
		DockSide::Right => (
			(centre_x - reach, centre_y),
			(centre_x + reach, centre_y - reach * 2.0),
			(centre_x + reach, centre_y + reach * 2.0),
		),
		DockSide::Top => (
			(centre_x, centre_y + reach),
			(centre_x - reach * 2.0, centre_y - reach),
			(centre_x + reach * 2.0, centre_y - reach),
		),
		DockSide::Bottom => (
			(centre_x, centre_y - reach),
			(centre_x - reach * 2.0, centre_y + reach),
			(centre_x + reach * 2.0, centre_y + reach),
		),
	};
	stroke_glyph(
		pixmap,
		layout,
		&[&[tail_a, tip, tail_b]],
		ink,
		glyph_width(w.min(h)),
		clip,
	);
}

/// Paints the button that joins a pinned card's call: the accent colour,
/// stronger under the pointer, with the service's name centred on it.
#[allow(clippy::too_many_arguments)]
fn paint_join(
	pixmap: &mut Pixmap,
	layout: &Layout,
	font_system: &mut FontSystem,
	swash: &mut SwashCache,
	palette: &Palette,
	label: &str,
	hovered: bool,
	rect: (f32, f32, f32, f32),
) {
	let alpha = if hovered { 1.0 } else { 0.85 };
	fill_rounded(pixmap, layout, rect, 6.0, palette.accent, alpha);
	let (x, y, width, height) = rect;
	let mut block = text_block(
		font_system,
		layout,
		label,
		BODY_SIZE,
		Weight::BOLD,
		text_color(palette.background),
		width,
	);
	let shaped = shaped_width(&block, layout);
	let top = y + (height - block.height) / 2.0;
	draw_block(
		pixmap,
		layout,
		font_system,
		swash,
		&mut block,
		x + ((width - shaped) / 2.0).max(0.0),
		top,
	);
}

/// Draws a laid-out block with its top-left corner at a logical position.
fn draw_block(
	pixmap: &mut Pixmap,
	layout: &Layout,
	font_system: &mut FontSystem,
	swash: &mut SwashCache,
	block: &mut Block,
	x: f32,
	y: f32,
) {
	let origin = (
		layout.physical(x).round() as i32,
		layout.physical(y).round() as i32,
	);
	block
		.buffer
		.draw(font_system, swash, block.color, |dx, dy, w, h, color| {
			blend_rect(pixmap, origin.0 + dx, origin.1 + dy, w, h, color)
		});
}

struct Block {
	buffer: Buffer,
	color: TextColor,
	/// Logical height of the laid-out text.
	height: f32,
}

fn card_blocks(
	font_system: &mut FontSystem,
	layout: &Layout,
	palette: &Palette,
	card: &Card,
	width: f32,
) -> Vec<Block> {
	let mut blocks = vec![
		text_block(
			font_system,
			layout,
			&card.title,
			TITLE_SIZE,
			Weight::BOLD,
			text_color(palette.text),
			width,
		),
		text_block(
			font_system,
			layout,
			&card.when,
			BODY_SIZE,
			Weight::NORMAL,
			text_color(palette.muted),
			width,
		),
	];

	for line in &card.lines {
		blocks.push(text_block(
			font_system,
			layout,
			line,
			BODY_SIZE,
			Weight::NORMAL,
			text_color(palette.text),
			width,
		));
	}

	blocks
}

fn text_block(
	font_system: &mut FontSystem,
	layout: &Layout,
	text: &str,
	size: f32,
	weight: Weight,
	color: TextColor,
	width: f32,
) -> Block {
	let metrics = Metrics::new(layout.physical(size), layout.physical(size * LINE_SPACING));
	let mut buffer = Buffer::new(font_system, metrics);
	buffer.set_size(Some(layout.physical(width)), None);
	buffer.set_text(
		text,
		&Attrs::new().family(Family::SansSerif).weight(weight),
		Shaping::Advanced,
		None,
	);
	buffer.shape_until_scroll(font_system, false);

	let lines = buffer.layout_runs().count().max(1);
	let height = lines as f32 * size * LINE_SPACING;

	Block {
		buffer,
		color,
		height,
	}
}

fn text_color(color: Color) -> TextColor {
	let [r, g, b, a] = color.into_rgba8();
	TextColor::rgba(b, g, r, a)
}

/// Trims a title so it stays on one row at the body size.
fn row_label(text: &str, width: f32) -> String {
	let limit = (width / CHAR_WIDTH).floor().max(1.0) as usize;
	if text.chars().count() <= limit {
		return text.to_owned();
	}
	let mut short: String = text.chars().take(limit.saturating_sub(1)).collect();
	short.push('…');
	short
}

fn paint_for(color: Color, alpha: f32) -> Paint<'static> {
	let mut paint = Paint::default();
	paint.set_color_rgba8(
		(color.b * 255.0).round() as u8,
		(color.g * 255.0).round() as u8,
		(color.r * 255.0).round() as u8,
		(color.a * alpha * 255.0).round() as u8,
	);
	paint.anti_alias = true;
	paint
}

fn fill_rect(
	pixmap: &mut Pixmap,
	layout: &Layout,
	rect: (f32, f32, f32, f32),
	color: Color,
	alpha: f32,
) {
	fill_rect_in(pixmap, layout, rect, color, alpha, None);
}

/// [`fill_rect`], kept inside `clip`.
fn fill_rect_in(
	pixmap: &mut Pixmap,
	layout: &Layout,
	(x, y, w, h): (f32, f32, f32, f32),
	color: Color,
	alpha: f32,
	clip: Option<&Mask>,
) {
	let s = layout.scale;
	if let Some(rect) = Rect::from_xywh(x * s, y * s, w * s, h * s) {
		let mut paint = paint_for(color, alpha);
		paint.anti_alias = false;
		pixmap.fill_rect(rect, &paint, Transform::identity(), clip);
	}
}

fn rounded_path(
	layout: &Layout,
	rect: (f32, f32, f32, f32),
	radius: f32,
) -> Option<tiny_skia::Path> {
	corner_path(layout, rect, [radius; 4])
}

/// A rectangle whose corners, clockwise from the top left, are rounded by
/// `radii`.
fn corner_path(
	layout: &Layout,
	(x, y, w, h): (f32, f32, f32, f32),
	radii: [f32; 4],
) -> Option<tiny_skia::Path> {
	let s = layout.scale;
	let (x, y, w, h) = (x * s, y * s, w * s, h * s);
	let radii = radii.map(|r| (r * s).min(w / 2.0).min(h / 2.0).max(0.0));
	pixel_corner_path((x, y, w, h), radii)
}

/// [`corner_path`] in surface pixels, with `radii` that already fit: a piece
/// of a larger rectangle may be no taller than its corners.
fn pixel_corner_path(
	(x, y, w, h): (f32, f32, f32, f32),
	radii: [f32; 4],
) -> Option<tiny_skia::Path> {
	let [tl, tr, br, bl] = radii.map(|r| r.max(0.0));

	let mut path = PathBuilder::new();
	path.move_to(x + tl, y);
	path.line_to(x + w - tr, y);
	path.quad_to(x + w, y, x + w, y + tr);
	path.line_to(x + w, y + h - br);
	path.quad_to(x + w, y + h, x + w - br, y + h);
	path.line_to(x + bl, y + h);
	path.quad_to(x, y + h, x, y + h - bl);
	path.line_to(x, y + tl);
	path.quad_to(x, y, x + tl, y);
	path.close();
	path.finish()
}

fn fill_rounded(
	pixmap: &mut Pixmap,
	layout: &Layout,
	rect: (f32, f32, f32, f32),
	radius: f32,
	color: Color,
	alpha: f32,
) {
	fill_rounded_in(pixmap, layout, rect, radius, color, alpha, None);
}

/// [`fill_rounded`], kept inside `clip`.
fn fill_rounded_in(
	pixmap: &mut Pixmap,
	layout: &Layout,
	rect: (f32, f32, f32, f32),
	radius: f32,
	color: Color,
	alpha: f32,
	clip: Option<&Mask>,
) {
	fill_corners(
		pixmap,
		layout,
		rect,
		[radius; 4],
		&paint_for(color, alpha),
		clip,
	);
}

/// Fills a rectangle whose corners, clockwise from the top left, are rounded
/// by `radii`.
///
/// Anti-aliasing a path costs for every row it spans, so only the rounded
/// ends are filled as paths, and the straight stretch between them as a
/// rectangle, which costs far less. That stretch starts and ends on whole
/// pixels, so the pieces meet without a seam.
fn fill_corners(
	pixmap: &mut Pixmap,
	layout: &Layout,
	(x, y, w, h): (f32, f32, f32, f32),
	radii: [f32; 4],
	paint: &Paint,
	clip: Option<&Mask>,
) {
	let s = layout.scale;
	let (x, y, w, h) = (x * s, y * s, w * s, h * s);
	let [tl, tr, br, bl] = radii.map(|r| (r * s).min(w / 2.0).min(h / 2.0).max(0.0));
	let mut path = |rect, radii| {
		if let Some(path) = pixel_corner_path(rect, radii) {
			pixmap.fill_path(&path, paint, FillRule::Winding, Transform::identity(), clip);
		}
	};
	// Split along the longer side, where the straight stretch is.
	let (start, end, from, to) = if h >= w {
		(y, y + h, tl.max(tr), bl.max(br))
	} else {
		(x, x + w, tl.max(bl), tr.max(br))
	};
	let (a, b) = ((start + from).ceil(), (end - to).floor());
	if b - a < 1.0 {
		path((x, y, w, h), [tl, tr, br, bl]);
		return;
	}
	let middle = if h >= w {
		path((x, y, w, a - y), [tl, tr, 0.0, 0.0]);
		path((x, b, w, y + h - b), [0.0, 0.0, br, bl]);
		Rect::from_xywh(x, a, w, b - a)
	} else {
		path((x, y, a - x, h), [tl, 0.0, 0.0, bl]);
		path((b, y, x + w - b, h), [0.0, tr, br, 0.0]);
		Rect::from_xywh(a, y, b - a, h)
	};
	if let Some(middle) = middle {
		pixmap.fill_rect(middle, paint, Transform::identity(), clip);
	}
}

fn stroke_rounded(
	pixmap: &mut Pixmap,
	layout: &Layout,
	rect: (f32, f32, f32, f32),
	radius: f32,
	color: Color,
	width: f32,
) {
	if let Some(path) = rounded_path(layout, rect, radius) {
		let stroke = Stroke {
			width: width * layout.scale,
			..Stroke::default()
		};
		pixmap.stroke_path(
			&path,
			&paint_for(color, 1.0),
			&stroke,
			Transform::identity(),
			None,
		);
	}
}

/// Source-over blends a glyph coverage rectangle onto the (premultiplied)
/// pixmap.
fn blend_rect(pixmap: &mut Pixmap, x: i32, y: i32, w: u32, h: u32, color: TextColor) {
	let (width, height) = (pixmap.width() as i32, pixmap.height() as i32);
	let alpha = color.a() as u32;
	if alpha == 0 {
		return;
	}
	let data = pixmap.data_mut();

	for row in y.max(0)..(y + h as i32).min(height) {
		for column in x.max(0)..(x + w as i32).min(width) {
			let at = (row * width + column) as usize * 4;
			let inverse = 255 - alpha;
			for (offset, channel) in [color.r(), color.g(), color.b()].into_iter().enumerate() {
				let source = channel as u32 * alpha / 255;
				data[at + offset] = (source + data[at + offset] as u32 * inverse / 255) as u8;
			}
			data[at + 3] = (alpha + data[at + 3] as u32 * inverse / 255) as u8;
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::dock::model::Card;

	fn segment(start_min: i32, end_min: i32) -> Segment {
		let card = Card {
			title: "Standup".into(),
			when: "09:00 – 09:30".into(),
			lines: vec!["Room 4".into()],
		};
		Segment {
			id: format!("{start_min}-{end_min}"),
			start_min,
			end_min,
			color: Color::from_rgb(0.2, 0.4, 0.9),
			completed: false,
			priority: 0,
			full: Card {
				lines: vec!["Room 4".into(), "Everything else".into()],
				..card.clone()
			},
			card,
			join: None,
		}
	}

	/// A segment of its own colour and title.
	fn colored(id: &str, start_min: i32, end_min: i32, color: Color) -> Segment {
		let mut segment = segment(start_min, end_min);
		segment.id = id.into();
		segment.color = color;
		segment.card.title = id.into();
		segment.card.lines.push(CLICK_HINT.into());
		segment
	}

	/// A scene of `segments` and their `overlaps` on a left strip, with
	/// nothing hovered or pinned.
	fn plain<'a>(segments: &'a [Segment], overlaps: &'a [Overlap]) -> Scene<'a> {
		Scene {
			segments,
			overlaps,
			now_minute: None,
			hovered: None,
			hovered_overlap: None,
			pinned: None,
			pinned_overlap: None,
			list_open: false,
			day_offset_min: 0,
			hour_lines: false,
			button_hovered: false,
			add_hovered: false,
			hovered_control: None,
			back_label: "",
			side: DockSide::Left,
			palette: palette(),
		}
	}

	/// A pixel's colour, undoing the red and blue swap of the pixmap.
	fn rgb(pixmap: &Pixmap, x: u32, y: u32) -> [u8; 3] {
		let pixel = pixmap.pixel(x, y).unwrap();
		[pixel.blue(), pixel.green(), pixel.red()]
	}

	fn near(actual: [u8; 3], color: Color) -> bool {
		let [r, g, b, _] = color.into_rgba8();
		actual
			.iter()
			.zip([r, g, b])
			.all(|(&a, e)| a.abs_diff(e) <= 3)
	}

	const RED: Color = Color::from_rgb(1.0, 0.0, 0.0);
	const BLUE: Color = Color::from_rgb(0.0, 0.0, 1.0);
	const GREEN: Color = Color::from_rgb(0.0, 1.0, 0.0);

	#[test]
	fn an_overlap_shows_a_stripe_of_every_colour_in_it() {
		let config = DockConfig {
			width: 30,
			..DockConfig::default()
		};
		let layout = Layout::new(&config, 316, 1440, 1);
		let (width, height) = layout.pixel_size();
		let segments = [
			colored("back", 600, 720, RED),
			colored("front", 660, 780, BLUE),
		];
		let overlaps = crate::dock::model::overlaps(&segments);
		let mut pixmap = Pixmap::new(width, height).unwrap();

		Renderer::default().paint(&layout, &plain(&segments, &overlaps), &mut pixmap);

		let columns =
			(layout.content_x as u32 + 2)..(layout.content_x + layout.content_width) as u32 - 2;
		let colours_at = |minute: f32| {
			let y = layout.along_of(minute) as u32;
			columns
				.clone()
				.map(|x| rgb(&pixmap, x, y))
				.collect::<Vec<_>>()
		};
		let inside = colours_at(690.0);
		assert!(inside.iter().any(|&c| near(c, RED)), "{inside:?}");
		assert!(inside.iter().any(|&c| near(c, BLUE)), "{inside:?}");
		// Where only one event is, it is just that event.
		assert!(colours_at(630.0).iter().all(|&c| near(c, RED)));
		assert!(colours_at(750.0).iter().all(|&c| near(c, BLUE)));
	}

	#[test]
	fn overlaps_that_touch_lean_opposite_ways() {
		let config = DockConfig {
			width: 30,
			..DockConfig::default()
		};
		let layout = Layout::new(&config, 316, 1440, 1);
		let (width, height) = layout.pixel_size();
		let segments = [
			colored("a", 600, 690, RED),
			colored("b", 630, 720, BLUE),
			colored("c", 660, 750, GREEN),
		];
		let overlaps = crate::dock::model::overlaps(&segments);
		assert_eq!(
			overlaps.iter().map(|o| o.flipped).collect::<Vec<_>>(),
			[false, true, false]
		);
		let mut pixmap = Pixmap::new(width, height).unwrap();

		Renderer::default().paint(&layout, &plain(&segments, &overlaps), &mut pixmap);

		// Along a stripe the colour holds; across it, it changes. `step` is
		// which way down the stripe goes for one pixel right.
		let follows = |overlap: &Overlap, step: i32| {
			let (x, y, w, h) = layout.overlap_rect(overlap);
			let (mut along, mut across) = (true, false);
			for py in (y as i32 + 3)..(y + h) as i32 - 3 {
				for px in (x as i32 + 1)..(x + w) as i32 - 2 {
					let here = rgb(&pixmap, px as u32, py as u32);
					along &= here == rgb(&pixmap, px as u32 + 1, (py + step) as u32);
					across |= here != rgb(&pixmap, px as u32 + 1, (py - step) as u32);
				}
			}
			along && across
		};
		// `/`, then `\`, then `/` again.
		assert!(follows(&overlaps[0], -1));
		assert!(follows(&overlaps[1], 1));
		assert!(follows(&overlaps[2], -1));
		assert!(!follows(&overlaps[1], -1));
	}

	#[test]
	fn hovering_an_overlap_outlines_the_event_on_top_and_the_overlap() {
		let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
		let (width, height) = layout.pixel_size();
		let segments = [
			colored("back", 600, 720, RED),
			colored("front", 660, 780, BLUE),
		];
		let overlaps = crate::dock::model::overlaps(&segments);
		let palette = palette();
		let mut pixmap = Pixmap::new(width, height).unwrap();

		let x = (layout.content_x + 0.5) as f64;
		let y = layout.along_of(690.0);
		let hovered = Scene {
			hovered: Some(1),
			hovered_overlap: layout.hit_overlap(&overlaps, x, y as f64),
			..plain(&segments, &overlaps)
		};
		assert_eq!(hovered.hovered_overlap, Some(0));
		Renderer::default().paint(&layout, &hovered, &mut pixmap);

		// The event's border runs along the edge, the overlap's inside it.
		let edge = layout.content_x as u32;
		assert!(near(rgb(&pixmap, edge, y as u32), palette.text));
		assert!(near(rgb(&pixmap, edge + 1, y as u32), palette.accent));
		// Past the overlap there is only the event's border.
		let below = layout.along_of(750.0) as u32;
		assert!(near(rgb(&pixmap, edge, below), palette.text));
		assert!(near(rgb(&pixmap, edge + 1, below), BLUE));
	}

	#[test]
	fn an_overlap_card_names_its_events_in_tabs_that_a_pinned_card_lets_you_pick() {
		let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
		let (width, height) = layout.pixel_size();
		let segments = [
			colored("back", 600, 720, RED),
			colored("front", 660, 780, BLUE),
		];
		let overlaps = crate::dock::model::overlaps(&segments);
		let mut renderer = Renderer::default();
		let mut pixmap = Pixmap::new(width, height).unwrap();

		let hovering = Scene {
			hovered: Some(1),
			hovered_overlap: Some(0),
			..plain(&segments, &overlaps)
		};
		renderer.paint(&layout, &hovering, &mut pixmap);
		// A hover card cannot be reached, so it says how to switch instead.
		assert!(renderer.controls().is_empty());
		let shown = &renderer.cards.last().unwrap().0.card;
		assert_eq!(shown.title, "front");
		assert_eq!(
			shown.lines.last().map(String::as_str),
			Some("Click, then pick another tab")
		);

		let pinned = Scene {
			pinned: Some(0),
			pinned_overlap: Some(0),
			..plain(&segments, &overlaps)
		};
		renderer.paint(&layout, &pinned, &mut pixmap);
		assert_eq!(renderer.cards.last().unwrap().0.card, segments[0].full);
		let (tx, ty, tw, th) = renderer.control_rect(Control::Tab(1)).unwrap();
		let (front_x, _, _, _) = renderer.control_rect(Control::Tab(0)).unwrap();
		assert!(front_x < tx);
		// The card sits level with the overlap, beside the strip.
		let (card_x, card_y, _, _) = layout.card_rect(layout.along_of(660.0), 0.0);
		assert!(tx > card_x && ty >= card_y);
		let (cx, cy) = ((tx + tw / 2.0) as f64, (ty + th / 2.0) as f64);
		assert_eq!(renderer.hit_control(cx, cy), Some(Control::Tab(1)));
		assert_eq!(renderer.control_rect(Control::Dropdown), None);
	}

	#[test]
	fn over_the_overlap_it_was_pinned_from_the_chosen_tab_has_the_border() {
		let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
		let (width, height) = layout.pixel_size();
		let segments = [
			colored("back", 600, 720, RED),
			colored("front", 660, 780, BLUE),
		];
		let overlaps = crate::dock::model::overlaps(&segments);
		let palette = palette();
		let mut pixmap = Pixmap::new(width, height).unwrap();

		// `front` is on top, but the `back` tab was chosen.
		let scene = Scene {
			hovered: Some(1),
			hovered_overlap: Some(0),
			pinned: Some(0),
			pinned_overlap: Some(0),
			..plain(&segments, &overlaps)
		};
		Renderer::default().paint(&layout, &scene, &mut pixmap);

		let edge = layout.content_x as u32;
		// Above the overlap only `back` is, and its border is the hovered one.
		assert!(near(
			rgb(&pixmap, edge, layout.along_of(630.0) as u32),
			palette.text
		));
		// Below it only `front` is, which has no border.
		assert!(near(
			rgb(&pixmap, edge, layout.along_of(750.0) as u32),
			BLUE
		));
	}

	#[test]
	fn more_than_three_overlapping_events_get_a_dropdown() {
		let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
		let (width, height) = layout.pixel_size();
		let segments: Vec<_> = ["a", "b", "c", "d"]
			.iter()
			.map(|id| colored(id, 600, 660, RED))
			.collect();
		let overlaps = crate::dock::model::overlaps(&segments);
		assert_eq!(overlaps[0].members.len(), MAX_TABS + 1);
		let mut renderer = Renderer::default();
		let mut pixmap = Pixmap::new(width, height).unwrap();
		let pinned = |list_open| Scene {
			pinned: Some(3),
			pinned_overlap: Some(0),
			list_open,
			..plain(&segments, &overlaps)
		};

		renderer.paint(&layout, &pinned(false), &mut pixmap);
		let closed: Vec<_> = renderer.controls().iter().map(|(c, _)| *c).collect();
		assert_eq!(closed, [Control::Dropdown]);

		renderer.paint(&layout, &pinned(true), &mut pixmap);
		let open: Vec<_> = renderer.controls().iter().map(|(c, _)| *c).collect();
		assert_eq!(
			open,
			[
				Control::Dropdown,
				Control::Choice(0),
				Control::Choice(1),
				Control::Choice(2),
				Control::Choice(3),
			]
		);
		// The list sits under the dropdown, one row after another.
		let (_, dropdown_y, _, dropdown_h) = renderer.control_rect(Control::Dropdown).unwrap();
		let (_, first_y, _, first_h) = renderer.control_rect(Control::Choice(0)).unwrap();
		let (_, second_y, _, _) = renderer.control_rect(Control::Choice(1)).unwrap();
		assert!(first_y >= dropdown_y + dropdown_h);
		assert_eq!(second_y, first_y + first_h);
	}

	#[test]
	fn the_pinned_card_shows_while_the_pointer_is_over_what_it_was_pinned_from() {
		// Any event in the overlap it was opened from.
		assert!(over_pinned((Some(1), Some(0)), (Some(0), Some(0))));
		assert!(!over_pinned((Some(0), Some(1)), (Some(0), Some(0))));
		// Its own event outside any overlap.
		assert!(over_pinned((Some(0), None), (Some(0), None)));
		assert!(!over_pinned((Some(0), Some(0)), (Some(0), None)));
		assert!(!over_pinned((Some(1), None), (Some(0), None)));
		// Nothing at all.
		assert!(!over_pinned((None, None), (Some(0), None)));
		assert!(!over_pinned((Some(0), None), (None, None)));
	}

	#[test]
	fn rounded_borders_survive_controls_and_repaints_on_every_edge() {
		for side in [
			DockSide::Left,
			DockSide::Right,
			DockSide::Top,
			DockSide::Bottom,
		] {
			for scale in [1, 2] {
				let config = DockConfig {
					side,
					width: 30,
					border_radius: 15.0,
					border_width: 4.0,
					..DockConfig::default()
				};
				let layout = Layout::new(&config, 300, 300, scale);
				let (width, height) = layout.pixel_size();
				let mut pixmap = Pixmap::new(width, height).unwrap();
				let scene = Scene {
					segments: &[],
					overlaps: &[],
					now_minute: Some(0.0),
					hovered: None,
					hovered_overlap: None,
					pinned: None,
					pinned_overlap: None,
					list_open: false,
					day_offset_min: 0,
					hour_lines: true,
					button_hovered: false,
					add_hovered: false,
					hovered_control: None,
					back_label: "",
					side,
					palette: palette(),
				};
				let mut renderer = Renderer::default();
				renderer.paint(&layout, &scene, &mut pixmap);
				let first = pixmap.clone();
				renderer.paint(&layout, &scene, &mut pixmap);
				assert_eq!(
					first.data(),
					pixmap.data(),
					"repaint must not accumulate edge alpha"
				);

				// Build the expected border without any content. Controls
				// must never change the pixels outside the content outline.
				let mut border = Pixmap::new(width, height).unwrap();
				let (x, y, w, h) = layout.strip_rect();
				fill_rounded(
					&mut border,
					&layout,
					(x, y, w, h),
					15.0,
					layout.border_color,
					1.0,
				);
				for (cx, cy) in [(x + 15.0, y + 15.0), (x + w - 15.0, y + h - 15.0)] {
					for py in ((cy - 15.0) as u32 * scale)..((cy + 15.0) as u32 * scale) {
						for px in ((cx - 15.0) as u32 * scale)..((cx + 15.0) as u32 * scale) {
							let dx = (px as f32 + 0.5) / scale as f32 - cx;
							let dy = (py as f32 + 0.5) / scale as f32 - cy;
							if dx * (cx - (x + w / 2.0)).signum() >= 0.0
								&& dy * (cy - (y + h / 2.0)).signum() >= 0.0
								&& dx.hypot(dy) > 13.0
							{
								assert_eq!(
									pixmap.pixel(px, py),
									border.pixel(px, py),
									"{side:?} at {px},{py}"
								);
							}
						}
					}
				}
			}
		}
	}

	#[test]
	fn task_button_fits_every_edge_and_scale() {
		for side in [
			DockSide::Left,
			DockSide::Right,
			DockSide::Top,
			DockSide::Bottom,
		] {
			let config = DockConfig {
				side,
				..DockConfig::default()
			};
			let (w, h) = if side.is_vertical() {
				(316, 800)
			} else {
				(800, 316)
			};
			for scale in [1, 2] {
				let layout = Layout::new(&config, w, h, scale);
				let (x, y, bw, bh) = layout.add_rect();
				assert!(layout.hit_add((x + bw / 2.0) as f64, (y + bh / 2.0) as f64));
				assert_eq!(
					layout.hit(
						&[segment(0, 1440)],
						(x + bw / 2.0) as f64,
						(y + bh / 2.0) as f64
					),
					None
				);
			}
		}
	}

	#[test]
	fn hour_lines_cross_the_strip_only_when_asked() {
		let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
		let (width, height) = layout.pixel_size();
		let scene = |hour_lines| Scene {
			segments: &[],
			overlaps: &[],
			now_minute: None,
			hovered: None,
			hovered_overlap: None,
			pinned: None,
			pinned_overlap: None,
			list_open: false,
			day_offset_min: 0,
			hour_lines,
			button_hovered: false,
			add_hovered: false,
			hovered_control: None,
			back_label: "",
			side: DockSide::Left,
			palette: palette(),
		};
		// One o'clock sits 60 minutes into the day.
		let y = layout.along_of(60.0).floor() as u32;

		let mut off = Pixmap::new(width, height).unwrap();
		Renderer::default().paint(&layout, &scene(false), &mut off);
		let mut on = Pixmap::new(width, height).unwrap();
		Renderer::default().paint(&layout, &scene(true), &mut on);

		// The reserved footer changes the fractional position; a one-pixel
		// hour line may rasterize to either neighbouring pixel.
		assert!((y.saturating_sub(1)..=y + 1).any(|row| on.pixel(5, row) != off.pixel(5, row)));
		assert_eq!(on.pixel(5, y + 10), off.pixel(5, y + 10));
		assert_eq!(on.pixel(150, y).unwrap().alpha(), 0);
	}

	#[test]
	fn a_pinned_card_stays_after_the_pointer_leaves_and_is_the_full_one() {
		let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
		let (width, height) = layout.pixel_size();
		let segments = [segment(600, 630)];
		let scene = |hovered, pinned| Scene {
			segments: &segments,
			overlaps: &[],
			now_minute: None,
			hovered,
			hovered_overlap: None,
			pinned,
			pinned_overlap: None,
			list_open: false,
			day_offset_min: 0,
			hour_lines: false,
			button_hovered: false,
			add_hovered: false,
			hovered_control: None,
			back_label: "",
			side: DockSide::Left,
			palette: palette(),
		};
		let mut renderer = Renderer::default();
		let mut pixmap = Pixmap::new(width, height).unwrap();

		renderer.paint(&layout, &scene(None, Some(0)), &mut pixmap);
		assert_eq!(pixmap.pixel(150, 615).unwrap().alpha(), 255);
		let shown = renderer.cards.last().unwrap().0.card.clone();
		assert_eq!(shown, segments[0].full);

		renderer.paint(&layout, &scene(Some(0), None), &mut pixmap);
		assert_eq!(renderer.cards.last().unwrap().0.card, segments[0].card);

		renderer.paint(&layout, &scene(None, None), &mut pixmap);
		assert_eq!(pixmap.pixel(150, 615).unwrap().alpha(), 0);
	}

	#[test]
	fn only_a_pinned_card_has_a_join_button_and_it_sits_under_the_time() {
		let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
		let (width, height) = layout.pixel_size();
		let mut segments = [segment(600, 630)];
		segments[0].join = Some(Join {
			label: "Open in Zoom".into(),
			url: "https://acme.zoom.us/j/1".into(),
		});
		let scene = |segments, hovered, pinned, join_hovered: bool| Scene {
			segments,
			overlaps: &[],
			now_minute: None,
			hovered,
			hovered_overlap: None,
			pinned,
			pinned_overlap: None,
			list_open: false,
			day_offset_min: 0,
			hour_lines: false,
			button_hovered: false,
			add_hovered: false,
			hovered_control: join_hovered.then_some(Control::Join),
			back_label: "",
			side: DockSide::Left,
			palette: palette(),
		};
		let mut renderer = Renderer::default();
		let mut pixmap = Pixmap::new(width, height).unwrap();

		renderer.paint(
			&layout,
			&scene(&segments, Some(0), None, false),
			&mut pixmap,
		);
		assert_eq!(renderer.control_rect(Control::Join), None);

		renderer.paint(
			&layout,
			&scene(&segments, None, Some(0), false),
			&mut pixmap,
		);
		let (x, y, w, h) = renderer.control_rect(Control::Join).unwrap();
		let (card_x, card_y, _, _) = layout.card_rect(layout.segment_rect(&segments[0]).1, 0.0);
		assert_eq!(x, card_x + CARD_PADDING);
		assert!(y > card_y + CARD_PADDING + TITLE_SIZE);
		assert_eq!(h, JOIN_HEIGHT);
		let (cx, cy) = ((x + w / 2.0) as f64, (y + 2.0) as f64);
		assert_eq!(renderer.hit_control(cx, cy), Some(Control::Join));
		assert_eq!(renderer.hit_control(cx, (y - 2.0) as f64), None);
		let resting = pixmap
			.pixel((x + 3.0) as u32, (y + h / 2.0) as u32)
			.unwrap();

		renderer.paint(&layout, &scene(&segments, None, Some(0), true), &mut pixmap);
		let hovered = pixmap
			.pixel((x + 3.0) as u32, (y + h / 2.0) as u32)
			.unwrap();
		assert_ne!(resting, hovered);

		// Hovering another span covers the pinned card, and its button goes.
		let mut two = [segments[0].clone(), segment(900, 930)];
		two[1].id = "other".into();
		renderer.paint(&layout, &scene(&two, Some(1), Some(0), false), &mut pixmap);
		assert_eq!(renderer.control_rect(Control::Join), None);

		let bare = [segment(600, 630)];
		renderer.paint(&layout, &scene(&bare, None, Some(0), false), &mut pixmap);
		assert_eq!(renderer.control_rect(Control::Join), None);
	}

	fn palette() -> Palette {
		Palette::from_theme(&iced::Theme::Light)
	}

	#[test]
	fn the_strip_hugs_the_chosen_edge() {
		let mut config = DockConfig::default();
		let left = Layout::new(&config, 316, 1000, 1);
		assert_eq!((left.strip_x, left.card_rect(0.0, 100.0).0), (0.0, 16.0));

		config.side = DockSide::Right;
		let right = Layout::new(&config, 316, 1000, 1);
		assert_eq!((right.strip_x, right.card_rect(0.0, 100.0).0), (306.0, 0.0));

		config.side = DockSide::Top;
		let top = Layout::new(&config, 1000, 316, 1);
		assert_eq!((top.strip_y, top.card_rect(0.0, 100.0).1), (0.0, 16.0));

		config.side = DockSide::Bottom;
		let bottom = Layout::new(&config, 1000, 316, 1);
		assert_eq!(
			(bottom.strip_y, bottom.card_rect(0.0, 100.0).1),
			(306.0, 200.0)
		);
	}

	#[test]
	fn the_border_sits_inside_the_strip() {
		let config = DockConfig::default();
		let layout = Layout::new(&config, 316, 1000, 1);

		assert_eq!(layout.border_width, 1.0);
		assert_eq!((layout.content_x, layout.content_y), (1.0, 1.0));
		assert_eq!(layout.content_width, 8.0);
	}

	#[test]
	fn a_two_pixel_strip_still_has_a_pixel_for_events() {
		let config = DockConfig {
			width: 2,
			..DockConfig::default()
		};
		let layout = Layout::new(&config, 316, 1000, 1);

		assert_eq!(layout.content_width, 1.0);
	}

	#[test]
	fn the_border_paints_around_the_background() {
		let config = DockConfig {
			border_color: crate::hex::HexColor(Color::from_rgb(0.0, 1.0, 0.0)),
			..DockConfig::default()
		};
		let layout = Layout::new(&config, 316, 1000, 1);
		let (width, height) = layout.pixel_size();
		let mut pixmap = Pixmap::new(width, height).unwrap();
		let scene = Scene {
			segments: &[],
			overlaps: &[],
			now_minute: None,
			hovered: None,
			hovered_overlap: None,
			pinned: None,
			pinned_overlap: None,
			list_open: false,
			day_offset_min: 0,
			hour_lines: false,
			button_hovered: false,
			add_hovered: false,
			hovered_control: None,
			back_label: "",
			side: DockSide::Left,
			palette: palette(),
		};

		Renderer::default().paint(&layout, &scene, &mut pixmap);

		let border = pixmap.pixel(0, 300).unwrap();
		assert_eq!((border.blue(), border.green()), (0, 255));
		let background = pixmap.pixel(1, 300).unwrap();
		assert_eq!(background.alpha(), 255);
		assert_ne!((background.blue(), background.green()), (0, 255));
	}

	#[test]
	fn a_horizontal_strip_runs_left_to_right_and_its_card_hangs_below() {
		let config = DockConfig {
			side: DockSide::Top,
			..DockConfig::default()
		};
		let layout = Layout::new(&config, 1000, 316, 1);
		let segment = segment(600, 630);

		let (x, y, w, h) = layout.segment_rect(&segment);
		assert_eq!((y, h), (layout.content_y, layout.content_height));
		assert!(x > layout.button_rect().0 + layout.button_rect().2);
		assert!(w > 0.0);
		assert_eq!(layout.hit(&[segment], f64::from(x) + 1.0, 5.0), Some(0));

		// A top strip puts its card underneath the strip.
		assert_eq!(layout.card_rect(x, 100.0).1, 16.0);
	}

	#[test]
	fn hits_are_limited_to_the_strip_and_the_segment() {
		let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
		let segments = [segment(60, 120)];

		assert_eq!(layout.hit(&segments, 5.0, 90.0), Some(0));
		assert_eq!(layout.hit(&segments, 5.0, 140.0), None);
		assert_eq!(layout.hit(&segments, 50.0, 90.0), None);
	}

	#[test]
	fn hit_returns_the_segment_that_is_painted_last() {
		let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
		let mut bottom = segment(600, 660);
		bottom.id = "bottom".into();
		let mut top = segment(600, 660);
		top.id = "top".into();
		// Back to front: `top` is the last element and so sits on top.
		let segments = [bottom, top];

		let (_, y, _, h) = layout.segment_rect(&segments[1]);

		assert_eq!(layout.hit(&segments, 5.0, (y + h / 2.0) as f64), Some(1));
	}

	#[test]
	fn minute_at_inverts_along_of() {
		let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
		let y = layout.along_of(600.0);

		let minute = layout
			.minute_at((layout.content_x + 1.0) as f64, y as f64)
			.unwrap();

		assert!((minute - 600.0).abs() < 0.01);
	}

	#[test]
	fn a_window_of_the_day_fills_the_strip_between_the_buttons() {
		let whole = Layout::new(&DockConfig::default(), 316, 1440, 1);
		let window = DayWindow::new(120.0, 720.0).unwrap();
		let layout = whole.with_window(window);

		// Its ends sit where midnight and the next midnight sit on the whole day.
		assert_eq!(layout.along_of(120.0), whole.along_of(0.0));
		assert_eq!(layout.along_of(720.0), whole.along_of(DAY_MINUTES as f32));
		let x = (layout.content_x + 1.0) as f64;
		let minute = layout.minute_at(x, layout.along_of(300.0) as f64).unwrap();
		assert!((minute - 300.0).abs() < 0.01);

		// Outside the window nothing is drawn or hovered; across its edge a
		// segment is cut off at the edge.
		let segments = [segment(0, 60), segment(60, 180)];
		assert!(!layout.shows(&segments[0]));
		let (_, top, _, height) = layout.segment_rect(&segments[1]);
		assert_eq!(top, layout.along_of(120.0));
		assert!((top + height - layout.along_of(180.0)).abs() < 0.01);
		assert_eq!(
			layout.hit(&segments, x, layout.along_of(150.0) as f64),
			Some(1)
		);
	}

	#[test]
	fn a_window_hides_the_hours_and_the_now_line_outside_it() {
		let layout = Layout::new(&DockConfig::default(), 316, 1440, 1)
			.with_window(DayWindow::new(120.0, 720.0).unwrap());
		let (width, height) = layout.pixel_size();
		let scene = |now_minute, hour_lines| Scene {
			segments: &[],
			overlaps: &[],
			now_minute,
			hovered: None,
			hovered_overlap: None,
			pinned: None,
			pinned_overlap: None,
			list_open: false,
			day_offset_min: 0,
			hour_lines,
			button_hovered: false,
			add_hovered: false,
			hovered_control: None,
			back_label: "",
			side: DockSide::Left,
			palette: palette(),
		};
		let paint = |scene: &Scene| {
			let mut pixmap = Pixmap::new(width, height).unwrap();
			Renderer::default().paint(&layout, scene, &mut pixmap);
			pixmap
		};
		let empty = paint(&scene(None, false));

		// "Now" is past the window, so the strip is as if there were none.
		assert_eq!(paint(&scene(Some(900.0), false)).data(), empty.data());
		let now = paint(&scene(Some(600.0), false));
		let y = layout.along_of(600.0).floor() as u32;
		assert_ne!(now.pixel(5, y), empty.pixel(5, y));

		// Three o'clock is inside, one o'clock is not drawn at all.
		let lines = paint(&scene(None, true));
		let y = layout.along_of(180.0).floor() as u32;
		assert!(
			(y.saturating_sub(1)..=y + 1).any(|row| lines.pixel(5, row) != empty.pixel(5, row))
		);
		let rows_changed = (0..height)
			.filter(|&row| lines.pixel(5, row) != empty.pixel(5, row))
			.count();
		// Nine hours strictly between 02:00 and 12:00, a pixel or two each.
		assert!((9..=18).contains(&rows_changed), "{rows_changed}");
	}

	#[test]
	fn the_back_button_sits_at_the_start_and_inside_the_strip_width() {
		let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
		let (x, y, w, h) = layout.button_rect();

		assert_eq!((x, y, w, h), (1.0, 1.0, 8.0, 8.0));
		assert!(layout.hit_button(5.0, 5.0));
		assert!(!layout.hit_button(5.0, 11.0));
		assert!(!layout.hit_button(50.0, 5.0));
	}

	#[test]
	fn the_day_starts_below_the_button() {
		let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
		let midnight = segment(0, 30);

		let (_, top, _, _) = layout.segment_rect(&midnight);

		assert!(top >= layout.button_rect().3);
		assert_eq!(layout.hit(&[midnight], 5.0, 5.0), None);
	}

	#[test]
	fn hovering_the_back_button_shows_what_it_opens() {
		let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
		let (width, height) = layout.pixel_size();
		let mut pixmap = Pixmap::new(width, height).unwrap();
		let scene = Scene {
			segments: &[],
			overlaps: &[],
			now_minute: None,
			hovered: None,
			hovered_overlap: None,
			pinned: None,
			pinned_overlap: None,
			list_open: false,
			day_offset_min: 0,
			hour_lines: false,
			button_hovered: true,
			add_hovered: false,
			hovered_control: None,
			back_label: "Open the side panel",
			side: DockSide::Left,
			palette: palette(),
		};

		Renderer::default().paint(&layout, &scene, &mut pixmap);

		let accent = scene.palette.accent.into_rgba8();
		let corner = pixmap.pixel(3, 5).unwrap();
		assert_eq!(corner.alpha(), 255);
		assert_eq!(corner.blue(), accent[0]);
		assert_eq!(pixmap.pixel(150, 20).unwrap().alpha(), 255);
		assert_eq!(pixmap.pixel(150, 700).unwrap().alpha(), 0);
	}

	#[test]
	fn tiny_segments_stay_hoverable() {
		let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
		let (_, _, _, height) = layout.segment_rect(&segment(60, 61));

		assert!(height >= MIN_SEGMENT_HEIGHT);
	}

	#[test]
	fn gaps_are_background_and_the_rest_of_the_surface_is_clear() {
		let config = DockConfig::default();
		let layout = Layout::new(&config, 316, 1440, 1);
		let (width, height) = layout.pixel_size();
		let mut pixmap = Pixmap::new(width, height).unwrap();
		let scene = Scene {
			segments: &[segment(60, 120)],
			overlaps: &[],
			now_minute: Some(600.0),
			hovered: None,
			hovered_overlap: None,
			pinned: None,
			pinned_overlap: None,
			list_open: false,
			day_offset_min: 0,
			hour_lines: false,
			button_hovered: false,
			add_hovered: false,
			hovered_control: None,
			back_label: "Open the side panel",
			side: DockSide::Left,
			palette: palette(),
		};

		Renderer::default().paint(&layout, &scene, &mut pixmap);

		let at = |x: u32, y: u32| pixmap.pixel(x, y).unwrap();
		// A gap in the strip is the opaque background colour.
		let gap = at(5, 300);
		assert_eq!(gap.alpha(), 255);
		let background = scene.palette.background.into_rgba8();
		assert_eq!(
			(gap.blue(), gap.green(), gap.red()),
			(background[0], background[1], background[2])
		);
		// The segment is its own colour.
		assert_ne!(at(5, 90), gap);
		// The "now" line is the danger colour.
		let now = scene.palette.now.into_rgba8();
		let now_y = layout.along_of(600.0).floor() as u32;
		assert_eq!(at(5, now_y).blue(), now[0]);
		// Beyond the strip nothing is painted, so clicks and eyes pass through.
		assert_eq!(at(100, 300).alpha(), 0);
	}

	#[test]
	fn hovering_draws_a_card_beside_the_segment() {
		let config = DockConfig::default();
		let layout = Layout::new(&config, 316, 1440, 1);
		let (width, height) = layout.pixel_size();
		let mut pixmap = Pixmap::new(width, height).unwrap();
		let scene = Scene {
			segments: &[segment(600, 630)],
			overlaps: &[],
			now_minute: None,
			hovered: Some(0),
			hovered_overlap: None,
			pinned: None,
			pinned_overlap: None,
			list_open: false,
			day_offset_min: 0,
			hour_lines: false,
			button_hovered: false,
			add_hovered: false,
			hovered_control: None,
			back_label: "Open the side panel",
			side: DockSide::Left,
			palette: palette(),
		};

		Renderer::default().paint(&layout, &scene, &mut pixmap);

		assert_eq!(pixmap.pixel(150, 615).unwrap().alpha(), 255);
		assert_eq!(pixmap.pixel(150, 100).unwrap().alpha(), 0);
	}

	#[test]
	fn moving_off_a_card_clears_it_and_only_damages_what_changed() {
		let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
		let (width, height) = layout.pixel_size();
		let mut pixmap = Pixmap::new(width, height).unwrap();
		let segments = [segment(600, 630)];
		let scene = |hovered| Scene {
			segments: &segments,
			overlaps: &[],
			now_minute: None,
			hovered,
			hovered_overlap: None,
			pinned: None,
			pinned_overlap: None,
			list_open: false,
			day_offset_min: 0,
			hour_lines: false,
			button_hovered: false,
			add_hovered: false,
			hovered_control: None,
			back_label: "Open the side panel",
			side: DockSide::Left,
			palette: palette(),
		};
		let mut renderer = Renderer::default();

		let covers = |damage: &[PixelRect], x: i32, y: i32| {
			damage
				.iter()
				.any(|r| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height)
		};

		let hovered = renderer.paint(&layout, &scene(Some(0)), &mut pixmap);
		assert_eq!(pixmap.pixel(150, 615).unwrap().alpha(), 255);
		assert!(covers(&hovered, 150, 615));

		let left = renderer.paint(&layout, &scene(None), &mut pixmap);
		assert_eq!(pixmap.pixel(150, 615).unwrap().alpha(), 0);
		assert!(covers(&left, 150, 615));
		assert!(!covers(&left, 150, 100));

		let idle = renderer.paint(&layout, &scene(None), &mut pixmap);
		assert_eq!(idle.len(), 1);
		assert!(!covers(&idle, 150, 615));
	}

	#[test]
	fn the_same_card_is_only_shaped_once() {
		let layout = Layout::new(&DockConfig::default(), 316, 1440, 1);
		let (width, height) = layout.pixel_size();
		let mut pixmap = Pixmap::new(width, height).unwrap();
		let segments = [segment(600, 630), segment(700, 730)];
		let mut renderer = Renderer::default();

		for hovered in [0, 1, 0, 1, 0] {
			let scene = Scene {
				segments: &segments,
				overlaps: &[],
				now_minute: None,
				hovered: Some(hovered),
				hovered_overlap: None,
				pinned: None,
				pinned_overlap: None,
				list_open: false,
				day_offset_min: 0,
				hour_lines: false,
				button_hovered: false,
				add_hovered: false,
				hovered_control: None,
				back_label: "Open the side panel",
				side: DockSide::Left,
				palette: palette(),
			};
			renderer.paint(&layout, &scene, &mut pixmap);
		}

		// Both segments carry identical card text, so one entry serves both.
		assert_eq!(renderer.cards.len(), 1);
	}

	#[test]
	fn copying_a_patch_leaves_the_rest_of_the_buffer_alone() {
		let mut pixmap = Pixmap::new(4, 2).unwrap();
		pixmap.data_mut().copy_from_slice(&[
			1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, //
			17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32,
		]);
		let mut canvas = [0u8; 32];
		let patch = PixelRect {
			x: 1,
			y: 1,
			width: 2,
			height: 1,
		};

		copy_patch(&pixmap, &mut canvas, patch);

		assert_eq!(&canvas[..20], &[0; 20]);
		assert_eq!(&canvas[20..28], &[21, 22, 23, 24, 25, 26, 27, 28]);
		assert_eq!(&canvas[28..], &[0; 4]);
	}
}
