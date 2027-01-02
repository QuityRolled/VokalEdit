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
    fn package_config_accepts_v2_and_warns_on_wrong_version() {
        let source = Path::new("pkg.svpk");
        let config = parse_config(br#"{"name":"Voice","version":"101","formatVersion":2}"#, source).unwrap();
        assert_eq!(config.version.as_deref(), Some("101"));
        assert!(config.warnings.is_empty());
        let config = parse_config(br#"{"name":"Voice","formatVersion":99}"#, source).unwrap();
        assert_eq!(config.name.as_deref(), Some("Voice"));
        assert_eq!(config.warnings.len(), 1);
        assert!(config.warnings[0].contains("Wrong voicebank package version 99"), "{:?}", config.warnings);
        assert!(config.warnings[0].contains("pkg.svpk"), "{:?}", config.warnings);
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
    fn extraction_plan_uses_package_models_over_existing_copies() {
        let found = vec![
            "acoustic.dnni".to_owned(),
            "duration.dnni".to_owned(),
            "f0.dnni".to_owned(),
            "vocoder.dnni".to_owned(),
        ];
        let existing = vec!["f0.dnni".to_owned()];
        let plan = plan_extraction(&found, &existing);
        assert!(plan.keep.contains(&"f0.dnni".to_owned()));
        assert!(plan.copy.contains(&"f0.dnni".to_owned()));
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

    /// Builds a ZIP with data descriptors (flag 0x0808), a ZIP64 EOCD record and locator,
    /// and a normal 32-bit EOCD, like the real SynthV Flat `.sfpk` packages.
    fn zip64_descriptor_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut output = Vec::new();
        let mut central = Vec::new();
        for (name, data) in entries {
            let offset = output.len() as u32;
            let mut crc = Crc::new();
            crc.update(data);
            let sum = crc.sum();
            output.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            output.extend_from_slice(&20u16.to_le_bytes());
            output.extend_from_slice(&0x0808u16.to_le_bytes());
            output.extend_from_slice(&0u16.to_le_bytes());
            output.extend_from_slice(&0u16.to_le_bytes());
            output.extend_from_slice(&0u16.to_le_bytes());
            output.extend_from_slice(&0u32.to_le_bytes());
            output.extend_from_slice(&0u32.to_le_bytes());
            output.extend_from_slice(&0u32.to_le_bytes());
            output.extend_from_slice(&(name.len() as u16).to_le_bytes());
            output.extend_from_slice(&0u16.to_le_bytes());
            output.extend_from_slice(name.as_bytes());
            output.extend_from_slice(data);
            output.extend_from_slice(&0x0807_4b50u32.to_le_bytes());
            output.extend_from_slice(&sum.to_le_bytes());
            output.extend_from_slice(&(data.len() as u32).to_le_bytes());
            output.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&45u16.to_le_bytes());
            central.extend_from_slice(&45u16.to_le_bytes());
            central.extend_from_slice(&0x0808u16.to_le_bytes());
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
        let central_offset = output.len() as u64;
        let central_size = central.len() as u64;
        output.extend_from_slice(&central);
        let zip64_offset = output.len() as u64;
        output.extend_from_slice(&0x0606_4b50u32.to_le_bytes());
        output.extend_from_slice(&44u64.to_le_bytes());
        output.extend_from_slice(&45u16.to_le_bytes());
        output.extend_from_slice(&45u16.to_le_bytes());
        output.extend_from_slice(&0u32.to_le_bytes());
        output.extend_from_slice(&0u32.to_le_bytes());
        output.extend_from_slice(&(entries.len() as u64).to_le_bytes());
        output.extend_from_slice(&(entries.len() as u64).to_le_bytes());
        output.extend_from_slice(&central_size.to_le_bytes());
        output.extend_from_slice(&central_offset.to_le_bytes());
        output.extend_from_slice(&0x0706_4b50u32.to_le_bytes());
        output.extend_from_slice(&0u32.to_le_bytes());
        output.extend_from_slice(&zip64_offset.to_le_bytes());
        output.extend_from_slice(&1u32.to_le_bytes());
        output.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        output.extend_from_slice(&0u16.to_le_bytes());
        output.extend_from_slice(&0u16.to_le_bytes());
        output.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        output.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        output.extend_from_slice(&(central_size as u32).to_le_bytes());
        output.extend_from_slice(&(central_offset as u32).to_le_bytes());
        output.extend_from_slice(&0u16.to_le_bytes());
        output
    }

    fn zip64_package_bytes(name: &str, version: &str) -> Vec<u8> {
        let info = format!(r#"{{"name":"{name}","version":"{version}","language":"english"}}"#);
        let config = format!(r#"{{"name":"{name}","version":"{version}","formatVersion":2}}"#);
        let manifest = format!(r#"{{"name":"{name}","version":"{version}"}}"#);
        zip64_descriptor_bytes(&[
            ("config.json", config.as_bytes()),
            ("info.nofs", info.as_bytes()),
            ("manifest.json", manifest.as_bytes()),
            ("profile.png", b"\x89PNG\r\n\x1a\n"),
        ])
    }

    #[test]
    fn opens_zip_with_data_descriptors_and_trailing_zip64_block() {
        let bytes = zip64_package_bytes("Zip64 Singer", "100");
        let path = temp_file("flat-zip64.sfpk", &bytes);
        let mut archive = super::super::zip::Archive::open(&path).unwrap_or_else(|error| panic!("{error}"));
        let mut names: Vec<String> = archive.entries.iter().map(|entry| entry.name.clone()).collect();
        names.sort();
        assert_eq!(names, ["config.json", "info.nofs", "manifest.json", "profile.png"]);
        assert_eq!(
            archive.read("info.nofs").unwrap(),
            br#"{"name":"Zip64 Singer","version":"100","language":"english"}"#
        );
        assert!(archive.read("profile.png").unwrap().starts_with(b"\x89PNG"));
        let out = temp_dir("zip64-extract");
        archive.extract_all(&out).unwrap();
        assert!(out.join("config.json").is_file());
        assert!(out.join("manifest.json").is_file());
        assert!(out.join("profile.png").is_file());
        let _ = fs::remove_file(&path);
        let _ = fs::remove_dir_all(&out);
    }

    #[test]
    fn opens_prefixed_svpk_with_trailing_zip64_block() {
        let bank = zip64_package_bytes("Envelope Singer", "100");
        let mut bytes = b"SVPK-ENVELOPE".to_vec();
        bytes.extend_from_slice(&bank);
        let path = temp_file("envelope-zip64.svpk", &bytes);
        let mut archive = super::super::zip::Archive::open(&path).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(archive.entries.len(), 4);
        assert!(archive.read("config.json").unwrap().starts_with(b"{"));
        let out = temp_dir("zip64-envelope-extract");
        archive.extract_all(&out).unwrap();
        assert!(out.join("info.nofs").is_file());
        assert!(out.join("profile.png").is_file());
        let _ = fs::remove_file(&path);
        let _ = fs::remove_dir_all(&out);
    }

    #[test]
    fn installs_standalone_sfpk_with_zip64_tail() {
        let root = temp_dir("zip64-install-root");
        let _guard = super::super::folders::test_root(&root);
        let path = temp_file("ANRI-style.sfpk", &zip64_package_bytes("Zip64 Singer", "100"));
        let outcomes = crate::synthesis::install::install_many(&path, InstallOptions::default(), &mut |_| {});
        let _ = fs::remove_file(&path);
        assert_eq!(outcomes.len(), 1);
        let installed = outcomes[0].as_ref().unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(installed.name, "Zip64 Singer");
        let target = root.join("Voices").join("R2 AI Flat").join("Zip64 Singer").join("profile.png");
        assert!(target.is_file(), "missing {}", target.display());
        let _ = fs::remove_dir_all(&root);
    }

    fn flat_bank_zip_with_files(name: &str, version: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
        let info = format!(
            r#"{{"name":"{name}","version":"{version}","vendor":"Test","language":"english"}}"#
        );
        let config = format!(
            r#"{{"name":"{name}","version":"{version}","formatVersion":2}}"#
        );
        let mut entries: Vec<(&str, &[u8])> = vec![
            ("info.nofs", info.as_bytes()),
            ("package-config", config.as_bytes()),
        ];
        entries.extend_from_slice(files);
        zip_bytes(&entries)
    }

    #[test]
    fn installs_and_merges_latest_then_history_sfpks_bundles() {
        let root = temp_dir("merge-root");
        let _guard = super::super::folders::test_root(&root);
        let kasane_v1 = flat_bank_zip_with_files("Merge Singer", "101", &[
            ("models/acoustic.dnni", b"old acoustic"),
            ("models/old-only.dnni", b"stale model"),
            ("profile.png", b"old art"),
            ("notes.txt", b"old notes"),
        ]);
        let rose_v1 = flat_bank_zip_with_files("Second Singer", "100", &[("models/keep.dnni", b"first")]);
        let latest = zip_bytes(&[
            ("banks/kasane.sfpk", &kasane_v1),
            ("banks/rose.sfpk", &rose_v1),
        ]);
        let latest_path = temp_file("latest.sfpks", &latest);
        let first = crate::synthesis::install::install_many(&latest_path, InstallOptions::default(), &mut |_| {});
        let _ = fs::remove_file(&latest_path);
        assert_eq!(first.len(), 2, "latest bundle outcomes");
        for outcome in &first {
            outcome.as_ref().unwrap_or_else(|error| panic!("latest install failed: {error}"));
        }

        let kasane_v2 = flat_bank_zip_with_files("Merge Singer", "102", &[
            ("models/acoustic.dnni", b"new acoustic"),
            ("models/new-only.dnni", b"added model"),
            ("profile.png", b"new art"),
            ("added.txt", b"added text"),
        ]);
        let rose_v2 = flat_bank_zip_with_files("Second Singer", "101", &[("models/new.dnni", b"second")]);
        let history = zip_bytes(&[
            ("banks/kasane.sfpk", &kasane_v2),
            ("banks/rose.sfpk", &rose_v2),
        ]);
        let history_path = temp_file("history.sfpks", &history);
        let second = crate::synthesis::install::install_many(&history_path, InstallOptions::default(), &mut |_| {});
        let _ = fs::remove_file(&history_path);
        assert_eq!(second.len(), 2, "history bundle outcomes");
        for outcome in &second {
            outcome.as_ref().unwrap_or_else(|error| panic!("history merge failed: {error}"));
        }

        let bank = root.join("Voices").join("R2 AI Flat").join("Merge Singer");
        let info = fs::read_to_string(bank.join("info.nofs")).unwrap();
        assert!(info.contains("\"version\":\"102\""), "{info}");
        assert_eq!(fs::read(bank.join("models/acoustic.dnni")).unwrap(), b"new acoustic");
        assert_eq!(fs::read(bank.join("models/new-only.dnni")).unwrap(), b"added model");
        assert_eq!(fs::read(bank.join("profile.png")).unwrap(), b"new art");
        assert_eq!(fs::read(bank.join("notes.txt")).unwrap(), b"old notes");
        assert!(bank.join("added.txt").is_file());
        assert_eq!(fs::read(bank.join("models/old-only.dnni")).unwrap(), b"stale model", "files missing from a partial update must be kept");
        let merged_messages = second[0].as_ref().unwrap().messages.join("\n");
        assert!(merged_messages.contains("Merged update"), "{merged_messages}");

        let other = root.join("Voices").join("R2 AI Flat").join("Second Singer");
        assert_eq!(fs::read(other.join("models/keep.dnni")).unwrap(), b"first");
        assert_eq!(fs::read(other.join("models/new.dnni")).unwrap(), b"second");
        let catalog = crate::synthesis::voice::VoiceCatalog::scan(&root.join("Voices")).unwrap();
        assert_eq!(catalog.entries.len(), 2);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn refuses_merge_when_same_folder_holds_a_different_voicebank() {
        let root = temp_dir("merge-conflict-root");
        let _guard = super::super::folders::test_root(&root);
        let first_bytes = zip_bytes(&[
            ("info.nofs", br#"{"name":"First Bank","version":"100","language":"english"}"#),
            ("package-config", br#"{"name":"Shared Folder","version":"100","formatVersion":2}"#),
            ("models/first.dnni", b"first"),
        ]);
        let first_path = temp_file("first-conflict.sfpk", &first_bytes);
        let first = crate::synthesis::install::install_many(&first_path, InstallOptions::default(), &mut |_| {});
        let _ = fs::remove_file(&first_path);
        first[0].as_ref().unwrap_or_else(|error| panic!("{error}"));

        let second_bytes = zip_bytes(&[
            ("info.nofs", br#"{"name":"Other Bank","version":"100","language":"english"}"#),
            ("package-config", br#"{"name":"Shared Folder","version":"100","formatVersion":2}"#),
            ("models/other.dnni", b"other"),
        ]);
        let second_path = temp_file("second-conflict.sfpk", &second_bytes);
        let second = crate::synthesis::install::install_many(&second_path, InstallOptions::default(), &mut |_| {});
        let _ = fs::remove_file(&second_path);
        let error = second[0].as_ref().unwrap_err();
        assert!(error.contains("conflicting source files"), "{error}");
        assert!(error.contains("First Bank") && error.contains("Other Bank"), "{error}");
        let expected_marker = root.join("Voices").join("R2 AI Flat").join("Shared Folder").join("info.nofs").display().to_string().replace('\\', "/");
        assert!(error.replace('\\', "/").contains(&expected_marker), "{error}");

        let bank = root.join("Voices").join("R2 AI Flat").join("Shared Folder");
        assert_eq!(fs::read(bank.join("models/first.dnni")).unwrap(), b"first");
        assert!(!bank.join("models/other.dnni").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn installs_reupload_with_version_warnings() {
        let root = temp_dir("reupload-root");
        let _guard = super::super::folders::test_root(&root);
        let bytes = zip_bytes(&[
            ("info.nofs", br#"{"name":"Reupload Singer","version":"0","language":"english"}"#),
            ("package-config", br#"{"name":"Reupload Singer","version":"100","formatVersion":99}"#),
        ]);
        let path = temp_file("reupload.sfpk", &bytes);
        let outcomes = crate::synthesis::install::install_many(&path, InstallOptions::default(), &mut |_| {});
        let _ = fs::remove_file(&path);
        assert_eq!(outcomes.len(), 1);
        let installed = outcomes[0].as_ref().unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(installed.name, "Reupload Singer");
        assert!(installed.messages.iter().any(|message| message.contains("Wrong voicebank package version 99")), "{:?}", installed.messages);
        assert!(installed.messages.iter().any(|message| message.contains("package config says 100")), "{:?}", installed.messages);
        assert!(root.join("Voices").join("R2 AI Flat").join("Reupload Singer").join("info.nofs").is_file());
        let _ = fs::remove_dir_all(&root);
    }


#[test]
fn installs_extracted_utau_folder_and_catalog_detects_it() {
    let root = temp_dir("utau-root");
    let _guard = super::super::folders::test_root(&root);
    let source = temp_dir("utau-source").join("UTAU Test");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("oto.ini"), "a.wav=a,0,10,-10,20,5\n").unwrap();
    fs::write(source.join("a.wav"), b"RIFF").unwrap();

    assert!(super::super::package::contains_voicebank(&source));
    let outcomes = crate::synthesis::install::install_many(
        &source,
        InstallOptions::default(),
        &mut |_| {},
    );
    assert_eq!(outcomes.len(), 1);
    let installed = outcomes[0].as_ref().unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(installed.name, "UTAU Test");
    assert_eq!(installed.kind, Kind::UtauVoice);
    let target = root.join("Voices").join("UTAU").join("UTAU Test");
    assert!(target.join("oto.ini").is_file());
    assert!(target.join("a.wav").is_file());

    let catalog = crate::synthesis::voice::VoiceCatalog::scan(&root).unwrap();
    assert!(
        catalog.entries.iter().any(|entry| {
            entry.display_name == "UTAU Test"
                && entry.family == Some(crate::synthesis::voice::VoiceFamily::Utau)
        }),
        "{:?}",
        catalog.entries
    );
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(source.parent().unwrap());
}

#[test]
fn reinstall_merges_into_existing_utau_folder_and_overwrites_files() {
    let root = temp_dir("utau-merge-root");
    let _guard = super::super::folders::test_root(&root);
    let source = temp_dir("utau-merge-source").join("UTAU Test");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("oto.ini"), "a.wav=a,0,10,10,20,5\n").unwrap();
    fs::write(source.join("a.wav"), b"old audio").unwrap();
    let first =
        crate::synthesis::install::install_many(&source, InstallOptions::default(), &mut |_| {});
    let installed = first[0].as_ref().unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(installed.name, "UTAU Test");
    let target = root.join("Voices").join("UTAU").join("UTAU Test");
    fs::write(target.join("keep-me.txt"), b"kept").unwrap();

    fs::write(
        source.join("oto.ini"),
        "a.wav=a,0,10,10,20,5\nla.wav=ら,0,10,10,20,5\n",
    )
    .unwrap();
    fs::write(source.join("a.wav"), b"new audio").unwrap();
    fs::write(source.join("added.txt"), b"added").unwrap();
    let second =
        crate::synthesis::install::install_many(&source, InstallOptions::default(), &mut |_| {});
    let installed = second[0].as_ref().unwrap_or_else(|error| panic!("{error}"));
    assert!(
        installed
            .messages
            .iter()
            .any(|message| message.contains("Merged update")),
        "expected merge message: {:?}",
        installed.messages
    );
    assert_eq!(fs::read(target.join("a.wav")).unwrap(), b"new audio");
    let oto = fs::read_to_string(target.join("oto.ini")).unwrap();
    assert!(oto.contains("la.wav=ら"), "{oto}");
    assert_eq!(fs::read(target.join("added.txt")).unwrap(), b"added");
    assert_eq!(fs::read(target.join("keep-me.txt")).unwrap(), b"kept");
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(source.parent().unwrap());
}

#[test]
fn installs_utau_zip_and_reinstalls_merging_over_existing_folder() {
    let root = temp_dir("utau-zip-merge-root");
    let _guard = super::super::folders::test_root(&root);
    let first_oto = "a.wav=あ,0,10,10,20,5\n";
    let bytes = zip_bytes(&[
        ("足立レイver3.5.0/oto.ini", first_oto.as_bytes()),
        ("足立レイver3.5.0/a.wav", b"old audio"),
        ("足立レイver3.5.0/character.txt", b"image=Rei.bmp\n"),
    ]);
    let path = temp_file("utau-zip-merge.zip", &bytes);
    let first =
        crate::synthesis::install::install_many(&path, InstallOptions::default(), &mut |_| {});
    let installed = first[0].as_ref().unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(installed.name, "足立レイver3.5");
    assert_eq!(installed.kind, Kind::UtauVoice);
    let target = root.join("Voices").join("UTAU").join("足立レイver3.5");
    fs::write(target.join("keep-me.txt"), b"kept").unwrap();

    let updated = zip_bytes(&[
        (
            "足立レイver3.5.0/oto.ini",
            "a.wav=あ,0,10,10,20,5\nら.wav=ら,0,10,10,20,5\n".as_bytes(),
        ),
        ("足立レイver3.5.0/a.wav", b"new audio"),
        ("足立レイver3.5.0/character.txt", b"image=Rei.bmp\n"),
    ]);
    let path = temp_file("utau-zip-merge-updated.zip", &updated);
    let second =
        crate::synthesis::install::install_many(&path, InstallOptions::default(), &mut |_| {});
    let installed = second[0].as_ref().unwrap_or_else(|error| panic!("{error}"));
    assert!(
        installed
            .messages
            .iter()
            .any(|message| message.contains("Merged update")),
        "{:?}",
        installed.messages
    );
    assert_eq!(fs::read(target.join("a.wav")).unwrap(), b"new audio");
    let oto = fs::read_to_string(target.join("oto.ini")).unwrap();
    assert!(oto.contains("ら.wav=ら"), "{oto}");
    assert_eq!(fs::read(target.join("keep-me.txt")).unwrap(), b"kept");
    let _ = fs::remove_file(path);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn locked_file_install_error_is_bilingual() {
    let error = crate::synthesis::install::write_error(
        "Cannot copy a.wav to target/a.wav",
        Path::new("target/a.wav"),
        &std::io::Error::new(std::io::ErrorKind::PermissionDenied, "Access is denied"),
    );
    assert!(
        error.contains("file is in use by another program"),
        "{error}"
    );
    assert!(
        error.contains("dosya başka bir program tarafından kullanılıyor"),
        "{error}"
    );
    assert!(error.contains("target/a.wav"), "{error}");
}

#[test]
fn malformed_optional_translations_do_not_create_scan_notices() {
    let root = temp_dir("silent-translations");
    fs::write(root.join("oto.ini"), "a.wav=あ,0,10,10,20,5\n").unwrap();
    fs::write(root.join("a.wav"), b"RIFF").unwrap();
    fs::create_dir_all(root.join("translations")).unwrap();
    fs::write(
        root.join("translations").join("en-us.txt"),
        "\"unterminated\nnot a quote\n",
    )
    .unwrap();
    let catalog = crate::synthesis::voice::VoiceCatalog::scan(&root).unwrap();
    assert!(
        catalog
            .warnings
            .iter()
            .all(|warning| !warning.contains("Optional voice translations")),
        "translations must be skipped silently: {:?}",
        catalog.warnings
    );
    assert_eq!(catalog.entries.len(), 1);
    let _ = fs::remove_dir_all(&root);
}
