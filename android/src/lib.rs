//! Android shared library entry point loaded by `android.app.NativeActivity`.

#![cfg(target_os = "android")]

#[unsafe(no_mangle)]
pub fn android_main(app: rynthvx::winit::platform::android::activity::AndroidApp) {
    rynthvx::run_android(app);
}
