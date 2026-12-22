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


    fn temp_dir(name: &str) -> PathBuf {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("vokaledit-voicebank-{unique}-{name}"));
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn flat_bank_zip(name: &str, version: &str) -> Vec<u8> {
        let info = format!(
            r#"{{"name":"{name}","version":"{version}","vendor":"Test","language":"english"}}"#
        );
        let config = format!(
            r#"{{"name":"{name}","version":"{version}","formatVersion":2}}"#
        );
        zip_bytes(&[
            ("info.nofs", info.as_bytes()),
            ("package-config", config.as_bytes()),
        ])
    }

    #[test]
    fn detects_zip_archives_by_signature_not_extension() {
        let bytes = flat_bank_zip("Signature Singer", "100");
        let unknown = temp_file("voice.unknown", &bytes);
        let no_extension = temp_file("voice", &bytes);
        let plain = temp_file("plain.svpk", b"not a zip archive");
        let mut envelope = b"SVPK-ENVELOPE".to_vec();
        envelope.extend_from_slice(&bytes);
        let prefixed = temp_file("envelope.svpk", &envelope);

        assert!(looks_like_archive(&unknown));
        assert!(looks_like_archive(&no_extension));
        assert!(looks_like_archive(&prefixed));
        assert!(!looks_like_archive(&plain));

        for path in [unknown, no_extension, plain, prefixed] {
            let _ = fs::remove_file(path);
        }
    }

    #[test]
    fn installs_single_sfpk_voicebank() {
        let root = temp_dir("single-root");
        let _guard = super::super::folders::test_root(&root);
        let path = temp_file("singer.sfpk", &flat_bank_zip("SFpk Singer", "100"));

        let outcomes = crate::synthesis::install::install_many(
            &path,
            InstallOptions::default(),
            &mut |_| {},
        );
        let _ = fs::remove_file(&path);

        assert_eq!(outcomes.len(), 1);
        let installed = outcomes[0].as_ref().unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(installed.name, "SFpk Singer");
        assert_eq!(installed.kind, Kind::R2FlatVoice);
        let target = root
            .join("Voices")
            .join("R2 AI Flat")
            .join("SFpk Singer")
            .join("info.nofs");
        assert!(target.is_file(), "missing {}", target.display());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn installs_zip_archive_with_zip_extension() {
        let root = temp_dir("zip-root");
        let _guard = super::super::folders::test_root(&root);
        let path = temp_file("singer.zip", &flat_bank_zip("Zip Singer", "100"));

        let outcomes = crate::synthesis::install::install_many(
            &path,
            InstallOptions::default(),
            &mut |_| {},
        );
        let _ = fs::remove_file(&path);

        assert_eq!(outcomes.len(), 1);
        let installed = outcomes[0].as_ref().unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(installed.name, "Zip Singer");
        assert_eq!(installed.kind, Kind::R2FlatVoice);
        let target = root
            .join("Voices")
            .join("R2 AI Flat")
            .join("Zip Singer")
            .join("info.nofs");
        assert!(target.is_file(), "missing {}", target.display());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn installs_every_bank_in_sfpks_bundle() {
        let root = temp_dir("bundle-root");
        let _guard = super::super::folders::test_root(&root);
        let alpha = flat_bank_zip("Alpha Singer", "100");
        let beta = flat_bank_zip("Beta Singer", "101");
        let bundle = zip_bytes(&[
            ("banks/alpha.sfpk", &alpha),
            ("banks/beta.sfpk", &beta),
        ]);
        let path = temp_file("bundle.sfpks", &bundle);

        let outcomes = crate::synthesis::install::install_many(
            &path,
            InstallOptions::default(),
            &mut |_| {},
        );
        let _ = fs::remove_file(&path);

        let mut names = Vec::new();
        for outcome in &outcomes {
            match outcome {
                Ok(installed) => {
                    assert_eq!(installed.kind, Kind::R2FlatVoice);
                    names.push(installed.name.clone());
                }
                Err(error) => panic!("bundle install failed: {error}"),
            }
        }
        names.sort();
        assert_eq!(names, ["Alpha Singer", "Beta Singer"]);
        for name in ["Alpha Singer", "Beta Singer"] {
            let target = root
                .join("Voices")
                .join("R2 AI Flat")
                .join(name)
                .join("info.nofs");
            assert!(target.is_file(), "missing {}", target.display());
        }
        let catalog = crate::synthesis::voice::VoiceCatalog::scan(&root.join("Voices")).unwrap();
        let mut listed: Vec<String> = catalog.entries.iter().map(|entry| entry.display_name.clone()).collect();
        listed.sort();
        assert_eq!(listed, ["Alpha Singer", "Beta Singer"]);
        let _ = fs::remove_dir_all(&root);
    }
