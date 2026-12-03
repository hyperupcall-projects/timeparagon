//! A button-anchored menu whose contents live entirely in the overlay layer.
use crate::app::Message;
use iced::{Element, Length, Rectangle, Renderer, Size, Theme, mouse};

pub(super) fn anchored_menu<'a>(
	content: impl Into<Element<'a, Message>>,
	menu: impl Into<Element<'a, Message>>,
	open: bool,
	dismiss: Message,
) -> Element<'a, Message> {
	Element::new(AnchoredMenu {
		content: content.into(),
		menu: menu.into(),
		open,
		dismiss,
		width: None,
		left: false,
		prefer_above: false,
	})
}

/// A menu that opens above its button, `width` wide (or matching the button
/// when `width` is `None`). `left` aligns its left edge to the button's left;
/// otherwise its right edge aligns to the button's right.
pub(super) fn anchored_menu_above<'a>(
	content: impl Into<Element<'a, Message>>,
	menu: impl Into<Element<'a, Message>>,
	open: bool,
	dismiss: Message,
	width: Option<f32>,
	left: bool,
) -> Element<'a, Message> {
	Element::new(AnchoredMenu {
		content: content.into(),
		menu: menu.into(),
		open,
		dismiss,
		width,
		left,
		prefer_above: true,
	})
}

/// A menu `width` wide whose right edge lines up with its button's, for a
/// button smaller than what it opens.
pub(super) fn anchored_dropdown<'a>(
	content: impl Into<Element<'a, Message>>,
	menu: impl Into<Element<'a, Message>>,
	open: bool,
	dismiss: Message,
	width: f32,
) -> Element<'a, Message> {
	Element::new(AnchoredMenu {
		content: content.into(),
		menu: menu.into(),
		open,
		dismiss,
		width: Some(width),
		left: false,
		prefer_above: false,
	})
}

/// A popover `width` wide that opens under its button, starting at its left
/// edge.
pub(super) fn anchored_popover<'a>(
	content: impl Into<Element<'a, Message>>,
	menu: impl Into<Element<'a, Message>>,
	open: bool,
	dismiss: Message,
	width: f32,
) -> Element<'a, Message> {
	Element::new(AnchoredMenu {
		content: content.into(),
		menu: menu.into(),
		open,
		dismiss,
		width: Some(width),
		left: true,
		prefer_above: false,
	})
}

struct AnchoredMenu<'a> {
	content: Element<'a, Message>,
	menu: Element<'a, Message>,
	open: bool,
	dismiss: Message,
	/// None matches the button's width.
	width: Option<f32>,
	/// Line up the menu's left edge with the button's, not its right.
	left: bool,
	/// Open above the anchor when there is room, rather than below.
	prefer_above: bool,
}

impl iced::advanced::widget::Widget<Message, Theme, Renderer> for AnchoredMenu<'_> {
	fn children(&self) -> Vec<iced::advanced::widget::Tree> {
		vec![
			iced::advanced::widget::Tree::new(&self.content),
			iced::advanced::widget::Tree::new(&self.menu),
		]
	}
	fn diff(&self, tree: &mut iced::advanced::widget::Tree) {
		tree.diff_children(&[&self.content, &self.menu]);
	}

	fn size(&self) -> Size<Length> {
		self.content.as_widget().size()
	}

	fn layout(
		&mut self,
		tree: &mut iced::advanced::widget::Tree,
		renderer: &Renderer,
		limits: &iced::advanced::layout::Limits,
	) -> iced::advanced::layout::Node {
		self.content
			.as_widget_mut()
			.layout(&mut tree.children[0], renderer, limits)
	}

	fn operate(
		&mut self,
		tree: &mut iced::advanced::widget::Tree,
		layout: iced::advanced::Layout<'_>,
		renderer: &Renderer,
		operation: &mut dyn iced::advanced::widget::Operation,
	) {
		operation.traverse(&mut |operation| {
			self.content.as_widget_mut().operate(
				&mut tree.children[0],
				layout,
				renderer,
				operation,
			);
		});
	}

	fn update(
		&mut self,
		tree: &mut iced::advanced::widget::Tree,
		event: &iced::Event,
		layout: iced::advanced::Layout<'_>,
		cursor: mouse::Cursor,
		renderer: &Renderer,
		clipboard: &mut dyn iced::advanced::Clipboard,
		shell: &mut iced::advanced::Shell<'_, Message>,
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
		tree: &iced::advanced::widget::Tree,
		renderer: &mut Renderer,
		theme: &Theme,
		style: &iced::advanced::renderer::Style,
		layout: iced::advanced::Layout<'_>,
		cursor: mouse::Cursor,
		viewport: &Rectangle,
	) {
		self.content.as_widget().draw(
			&tree.children[0],
			renderer,
			theme,
			style,
			layout,
			cursor,
			viewport,
		);
	}

	fn mouse_interaction(
		&self,
		tree: &iced::advanced::widget::Tree,
		layout: iced::advanced::Layout<'_>,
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
		tree: &'b mut iced::advanced::widget::Tree,
		layout: iced::advanced::Layout<'b>,
		renderer: &Renderer,
		viewport: &Rectangle,
		translation: iced::Vector,
	) -> Option<iced::advanced::overlay::Element<'b, Message, Theme, Renderer>> {
		if self.open {
			Some(iced::advanced::overlay::Element::new(Box::new(
				MenuOverlay {
					content: &mut self.menu,
					tree: &mut tree.children[1],
					anchor: layout.bounds() + translation,
					dismiss: self.dismiss.clone(),
					width: self.width,
					left: self.left,
					prefer_above: self.prefer_above,
				},
			)))
		} else {
			self.content.as_widget_mut().overlay(
				&mut tree.children[0],
				layout,
				renderer,
				viewport,
				translation,
			)
		}
	}
}

struct MenuOverlay<'a, 'b> {
	content: &'b mut Element<'a, Message>,
	tree: &'b mut iced::advanced::widget::Tree,
	anchor: Rectangle,
	dismiss: Message,
	width: Option<f32>,
	left: bool,
	prefer_above: bool,
}

impl iced::advanced::Overlay<Message, Theme, Renderer> for MenuOverlay<'_, '_> {
	fn layout(&mut self, renderer: &Renderer, bounds: Size) -> iced::advanced::layout::Node {
		let width = self.width.unwrap_or(self.anchor.width).min(bounds.width);
		let limits = iced::advanced::layout::Limits::new(
			Size::new(width, 0.0),
			Size::new(width, bounds.height),
		);
		let node = self
			.content
			.as_widget_mut()
			.layout(self.tree, renderer, &limits);
		let size = node.size();
		let below = self.anchor.y + self.anchor.height + 4.0;
		let above = self.anchor.y - size.height - 4.0;
		let y = if self.prefer_above {
			if above >= 0.0 {
				above
			} else {
				below.min((bounds.height - size.height).max(0.0))
			}
		} else if below + size.height <= bounds.height {
			below
		} else {
			above.max(0.0)
		};
		// A popover stays clear of the pane's scrollbar, with a little room.
		let right_margin = if self.left && !self.prefer_above {
			crate::ui::controls::SCROLLBAR_GUTTER + 6.0
		} else {
			0.0
		};
		let x = if self.width.is_some() && !self.left {
			self.anchor.x + self.anchor.width - size.width
		} else {
			self.anchor.x
		}
		.clamp(0.0, (bounds.width - size.width - right_margin).max(0.0));
		node.move_to(iced::Point::new(x, y))
	}

	// Iced recreates overlays between layout and drawing. Read the visible
	// bounds from the supplied layout rather than storing them on the overlay.
	fn draw(
		&self,
		renderer: &mut Renderer,
		theme: &Theme,
		style: &iced::advanced::renderer::Style,
		layout: iced::advanced::Layout<'_>,
		cursor: mouse::Cursor,
	) {
		self.content.as_widget().draw(
			self.tree,
			renderer,
			theme,
			style,
			layout,
			cursor,
			&layout.bounds(),
		);
	}

	fn operate(
		&mut self,
		layout: iced::advanced::Layout<'_>,
		renderer: &Renderer,
		operation: &mut dyn iced::advanced::widget::Operation,
	) {
		self.content
			.as_widget_mut()
			.operate(self.tree, layout, renderer, operation);
	}

	fn update(
		&mut self,
		event: &iced::Event,
		layout: iced::advanced::Layout<'_>,
		cursor: mouse::Cursor,
		renderer: &Renderer,
		clipboard: &mut dyn iced::advanced::Clipboard,
		shell: &mut iced::advanced::Shell<'_, Message>,
	) {
		let outside_click = matches!(
			event,
			iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
		) && !cursor.is_over(layout.bounds());
		let escape = matches!(
			event,
			iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
				key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
				..
			})
		);
		if outside_click || escape {
			shell.publish(self.dismiss.clone());
			shell.capture_event();
			return;
		}
		self.content.as_widget_mut().update(
			self.tree,
			event,
			layout,
			cursor,
			renderer,
			clipboard,
			shell,
			&layout.bounds(),
		);
	}

	// Tooltips and other overlays inside the menu.
	fn overlay<'c>(
		&'c mut self,
		layout: iced::advanced::Layout<'c>,
		renderer: &Renderer,
	) -> Option<iced::advanced::overlay::Element<'c, Message, Theme, Renderer>> {
		let viewport = layout.bounds();
		self.content.as_widget_mut().overlay(
			self.tree,
			layout,
			renderer,
			&viewport,
			iced::Vector::ZERO,
		)
	}

	fn mouse_interaction(
		&self,
		layout: iced::advanced::Layout<'_>,
		cursor: mouse::Cursor,
		renderer: &Renderer,
	) -> mouse::Interaction {
		self.content.as_widget().mouse_interaction(
			self.tree,
			layout,
			cursor,
			&layout.bounds(),
			renderer,
		)
	}
}
