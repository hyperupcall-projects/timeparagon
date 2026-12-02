//! AI controls shared by the task/event creation form.
use crate::{day, editor::worker, media_input};
use dioxus::prelude::*;
use serde_json::{Value, json};
use std::{
	sync::{
		Arc,
		atomic::{AtomicBool, AtomicU64, Ordering},
	},
	time::Duration,
};
use timeparagon_core::{
	ai_input::{self, Settings, voice::Patch},
	config::{Config, ProjectsSettings},
	timeblocking as tb,
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TaskDraft {
	pub due: String,
	pub due_time: String,
	pub deadline: String,
	pub metadata: tb::Metadata,
}
impl TaskDraft {
	pub fn merge(
		&self,
		text: &str,
		today: chrono::NaiveDate,
		projects: &ProjectsSettings,
	) -> (String, Self) {
		let parsed = day::quick_task(text, today, projects);
		let mut result = self.clone();
		for token in timeparagon_core::task_input::detect(text, today, projects) {
			use timeparagon_core::task_input::Value::*;
			match token.value {
				Due(day) => result.due = day.to_string(),
				Deadline(day) => result.deadline = day.to_string(),
				Priority(p) => result.metadata.priority = Some(p),
				Minutes(m) => result.metadata.minutes = m,
				Label(l) => {
					if !result.metadata.labels.contains(&l) {
						result.metadata.labels.push(l);
					}
				}
				Project(p) => {
					if !result.metadata.projects.contains(&p) {
						result.metadata.projects.push(p);
					}
				}
			}
		}
		(parsed.title, result)
	}
	pub fn apply(&mut self, patch: &Patch) {
		if let Some(v) = &patch.due {
			self.due = v.clone();
			if v.is_empty() {
				self.due_time.clear();
			}
		}
		if let Some(v) = &patch.due_time {
			self.due_time = v.clone();
		}
		if let Some(v) = &patch.deadline {
			self.deadline = v.clone();
		}
		if let Some(v) = patch.priority {
			self.metadata.priority = v;
		}
		if let Some(v) = patch.minutes {
			self.metadata.minutes = v;
		}
		if let Some(v) = &patch.labels {
			self.metadata.labels = v.clone();
		}
		if let Some(v) = &patch.projects {
			self.metadata.projects = v.clone();
		}
	}
	pub fn save(
		mut self,
		title: &str,
		description: &str,
		settings: &timeparagon_core::config::CalendarSettings,
	) -> Result<(), String> {
		if title.trim().is_empty() || title.chars().count() > 1024 {
			return Err("Enter a task name (maximum 1024 characters)".into());
		}
		let due = if self.due.is_empty() {
			None
		} else {
			Some(timeparagon_core::calendar::deadline::parse_date(&self.due)?)
		};
		self.metadata.deadline = if self.deadline.is_empty() {
			None
		} else {
			Some(timeparagon_core::calendar::deadline::parse_input(
				&self.deadline,
			)?)
		};
		let schedule = if self.due_time.is_empty() {
			None
		} else {
			let start =
				ai_input::voice::due_start(&self.due, &self.due_time).map_err(|e| e.to_string())?;
			Some((
				start,
				start
					+ chrono::Duration::minutes(if self.metadata.minutes == 0 {
						30
					} else {
						self.metadata.minutes
					} as i64),
			))
		};
		timeparagon_core::calendar::operations::create_task_at(
			settings,
			title.trim(),
			description,
			due,
			Some(self.metadata),
			schedule,
		)
		.map(|_| ())
	}
}

static NEXT: AtomicU64 = AtomicU64::new(1);
struct Session {
	id: String,
	cancel: Arc<AtomicBool>,
}
impl Session {
	fn new() -> Self {
		Self {
			id: format!(
				"{}-{}",
				std::process::id(),
				NEXT.fetch_add(1, Ordering::Relaxed)
			),
			cancel: Arc::new(AtomicBool::new(false)),
		}
	}
}
impl Drop for Session {
	fn drop(&mut self) {
		self.cancel.store(true, Ordering::Relaxed);
		media_input::cancel(&self.id);
	}
}

/// How the creation sheet takes in what is being added: typed in by hand, or
/// read by a model from a recording, text or a picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Capture {
	#[default]
	Manual,
	Voice,
	Text,
	Picture,
	Upload,
}

impl Capture {
	/// The ways a recording, text or picture is read in.
	pub const MULTIMEDIA: [Capture; 4] = [
		Capture::Voice,
		Capture::Text,
		Capture::Picture,
		Capture::Upload,
	];

	pub fn label(self) -> &'static str {
		match self {
			Capture::Manual => "Manual entry",
			Capture::Voice => "Record voice",
			Capture::Text => "Paste text",
			Capture::Picture => "Take picture",
			Capture::Upload => "Upload file or screenshot",
		}
	}

	/// Whether its items are events read from a text or picture, reviewed one
	/// at a time from a list.
	pub fn reads_events(self) -> bool {
		matches!(self, Capture::Text | Capture::Picture | Capture::Upload)
	}

	/// The icon it is shown with; typing it in by hand has none.
	pub fn icon(self) -> Element {
		match self {
			Capture::Manual => rsx! {},
			Capture::Voice => rsx! {
				svg { class: "capture-icon", width: "20", height: "20", view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "2", "aria-hidden": "true",
					rect { x:"9", y:"2", width:"6", height:"12", rx:"3" }
					path { d:"M5 10v2a7 7 0 0 0 14 0v-2M12 19v3m-4 0h8" }
				}
			},
			Capture::Text => rsx! {
				svg { class: "capture-icon", width:"20",height:"20",view_box:"0 0 24 24",fill:"none",stroke:"currentColor",stroke_width:"2","aria-hidden":"true",
					path { d:"M5 3h10l4 4v14H5zM15 3v4h4M8 11h8M8 14h8M8 17h5" }
				}
			},
			Capture::Picture | Capture::Upload => rsx! {
				svg { class: "capture-icon", width:"20",height:"20",view_box:"0 0 24 24",fill:"none",stroke:"currentColor",stroke_width:"2","aria-hidden":"true",
					rect { x:"3",y:"3",width:"18",height:"18",rx:"2" } circle { cx:"8",cy:"8",r:"1" } path { d:"m3 17 6-6 4 4 3-3 5 5" }
				}
			},
		}
	}
}

/// The controls for one way of capturing an item other than typing it in: a
/// button that records, the box for text, or the buttons that take or fetch a
/// picture.
#[component]
pub fn Controls(
	settings: Settings,
	context: Value,
	capture: Capture,
	disabled: bool,
	mut active: Signal<bool>,
	on_patch: EventHandler<Patch>,
	/// Events read from a picture or text, and which of the two ("picture", "text").
	on_events: EventHandler<(Vec<ai_input::events::Found>, &'static str)>,
) -> Element {
	let session = use_hook(|| Arc::new(Session::new()));
	let mut phase = use_signal(String::new);
	let mut level = use_signal(|| 0.0f64);
	let mut text = use_signal(String::new);
	let mut error = use_signal(|| None::<String>);
	let mut log = use_signal(String::new);
	let mut debug = use_signal(|| false);
	let id = session.id.clone();
	let text_settings = settings.clone();
	let mut read_text = move || {
		if active() || disabled || text().trim().is_empty() {
			return;
		}
		let settings = text_settings.clone();
		let missing = if settings.extraction_provider == "openrouter" {
			settings.extraction_openrouter_model.trim().is_empty()
		} else {
			settings.extraction_ollama_model.trim().is_empty()
		};
		if missing {
			error.set(Some(
				"Set the text extraction model in Settings → AI → Text extraction".into(),
			));
			return;
		}
		error.set(None);
		phase.set("Reading text…".into());
		active.set(true);
		let input = text();
		spawn(async move {
			let result = worker(move || {
				ai_input::text::extract(&input, &settings).map_err(|e| e.to_string())
			})
			.await;
			match result {
				Ok(events) if events.is_empty() => {
					error.set(Some("No calendar events found in this text".into()))
				}
				Ok(events) => {
					text.set(String::new());
					on_events.call((events, "text"));
				}
				Err(message) => error.set(Some(message)),
			}
			active.set(false);
			phase.set(String::new());
		});
	};
	let mut run = move |source: &'static str| {
		if active() || disabled {
			return;
		}
		let settings = settings.clone();
		let context = context.clone();
		let id = session.id.clone();
		let cancel = session.cancel.clone();
		let missing = if source == "voice" && settings.whisper_url.trim().is_empty() {
			Some("Set the Whisper server URL in Settings → AI → Voice input")
		} else if source == "voice" && settings.model.trim().is_empty() {
			Some("Set the Ollama extraction model in Settings → AI → Voice input → Ollama")
		} else if source != "voice"
			&& (if settings.image_provider == "openrouter" {
				settings.image_openrouter_model.trim().is_empty()
			} else {
				settings.image_ollama_model.trim().is_empty()
			}) {
			Some("Set the image model in Settings → AI → Image input")
		} else {
			None
		};
		if let Some(message) = missing {
			error.set(Some(message.into()));
			return;
		}
		error.set(None);
		log.set(String::new());
		phase.set("Opening input".into());
		active.set(true);
		spawn(async move {
			let result = async {
				media_input::request(json!({"op":"start","id":id,"source":source}))?;
				let path = loop {
					tokio::time::sleep(Duration::from_millis(50)).await;
					let value = media_input::request(json!({"op":"poll","id":id}))?;
					if value["cancelled"].as_bool() == Some(true) {
						return Ok(None);
					}
					if let Some(path) = value["path"].as_str() {
						break path.to_owned();
					}
					if let Some(p) = value["phase"].as_str() {
						phase.set(p.to_owned());
					}
					level.set(value["level"].as_f64().unwrap_or_default());
				};
				level.set(0.0);
				if source == "voice" {
					phase.set("Transcribing…".into());
					let options = settings.clone();
					let (transcript, patch_context) = worker(move || {
						let bytes = std::fs::read(&path).map_err(|e| e.to_string());
						let _ = std::fs::remove_file(&path);
						let transcript = ai_input::voice::transcribe(&options, &bytes?)
							.map_err(|e| e.to_string())?;
						Ok((transcript, context))
					})
					.await?;
					log.set(format!("Whisper transcript\n{transcript}\n\n"));
					phase.set("Extracting…".into());
					let (tx, rx) = std::sync::mpsc::channel();
					let job = tokio::task::spawn_blocking(move || {
						ai_input::voice::extract(
							&settings,
							patch_context,
							&transcript,
							&cancel,
							&mut |label, body| {
								let _ = tx.send(format!("{label}\n{body}\n\n"));
							},
						)
						.map_err(|e| e.to_string())
					});
					while !job.is_finished() {
						for entry in rx.try_iter() {
							log.write().push_str(&entry);
						}
						tokio::time::sleep(Duration::from_millis(50)).await;
					}
					let result = job.await.map_err(|e| e.to_string())?;
					for entry in rx.try_iter() {
						log.write().push_str(&entry);
					}

					let patch = result?;
					log.write()
						.push_str(&format!("Validated patch\n{patch:#?}"));
					on_patch.call(patch);
				} else {
					phase.set("Reading picture…".into());
					let events = worker(move || {
						let bytes = std::fs::read(&path).map_err(|e| e.to_string());
						let _ = std::fs::remove_file(&path);
						ai_input::image::extract(&bytes?, &settings).map_err(|e| e.to_string())
					})
					.await?;
					if events.is_empty() {
						return Err("No calendar events found in this picture".to_owned());
					}
					on_events.call((events, "picture"));
				}
				Ok::<_, String>(Some(()))
			}
			.await;
			media_input::cancel(&id);
			if let Err(message) = result {
				log.write().push_str(&format!("\nERROR: {message}"));
				error.set(Some(message));
			}
			active.set(false);
			phase.set(String::new());
			level.set(0.0);
		});
	};
	let brightness = level() * 45.0;
	let mut voice_run = run.clone();
	let mut camera_run = run.clone();
	let mut paste_run = run.clone();
	let listening = phase() == "Listening";
	rsx! {
		div { class: "ai-input",
			match capture {
				Capture::Voice => rsx! {
					div { class: "ai-toolbar",
						button { class: "btn ai-microphone ai-source", r#type: "button", aria_pressed: listening.to_string(),
							style: "background: color-mix(in srgb, var(--card), white {brightness}%);", disabled: disabled || (active() && !listening),
							onclick: move |_| { if active() { let _ = media_input::request(json!({"op":"stop","id":id})); phase.set("Finishing recording…".into()); } else { voice_run("voice"); } },
							{Capture::Voice.icon()}
							if listening { "Finish recording" } else { "Start recording" }
						}
					}
					if !active() {
						p { class: "hint", "Say what to do and when; the task below fills in as it is understood." }
					}
				},
				Capture::Text => rsx! {
					textarea { class:"client-input", aria_label:"Text to read events from", placeholder:"Paste an email, message or schedule…", rows:"6", value:"{text}", disabled: active(), oninput:move |event| text.set(event.value()) }
					div { class: "ai-toolbar",
						button { class:"btn primary", r#type:"button", disabled: disabled || active() || text().trim().is_empty(), onclick:move |_| read_text(), "Find events" }
					}
				},
				Capture::Picture => rsx! {
					div { class: "ai-toolbar",
						button { class:"btn ai-source", r#type:"button", disabled: disabled || active(), onclick:move |_| camera_run("camera"),
							{Capture::Picture.icon()} "Take picture"
						}
					}
				},
				Capture::Upload => rsx! {
					div { class: "ai-toolbar",
						button { class:"btn ai-source", r#type:"button", disabled: disabled || active(), onclick:move |_| run("file"),
							{Capture::Upload.icon()} "Choose file"
						}
						button { class:"btn ai-source", r#type:"button", disabled: disabled || active(), onclick:move |_| paste_run("clipboard"),
							{Capture::Upload.icon()} "Paste screenshot"
						}
					}
					p {class:"hint","A screenshot or picture: PNG, JPEG or WebP, up to 20 MB."}
				},
				Capture::Manual => rsx! {},
			}
			if active() { button { class:"btn",r#type:"button",onclick:move |_| debug.set(true), "{phase}" } }
			else if !log().is_empty() { button { class:"btn",r#type:"button",onclick:move |_| debug.set(true),"Model debug" } }
			if let Some(message) = error() { p {class:"editor-error",role:"alert","{message}"} }
			if debug() {
				div {class:"modal-backdrop ai-debug",onpointerdown:move |event| { event.stop_propagation(); debug.set(false); },onkeydown:move |event| {if event.key() == Key::Escape { debug.set(false); }},
					div {class:"modal",role:"dialog",aria_label:"Model debug",onpointerdown:move |event|event.stop_propagation(),
						div {class:"modal-head",h2 {"Model debug"} button {class:"modal-close",r#type:"button",onclick:move |_|debug.set(false),"×"}}
						pre {class:"ai-debug-log","{log}"}
						button {class:"btn",r#type:"button",onclick:move |_| { #[cfg(target_os = "android")]
								if let Err(message) = media_input::request(json!({"op":"copy","id":"debug","text":log()})) {error.set(Some(message));}
								#[cfg(not(target_os = "android"))]
								{let text = serde_json::to_string(&log()).unwrap_or_default(); document::eval(&format!("navigator.clipboard.writeText({text})"));} },"Copy debug log"}
					}
				}
			}
		}
	}
}

fn setting<'a>(settings: &'a mut Settings, key: &str) -> &'a mut String {
	match key {
		"binary" => &mut settings.binary,
		"whisper_url" => &mut settings.whisper_url,
		"whisper_model" => &mut settings.whisper_model,
		"ollama_url" => &mut settings.ollama_url,
		"model" => &mut settings.model,
		"voice_openrouter_model" => &mut settings.voice_openrouter_model,
		"image_provider" => &mut settings.image_provider,
		"image_ollama_url" => &mut settings.image_ollama_url,
		"image_ollama_model" => &mut settings.image_ollama_model,
		"image_openrouter_model" => &mut settings.image_openrouter_model,
		"extraction_provider" => &mut settings.extraction_provider,
		"extraction_ollama_url" => &mut settings.extraction_ollama_url,
		"extraction_ollama_model" => &mut settings.extraction_ollama_model,
		"extraction_openrouter_model" => &mut settings.extraction_openrouter_model,
		_ => unreachable!(),
	}
}

const OPENROUTER: (&str, &str) = ("openrouter", "OpenRouter");
const OLLAMA: (&str, &str) = ("ollama", "Ollama");
const WHISPER: (&str, &str) = ("whisper", "whisper.cpp");
const OLLAMA_URL: &str = "http://localhost:11434";

#[component]
fn ProviderButtons(
	providers: &'static [(&'static str, &'static str)],
	selected: &'static str,
	label: &'static str,
	on_select: EventHandler<&'static str>,
) -> Element {
	rsx! {
		div { class: "settings-choices", role: "group", aria_label: "{label}",
			for &(provider, name) in providers {
				button {
					key: "{provider}",
					class: if selected == provider { "btn primary" } else { "btn" },
					r#type: "button",
					aria_pressed: (selected == provider).to_string(),
					onclick: move |_| on_select.call(provider),
					"{name}"
				}
			}
		}
	}
}

fn selected_provider(value: &str) -> &'static str {
	if value == OPENROUTER.0 {
		OPENROUTER.0
	} else {
		OLLAMA.0
	}
}

fn field_label(id: &str, label: &str, info: Option<&str>) -> Element {
	rsx! {
		if let Some(info) = info {
			div { class: "settings-title",
				label { r#for: "{id}", "{label}" }
				details { class: "settings-info",
					summary { aria_label: "About {label}", title: "About {label}", "ⓘ" }
					p { "{info}" }
				}
			}
		} else {
			label { r#for: "{id}", "{label}" }
		}
	}
}

fn save_model_setting(
	path: &std::path::Path,
	key: &str,
	value: String,
) -> std::io::Result<Settings> {
	timeparagon_core::settings::update(path, |config: &mut Config| {
		*setting(&mut config.voice, key) = value;
		config.voice.clone()
	})
}

#[component]
pub fn ModelSettings(mut config: Signal<Config>) -> Element {
	use crate::sleep::InfoTitle;
	use timeparagon_core::secrets::{self, keys::OPENROUTER_TOKEN};

	let mut voice_tab = use_signal(|| WHISPER.0);
	let mut error = use_signal(|| None::<String>);
	let mut token = use_signal(|| {
		secrets::path()
			.and_then(|path| secrets::read(&path, OPENROUTER_TOKEN).ok().flatten())
			.unwrap_or_default()
	});
	let mut token_status = use_signal(|| None::<Result<&'static str, &'static str>>);
	let save = use_callback(move |(key, value): (&'static str, String)| {
		let result = timeparagon_core::task_db::path()
			.ok_or_else(|| std::io::Error::other("Cannot locate the settings database"))
			.and_then(|path| save_model_setting(&path, key, value));
		match result {
			Ok(saved) => {
				config.write().voice = saved;
				error.set(None);
			}
			Err(cause) => error.set(Some(format!("Could not save AI settings: {cause}"))),
		}
	});
	let save_token = use_callback(move |value: String| {
		let trimmed = value.trim();
		let result = secrets::path()
			.ok_or_else(|| std::io::Error::other("No secrets directory"))
			.and_then(|path| {
				if trimmed.is_empty() {
					secrets::remove(&path, OPENROUTER_TOKEN)
				} else {
					secrets::write(&path, OPENROUTER_TOKEN, trimmed)
				}
			});
		token_status.set(Some(match result {
			Ok(()) if trimmed.is_empty() => Ok("Token removed"),
			Ok(()) => Ok("Token saved"),
			Err(_) => Err("Could not save token. Check the private secrets file and try again."),
		}));
		token.set(value);
	});
	let mut settings = config.read().voice.clone();
	let field = |settings: &mut Settings, key: &'static str, label, placeholder: &str, info| {
		let value = setting(settings, key);
		let id = format!("settings-ai-{key}");
		rsx! {
			{field_label(&id, label, info)}
			input {
				id: "{id}",
				class: "client-input",
				r#type: "text",
				value: "{value}",
				placeholder: "{placeholder}",
				autocapitalize: "off",
				spellcheck: "false",
				oninput: move |event| save.call((key, event.value())),
			}
		}
	};
	let openrouter = |settings: &mut Settings, key: &'static str| {
		let id = format!("settings-ai-{key}-token");
		rsx! {
			{field_label(&id, "API token", Some("Stored privately on this device as you type or paste. Clear the field to remove it. The same token is used for voice, image, and text extraction."))}
			input {
				id: "{id}",
				class: "client-input",
				r#type: "password",
				value: "{token}",
				placeholder: "OpenRouter API token",
				autocomplete: "off",
				oninput: move |event| save_token.call(event.value()),
			}
			match token_status() {
				Some(Ok(message)) => rsx! { p { class: "hint", role: "status", "{message}" } },
				Some(Err(message)) => rsx! { p { class: "error-text", role: "alert", "{message}" } },
				None => rsx! {},
			}
			{field(settings, key, "Model ID", "provider/model", None)}
		}
	};
	let image_tab = selected_provider(&settings.image_provider);
	let extraction_tab = selected_provider(&settings.extraction_provider);
	rsx! {
		h3 { class: "settings-heading", "AI" }
		div { class: "ai-settings-group",
			if voice_tab() == WHISPER.0 {
				InfoTitle {
					title: "Voice input",
					info: "Tap the microphone again to finish. Recordings stop after 2 minutes.",
					sub: true,
				}
			} else {
				h4 { class: "settings-subheading", "Voice input" }
			}
			ProviderButtons {
				label: "Voice input",
				providers: &[OPENROUTER, OLLAMA, WHISPER],
				selected: voice_tab(),
				on_select: move |provider| voice_tab.set(provider),
			}
			match voice_tab() {
				"openrouter" => openrouter(&mut settings, "voice_openrouter_model"),
				"ollama" => rsx! {
					{field(&mut settings, "ollama_url", "Ollama server", OLLAMA_URL, None)}
					{field(&mut settings, "model", "Ollama extraction model", "", None)}
				},
				_ => rsx! {
					{field(&mut settings, "whisper_url", "Whisper server URL", "http://server:8080", Some("Android uses the model loaded on the server. Enter an address reachable from this phone."))}
					{field(&mut settings, "binary", "whisper.cpp binary", "whisper-cli", Some("Desktop only. A name on PATH or a full path."))}
					{field(&mut settings, "whisper_model", "Whisper model file", "/path/to/ggml-base.bin", Some("Desktop only. A ggml .bin file."))}
				},
			}
		}
		div { class: "ai-settings-group",
			h4 { class: "settings-subheading", "Image input" }
			ProviderButtons {
				label: "Image input",
				providers: &[OPENROUTER, OLLAMA],
				selected: image_tab,
				on_select: move |provider: &str| save.call(("image_provider", provider.into())),
			}
			if image_tab == OPENROUTER.0 {
				{openrouter(&mut settings, "image_openrouter_model")}
			} else {
				{field(&mut settings, "image_ollama_url", "Ollama server", OLLAMA_URL, None)}
				{field(&mut settings, "image_ollama_model", "Ollama image model", "", None)}
			}
		}
		div { class: "ai-settings-group",
			InfoTitle { title: "Text extraction", info: "Reads events from typed or pasted text.", sub: true }
			ProviderButtons {
				label: "Text extraction",
				providers: &[OPENROUTER, OLLAMA],
				selected: extraction_tab,
				on_select: move |provider: &str| save.call(("extraction_provider", provider.into())),
			}
			if extraction_tab == OPENROUTER.0 {
				{openrouter(&mut settings, "extraction_openrouter_model")}
			} else {
				{field(&mut settings, "extraction_ollama_url", "Ollama server", OLLAMA_URL, None)}
				{field(&mut settings, "extraction_ollama_model", "Ollama extraction model", "", None)}
			}
		}
		if let Some(message) = error() {
			p { class: "error-text", role: "alert", "{message}" }
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn model_settings_follow_desktop_provider_order() {
		fn preview() -> Element {
			let config = use_signal(|| {
				let mut config = Config::default();
				config.voice.image_provider = "openrouter".into();
				config
			});
			rsx! { ModelSettings { config } }
		}
		let mut dom = VirtualDom::new(preview);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		let mut groups = html.split("class=\"ai-settings-group\"").skip(1);
		for (providers, fields) in [
			(
				&["OpenRouter", "Ollama", "whisper.cpp"][..],
				&[
					"Whisper server URL",
					"whisper.cpp binary",
					"Whisper model file",
				][..],
			),
			(
				&["OpenRouter", "Ollama"][..],
				&["API token", "Model ID"][..],
			),
			(
				&["OpenRouter", "Ollama"][..],
				&["Ollama server", "Ollama extraction model"][..],
			),
		] {
			let group = groups.next().unwrap();
			let mut remaining = group;
			for provider in providers {
				remaining = remaining
					.split_once(&format!(">{provider}</button>"))
					.unwrap_or_else(|| panic!("Missing or out of order: {provider}"))
					.1;
			}
			for field in fields {
				remaining = remaining
					.split_once(&format!(">{field}</label>"))
					.unwrap_or_else(|| panic!("Missing or out of order: {field}"))
					.1;
			}
		}
		assert!(groups.next().is_none());
		assert!(!html.contains("Save AI settings"));
	}

	#[test]
	fn model_settings_edits_save_independently() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("settings.sqlite3");
		for (key, value) in [
			("model", "voice-model"),
			("extraction_ollama_model", "text-model"),
			("image_provider", "openrouter"),
			("image_openrouter_model", "owner/image-model"),
			("extraction_ollama_model", ""),
		] {
			save_model_setting(&path, key, value.into()).unwrap();
		}
		let saved = timeparagon_core::settings::load::<Config>(&path, |_| {})
			.unwrap()
			.value
			.voice;
		assert_eq!(saved.model, "voice-model");
		assert!(saved.extraction_ollama_model.is_empty());
		assert_eq!(saved.image_provider, "openrouter");
		assert_eq!(saved.image_openrouter_model, "owner/image-model");
	}

	#[test]
	fn later_voice_commands_preserve_manual_fields_and_explicit_clears() {
		let mut task = TaskDraft::default();
		let context = json!({"projects":[],"today":"2026-11-17"});
		task.apply(
			&ai_input::voice::validate_patch(
				r#"{"due_time":"21:00","priority":"P1","labels":["home"],"deadline":"2026-11-18 17:30"}"#,
				&context,
			)
			.unwrap(),
		);
		task.metadata.minutes = 45;
		task.apply(&ai_input::voice::validate_patch(r#"{"due":"2026-11-19"}"#, &context).unwrap());
		assert_eq!(task.due_time, "21:00");
		assert_eq!(task.metadata.minutes, 45);
		assert_eq!(task.deadline, "2026-11-18 17:30");
		task.apply(
			&ai_input::voice::validate_patch(
				r#"{"due":"","labels":[],"priority":"none"}"#,
				&context,
			)
			.unwrap(),
		);
		assert!(task.due.is_empty() && task.due_time.is_empty());
		assert!(task.metadata.labels.is_empty() && task.metadata.priority.is_none());
	}
	#[test]
	fn quick_keywords_refine_voice_metadata_without_erasing_other_fields() {
		let mut task = TaskDraft::default();
		task.metadata.labels = vec!["home".into()];
		task.metadata.minutes = 45;
		task.deadline = "2026-12-05".into();
		let (title, task) = task.merge(
			"Pay rent tomorrow p1",
			chrono::NaiveDate::from_ymd_opt(2026, 11, 17).unwrap(),
			&ProjectsSettings::default(),
		);
		assert_eq!(title, "Pay rent");
		assert_eq!(task.due, "2026-11-18");
		assert_eq!(task.metadata.minutes, 45);
		assert_eq!(task.metadata.labels, vec!["home"]);
		assert_eq!(task.deadline, "2026-12-05");
	}
}
