//! The name of the app text is read from, for the overlay's panel header.

/// The display name of the app that owns the foreground window, such as
/// "Microsoft Edge": its executable's file description, else the
/// executable's name. `None` where this isn't available.
#[cfg(windows)]
pub fn foreground_app_name() -> Option<String> {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

    // SAFETY: plain Win32 calls that only read the foreground window.
    let pid = unsafe {
        let window = GetForegroundWindow();
        if window.is_invalid() {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        pid
    };
    if pid == 0 || pid == std::process::id() {
        return None;
    }
    app_name_for_pid(pid)
}

/// The display name of the app running as process `pid`: its executable's
/// file description, else the executable's name.
#[cfg(windows)]
pub fn app_name_for_pid(pid: u32) -> Option<String> {
    use windows::core::{HSTRING, PCWSTR, PWSTR};
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };

    // SAFETY: plain Win32 calls; every buffer outlives the call that fills it
    // and the process handle is closed before returning.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        let queried = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(process);
        queried.ok()?;
        let path = String::from_utf16_lossy(&path[..len as usize]);
        let exe_name = std::path::Path::new(&path)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned());

        let wide_path = HSTRING::from(path.as_str());
        let size = GetFileVersionInfoSizeW(PCWSTR(wide_path.as_ptr()), None);
        if size == 0 {
            return exe_name;
        }
        let mut info = vec![0u8; size as usize];
        if GetFileVersionInfoW(
            PCWSTR(wide_path.as_ptr()),
            None,
            size,
            info.as_mut_ptr().cast(),
        )
        .is_err()
        {
            return exe_name;
        }

        // The first language and code page the version info has.
        let mut value = std::ptr::null_mut();
        let mut value_len = 0u32;
        let translation = HSTRING::from("\\VarFileInfo\\Translation");
        if !VerQueryValueW(
            info.as_ptr().cast(),
            PCWSTR(translation.as_ptr()),
            &mut value,
            &mut value_len,
        )
        .as_bool()
            || value_len < 4
        {
            return exe_name;
        }
        let lang = *(value as *const u16);
        let code_page = *(value as *const u16).add(1);

        let key = HSTRING::from(format!(
            "\\StringFileInfo\\{lang:04x}{code_page:04x}\\FileDescription"
        ));
        if !VerQueryValueW(
            info.as_ptr().cast(),
            PCWSTR(key.as_ptr()),
            &mut value,
            &mut value_len,
        )
        .as_bool()
            || value_len == 0
        {
            return exe_name;
        }
        let chars = std::slice::from_raw_parts(value as *const u16, value_len as usize);
        let description = String::from_utf16_lossy(chars)
            .trim_end_matches('\0')
            .trim()
            .to_string();
        if description.is_empty() {
            exe_name
        } else {
            Some(description)
        }
    }
}

#[cfg(not(windows))]
pub fn foreground_app_name() -> Option<String> {
    None
}
