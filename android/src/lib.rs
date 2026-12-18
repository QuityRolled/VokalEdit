//! Android shared library entry point loaded by `VokalActivity`.
//! It also owns the JNI side of the Storage Access Framework picker bridge.

#![cfg(target_os = "android")]

use jni::{EnvUnowned, JavaVM, jni_mangle, jni_sig, jni_str, objects::{JObject, JObjectArray, JString, JValue}};
use rynthvx::platform::dialogs::deliver_android_picker_result;
use std::path::PathBuf;
use std::sync::OnceLock;
use rynthvx::winit::platform::android::activity::AndroidApp;

static APP: OnceLock<AndroidApp> = OnceLock::new();

#[jni_mangle("com.quityrolled.vokaledit.VokalActivity")]
pub extern "system" fn native_on_picker_result<'local>(
    mut unowned_env: EnvUnowned<'local>,
    _class: JObject<'local>,
    kind: jni::sys::jint,
    paths: JObjectArray<'local, JString<'local>>,
    error: JString<'local>,
) {
    let outcome = unowned_env.with_env(|env| -> jni::errors::Result<()> {
        let mut out = Vec::new();
        if !paths.is_null() {
            let length = paths.len(env)?;
            for index in 0..length {
                let item: JString = paths.get_element(env, index)?;
                if !item.is_null() {
                    let text = item.try_to_string(env)?;
                    if !text.is_empty() {
                        out.push(PathBuf::from(text));
                    }
                }
            }
        }
        let message = if error.is_null() {
            None
        } else {
            let text = error.try_to_string(env)?;
            if text.trim().is_empty() { None } else { Some(text) }
        };
        deliver_android_picker_result(kind, out, message);
        Ok(())
    });
    outcome.resolve::<jni::errors::LogErrorAndDefault>();
}

fn start_android_picker(app: &AndroidApp, kind: i32, file_name: &str) -> Result<(), String> {
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    vm.attach_current_thread(|env| -> jni::errors::Result<()> {
        let activity_ptr = app.activity_as_ptr() as jni::sys::jobject;
        let activity = unsafe { env.as_cast_raw::<JObject>(&activity_ptr)? };
        let name = env.new_string(file_name)?;
        env.call_method(
            &activity,
            jni_str!("startPicker"),
            jni_sig!("(ILjava/lang/String;Ljava/lang/String;Ljava/lang/String;)V"),
            &[
                JValue::Int(kind),
                JValue::Object(&JObject::null()),
                JValue::Object(&JObject::null()),
                JValue::Object(&name),
            ],
        )?;
        Ok(())
    })
    .map_err(|error| error.to_string())
}

fn launch_picker(kind: i32, file_name: &str) -> Result<(), String> {
    let app = APP.get().cloned().ok_or_else(|| "Android activity is not ready".to_owned())?;
    let name = file_name.to_owned();
    let worker = app.clone();
    app.run_on_java_main_thread(Box::new(move || {
        if let Err(error) = start_android_picker(&worker, kind, &name) {
            eprintln!("VokalEdit: Cannot start Android picker: {error}");
            deliver_android_picker_result(kind, Vec::new(), Some(error));
        }
    }));
    Ok(())
}

#[unsafe(no_mangle)]
pub fn android_main(app: AndroidApp) {
    let _ = APP.set(app.clone());
    rynthvx::platform::dialogs::set_android_picker_launcher(launch_picker);
    rynthvx::run_android(app);
}
