//! Storage Access Framework bridge. The shared Markdown codec still owns file
//! naming and front matter; only document I/O is delegated to Android.
use super::{Library, Saved, files};
use jni::{
	JValue, jni_sig, jni_str,
	objects::{JClass, JObject, JString},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, io, path::Path};

pub fn is_tree(path: &Path) -> bool {
	path.to_string_lossy().starts_with("content://")
}

pub fn request(request: Value) -> io::Result<Value> {
	let context = ndk_context::android_context();
	let vm = unsafe { jni::JavaVM::from_raw(context.vm().cast()) };
	let result = vm.attach_current_thread(|env| -> jni::errors::Result<String> {
		// Borrow the runtime-owned global context without taking ownership.
		let raw_activity = context.context().cast();
		let activity = unsafe { env.as_cast_raw::<JObject>(&raw_activity) }?;
		let loader = env
			.call_method(
				&activity,
				jni_str!("getClassLoader"),
				jni_sig!("()Ljava/lang/ClassLoader;"),
				&[],
			)?
			.l()?;
		let name = env.new_string("dev.kofler.timeparagon.notes.NotesStorage")?;
		let class = env
			.call_method(
				loader,
				jni_str!("loadClass"),
				jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"),
				&[JValue::Object(&name)],
			)?
			.l()?;
		let class = JClass::cast_local(env, class)?;
		let input = env.new_string(request.to_string())?;
		let output = env
			.call_static_method(
				class,
				jni_str!("run"),
				jni_sig!("(Landroid/content/Context;Ljava/lang/String;)Ljava/lang/String;"),
				&[JValue::Object(&activity), JValue::Object(&input)],
			)?
			.l()?;
		JString::cast_local(env, output)?.try_to_string(env)
	});
	// Thread attachment catches Java exceptions, preserving their message and
	// stack trace while clearing them before the next request on this thread.
	let text =
		result.map_err(|error| io::Error::other(format!("Android notes storage: {error}")))?;
	let value: Value = serde_json::from_str(&text).map_err(io::Error::other)?;
	if let Some(error) = value.get("error").and_then(Value::as_str) {
		return Err(io::Error::other(error.to_owned()));
	}
	Ok(value)
}

#[derive(Deserialize)]
struct Document {
	name: String,
	text: String,
	modified: i64,
}
fn documents(directory: &Path) -> io::Result<Vec<Document>> {
	serde_json::from_value(request(json!({"op":"read", "tree":directory}))?["files"].clone())
		.map_err(io::Error::other)
}
pub(super) fn read(directory: &Path) -> io::Result<Library> {
	Ok(Library {
		notes: documents(directory)?
			.into_iter()
			.map(|doc| files::parse(&doc.name, &doc.text, doc.modified))
			.collect(),
		removed: Vec::new(),
		removed_ids: Vec::new(),
	})
}
pub(super) fn fingerprint(directory: &Path) -> u64 {
	use std::hash::{Hash, Hasher};
	let mut hash = std::collections::hash_map::DefaultHasher::new();
	request(json!({"op":"stat", "tree":directory}))
		.ok()
		.map(|v| v.to_string())
		.hash(&mut hash);
	hash.finish()
}
fn stage(directory: &Path) -> io::Result<(tempfile::TempDir, BTreeMap<String, String>)> {
	// Android's default temporary directory is not writable by an app. Use
	// the private cache configured at startup instead.
	let dirs = crate::config::project_dirs()
		.ok_or_else(|| io::Error::other("No app cache directory for notes"))?;
	std::fs::create_dir_all(dirs.cache_dir())?;
	let scratch = tempfile::tempdir_in(dirs.cache_dir())?;
	let mut before = BTreeMap::new();
	for doc in documents(directory)? {
		// Providers are untrusted: never use a display name as a relative path.
		if Path::new(&doc.name).file_name().and_then(|n| n.to_str()) != Some(doc.name.as_str()) {
			return Err(io::Error::other("Invalid document name"));
		}
		std::fs::write(scratch.path().join(&doc.name), &doc.text)?;
		before.insert(doc.name, doc.text);
	}
	Ok((scratch, before))
}

pub(super) fn save(library: &Library, directory: &Path) -> io::Result<Saved> {
	let (scratch, before) = stage(directory)?;
	let saved = files::write(library, scratch.path())?;
	let mut writes = BTreeMap::new();
	for (_, name) in &saved.files {
		let text = std::fs::read_to_string(scratch.path().join(name))?;
		if before.get(name) != Some(&text) {
			writes.insert(name, text);
		}
	}
	let removed: Vec<_> = before
		.keys()
		.filter(|name| !scratch.path().join(name).exists())
		.collect();
	request(json!({"op":"write", "tree":directory, "writes":writes, "removed":removed}))?;
	Ok(saved)
}
pub fn open(directory: &Path, file: &str) -> io::Result<()> {
	request(json!({"op":"open", "tree":directory, "file":file})).map(|_| ())
}
