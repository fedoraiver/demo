use super::*;
use super::{
    manifest::Manifest,
    mix::amplitude_volume,
    playback::{LoadedSound, Voice},
};
use crate::settings::GameSettings;
use bevy::{
    app::TaskPoolPlugin,
    ecs::schedule::SingleThreadedExecutor,
    log::{tracing, tracing_subscriber, tracing_subscriber::fmt::MakeWriter},
    scene::ScenePlugin,
};
use bevy_seedling::{
    firewheel::SymphoniumAudioF32,
    prelude::{AudioSample, SamplePlayer, SamplerPool, Volume, VolumeNode},
};
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
struct AudioLog {
    bytes: Arc<Mutex<Vec<u8>>>,
}

impl<'a> MakeWriter<'a> for AudioLog {
    type Writer = <Mutex<Vec<u8>> as MakeWriter<'a>>::Writer;

    fn make_writer(&'a self) -> Self::Writer {
        self.bytes.as_ref().make_writer()
    }
}

impl AudioLog {
    fn dispatch(&self) -> tracing::Dispatch {
        tracing::Dispatch::new(
            tracing_subscriber::fmt()
                .with_ansi(false)
                .with_max_level(tracing::Level::DEBUG)
                .with_writer(self.clone())
                .finish(),
        )
    }
}

#[test]
fn shipped_manifest_maps_all_cues_once() {
    let manifest = Manifest::parse(MANIFEST).unwrap();
    for asset in manifest.assets {
        let path = audio_asset_path(&asset.path);
        assert!(path.is_file(), "Missing audio asset: {}", path.display());
    }
}

#[test]
fn manifest_accepts_additional_categories_and_unregistered_assets() {
    let mut manifest: serde_json::Value = serde_json::from_str(MANIFEST).unwrap();
    let mut asset = manifest["assets"][0].clone();
    asset["id"] = serde_json::json!("future_effect");
    asset["category"] = serde_json::json!("effects");
    asset["path"] = serde_json::json!("audio/effects/future_effect.ogg");
    asset["event_ids"] = serde_json::json!(["future_effect"]);
    manifest["assets"].as_array_mut().unwrap().push(asset);

    let parsed = Manifest::parse(&serde_json::to_string(&manifest).unwrap()).unwrap();
    assert!(
        parsed
            .assets
            .iter()
            .any(|asset| asset.id == "future_effect" && asset.category == "effects")
    );
}

#[test]
fn registered_events_require_their_declared_categories() {
    let mut manifest: serde_json::Value = serde_json::from_str(MANIFEST).unwrap();
    manifest["assets"][0]["category"] = serde_json::json!("effects");
    manifest["assets"][0]["path"] = serde_json::json!("audio/effects/menu.ogg");
    assert!(Manifest::parse(&serde_json::to_string(&manifest).unwrap()).is_err());
}

#[test]
fn cues_follow_registration_order_and_require_one_asset_per_event() {
    let mut manifest: serde_json::Value = serde_json::from_str(MANIFEST).unwrap();
    let assets = manifest["assets"].as_array_mut().unwrap();
    let hover_index = assets
        .iter()
        .position(|asset| asset["id"] == "menu_hover")
        .unwrap();
    let hover_asset = assets.remove(hover_index);
    let shared_asset = assets
        .iter_mut()
        .find(|asset| asset["id"] == "menu_cancel")
        .unwrap();
    shared_asset["event_ids"] =
        serde_json::json!(["menu_cancel", "future_effect", "menu_hover", "menu_cancel"]);

    let parsed = Manifest::parse(&manifest.to_string()).unwrap();
    let shared_asset = parsed
        .assets
        .iter()
        .find(|asset| asset.id == "menu_cancel")
        .unwrap();
    assert_eq!(
        shared_asset.cues().collect::<Vec<_>>(),
        [SoundCue::MenuHover, SoundCue::MenuCancel]
    );

    manifest["assets"].as_array_mut().unwrap().push(hover_asset);
    assert_eq!(
        Manifest::parse(&manifest.to_string()).err().as_deref(),
        Some("Invalid one-shot event mapping: menu_hover")
    );
}

#[test]
fn registered_events_reject_missing_and_looped_mappings() {
    let mut looped: serde_json::Value = serde_json::from_str(MANIFEST).unwrap();
    let asset = looped["assets"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|asset| asset["id"] == "menu_hover")
        .unwrap();
    asset["playback"]["looped"] = serde_json::json!(true);
    let mut missing = looped.clone();
    missing["assets"]
        .as_array_mut()
        .unwrap()
        .retain(|asset| asset["id"] != "menu_hover");
    for invalid in [missing, looped] {
        assert_eq!(
            Manifest::parse(&invalid.to_string()).err().as_deref(),
            Some("Invalid one-shot event mapping: menu_hover")
        );
    }
}

#[test]
fn manifest_rejects_unsupported_schema_and_invalid_asset_policies() {
    use serde_json::{Value, json};

    let shipped: Value = serde_json::from_str(MANIFEST).unwrap();
    let mut unsupported = shipped.clone();
    unsupported["schema_version"] = json!(2);
    assert_eq!(
        Manifest::parse(&unsupported.to_string()).err().as_deref(),
        Some("Unsupported audio manifest schema")
    );

    // 非法配置不能随其他有效素材一起进入声音库。
    for (field, invalid) in [
        ("/assets/0/id", shipped["assets"][1]["id"].clone()),
        ("/assets/0/path", json!("audio/ui/../menu_cancel.ogg")),
        ("/assets/0/path", json!("audio/ui/menu_cancel.mp3")),
        ("/assets/0/playback/volume", json!(-0.01)),
        ("/assets/0/playback/volume", json!(1.01)),
        ("/assets/0/playback/cooldown_seconds", json!(-0.01)),
        ("/assets/0/playback/cooldown_seconds", json!(10.01)),
        ("/assets/0/playback/max_instances", json!(0)),
        ("/assets/0/playback/max_instances", json!(MAX_VOICES + 1)),
    ] {
        let mut invalid_manifest = shipped.clone();
        *invalid_manifest.pointer_mut(field).unwrap() = invalid;
        let asset_id = invalid_manifest["assets"][0]["id"].as_str().unwrap();
        assert_eq!(
            Manifest::parse(&invalid_manifest.to_string()).err(),
            Some(format!("Invalid audio asset policy: {asset_id}")),
            "{field}"
        );
    }
}

#[test]
fn audio_mix_preserves_asset_balance_and_multiplies_master_and_ui_volume() {
    let mut mix = AudioMix::default();
    for asset_volume in [0.2, 0.5, 1.0] {
        assert_eq!(mix.request_mix_gain(asset_volume), Some(MASTER_GAIN));
        let actual = mix.pool_volume().amp() * amplitude_volume(asset_volume).amp();
        assert!((f64::from(actual) - MASTER_GAIN * asset_volume).abs() < 1e-6);
    }
    assert_eq!(mix.request_mix_gain(0.0), None);
    // 非零素材倍率即使超出采样器可表示的振幅范围，仍保留排队资格。
    let tiny_asset_volume = f64::from_bits(1);
    assert_eq!(mix.request_mix_gain(tiny_asset_volume), Some(MASTER_GAIN));
    assert_eq!(amplitude_volume(tiny_asset_volume).amp(), 0.0);
    mix.settings.ui_volume = 60;
    mix.settings.master_volume = 50;
    assert_eq!(mix.request_mix_gain(1.0), Some(0.075));
    assert!((f64::from(mix.pool_volume().amp()) - 0.075).abs() < 1e-6);
    mix.settings.master_volume = 0;
    assert_eq!(mix.request_mix_gain(1.0), None);
    let silent = mix.pool_volume();
    assert_eq!(silent, Volume::SILENT);
    assert_eq!(silent.amp(), 0.0);
}

#[test]
fn preview_overrides_saved_mix_and_clearing_uses_latest_applied_values() {
    let mut app = queued_test_app();
    let saved = AudioSettings {
        master_volume: 40,
        ui_volume: 80,
    };
    let preview = AudioSettings {
        master_volume: 75,
        ui_volume: 50,
    };
    app.world_mut().resource_mut::<GameSettings>().audio = saved;
    app.world_mut().resource_mut::<AudioPreview>().settings = Some(preview);
    app.update();
    assert_eq!(app.world().resource::<AudioMix>().settings, preview);
    assert_eq!(app.world().resource::<GameSettings>().audio, saved);
    app.update();
    assert_eq!(app.world().resource::<AudioMix>().settings, preview);
    app.world_mut().resource_mut::<AudioPreview>().settings = None;
    app.update();
    assert_eq!(app.world().resource::<AudioMix>().settings, saved);
    assert!(!app.world().resource::<AudioMix>().preview);
    app.world_mut().resource_mut::<GameSettings>().audio = preview;
    app.world_mut().resource_mut::<AudioPreview>().settings = Some(AudioSettings {
        master_volume: 5,
        ..preview
    });
    app.update();
    assert_eq!(app.world().resource::<AudioMix>().settings.master_volume, 5);
    app.world_mut().resource_mut::<AudioPreview>().settings = None;
    app.update();
    assert_eq!(app.world().resource::<AudioMix>().settings, preview);
}

#[test]
fn muted_requests_are_discarded_without_cooldown_and_unmute_does_not_replay() {
    for muted in [
        AudioSettings {
            master_volume: 0,
            ..default()
        },
        AudioSettings {
            ui_volume: 0,
            ..default()
        },
    ] {
        let mut app = queued_test_app();
        let source = app.world_mut().spawn_empty().id();
        app.world_mut().resource_mut::<GameSettings>().audio = muted;
        for cue in SoundCue::ALL {
            app.world_mut()
                .write_message(SoundRequest::new(cue, source));
        }
        app.update();
        assert_eq!(voice_count(&mut app), 0);
        app.world_mut().resource_mut::<GameSettings>().audio = AudioSettings::default();
        app.update();
        assert_eq!(voice_count(&mut app), 0);
        for cue in SoundCue::ALL {
            app.world_mut()
                .write_message(SoundRequest::new(cue, source));
        }
        app.update();
        assert_eq!(voice_count(&mut app), SoundCue::ALL.len());
    }
}

/// 夹具只装配采样实体，不初始化音频设备；排队声音也计入跨帧并发上限。
#[test]
fn queued_requests_obey_limits_without_audio_device() {
    let mut app = queued_test_app();
    let source = app.world_mut().spawn_empty().id();
    for cue in SoundCue::ALL {
        app.world_mut()
            .write_message(SoundRequest::new(cue, source));
    }
    app.update();
    assert_eq!(voice_count(&mut app), 3);
    app.world_mut()
        .resource_mut::<Time<Real>>()
        .advance_by(std::time::Duration::from_secs(2));
    // 本帧只剩一个名额，先到的悬停请求占用名额，即使声音实体尚未生成。
    for cue in [SoundCue::MenuHover, SoundCue::MenuConfirm] {
        app.world_mut()
            .write_message(SoundRequest::new(cue, source));
    }
    app.update();
    let hover = {
        let world = app.world_mut();
        let mut voices = world.query::<(Entity, &Voice, &SamplePlayer)>();
        assert_eq!(voices.iter(world).count(), MAX_VOICES);
        assert!(
            voices
                .iter(world)
                .all(|(_, _, player)| player.volume.amp() > 0.0)
        );
        let mut hovers = voices
            .iter(world)
            .filter(|(_, voice, _)| voice.cue == SoundCue::MenuHover);
        let (hover, _, _) = hovers.next().unwrap();
        assert_eq!(hovers.count(), 1);
        hover
    };
    // 并发拒绝不启动冷却，释放名额后同一时刻可接受确认请求。
    app.world_mut().despawn(hover);
    app.world_mut()
        .write_message(SoundRequest::new(SoundCue::MenuConfirm, source));
    app.update();
    assert_eq!(voice_count(&mut app), MAX_VOICES);
}

fn playback_test_app() -> App {
    let mut app = App::new();
    // BSN 装配依赖资产与场景服务；保留手动真实时间，不安装设备、窗口或渲染插件。
    app.add_plugins((
        TaskPoolPlugin::default(),
        AssetPlugin::default(),
        ScenePlugin,
    ))
    .init_resource::<Time<Real>>()
    .init_asset::<AudioSample>()
    .init_resource::<GameSettings>()
    .init_resource::<AudioMix>()
    .init_resource::<AudioPreview>()
    .init_resource::<SoundBank>()
    .add_message::<SoundRequest>()
    .add_message::<AppExit>()
    .add_systems(Startup, spawn_ui_pool)
    .add_systems(
        Update,
        (sync_audio_mix, sync_pool_volume, play_requests).chain(),
    );
    register_exit(&mut app);
    app
}

fn queued_test_app() -> App {
    let mut app = playback_test_app();
    let manifest = Manifest::parse(MANIFEST).unwrap();
    for cue in SoundCue::ALL {
        let asset = manifest
            .assets
            .iter()
            .find(|asset| asset.cues().any(|mapped| mapped == cue))
            .unwrap();
        let path = audio_asset_path(&asset.path);
        let sample = decode_sample(&path);
        let handle = app
            .world_mut()
            .resource_mut::<Assets<AudioSample>>()
            .add(sample);
        app.world_mut().resource_mut::<SoundBank>().sounds.insert(
            cue,
            LoadedSound {
                handle,
                policy: asset.playback.clone(),
            },
        );
    }
    app
}

#[test]
fn malformed_manifest_stops_preload_and_reports_the_parse_failure() {
    let mut app = playback_test_app();
    let logs = AudioLog::default();
    tracing::dispatcher::with_default(&logs.dispatch(), || {
        app.world_mut()
            .resource_scope(|world, bank: Mut<SoundBank>| {
                playback::preload_manifest(
                    r#"{"schema_version":1,"assets":"invalid"}"#,
                    world.resource::<AssetServer>(),
                    bank,
                );
            });
    });
    assert!(app.world().resource::<SoundBank>().sounds.is_empty());
    let bytes = logs.bytes.lock().unwrap();
    let logged = std::str::from_utf8(&bytes).unwrap();
    assert!(logged.contains("Audio pipeline disabled"), "{logged}");
    assert!(logged.contains("load_audio_manifest"), "{logged}");
    assert!(logged.contains("expected a sequence"), "{logged}");
}

#[test]
fn startup_preloads_menu_cues_for_headless_playback() {
    use bevy::asset::LoadState;
    use bevy_seedling::sample::{AudioLoaderConfig, SampleLoader};
    use std::{
        num::NonZeroU32,
        thread,
        time::{Duration, Instant},
    };

    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        ScenePlugin,
        GameAudioPlugin,
    ))
    .init_resource::<GameSettings>();
    // 注册实际采样加载器，提供采样率即可解码，无需初始化输出流。
    let sample_rate = SampleRate::new(NonZeroU32::new(44_100).unwrap());
    app.register_asset_loader(SampleLoader::new(sample_rate, AudioLoaderConfig::default()));
    let use_test_thread = |schedule: &mut Schedule| {
        schedule.set_executor(SingleThreadedExecutor::new());
    };
    app.edit_schedule(Startup, use_test_thread)
        .edit_schedule(Update, use_test_thread);
    app.finish();
    app.cleanup();

    let logs = AudioLog::default();
    let dispatch = logs.dispatch();
    // 运行插件注册的启动、加载和播放调度，跳过 CPAL 打开设备的 PostStartup。
    app.world_mut().run_schedule(PreStartup);
    tracing::dispatcher::with_default(&dispatch, || {
        app.world_mut().run_schedule(Startup);
    });
    assert!(!app.world().contains_resource::<SampleRate>());

    let missing_path = format!("audio/ui/missing-test-{}.ogg", uuid::Uuid::new_v4());
    let missing = app
        .world()
        .resource::<AssetServer>()
        .load::<AudioSample>(missing_path.clone());

    let manifest = Manifest::parse(MANIFEST).unwrap();
    let handles: Vec<_> = manifest
        .assets
        .iter()
        .filter(|asset| asset.cues().next().is_some())
        .map(|asset| {
            app.world()
                .resource::<AssetServer>()
                .get_handle::<AudioSample>(asset.path.clone())
                .unwrap_or_else(|| panic!("Startup did not request {}", asset.path))
        })
        .collect();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let server = app.world().resource::<AssetServer>();
        let missing_failed = matches!(
            server.get_load_state(missing.id()),
            Some(LoadState::Failed(_))
        );
        if missing_failed && handles.iter().all(|handle| server.is_loaded(handle.id())) {
            break;
        }
        for handle in &handles {
            if let Some(LoadState::Failed(error)) = server.get_load_state(handle.id()) {
                panic!("Menu audio sample {handle:?} failed to load: {error}");
            }
        }
        assert!(Instant::now() < deadline, "Menu audio samples did not load");
        thread::sleep(Duration::from_millis(1));
        app.world_mut().run_schedule(PreUpdate);
    }

    let source = app.world_mut().spawn_empty().id();
    app.world_mut()
        .resource_mut::<GameSettings>()
        .audio
        .master_volume = 0;
    app.world_mut()
        .write_message(SoundRequest::new(SoundCue::MenuConfirm, source));
    tracing::dispatcher::with_default(&dispatch, || {
        app.world_mut().run_schedule(Update);
    });
    assert_eq!(voice_count(&mut app), 0);

    app.world_mut().resource_mut::<AudioPreview>().settings = Some(AudioSettings::default());
    for cue in SoundCue::ALL {
        app.world_mut()
            .write_message(SoundRequest::new(cue, source));
    }
    tracing::dispatcher::with_default(&dispatch, || {
        app.world_mut().run_schedule(Update);
    });

    let logs = logs.bytes.lock().unwrap();
    let logs = std::str::from_utf8(&logs).unwrap();
    for marker in [
        "Audio pipeline initialized",
        "reason=\"muted\"",
        "reason=\"applied_settings\"",
        "reason=\"settings_preview\"",
        "reason=\"accepted_sound_request\"",
    ] {
        assert!(logs.contains(marker), "Missing {marker}: {logs}");
    }
    assert!(
        logs.lines().any(|line| {
            line.contains("demo::audio")
                && line.contains("Audio asset failed to load")
                && line.contains(&missing_path)
        }),
        "{logs}"
    );

    let world = app.world_mut();
    let mut voices = world.query::<(&Voice, &SamplePlayer)>();
    assert_eq!(voices.iter(world).count(), SoundCue::ALL.len());
    let server = world.resource::<AssetServer>();
    for asset in &manifest.assets {
        for cue in asset.cues() {
            let (_, player) = voices
                .iter(world)
                .find(|(voice, _)| voice.cue == cue)
                .unwrap();
            let sample_path = server.get_path(player.sample.id()).unwrap();
            assert_eq!(sample_path.path(), std::path::Path::new(&asset.path));
            assert!((f64::from(player.volume.amp()) - asset.playback.volume).abs() < 1e-6);
        }
    }
}

#[test]
fn menu_cooldown_uses_real_time_while_virtual_time_is_paused() {
    use bevy::time::{TimePlugin, TimeUpdateStrategy};
    use std::time::Duration;

    let mut app = queued_test_app();
    app.add_plugins(TimePlugin)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
    app.update();
    app.world_mut().resource_mut::<Time<Virtual>>().pause();
    let source = app.world_mut().spawn_empty().id();
    for _ in 0..2 {
        app.world_mut()
            .write_message(SoundRequest::new(SoundCue::MenuHover, source));
    }
    app.update();
    let paused_at = app.world().resource::<Time>().elapsed();
    assert_eq!(voice_count(&mut app), 1);

    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        20,
    )));
    app.world_mut()
        .write_message(SoundRequest::new(SoundCue::MenuHover, source));
    app.update();
    assert_eq!(voice_count(&mut app), 1);

    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        80,
    )));
    app.world_mut()
        .write_message(SoundRequest::new(SoundCue::MenuHover, source));
    app.update();
    assert_eq!(app.world().resource::<Time>().elapsed(), paused_at);
    assert!(app.world().resource::<Time<Real>>().elapsed() > paused_at);
    assert_eq!(voice_count(&mut app), 2);

    // Queued 实例也受单事件上限约束，即使冷却已结束仍不增加第三条。
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs(1)));
    app.world_mut()
        .write_message(SoundRequest::new(SoundCue::MenuHover, source));
    app.update();
    assert_eq!(voice_count(&mut app), 2);
}

#[test]
fn unloaded_menu_cue_is_discarded_instead_of_replayed_after_loading() {
    let mut app = queued_test_app();
    let source = app.world_mut().spawn_empty().id();
    let handle = app.world().resource::<SoundBank>().sounds[&SoundCue::MenuConfirm]
        .handle
        .clone();
    let sound = app
        .world_mut()
        .resource_mut::<Assets<AudioSample>>()
        .remove(handle.id())
        .unwrap();
    app.world_mut()
        .write_message(SoundRequest::new(SoundCue::MenuConfirm, source));
    app.update();
    assert_eq!(voice_count(&mut app), 0);
    app.world_mut()
        .resource_mut::<Assets<AudioSample>>()
        .insert(handle.id(), sound)
        .unwrap();
    app.update();
    assert_eq!(voice_count(&mut app), 0);
    app.world_mut()
        .write_message(SoundRequest::new(SoundCue::MenuConfirm, source));
    app.update();
    assert_eq!(voice_count(&mut app), 1);
}

#[test]
fn unmapped_and_silent_assets_do_not_block_other_requests_or_replay() {
    let mut app = queued_test_app();
    let source = app.world_mut().spawn_empty().id();
    let (unmapped, original_volume) = {
        let mut bank = app.world_mut().resource_mut::<SoundBank>();
        let unmapped = bank.sounds.remove(&SoundCue::MenuHover).unwrap();
        let silent = bank.sounds.get_mut(&SoundCue::MenuCancel).unwrap();
        let original_volume = std::mem::replace(&mut silent.policy.volume, 0.0);
        (unmapped, original_volume)
    };
    for cue in SoundCue::ALL {
        app.world_mut()
            .write_message(SoundRequest::new(cue, source));
    }
    app.update();
    let world = app.world_mut();
    let mut voices = world.query::<&Voice>();
    assert_eq!(voices.single(world).unwrap().cue, SoundCue::MenuConfirm);

    let mut bank = world.resource_mut::<SoundBank>();
    bank.sounds.insert(SoundCue::MenuHover, unmapped);
    bank.sounds
        .get_mut(&SoundCue::MenuCancel)
        .unwrap()
        .policy
        .volume = original_volume;
    app.update();
    assert_eq!(voice_count(&mut app), 1);

    for cue in [SoundCue::MenuHover, SoundCue::MenuCancel] {
        app.world_mut()
            .write_message(SoundRequest::new(cue, source));
    }
    app.update();
    let world = app.world_mut();
    for cue in SoundCue::ALL {
        assert_eq!(
            voices.iter(world).filter(|voice| voice.cue == cue).count(),
            1
        );
    }
}

#[test]
fn seedling_decodes_every_shipped_file_without_opening_device() {
    let manifest = Manifest::parse(MANIFEST).unwrap();
    for asset in manifest.assets {
        let path = audio_asset_path(&asset.path);
        let sample = decode_sample(&path);
        assert!(sample.get().len_frames() > 0);
    }
}

fn audio_asset_path(path: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap())
        .join("../../assets")
        .join(path)
}

fn voice_count(app: &mut App) -> usize {
    let world = app.world_mut();
    world
        .query_filtered::<Entity, With<Voice>>()
        .iter(world)
        .count()
}

fn decode_sample(path: &std::path::Path) -> AudioSample {
    let probed = symphonium::probe_from_file(path, None).unwrap();
    let decoded = symphonium::decode_f32(probed, &Default::default(), None, None, None).unwrap();
    SymphoniumAudioF32(decoded).into()
}

#[test]
fn pool_volume_updates_queued_players_without_changing_asset_gain() {
    let mut app = queued_test_app();
    let source = app.world_mut().spawn_empty().id();
    app.world_mut()
        .write_message(SoundRequest::new(SoundCue::MenuConfirm, source));
    app.update();
    let asset_gain = app.world().resource::<SoundBank>().sounds[&SoundCue::MenuConfirm]
        .policy
        .volume;
    let (entity, original_volume) = {
        let world = app.world_mut();
        let mut query = world.query_filtered::<(Entity, &SamplePlayer), With<Voice>>();
        let (entity, player) = query.single(world).unwrap();
        (entity, player.volume)
    };
    assert!((f64::from(original_volume.amp()) - asset_gain).abs() < 1e-6);
    for (settings, expected) in [
        (
            AudioSettings {
                master_volume: 1,
                ui_volume: 1,
            },
            0.000025,
        ),
        (
            AudioSettings {
                master_volume: 50,
                ui_volume: 60,
            },
            0.075,
        ),
        (
            AudioSettings {
                master_volume: 0,
                ui_volume: 100,
            },
            0.0,
        ),
        (AudioSettings::default(), MASTER_GAIN),
    ] {
        app.world_mut().resource_mut::<AudioPreview>().settings = Some(settings);
        app.update();
        let world = app.world_mut();
        let mut query = world.query_filtered::<&VolumeNode, With<SamplerPool<UiPool>>>();
        let pool = query.single(world).unwrap();
        let actual = pool.volume.amp_clamped(pool.min_gain);
        assert_eq!(pool.smooth_seconds, 0.0);
        assert!((f64::from(actual) - expected).abs() < 1e-6);
        assert!((f64::from(actual * original_volume.amp()) - expected * asset_gain).abs() < 1e-6);
        assert_eq!(
            world.get::<SamplePlayer>(entity).unwrap().volume,
            original_volume
        );
    }
}

#[test]
fn despawned_voice_releases_limit_and_exit_cleans_up_players() {
    let mut app = queued_test_app();
    let source = app.world_mut().spawn_empty().id();
    app.world_mut()
        .write_message(SoundRequest::new(SoundCue::MenuConfirm, source));
    app.update();
    let entity = {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<Voice>>()
            .single(world)
            .unwrap()
    };
    app.world_mut().despawn(entity);
    app.world_mut()
        .resource_mut::<Time<Real>>()
        .advance_by(std::time::Duration::from_secs(2));
    app.world_mut()
        .write_message(SoundRequest::new(SoundCue::MenuConfirm, source));
    app.update();
    assert_eq!(voice_count(&mut app), 1);
    app.world_mut().write_message(AppExit::Success);
    app.update();
    assert_eq!(voice_count(&mut app), 0);
}

#[test]
fn last_phase_exit_removes_voices_before_the_pool_runs() {
    use bevy::window::ExitSystems;

    #[derive(Resource, Default)]
    struct PoolObserved {
        ran: bool,
    }

    fn request_exit(mut exit: MessageWriter<AppExit>) {
        exit.write(AppExit::Success);
    }

    fn observe_pool(voices: Query<(), With<Voice>>, mut observed: ResMut<PoolObserved>) {
        assert!(voices.is_empty());
        observed.ran = true;
    }

    let mut app = queued_test_app();
    let source = app.world_mut().spawn_empty().id();
    app.world_mut()
        .write_message(SoundRequest::new(SoundCue::MenuConfirm, source));
    app.update();
    assert_eq!(voice_count(&mut app), 1);
    // 模拟窗口在 Last 才产生退出消息，复用生产注册检查销毁命令的可见性。
    app.init_resource::<PoolObserved>().add_systems(
        Last,
        (
            request_exit.in_set(ExitSystems),
            observe_pool.in_set(SeedlingSystems::Pool),
        ),
    );
    app.update();
    assert!(app.world().resource::<PoolObserved>().ran);
    assert_eq!(voice_count(&mut app), 0);
}

#[test]
fn parameter_changes_do_not_wait_for_the_audio_clock() {
    use bevy_seedling::{SeedlingCorePlugin, node::DiffTimer};

    #[derive(Component)]
    struct ObservedVolume;

    #[derive(Resource, Default)]
    struct DiffObserved {
        changed: bool,
    }

    fn observe_diff(
        timer: DiffTimer,
        volume: Single<Ref<VolumeNode>, With<ObservedVolume>>,
        mut observed: ResMut<DiffObserved>,
    ) {
        observed.changed = timer.should_diff(&*volume);
    }

    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), SeedlingCorePlugin))
        .init_resource::<DiffObserved>()
        .add_systems(Update, observe_diff);
    configure_output_lifecycle(&mut app);
    let node = app
        .world_mut()
        .spawn((ObservedVolume, VolumeNode::default()))
        .id();
    app.finish();
    app.cleanup();
    app.update();
    let elapsed = app
        .world()
        .resource::<Time<bevy_seedling::time::Audio>>()
        .elapsed();
    app.world_mut().get_mut::<VolumeNode>(node).unwrap().volume = amplitude_volume(0.125);
    app.update();
    assert_eq!(
        app.world()
            .resource::<Time<bevy_seedling::time::Audio>>()
            .elapsed(),
        elapsed,
    );
    assert!(app.world().resource::<DiffObserved>().changed);
}

#[test]
fn unavailable_output_keeps_core_running_without_a_device() {
    use bevy_seedling::SeedlingCorePlugin;

    fn unavailable() -> Result {
        Err(StartStreamError::DefaultOutputDeviceNotFound.into())
    }

    fn must_wait_for_output() {
        panic!("audio work ran before a stream was initialized");
    }

    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), SeedlingCorePlugin))
        .add_systems(PostStartup, unavailable)
        .edit_schedule(PostStartup, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        })
        .add_systems(Last, must_wait_for_output.in_set(SeedlingSystems::Acquire));
    configure_output_lifecycle(&mut app);
    app.finish();
    app.cleanup();
    let logs = AudioLog::default();
    tracing::dispatcher::with_default(&logs.dispatch(), || app.update());
    app.update();
    assert!(!app.world().contains_resource::<SampleRate>());
    let bytes = logs.bytes.lock().unwrap();
    let logged = std::str::from_utf8(&bytes).unwrap();
    assert!(logged.contains("audio_device_unavailable"), "{logged}");
    assert!(
        logged.contains("Audio output unavailable; game continues"),
        "{logged}"
    );
}

#[test]
fn output_error_handler_preserves_other_errors_default_policy() {
    fn unrelated_failure() -> Result {
        Err(std::io::Error::other("unrelated failure").into())
    }

    let mut app = App::new();
    configure_output_lifecycle(&mut app);
    app.add_systems(Update, unrelated_failure);
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.update())).is_err());
}
