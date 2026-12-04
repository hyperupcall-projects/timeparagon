//! Rounded clipping for window content. Iced containers only clip a rectangle.
//! The content's overlays, such as tooltips and menus, stay inside it too.
use iced::advanced::{
	Clipboard, Layout, Shell, Widget, layout, overlay, renderer,
	widget::{Operation, Tree},
};
use iced::{Element, Length, Rectangle, Renderer, Size, Theme, Vector, mouse};

pub fn rounded_clip<'a, Message: 'a>(
	content: impl Into<Element<'a, Message>>,
	radius: f32,
) -> Element<'a, Message> {
	Element::new(RoundedClip {
		content: content.into(),
		radius,
	})
}

struct RoundedClip<'a, Message> {
	content: Element<'a, Message>,
	radius: f32,
}

impl<Message> Widget<Message, Theme, Renderer> for RoundedClip<'_, Message> {
	fn children(&self) -> Vec<Tree> {
		vec![Tree::new(&self.content)]
	}
	fn diff(&self, tree: &mut Tree) {
		tree.diff_children(&[&self.content]);
	}
	fn size(&self) -> Size<Length> {
		self.content.as_widget().size()
	}
	fn layout(
		&mut self,
		tree: &mut Tree,
		renderer: &Renderer,
		limits: &layout::Limits,
	) -> layout::Node {
		self.content
			.as_widget_mut()
			.layout(&mut tree.children[0], renderer, limits)
	}
	fn operate(
		&mut self,
		tree: &mut Tree,
		layout: Layout<'_>,
		renderer: &Renderer,
		operation: &mut dyn Operation,
	) {
		self.content
			.as_widget_mut()
			.operate(&mut tree.children[0], layout, renderer, operation);
	}
	fn update(
		&mut self,
		tree: &mut Tree,
		event: &iced::Event,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		renderer: &Renderer,
		clipboard: &mut dyn Clipboard,
		shell: &mut Shell<'_, Message>,
		viewport: &Rectangle,
	) {
		self.content.as_widget_mut().update(
			&mut tree.children[0],
			event,
			layout,
			cursor,
			renderer,
			clipboard,
			shell,
			viewport,
		);
	}
	fn draw(
		&self,
		tree: &Tree,
		renderer: &mut Renderer,
		theme: &Theme,
		style: &renderer::Style,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		viewport: &Rectangle,
	) {
		use iced::advanced::Renderer as _;
		let bounds = layout.bounds();
		// The renderer exposes rectangular scissor layers. Only the corner
		// bands need separate draws; the entire middle is drawn in one pass.
		let radius = self
			.radius
			.min(bounds.width / 2.0)
			.min(bounds.height / 2.0)
			.max(0.0);
		let mut draw = |clip: Rectangle| {
			if let Some(clip) = clip.intersection(viewport) {
				renderer.with_layer(clip, |renderer| {
					self.content.as_widget().draw(
						&tree.children[0],
						renderer,
						theme,
						style,
						layout,
						cursor,
						&clip,
					);
				});
			}
		};
		draw(Rectangle {
			y: bounds.y + radius,
			height: bounds.height - 2.0 * radius,
			..bounds
		});
		let mut offset = 0.0;
		while offset < radius {
			let height = (radius - offset).min(1.0);
			let dy = radius - offset;
			let inset = radius - (radius * radius - dy * dy).max(0.0).sqrt();
			for y in [
				bounds.y + offset,
				bounds.y + bounds.height - offset - height,
			] {
				draw(Rectangle {
					x: bounds.x + inset,
					y,
					width: bounds.width - 2.0 * inset,
					height,
				});
			}
			offset += height;
		}
	}
	fn mouse_interaction(
		&self,
		tree: &Tree,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		viewport: &Rectangle,
		renderer: &Renderer,
	) -> mouse::Interaction {
		self.content.as_widget().mouse_interaction(
			&tree.children[0],
			layout,
			cursor,
			viewport,
			renderer,
		)
	}
	fn overlay<'b>(
		&'b mut self,
		tree: &'b mut Tree,
		layout: Layout<'b>,
		renderer: &Renderer,
		viewport: &Rectangle,
		translation: Vector,
	) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
		// The content's overlays are laid out as if the body were the whole
		// window, then moved back into place.
		let body = layout.bounds() + translation;
		let origin = Vector::new(body.x, body.y);
		self.content
			.as_widget_mut()
			.overlay(
				&mut tree.children[0],
				layout,
				renderer,
				viewport,
				translation - origin,
			)
			.map(|inner| {
				overlay::Element::new(Box::new(Inside {
					inner,
					origin,
					size: body.size(),
				}))
			})
	}
}

/// An overlay kept inside the body it was opened from. Tooltips and menus
/// snap within the space they are given, which is otherwise the whole window,
/// margin and border included, so one near the panel's edge would hang over
/// the transparent margin.
struct Inside<'a, Message> {
	inner: overlay::Element<'a, Message, Theme, Renderer>,
	origin: Vector,
	size: Size,
}

impl<Message> overlay::Overlay<Message, Theme, Renderer> for Inside<'_, Message> {
	fn layout(&mut self, renderer: &Renderer, bounds: Size) -> layout::Node {
		let size = Size::new(
			self.size.width.min(bounds.width - self.origin.x).max(0.0),
			self.size.height.min(bounds.height - self.origin.y).max(0.0),
		);
		self.inner
			.as_overlay_mut()
			.layout(renderer, size)
			.translate(self.origin)
	}
	fn draw(
		&self,
		renderer: &mut Renderer,
		theme: &Theme,
		style: &renderer::Style,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
	) {
		self.inner
			.as_overlay()
			.draw(renderer, theme, style, layout, cursor);
	}
	fn operate(&mut self, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
		self.inner
			.as_overlay_mut()
			.operate(layout, renderer, operation);
	}
	fn update(
		&mut self,
		event: &iced::Event,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		renderer: &Renderer,
		clipboard: &mut dyn Clipboard,
		shell: &mut Shell<'_, Message>,
	) {
		self.inner
			.as_overlay_mut()
			.update(event, layout, cursor, renderer, clipboard, shell);
	}
	fn mouse_interaction(
		&self,
		layout: Layout<'_>,
		cursor: mouse::Cursor,
		renderer: &Renderer,
	) -> mouse::Interaction {
		self.inner
			.as_overlay()
			.mouse_interaction(layout, cursor, renderer)
	}
	fn overlay<'b>(
		&'b mut self,
		layout: Layout<'b>,
		renderer: &Renderer,
	) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
		self.inner.as_overlay_mut().overlay(layout, renderer)
	}
	fn index(&self) -> f32 {
		self.inner.as_overlay().index()
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use iced::{
		Color, Fill,
		widget::{Space, button, container, row, text, tooltip},
	};
	use iced_test::{Simulator, core::Settings};

	const RED: [u8; 4] = [255, 0, 0, 255];

	/// The rendered pixels, at the simulator's scale of two per unit.
	fn pixels<Message>(ui: &mut Simulator<'_, Message>) -> iced::advanced::graphics::image::Buffer {
		let directory = tempfile::tempdir().unwrap();
		ui.snapshot(&Theme::Light)
			.unwrap()
			.matches_image(directory.path().join("clip"))
			.unwrap();
		let path = std::fs::read_dir(directory.path())
			.unwrap()
			.next()
			.unwrap()
			.unwrap()
			.path();
		iced::advanced::graphics::image::load(&iced::advanced::image::Handle::from_path(path))
			.unwrap()
	}

	#[test]
	fn square_children_cannot_paint_into_rounded_corners() {
		for radius in [0.0, 8.0, 30.0] {
			let child = container(Space::new().width(Fill).height(Fill))
				.style(|_| container::Style::default().background(Color::from_rgb(1.0, 0.0, 0.0)));
			let element: Element<'_, ()> = rounded_clip(child, radius);
			let mut ui = Simulator::with_size(Settings::default(), Size::new(64.0, 64.0), element);
			let image = pixels(&mut ui);
			assert_eq!(image.get_pixel(64, 64).0, RED);
			for (x, y) in [(0, 0), (127, 0), (0, 127), (127, 127)] {
				if radius > 0.0 {
					assert_ne!(image.get_pixel(x, y).0, RED);
				} else {
					assert_eq!(image.get_pixel(x, y).0, RED);
				}
			}
		}
	}

	#[test]
	fn a_tooltip_at_the_edge_stays_out_of_the_margin() {
		// A body inset 40 from each side of a 300-wide window, with a small
		// button at its right edge whose red tooltip is wider than the button.
		let tip = container(text("A tooltip far wider than its button"))
			.style(|_| container::Style::default().background(Color::from_rgb(1.0, 0.0, 0.0)));
		let body = row![
			Space::new().width(Fill),
			tooltip(button(text("B")).width(20), tip, tooltip::Position::Top),
		]
		.height(Fill)
		.align_y(iced::Bottom);
		let element: Element<'_, ()> = container(rounded_clip(body, 8.0))
			.padding(40)
			.width(Fill)
			.height(Fill)
			.into();
		let mut ui = Simulator::with_size(Settings::default(), Size::new(300.0, 160.0), element);
		let button = ui.find("B").unwrap().bounds().center();
		ui.point_at(button);
		let _ = ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved {
			position: button,
		})]);

		let image = pixels(&mut ui);
		let red_columns: Vec<u32> = (0..image.width())
			.filter(|&x| (0..image.height()).any(|y| image.get_pixel(x, y).0 == RED))
			.collect();
		assert!(!red_columns.is_empty(), "the tooltip opened");
		// 40 and 260 units, at two pixels each.
		assert!(
			red_columns.iter().all(|&x| (80..520).contains(&x)),
			"{red_columns:?}"
		);
	}
}
