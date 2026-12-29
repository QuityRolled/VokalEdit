#[cfg(test)]
mod tests {
    use super::*;

    fn args(items: &[&str]) -> SetupArgs {
        parse_args(items.iter().map(OsString::from))
    }

    #[test]
    fn parses_windows_silent_and_linux_silent_arguments() {
        let parsed = args(&["/S", "/D=C:\\Users\\Test\\VokalEdit"]);
        assert!(parsed.silent);
        assert_eq!(parsed.dir, Some(PathBuf::from(r"C:\Users\Test\VokalEdit")));
        let parsed = args(&["--uninstall", "/purge", "/s"]);
        assert!(parsed.uninstall && parsed.purge && parsed.silent);
        let parsed = args(&["--silent", "--dir=/home/quity/VokalEdit"]);
        assert!(parsed.silent);
        assert_eq!(parsed.dir, Some(PathBuf::from("/home/quity/VokalEdit")));
        let parsed = args(&["-s", "--dir", "/tmp/ve", "--lang=tr"]);
        assert!(parsed.silent);
        assert_eq!(parsed.dir, Some(PathBuf::from("/tmp/ve")));
        assert_eq!(parsed.lang, Some(Lang::Tr));
        let parsed = args(&["--uninstall", "--purge", "--silent"]);
        assert!(parsed.uninstall && parsed.purge && parsed.silent);
    }

    #[test]
    fn language_selection_defaults_to_turkish_only_for_turkish_locales() {
        assert_eq!(Lang::from_locale("tr_TR.UTF-8"), Lang::Tr);
        assert_eq!(Lang::from_locale("tr-TR"), Lang::Tr);
        assert_eq!(Lang::from_locale("en_US.UTF-8"), Lang::En);
        assert_eq!(Lang::from_locale("de_DE.UTF-8"), Lang::En);
    }

    #[test]
    fn formats_sizes_and_space_line_in_turkish_and_english() {
        assert_eq!(format_size(13_400_000, Lang::Tr), "13,4 MB");
        assert_eq!(format_size(13_400_000, Lang::En), "13.4 MB");
        assert_eq!(format_size(21_500_000, Lang::Tr), "21,5 MB");
        assert_eq!(format_size(64_200_000_000, Lang::Tr), "64,2 GB");
        assert_eq!(format_size(64_200_000_000, Lang::En), "64.2 GB");
        assert_eq!(format_size(54_000_000, Lang::Tr), "54 MB");
        assert_eq!(
            format_space_line(54_000_000, 64_200_000_000, Lang::Tr),
            "Gereken alan 54 MB · Boş alan 64,2 GB"
        );
        assert_eq!(
            format_space_line(54_000_000, 64_200_000_000, Lang::En),
            "Required space 54 MB · Free space 64.2 GB"
        );
    }

    #[test]
    fn estimates_progress_percentage_and_remaining_time() {
        assert_eq!(percent(0, 100), 0);
        assert_eq!(percent(62, 100), 62);
        assert_eq!(percent(120, 100), 100);
        assert_eq!(percent(1, 0), 0);
        let elapsed = Duration::from_secs(4);
        assert_eq!(estimated_seconds(10, 20, elapsed), Some(4));
        assert_eq!(estimated_seconds(20, 20, elapsed), None);
        assert_eq!(estimated_seconds(0, 20, elapsed), None);
        assert_eq!(
            format_progress_detail(13_400_000, 21_500_000, Duration::from_secs(4), Lang::Tr),
            "13,4 MB / 21,5 MB · kalan 3 sn"
        );
        assert_eq!(
            format_progress_detail(13_400_000, 21_500_000, Duration::from_secs(4), Lang::En),
            "13.4 MB / 21.5 MB · 3 s left"
        );
        assert_eq!(format_duration(65, Lang::Tr), "1 dk 5 sn");
        assert_eq!(format_duration(65, Lang::En), "1 min 5 s");
    }

    #[test]
    fn uninstall_keeps_user_data_unless_purge_is_chosen() {
        let normal = uninstall_plan(false, false, false);
        assert!(normal.remove_app && !normal.purge_user_data);
        let checked = uninstall_plan(true, false, false);
        assert!(checked.remove_app && checked.purge_user_data);
        let silent_default = uninstall_plan(false, false, true);
        assert!(silent_default.remove_app && !silent_default.purge_user_data);
        let silent_purge = uninstall_plan(false, true, true);
        assert!(silent_purge.remove_app && silent_purge.purge_user_data);
    }

    #[test]
    fn detects_uninstall_binary_by_name_or_flag() {
        let plain = SetupArgs::default();
        assert!(!is_uninstall_invocation(&plain, Path::new("vokaledit-setup.exe")));
        assert!(is_uninstall_invocation(&plain, Path::new("vokaledit-uninstall.exe")));
        assert!(is_uninstall_invocation(&plain, Path::new("vokaledit-uninstall-linux-x64")));
        let flagged = args(&["--uninstall"]);
        assert!(is_uninstall_invocation(&flagged, Path::new("vokaledit-setup-linux-x64")));
    }

    #[test]
    fn every_visible_string_exists_in_turkish_and_english() {
        for key in all_keys() {
            let tr = t(Lang::Tr, key);
            let en = t(Lang::En, key);
            assert!(!tr.trim().is_empty(), "{key} has no Turkish text");
            assert!(!en.trim().is_empty(), "{key} has no English text");
            assert_ne!(tr, key, "{key} is missing from the Turkish table");
            assert_ne!(en, key, "{key} is missing from the English table");
        }
        assert_eq!(t(Lang::Tr, "welcome.heading"), "VokalEdit'e Hoş Geldiniz");
        assert_eq!(t(Lang::En, "welcome.heading"), "Welcome to VokalEdit");
        assert_eq!(t(Lang::Tr, "uninstall.info.linux"), "~/.config/VokalEdit* klasörlerinize dokunulmaz");
    }

    #[test]
    fn payload_footer_is_read_and_unsafe_paths_are_skipped() {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut cursor);
            let options: zip::write::SimpleFileOptions = zip::write::SimpleFileOptions::default();
            for (name, data) in [("vokaledit.exe", b"exe".as_slice()), ("std-resources/a.txt", b"data"), ("../escape.txt", b"bad")] {
                writer.start_file(name, options).unwrap();
                writer.write_all(data).unwrap();
            }
            writer.finish().unwrap();
        }
        let payload = cursor.into_inner();
        let mut exe = b"MZ fake setup".to_vec();
        exe.extend_from_slice(&payload);
        exe.extend_from_slice(FOOTER_MAGIC);
        exe.extend_from_slice(&(payload.len() as u64).to_le_bytes());
        let extracted = payload_from_bytes(&exe).unwrap();
        assert_eq!(extracted, payload.as_slice());
        assert!(payload_from_bytes(b"no footer").is_err());
        let dir = tempfile::tempdir().unwrap();
        assert!(safe_entry_path(dir.path(), Path::new("../escape.txt")).is_none());
        assert!(safe_entry_path(dir.path(), Path::new("std-resources/a.txt")).is_some());
        assert_eq!(payload_uncompressed_size(extracted), 10);
    }
}
