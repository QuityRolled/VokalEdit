pub(crate) mod pipeline;
#[cfg(target_os = "android")]
pub(crate) fn selftest_native() -> Result<String, String> {
    pipeline::selftest_native()
}
