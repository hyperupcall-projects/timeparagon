//! Navbar line icons, drawn independently of the installed fonts.

use iced::widget::canvas::{
	self, Fill, Frame, Geometry, LineCap, LineJoin, Path, Stroke, fill, gradient,
};
use iced::{Color, Element, Point, Rectangle, Renderer, Size, Theme, mouse};
use timeparagon_core::more_menu::{MASONRY_TILE_RADIUS, MASONRY_TILES};
use timeparagon_core::theme::{life_tree, settings_gear};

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
		// Lit from above: lighter at the top, darker at the bottom.
		let lit = |top: Color, bottom: Color, from: f32, to: f32| Fill {
			style: canvas::Style::Gradient(
				gradient::Linear::new(point(12.0, from), point(12.0, to))
					.add_stop(0.0, top)
					.add_stop(1.0, bottom)
					.into(),
			),
			rule: fill::Rule::EvenOdd,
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
				// A brass gear with a hole through its hub, outlined in the
				// icon's ink so that it stands out on a lit tab too.
				let outline = Path::new(|builder| {
					for (i, (x, y)) in settings_gear::outline().into_iter().enumerate() {
						let p = point(x, y);
						if i == 0 {
							builder.move_to(p);
						} else {
							builder.line_to(p);
						}
					}
					builder.close();
					builder.circle(point(12.0, 12.0), settings_gear::HUB_RADIUS * scale);
				});
				let [top, bottom] = settings_gear::colors(palette.is_dark);
				frame.fill(&outline, lit(top, bottom, 2.0, 22.0));
				frame.stroke(
					&outline,
					Stroke {
						width: settings_gear::STROKE_WIDTH * scale,
						..stroke
					},
				);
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
				let page = Path::rounded_rectangle(
					point(3.5, 5.0),
					Size::new(17.0 * scale, 15.5 * scale),
					(2.5 * scale).into(),
				);
				frame.stroke(&page, stroke);
				frame.stroke(&Path::line(point(3.5, 10.0), point(20.5, 10.0)), stroke);
				for x in [8.0, 16.0] {
					frame.stroke(&Path::line(point(x, 3.0), point(x, 7.0)), stroke);
				}
			}
		}
		vec![frame.into_geometry()]
	}
}
