//! Android-only token storage. The AES key never leaves Android Keystore;
//! only an authenticated ciphertext is written to the no-backup directory.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use jni::objects::{JByteArray, JObject, JString};
use jni::{Env, JValue, JavaVM, jni_sig, jni_str};

use super::Tokens;

const ALIAS: &str = "dev.kofler.timeparagon.google-tokens.v1";
const HEADER: &[u8] = b"TTK1";
const AAD: &[u8] = b"timeparagon-google-tokens-v1";
const IV_LEN: usize = 12;
const TAG_LEN: usize = 16;
const MAX_FILE_SIZE: u64 = 64 * 1024;
static STORAGE: Mutex<()> = Mutex::new(());

// Local frames matter here: the sync worker remains attached to the VM and
// loads tokens repeatedly. Never retain JNI local references between calls.
fn with_jni<T>(f: impl FnOnce(&mut Env<'_>) -> jni::errors::Result<T>) -> io::Result<T> {
	// Dioxus initializes ndk-context before invoking the application's main.
	let context = ndk_context::android_context();
	let vm = unsafe { JavaVM::from_raw(context.vm().cast()) };
	// Attachment catches and clears Java exceptions before returning.
	vm.attach_current_thread(f).map_err(jni_error)
}

fn jni_error(error: jni::errors::Error) -> io::Error {
	io::Error::other(format!("Android token storage: {error}"))
}

fn path() -> io::Result<PathBuf> {
	with_jni(|env| {
		let context = ndk_context::android_context();
		// Borrow the runtime-owned context; do not delete its global reference.
		let raw_activity = context.context().cast();
		let activity = unsafe { env.as_cast_raw::<JObject>(&raw_activity) }?;
		let directory = env
			.call_method(
				&activity,
				jni_str!("getNoBackupFilesDir"),
				jni_sig!("()Ljava/io/File;"),
				&[],
			)?
			.l()?;
		let name = env
			.call_method(
				directory,
				jni_str!("getAbsolutePath"),
				jni_sig!("()Ljava/lang/String;"),
				&[],
			)?
			.l()?;
		let name = JString::cast_local(env, name)?.try_to_string(env)?;
		Ok(PathBuf::from(name).join("google-tokens.v1.enc"))
	})
}

fn key_store<'a>(env: &mut Env<'a>) -> jni::errors::Result<JObject<'a>> {
	let provider = env.new_string("AndroidKeyStore")?;
	let store = env
		.call_static_method(
			jni_str!("java/security/KeyStore"),
			jni_str!("getInstance"),
			jni_sig!("(Ljava/lang/String;)Ljava/security/KeyStore;"),
			&[JValue::Object(&provider)],
		)?
		.l()?;
	env.call_method(
		&store,
		jni_str!("load"),
		jni_sig!("(Ljava/security/KeyStore$LoadStoreParameter;)V"),
		&[JValue::Object(&JObject::null())],
	)?;
	Ok(store)
}

fn key<'a>(env: &mut Env<'a>, create: bool) -> jni::errors::Result<JObject<'a>> {
	let store = key_store(env)?;
	let alias = env.new_string(ALIAS)?;
	let existing = env
		.call_method(
			&store,
			jni_str!("getKey"),
			jni_sig!("(Ljava/lang/String;[C)Ljava/security/Key;"),
			&[JValue::Object(&alias), JValue::Object(&JObject::null())],
		)?
		.l()?;
	if !existing.is_null() {
		return Ok(existing);
	}
	if !create {
		return Err(jni::errors::Error::NullPtr(
			"Google token encryption key is unavailable; reconnect Google",
		));
	}

	let aes = env.new_string("AES")?;
	let provider = env.new_string("AndroidKeyStore")?;
	let generator = env
		.call_static_method(
			jni_str!("javax/crypto/KeyGenerator"),
			jni_str!("getInstance"),
			jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Ljavax/crypto/KeyGenerator;"),
			&[JValue::Object(&aes), JValue::Object(&provider)],
		)?
		.l()?;
	// PURPOSE_ENCRYPT | PURPOSE_DECRYPT = 1 | 2.
	let builder = env.new_object(
		jni_str!("android/security/keystore/KeyGenParameterSpec$Builder"),
		jni_sig!("(Ljava/lang/String;I)V"),
		&[JValue::Object(&alias), JValue::Int(3)],
	)?;
	env.call_method(
		&builder,
		jni_str!("setKeySize"),
		jni_sig!("(I)Landroid/security/keystore/KeyGenParameterSpec$Builder;"),
		&[JValue::Int(256)],
	)?;
	for (method, value) in [
		(jni_str!("setBlockModes"), "GCM"),
		(jni_str!("setEncryptionPaddings"), "NoPadding"),
	] {
		let value = env.new_string(value)?;
		let values = env.new_object_array(1, jni_str!("java/lang/String"), &value)?;
		env.call_method(
			&builder,
			method,
			jni_sig!(
				"([Ljava/lang/String;)Landroid/security/keystore/KeyGenParameterSpec$Builder;"
			),
			&[JValue::Object(&values)],
		)?;
	}
	let spec = env
		.call_method(
			builder,
			jni_str!("build"),
			jni_sig!("()Landroid/security/keystore/KeyGenParameterSpec;"),
			&[],
		)?
		.l()?;
	env.call_method(
		&generator,
		jni_str!("init"),
		jni_sig!("(Ljava/security/spec/AlgorithmParameterSpec;)V"),
		&[JValue::Object(&spec)],
	)?;
	env.call_method(
		generator,
		jni_str!("generateKey"),
		jni_sig!("()Ljavax/crypto/SecretKey;"),
		&[],
	)?
	.l()
}

fn crypt(input: &[u8], iv: Option<&[u8]>) -> io::Result<(Vec<u8>, Vec<u8>)> {
	with_jni(|env| {
		let key = key(env, iv.is_none())?;
		let transformation = env.new_string("AES/GCM/NoPadding")?;
		let cipher = env
			.call_static_method(
				jni_str!("javax/crypto/Cipher"),
				jni_str!("getInstance"),
				jni_sig!("(Ljava/lang/String;)Ljavax/crypto/Cipher;"),
				&[JValue::Object(&transformation)],
			)?
			.l()?;
		if let Some(iv) = iv {
			let iv = env.byte_array_from_slice(iv)?;
			let spec = env.new_object(
				jni_str!("javax/crypto/spec/GCMParameterSpec"),
				jni_sig!("(I[B)V"),
				&[JValue::Int(128), JValue::Object(&iv)],
			)?;
			env.call_method(
				&cipher,
				jni_str!("init"),
				jni_sig!("(ILjava/security/Key;Ljava/security/spec/AlgorithmParameterSpec;)V"),
				&[JValue::Int(2), JValue::Object(&key), JValue::Object(&spec)],
			)?;
		} else {
			// Let the provider generate a fresh random IV for every encryption.
			env.call_method(
				&cipher,
				jni_str!("init"),
				jni_sig!("(ILjava/security/Key;)V"),
				&[JValue::Int(1), JValue::Object(&key)],
			)?;
		}
		let aad = env.byte_array_from_slice(AAD)?;
		env.call_method(
			&cipher,
			jni_str!("updateAAD"),
			jni_sig!("([B)V"),
			&[JValue::Object(&aad)],
		)?;
		let input = env.byte_array_from_slice(input)?;
		let output = env
			.call_method(
				&cipher,
				jni_str!("doFinal"),
				jni_sig!("([B)[B"),
				&[JValue::Object(&input)],
			)?
			.l()?;
		let iv = env
			.call_method(&cipher, jni_str!("getIV"), jni_sig!("()[B"), &[])?
			.l()?;
		let output = JByteArray::cast_local(env, output)?;
		let iv = JByteArray::cast_local(env, iv)?;
		Ok((env.convert_byte_array(output)?, env.convert_byte_array(iv)?))
	})
}

fn read_bounded(path: &Path) -> io::Result<Vec<u8>> {
	use std::io::Read;
	let mut bytes = Vec::new();
	fs::File::open(path)?
		.take(MAX_FILE_SIZE + 1)
		.read_to_end(&mut bytes)?;
	if bytes.len() as u64 > MAX_FILE_SIZE {
		return Err(io::Error::new(
			io::ErrorKind::InvalidData,
			"Google token file is too large",
		));
	}
	Ok(bytes)
}

fn remove_if_present(path: &Path) -> io::Result<()> {
	match fs::remove_file(path) {
		Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
		result => result,
	}
}

fn remove_legacy() -> io::Result<()> {
	if let Some(path) = super::token_path() {
		remove_if_present(&path)?;
		remove_if_present(&path.with_extension("toml.tmp"))?;
	}
	Ok(())
}

fn save_at(path: &Path, tokens: &Tokens) -> io::Result<()> {
	let text = toml::to_string(tokens).map_err(io::Error::other)?;
	let (ciphertext, iv) = crypt(text.as_bytes(), None)?;
	if iv.len() != IV_LEN {
		return Err(io::Error::other(
			"Android returned an unexpected GCM IV length",
		));
	}
	let mut bytes = HEADER.to_vec();
	bytes.extend_from_slice(&iv);
	bytes.extend_from_slice(&ciphertext);
	crate::fsutil::write_atomic(path, &bytes, crate::fsutil::Kind::Private)?;
	// Do not delete the old token until its encrypted replacement is durable.
	remove_legacy()
}

pub(super) fn save(tokens: &Tokens) -> io::Result<()> {
	let _guard = STORAGE
		.lock()
		.map_err(|_| io::Error::other("token storage lock poisoned"))?;
	save_at(&path()?, tokens)
}

pub(super) fn load() -> io::Result<Option<Tokens>> {
	let _guard = STORAGE
		.lock()
		.map_err(|_| io::Error::other("token storage lock poisoned"))?;
	let path = path()?;
	match read_bounded(&path) {
		Ok(bytes) => {
			if bytes.len() < HEADER.len() + IV_LEN + TAG_LEN || !bytes.starts_with(HEADER) {
				return Err(io::Error::new(
					io::ErrorKind::InvalidData,
					"Invalid encrypted Google token file",
				));
			}
			let split = HEADER.len() + IV_LEN;
			let (plaintext, _) = crypt(&bytes[split..], Some(&bytes[HEADER.len()..split]))?;
			let tokens = toml::from_str(std::str::from_utf8(&plaintext).map_err(io::Error::other)?)
				.map_err(|_| {
					io::Error::new(
						io::ErrorKind::InvalidData,
						"Invalid decrypted Google tokens",
					)
				})?;
			remove_legacy()?;
			Ok(Some(tokens))
		}
		Err(error) if error.kind() == io::ErrorKind::NotFound => {
			// One-time upgrade from the old plaintext file. Encryption failure
			// is an error, never a reason to continue using plaintext storage.
			let Some(legacy) = super::token_path() else {
				return Ok(None);
			};
			let bytes = match read_bounded(&legacy) {
				Ok(bytes) => bytes,
				Err(error) if error.kind() == io::ErrorKind::NotFound => {
					// A crash in an older version may have left only the
					// plaintext temporary file. It must not linger in backups.
					remove_legacy()?;
					return Ok(None);
				}
				Err(error) => return Err(error),
			};
			let tokens = toml::from_str(std::str::from_utf8(&bytes).map_err(io::Error::other)?)
				.map_err(|_| {
					io::Error::new(io::ErrorKind::InvalidData, "Invalid legacy Google tokens")
				})?;
			save_at(&path, &tokens)?;
			Ok(Some(tokens))
		}
		Err(error) => Err(error),
	}
}

pub(super) fn clear() -> io::Result<()> {
	let _guard = STORAGE
		.lock()
		.map_err(|_| io::Error::other("token storage lock poisoned"))?;
	let path = path()?;
	remove_if_present(&path)?;
	remove_if_present(&path.with_extension("enc.tmp"))?;
	remove_legacy()?;
	with_jni(|env| {
		let store = key_store(env)?;
		let alias = env.new_string(ALIAS)?;
		env.call_method(
			store,
			jni_str!("deleteEntry"),
			jni_sig!("(Ljava/lang/String;)V"),
			&[JValue::Object(&alias)],
		)?;
		Ok(())
	})
}
