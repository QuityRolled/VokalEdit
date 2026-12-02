use std::{ffi::c_void, os::windows::ffi::OsStringExt, path::PathBuf, ptr};

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetSpecialFolderPathW(
        window: *mut c_void,
        path: *mut u16,
        folder: i32,
        create: i32,
    ) -> i32;
}

pub(super) fn roaming_directory() -> Result<PathBuf, String> {
    let mut buffer = [0u16; 260];

    if unsafe { SHGetSpecialFolderPathW(ptr::null_mut(), buffer.as_mut_ptr(), 0x1a, 0) } == 0 {
        return Err("Could not locate the current user's roaming configuration directory.".into());
    }
    let end = buffer
        .iter()
        .position(|unit| *unit == 0)
        .ok_or("The current user's roaming configuration directory path is invalid.")?;
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&buffer[..end])))
}
