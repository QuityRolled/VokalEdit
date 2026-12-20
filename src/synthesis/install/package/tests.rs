use super::*;
    use flate2::Crc;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn zip_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut output = Vec::new();
        let mut central = Vec::new();
        for (name, data) in entries {
            let offset = output.len() as u32;
            let mut crc = Crc::new();
            crc.update(data);
            let sum = crc.sum();
            output.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            output.extend_from_slice(&20u16.to_le_bytes());
            output.extend_from_slice(&0u16.to_le_bytes());
            output.extend_from_slice(&0u16.to_le_bytes());
            output.extend_from_slice(&0u16.to_le_bytes());
            output.extend_from_slice(&0u16.to_le_bytes());
            output.extend_from_slice(&sum.to_le_bytes());
            output.extend_from_slice(&(data.len() as u32).to_le_bytes());
            output.extend_from_slice(&(data.len() as u32).to_le_bytes());
            output.extend_from_slice(&(name.len() as u16).to_le_bytes());
            output.extend_from_slice(&0u16.to_le_bytes());
            output.extend_from_slice(name.as_bytes());
            output.extend_from_slice(data);
            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&sum.to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let central_offset = output.len() as u32;
        let central_size = central.len() as u32;
        output.extend_from_slice(&central);
        output.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        output.extend_from_slice(&0u16.to_le_bytes());
        output.extend_from_slice(&0u16.to_le_bytes());
        output.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        output.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        output.extend_from_slice(&central_size.to_le_bytes());
        output.extend_from_slice(&central_offset.to_le_bytes());
        output.extend_from_slice(&0u16.to_le_bytes());
        output
    }

    fn temp_file(name: &str, bytes: &[u8]) -> PathBuf {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("vokaledit-voicebank-{unique}-{name}"));
        fs::write(&path, bytes).unwrap();
        path
    }

    fn flat_profile() -> Vec<u8> {
        br#"{"name":"Test Singer","version":"100","language":"english"}"#.to_vec()
    }

    #[test]
    fn parses_flat_archive_by_content_even_with_unknown_extension() {
        let bytes = zip_bytes(&[
            ("info.nofs", &flat_profile()),
            ("package-config", br#"{"name":"Test Singer","version":"100","formatVersion":2}"#),
        ]);
        let path = temp_file("package.bin", &bytes);
        let inspection = inspect_voicebank(&path).unwrap();
        let _ = fs::remove_file(&path);
        assert_eq!(inspection.name, "Test Singer");
        assert_eq!(inspection.version.as_deref(), Some("100"));
    }

    #[test]
    fn package_config_accepts_v2_and_rejects_wrong_version() {
        let source = Path::new("pkg.svpk");
        let config = parse_config(br#"{"name":"Voice","version":"101","formatVersion":2}"#, source).unwrap();
        assert_eq!(config.version.as_deref(), Some("101"));
        let error = parse_config(br#"{"name":"Voice","formatVersion":99}"#, source).unwrap_err();
        assert!(error.contains("Wrong voicebank package version 99"), "{error}");
        assert!(error.contains("pkg.svpk"), "{error}");
    }

    #[test]
    fn missing_voice_marker_and_missing_config_checksum_are_explicit() {
        let bytes = zip_bytes(&[("package-config", br#"{"name":"Test"}"#)]);
        let path = temp_file("missing.svpk", &bytes);
        let outcomes = install_many_archive(&path, InstallOptions::default(), &mut |_| {}, 0);
        let _ = fs::remove_file(&path);
        let error = outcomes[0].as_ref().unwrap_err();
        assert!(error.contains("Missing required file"), "{error}");
        assert!(error.contains("voice.nofs or info.nofs"), "{error}");

        let bytes = zip_bytes(&[
            ("info.nofs", &flat_profile()),
            ("package-config", br#"{"name":"Test","checksums":{"missing.dnni":"abcd"}}"#),
        ]);
        let path = temp_file("checksum.svpk", &bytes);
        let outcomes = install_many_archive(&path, InstallOptions::default(), &mut |_| {}, 0);
        let _ = fs::remove_file(&path);
        let error = outcomes[0].as_ref().unwrap_err();
        assert!(error.contains("Missing required file 'missing.dnni'"), "{error}");
        assert!(error.contains("package checksums"), "{error}");
    }

    #[test]
    fn extraction_plan_never_overwrites_existing_models() {
        let found = vec![
            "acoustic.dnni".to_owned(),
            "duration.dnni".to_owned(),
            "f0.dnni".to_owned(),
            "vocoder.dnni".to_owned(),
        ];
        let existing = vec!["f0.dnni".to_owned()];
        let plan = plan_extraction(&found, &existing);
        assert!(plan.keep.contains(&"f0.dnni".to_owned()));
        assert!(!plan.copy.contains(&"f0.dnni".to_owned()));
        assert!(plan.copy.contains(&"acoustic.dnni".to_owned()));
        assert!(plan.copy.contains(&"duration.dnni".to_owned()));
        assert!(plan.copy.contains(&"vocoder.dnni".to_owned()));
    }

    #[test]
    fn detects_all_four_neural_model_roles_in_v2_package() {
        let bytes = zip_bytes(&[
            ("voice.nofs", b"not-parsed-by-inspection"),
            ("profile.png", b"png"),
            ("models/acoustic.dnni", b"model"),
            ("models/duration.dnni", b"model"),
            ("models/f0.dnni", b"model"),
            ("models/vocoder.dnni", b"model"),
        ]);
        let path = temp_file("v2.sfpk", &bytes);
        let inspection = inspect_voicebank(&path).unwrap();
        let _ = fs::remove_file(&path);
        let roles: Vec<&str> = inspection.models.iter().filter_map(|model| model.role.as_deref()).collect();
        assert_eq!(roles, ["acoustic/timbre", "duration", "f0", "vocoder"]);
    }

    #[test]
    fn space_check_reports_required_free_and_destination() {
        let destination = Path::new("/library/Voices/Test");
        let error = space_check(10 * 1024 * 1024, Some(1024 * 1024), destination).unwrap_err();
        assert!(error.contains("Not enough disk space"), "{error}");
        assert!(error.contains("/library/Voices/Test"), "{error}");
        assert!(error.contains("10.0 MiB"), "{error}");
        assert!(space_check(1024, Some(2048), destination).is_ok());
    }

    #[test]
    fn archive_checksum_mismatch_names_entry_and_file() {
        let mut bytes = zip_bytes(&[("info.nofs", &flat_profile())]);
        // Flip one byte inside the stored data without updating the CRC.
        let data_at = bytes.windows(8).position(|window| window == b"Test Sin").unwrap();
        bytes[data_at] = b'X';
        let path = temp_file("bad-crc.svpk", &bytes);
        let outcomes = install_many_archive(&path, InstallOptions::default(), &mut |_| {}, 0);
        let _ = fs::remove_file(&path);
        let error = outcomes[0].as_ref().unwrap_err();
        assert!(error.contains("Checksum mismatch for package entry 'info.nofs'"), "{error}");
        assert!(error.contains("bad-crc.svpk"), "{error}");
    }
