//! Native Android capture; temporary files are private and never attached to tasks.
use serde_json::{Value, json};
#[cfg(target_os = "android")]
use {
	jni::{
		JValue, jni_sig, jni_str,
		objects::{JClass, JObject, JString},
	},
	std::io,
};

pub fn request(value: Value) -> Result<Value, String> {
	#[cfg(target_os = "android")]
	{
		android_request(value).map_err(|error| error.to_string())
	}
	#[cfg(not(target_os = "android"))]
	{
		let _ = value;
		Err("Native media capture is available in the Android app.".into())
	}
}
pub fn cancel(id: &str) {
	let _ = request(json!({"op":"cancel", "id":id}));
}
#[cfg(target_os = "android")]
fn android_request(request: Value) -> io::Result<Value> {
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
		let name = env.new_string("dev.kofler.timeparagon.input.MediaInput")?;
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
	let text = result.map_err(|error| io::Error::other(format!("Android media input: {error}")))?;
	let value: Value = serde_json::from_str(&text).map_err(io::Error::other)?;
	if let Some(error) = value.get("error").and_then(Value::as_str) {
		return Err(io::Error::other(error.to_owned()));
	}
	Ok(value)
}
