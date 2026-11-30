//! More → About: the app's name, what it is for, who wrote it, its version
//! and where its source code lives.

use dioxus::prelude::*;
use timeparagon_core::about;

#[component]
pub fn AboutSheet(on_close: EventHandler<()>) -> Element {
	rsx! {
		div {
			class: "modal-backdrop",
			onclick: move |_| on_close.call(()),
			div {
				class: "modal",
				role: "dialog",
				aria_label: "About",
				onclick: move |event| event.stop_propagation(),
				div { class: "modal-head",
					h2 { class: "modal-title", "About" }
					div { class: "spacer" }
					button {
						class: "modal-close",
						title: "Close",
						onclick: move |_| on_close.call(()),
						"×"
					}
				}
				div { class: "modal-body about-body",
					h3 { class: "about-name", "{about::NAME}" }
					p { class: "about-description", "{about::DESCRIPTION}" }
					dl { class: "about-details",
						dt { "Author" }
						dd { "{about::AUTHOR}" }
						dt { "Version" }
						dd { "{about::VERSION}" }
						dt { "GitHub" }
						dd {
							button {
								class: "link-button",
								onclick: move |_| open_repository(),
								"{about::REPOSITORY}"
							}
						}
					}
				}
			}
		}
	}
}

fn open_repository() {
	spawn(async move {
		let _ = tokio::task::spawn_blocking(|| {
			timeparagon_core::calendar::oauth::open_in_browser(about::REPOSITORY)
		})
		.await;
	});
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_sheet_shows_every_detail() {
		fn app() -> Element {
			rsx! {
				AboutSheet { on_close: |_| {} }
			}
		}
		let mut dom = VirtualDom::new(app);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		for wanted in [
			about::NAME,
			about::DESCRIPTION,
			about::AUTHOR,
			about::VERSION,
			about::REPOSITORY,
		] {
			assert!(html.contains(wanted), "{wanted} is missing: {html}");
		}
	}
}
