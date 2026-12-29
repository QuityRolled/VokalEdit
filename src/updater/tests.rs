use super::*;
use super::apply::{apply_staged_directory, apply_staged_directory_impl};
use super::state::{download_allowed_on_check, load_update_settings, save_update_settings, UpdateSettings};
use std::sync::atomic::AtomicBool;
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    struct FakeClient {
        responses: HashMap<String, Vec<u8>>,
        downloads: Mutex<Vec<String>>,
        downloaded_bytes: HashMap<String, Vec<u8>>,
    }

    impl FakeClient {
        fn new() -> Self {
            Self {
                responses: HashMap::new(),
                downloads: Mutex::new(Vec::new()),
                downloaded_bytes: HashMap::new(),
            }
        }

        fn with(mut self, url: &str, body: Vec<u8>) -> Self {
            self.responses.insert(url.to_owned(), body);
            self
        }

        fn file(mut self, url: &str, body: Vec<u8>) -> Self {
            self.downloaded_bytes.insert(url.to_owned(), body);
            self
        }

        fn download_count(&self) -> usize {
            self.downloads.lock().unwrap().len()
        }
    }

    impl HttpClient for FakeClient {
        fn get(&self, url: &str) -> Result<Vec<u8>, String> {
            self.responses.get(url).cloned().ok_or_else(|| format!("no response for {url}"))
        }

        fn download(
            &self,
            url: &str,
            dest: &Path,
            _expected_size: u64,
            progress: &mut dyn FnMut(u64, u64),
            cancel: &AtomicBool,
        ) -> Result<(), String> {
            if cancel.load(Ordering::Relaxed) {
                return Err("update download cancelled".into());
            }
            self.downloads.lock().unwrap().push(url.to_owned());
            let bytes = self
                .downloaded_bytes
                .get(url)
                .ok_or_else(|| format!("no download for {url}"))?;
            fs::write(dest, bytes).map_err(|e| e.to_string())?;
            progress(bytes.len() as u64, bytes.len() as u64);
            Ok(())
        }
    }

    fn release_json(tag: &str, draft: bool, prerelease: bool, assets: &[(&str, &str)]) -> Vec<u8> {
        let assets: Vec<Value> = assets
            .iter()
            .map(|(name, url)| serde_json::json!({"name": name, "browser_download_url": url, "size": 4}))
            .collect();
        serde_json::json!({
            "tag_name": tag,
            "draft": draft,
            "prerelease": prerelease,
            "body": "Notes for this release",
            "assets": assets,
        })
        .to_string()
        .into_bytes()
    }

    #[test]
    fn version_compare_handles_equal_newer_older_prefix_and_digits() {
        assert!(!is_newer("0.1.82", "0.1.82").unwrap());
        assert!(!is_newer("0.1.82", "v0.1.82").unwrap());
        assert!(is_newer("0.1.81", "v0.1.82").unwrap());
        assert!(is_newer("0.1.9", "0.1.10").unwrap());
        assert!(!is_newer("0.1.10", "0.1.9").unwrap());
        assert!(is_newer("0.9.99", "1.0.0").unwrap());
        assert!(parse_version("v1.2.3").is_ok());
        assert!(parse_version("bad").is_err());
    }

    #[test]
    fn release_selects_platform_asset_and_skips_missing_or_unreleased() {
        let assets = [
            ("VokalEdit-win-x64.zip", "https://example.test/win.zip"),
            ("VokalEdit-linux-x64.tar.gz", "https://example.test/linux.tar.gz"),
            ("SHA256SUMS", "https://example.test/SHA256SUMS"),
        ];
        let json = release_json("v0.1.82", false, false, &assets);
        let win = release_decision(&json, "0.1.81", Platform::Windows).unwrap();
        assert!(matches!(win, ReleaseDecision::Available { asset_name, .. } if asset_name == "VokalEdit-win-x64.zip"));
        let linux = release_decision(&json, "0.1.81", Platform::Linux).unwrap();
        assert!(matches!(linux, ReleaseDecision::Available { asset_name, .. } if asset_name == "VokalEdit-linux-x64.tar.gz"));
        assert_eq!(
            release_decision(&json, "0.1.81", Platform::Other).unwrap(),
            ReleaseDecision::MissingAsset
        );
        let no_asset = release_json(
            "v0.1.82",
            false,
            false,
            &[("SHA256SUMS", "https://example.test/SHA256SUMS")],
        );
        assert_eq!(
            release_decision(&no_asset, "0.1.81", Platform::Windows).unwrap(),
            ReleaseDecision::MissingAsset
        );
        let draft = release_json("v0.1.82", true, false, &assets);
        assert!(matches!(
            release_decision(&draft, "0.1.81", Platform::Windows).unwrap(),
            ReleaseDecision::UpToDate { .. }
        ));
        let prerelease = release_json("v0.1.82", false, true, &assets);
        assert!(matches!(
            release_decision(&prerelease, "0.1.81", Platform::Windows).unwrap(),
            ReleaseDecision::UpToDate { .. }
        ));
        let sums_missing = release_json(
            "v0.1.82",
            false,
            false,
            &[("VokalEdit-win-x64.zip", "https://example.test/win.zip")],
        );
        assert_eq!(
            release_decision(&sums_missing, "0.1.81", Platform::Windows).unwrap(),
            ReleaseDecision::MissingChecksums
        );
    }

    #[test]
    fn up_to_date_check_never_downloads() {
        let assets = [
            ("VokalEdit-win-x64.zip", "https://example.test/win.zip"),
            ("SHA256SUMS", "https://example.test/SHA256SUMS"),
        ];
        let client = FakeClient::new()
            .with(RELEASES_URL, release_json("v0.1.82", false, false, &assets));
        let dir = tempfile::tempdir().unwrap();
        let mut progress_calls = 0;
        let outcome = perform_update_check(
            &client,
            "0.1.82",
            Platform::Windows,
            &dir.path().join("work"),
            true,
            dir.path(),
            &mut |_, _| progress_calls += 1,
        )
        .unwrap();
        assert!(matches!(outcome, CheckOutcome::UpToDate { .. }));
        assert_eq!(client.download_count(), 0);
        assert_eq!(progress_calls, 0);
    }

    #[test]
    fn sha256_mismatch_rejects_and_removes_download() {
        let asset_url = "https://example.test/VokalEdit-win-x64.zip";
        let sums_url = "https://example.test/SHA256SUMS";
        let assets = [("VokalEdit-win-x64.zip", asset_url), ("SHA256SUMS", sums_url)];
        let client = FakeClient::new()
            .with(RELEASES_URL, release_json("v0.1.82", false, false, &assets))
            .with(sums_url, format!("{}  VokalEdit-win-x64.zip\n", "0".repeat(64)).into_bytes())
            .file(asset_url, b"not-the-real-file".to_vec());
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path().join("work");
        let error = perform_update_check(
            &client,
            "0.1.81",
            Platform::Windows,
            &work,
            true,
            dir.path(),
            &mut |_, _| {},
        )
        .unwrap_err();
        assert!(error.contains("SHA256 mismatch"));
        assert!(!work.join("VokalEdit-win-x64.zip").exists());
        assert_eq!(client.download_count(), 1);
    }

    #[test]
    fn matching_sha_downloads_update_and_respects_disabled_auto_install() {
        let asset_url = "https://example.test/VokalEdit-linux-x64.tar.gz";
        let sums_url = "https://example.test/SHA256SUMS";
        let assets = [("VokalEdit-linux-x64.tar.gz", asset_url), ("SHA256SUMS", sums_url)];
        let payload = b"fake archive".to_vec();
        let mut hasher = Sha256::new();
        hasher.update(&payload);
        let hash: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        let client = FakeClient::new()
            .with(RELEASES_URL, release_json("v0.1.82", false, false, &assets))
            .with(sums_url, format!("{hash} *VokalEdit-linux-x64.tar.gz\n").into_bytes())
            .file(asset_url, payload);
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path().join("work");
        let outcome = perform_update_check(
            &client,
            "0.1.81",
            Platform::Linux,
            &work,
            false,
            dir.path(),
            &mut |_, _| {},
        )
        .unwrap();
        assert!(matches!(outcome, CheckOutcome::Available { downloaded: None, .. }));
        assert_eq!(client.download_count(), 0);

        let outcome = perform_update_check(
            &client,
            "0.1.81",
            Platform::Linux,
            &work,
            true,
            dir.path(),
            &mut |_, _| {},
        )
        .unwrap();
        assert!(matches!(outcome, CheckOutcome::Available { downloaded: Some(_), .. }));
        assert!(work.join("VokalEdit-linux-x64.tar.gz").is_file());
        assert_eq!(client.download_count(), 1);
    }

    #[test]
    fn unwritable_target_only_reports_available() {
        let asset_url = "https://example.test/VokalEdit-win-x64.zip";
        let sums_url = "https://example.test/SHA256SUMS";
        let assets = [("VokalEdit-win-x64.zip", asset_url), ("SHA256SUMS", sums_url)];
        let client = FakeClient::new()
            .with(RELEASES_URL, release_json("v0.1.82", false, false, &assets));
        let dir = tempfile::tempdir().unwrap();
        let missing_target = dir.path().join("does-not-exist");
        let outcome = perform_update_check(
            &client,
            "0.1.81",
            Platform::Windows,
            &dir.path().join("work"),
            true,
            &missing_target,
            &mut |_, _| {},
        )
        .unwrap();
        assert!(matches!(
            outcome,
            CheckOutcome::Available { writable: false, downloaded: None, .. }
        ));
        assert_eq!(client.download_count(), 0);
    }

    #[test]
    fn manual_check_never_allows_download_before_confirmation() {
        // Even with automatic updates enabled, a manual check must not download.
        assert!(!download_allowed_on_check(true, true));
        assert!(!download_allowed_on_check(true, false));
        // Automatic startup checks keep the silent download while enabled.
        assert!(download_allowed_on_check(false, true));
        assert!(!download_allowed_on_check(false, false));

        let asset_url = "https://example.test/VokalEdit-linux-x64.tar.gz";
        let sums_url = "https://example.test/SHA256SUMS";
        let assets = [("VokalEdit-linux-x64.tar.gz", asset_url), ("SHA256SUMS", sums_url)];
        let payload = b"fake archive".to_vec();
        let mut hasher = Sha256::new();
        hasher.update(&payload);
        let hash: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        let client = FakeClient::new()
            .with(RELEASES_URL, release_json("v0.1.99", false, false, &assets))
            .with(sums_url, format!("{hash} *VokalEdit-linux-x64.tar.gz\n").into_bytes())
            .file(asset_url, payload);
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path().join("work");
        // Check only: no download call yet, but the prompt has all details.
        let outcome = perform_update_check(
            &client,
            "0.1.98",
            Platform::Linux,
            &work,
            false,
            dir.path(),
            &mut |_, _| {},
        )
        .unwrap();
        assert_eq!(client.download_count(), 0);
        match outcome {
            CheckOutcome::Available { version, asset_name, notes, downloaded, .. } => {
                assert_eq!(version, "0.1.99");
                assert_eq!(asset_name, "VokalEdit-linux-x64.tar.gz");
                assert_eq!(notes, "Notes for this release");
                assert!(downloaded.is_none());
            }
            other => panic!("expected Available, got {other:?}"),
        }
        assert_eq!(client.download_count(), 0);
        // "Update now": only now does the download call run.
        let cancel = AtomicBool::new(false);
        download_and_verify(&client, "VokalEdit-linux-x64.tar.gz", asset_url, 4, sums_url, &work, &mut |_, _| {}, &cancel).unwrap();
        assert_eq!(client.download_count(), 1);
    }

    #[test]
    fn progress_percent_covers_known_partial_full_and_unknown_sizes() {
        assert_eq!(progress_percent(0, 0), None);
        assert_eq!(progress_percent(0, 100), Some(0));
        assert_eq!(progress_percent(62, 100), Some(62));
        assert_eq!(progress_percent(100, 100), Some(100));
        assert_eq!(progress_percent(120, 100), Some(100));
    }

    #[test]
    fn update_setting_defaults_on_and_persists() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("updater.json");
        assert!(load_update_settings(&path).auto_update);
        save_update_settings(&path, &UpdateSettings { auto_update: false }).unwrap();
        assert!(!load_update_settings(&path).auto_update);
        fs::write(&path, b"{}").unwrap();
        assert!(load_update_settings(&path).auto_update);
    }

    #[test]
    fn apply_update_args_parse_and_reject_bad_input() {
        let parsed = parse_apply_update_args(
            ["--apply-update", "/tmp/up", "/app", "123", "project.rvp"]
                .into_iter()
                .map(OsString::from),
        )
        .unwrap()
        .unwrap();
        assert_eq!(parsed.source, PathBuf::from("/tmp/up"));
        assert_eq!(parsed.target, PathBuf::from("/app"));
        assert_eq!(parsed.old_pid, 123);
        assert_eq!(parsed.relaunch_args, vec![OsString::from("project.rvp")]);
        assert!(parse_apply_update_args(["--normal"].into_iter().map(OsString::from)).unwrap().is_none());
        assert!(parse_apply_update_args(
            ["--apply-update", "/tmp/up", "/app"].into_iter().map(OsString::from)
        )
        .is_err());
        assert!(parse_apply_update_args(
            ["--apply-update", "/tmp/up", "/app", "abc"].into_iter().map(OsString::from)
        )
        .is_err());
    }

    #[test]
    fn staging_copies_app_files_and_leaves_user_data_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("app");
        let staging = dir.path().join("stage");
        let backup = dir.path().join("backup");
        fs::create_dir_all(target.join("std-resources")).unwrap();
        fs::write(target.join("vokaledit"), b"old-exe").unwrap();
        fs::write(target.join("std-resources/old.bin"), b"old-res").unwrap();
        fs::write(target.join("user-settings.json"), b"keep-me").unwrap();
        fs::create_dir_all(staging.join("std-resources")).unwrap();
        fs::write(staging.join("vokaledit"), b"new-exe").unwrap();
        fs::write(staging.join("std-resources/new.bin"), b"new-res").unwrap();
        apply_staged_directory(&staging, &target, &backup).unwrap();
        assert_eq!(fs::read(target.join("vokaledit")).unwrap(), b"new-exe");
        assert_eq!(fs::read(target.join("std-resources/new.bin")).unwrap(), b"new-res");
        assert!(!target.join("std-resources/old.bin").exists());
        assert_eq!(fs::read(target.join("user-settings.json")).unwrap(), b"keep-me");
        assert!(!backup.exists());
    }

    #[test]
    fn staging_failure_restores_old_files_from_backup() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("app");
        let staging = dir.path().join("stage");
        let backup = dir.path().join("backup");
        fs::create_dir_all(target.join("std-resources")).unwrap();
        fs::write(target.join("vokaledit"), b"old-exe").unwrap();
        fs::write(target.join("std-resources/old.bin"), b"old-res").unwrap();
        fs::create_dir_all(&staging).unwrap();
        fs::write(staging.join("vokaledit"), b"new-exe").unwrap();
        fs::create_dir_all(staging.join("std-resources")).unwrap();
        fs::write(staging.join("std-resources/new.bin"), b"new-res").unwrap();
        assert!(apply_staged_directory_impl(&staging, &target, &backup, Some(1)).is_err());
        assert_eq!(fs::read(target.join("vokaledit")).unwrap(), b"old-exe");
        assert_eq!(fs::read(target.join("std-resources/old.bin")).unwrap(), b"old-res");
        assert!(!target.join("std-resources/new.bin").exists());
    }
