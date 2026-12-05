//! Navbar line icons, drawn independently of the installed fonts.

use iced::widget::canvas::{self, Frame, Geometry, LineCap, LineJoin, Path, Stroke};
use iced::{Element, Point, Rectangle, Renderer, Size, Theme, mouse};
use timeparagon_core::more_menu::{MASONRY_TILE_RADIUS, MASONRY_TILES};
use timeparagon_core::theme::{calendar_page, life_tree, settings_sliders};

use crate::app::Message;

#[derive(Clone, Copy)]
pub(super) enum Icon {
	Masonry,
	Settings,
	Info,
	/// Life: a tree.
	Tree,
	/// Do and Plan, when the bar is too narrow to spell them out.
	Calendar,
}

pub(super) fn view<'a>(icon: Icon, size: f32, active: bool) -> Element<'a, Message> {
	iced::widget::canvas(NavIcon { icon, active })
		.width(size)
		.height(size)
		.into()
}

struct NavIcon {
	icon: Icon,
	active: bool,
}

impl canvas::Program<Message> for NavIcon {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let scale = bounds.width.min(bounds.height) / 24.0;
		let point = |x, y| Point::new(x * scale, y * scale);
		let palette = theme.extended_palette();
		let color = if self.active {
			palette.primary.weak.text
		} else {
			palette.background.base.text
		};
		let stroke = Stroke {
			style: canvas::Style::Solid(color),
			width: 1.8 * scale,
			line_cap: LineCap::Round,
			line_join: LineJoin::Round,
			..Default::default()
		};
		match self.icon {
			Icon::Masonry => {
				for (item, [x, y, width, height]) in MASONRY_TILES {
					let tile = Path::rounded_rectangle(
						point(x, y),
						Size::new(width * scale, height * scale),
						(MASONRY_TILE_RADIUS * scale).into(),
					);
					frame.fill(&tile, item.color(palette.is_dark));
				}
			}
			Icon::Settings => {
				// Two horizontal sliders (top knob right, bottom knob left),
				// with each active track and knob ring in color and the
				// remaining track in the icon's ink.
				let accents = settings_sliders::colors(palette.is_dark);
				let slider_stroke = |paint| Stroke {
					style: canvas::Style::Solid(paint),
					width: settings_sliders::STROKE_WIDTH * scale,
					..stroke
				};
				for (slider, accent) in settings_sliders::SLIDERS.into_iter().zip(accents) {
					let (active_from, active_to) = slider.active_track();
					let (rest_from, rest_to) = slider.rest_track();
					frame.stroke(
						&Path::line(point(active_from, slider.y), point(active_to, slider.y)),
						slider_stroke(accent),
					);
					frame.stroke(
						&Path::line(point(rest_from, slider.y), point(rest_to, slider.y)),
						slider_stroke(color),
					);
					frame.stroke(
						&Path::circle(
							point(slider.knob_x, slider.y),
							settings_sliders::KNOB_RADIUS * scale,
						),
						slider_stroke(accent),
					);
				}
			}
			Icon::Info => {
				frame.stroke(&Path::circle(point(12.0, 12.0), 10.0 * scale), stroke);
				frame.stroke(&Path::line(point(12.0, 11.0), point(12.0, 17.0)), stroke);
				frame.fill(&Path::circle(point(12.0, 7.5), 1.4 * scale), color);
			}
			Icon::Tree => {
				// A tall, thin tree whose branches end in round clusters of
				// leaves, in three greens so that neighbouring clusters stand
				// apart. The trunk is drawn in the icon's ink.
				let leaves = life_tree::colors(palette.is_dark);
				let trunk = Path::new(|builder| {
					builder.move_to(point(11.0, 23.0));
					builder.line_to(point(12.9, 23.0));
					builder.line_to(point(12.4, 9.0));
					builder.line_to(point(11.6, 9.0));
					builder.close();
				});
				frame.fill(&trunk, color);
				let branches = Path::new(|builder| {
					builder.move_to(point(11.9, 18.2));
					builder.quadratic_curve_to(point(9.0, 17.6), point(7.6, 13.6));
					builder.move_to(point(12.3, 17.2));
					builder.quadratic_curve_to(point(15.0, 16.8), point(16.6, 13.4));
				});
				frame.stroke(
					&branches,
					Stroke {
						width: 1.1 * scale,
						..stroke
					},
				);
				for (x, y, radius, shade) in life_tree::LEAVES {
					frame.fill(&Path::circle(point(x, y), radius * scale), leaves[shade]);
				}
			}
			Icon::Calendar => {
				// A filled page with no outline: a red header held by two
				// rings in the icon's ink, over day tiles where today and an
				// event stand out in color from the faint plain days.
				let tile = |[x, y, width, height]: [f32; 4], radius: f32| {
					Path::rounded_rectangle(
						point(x, y),
						Size::new(width * scale, height * scale),
						(radius * scale).into(),
					)
				};
				let [header, ..] = calendar_page::colors(palette.is_dark);
				frame.fill(
					&tile(calendar_page::HEADER, calendar_page::HEADER_RADIUS),
					header,
				);
				for ring in calendar_page::RINGS {
					frame.fill(&tile(ring, calendar_page::RING_RADIUS), color);
				}
				for (day, accent) in calendar_page::DAYS {
					let paint = accent.map_or(
						color.scale_alpha(calendar_page::PLAIN_DAY_ALPHA),
						|accent| accent.color(palette.is_dark),
					);
					frame.fill(&tile(day, calendar_page::DAY_RADIUS), paint);
				}
			}
		}
		vec![frame.into_geometry()]
	}
}
