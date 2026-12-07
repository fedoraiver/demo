//! 音效清单与播放策略的加载边界。

use super::{MAX_VOICES, SoundCue};
use serde::Deserialize;
use std::collections::HashSet;

const SUPPORTED_SCHEMA_VERSION: u32 = 1;
const MAX_COOLDOWN_SECONDS: f64 = 10.0;

#[derive(Deserialize)]
pub(super) struct Manifest {
    schema_version: u32,
    pub(super) assets: Vec<ManifestAsset>,
}

#[derive(Deserialize)]
pub(super) struct ManifestAsset {
    pub(super) id: String,
    pub(super) path: String,
    pub(super) category: String,
    event_ids: Vec<String>,
    pub(super) playback: PlaybackPolicy,
}

impl ManifestAsset {
    /// 按项目登记顺序返回此素材关联的声音事件，同一事件只返回一次。
    pub(super) fn cues(&self) -> impl Iterator<Item = SoundCue> + '_ {
        SoundCue::ALL.into_iter().filter(|cue| self.maps_cue(*cue))
    }

    fn maps_cue(&self, cue: SoundCue) -> bool {
        self.event_ids.iter().any(|id| id == cue.id())
    }

    fn has_valid_path(&self) -> bool {
        self.path.starts_with(&format!("audio/{}/", self.category))
            && !self.path.contains("..")
            && (self.path.ends_with(".wav") || self.path.ends_with(".ogg"))
    }
}

#[derive(Deserialize, Clone)]
pub(super) struct PlaybackPolicy {
    pub(super) volume: f64,
    pub(super) cooldown_seconds: f64,
    pub(super) max_instances: usize,
    pub(super) looped: bool,
}

impl PlaybackPolicy {
    /// 清单允许分数振幅与秒数，单事件实例上限不能超过池容量。
    fn is_valid(&self) -> bool {
        self.volume.is_finite()
            && (0.0..=1.0).contains(&self.volume)
            && self.cooldown_seconds.is_finite()
            && (0.0..=MAX_COOLDOWN_SECONDS).contains(&self.cooldown_seconds)
            && (1..=MAX_VOICES).contains(&self.max_instances)
    }
}

impl Manifest {
    /// 校验资源策略与已注册事件的映射，分类由各事件的契约决定。
    /// 校验失败返回错误，加载端记录日志并停止本次声音资源加载。
    pub(super) fn parse(text: &str) -> Result<Self, String> {
        let manifest: Self = serde_json::from_str(text).map_err(|error| error.to_string())?;
        if manifest.schema_version != SUPPORTED_SCHEMA_VERSION {
            return Err("Unsupported audio manifest schema".into());
        }
        let mut ids = HashSet::new();
        for asset in &manifest.assets {
            if !ids.insert(&asset.id) || !asset.has_valid_path() || !asset.playback.is_valid() {
                return Err(format!("Invalid audio asset policy: {}", asset.id));
            }
        }
        for cue in SoundCue::ALL {
            let mut matches = manifest.assets.iter().filter(|asset| asset.maps_cue(cue));
            let valid_mapping = matches
                .next()
                .is_some_and(|asset| !asset.playback.looped && asset.category == cue.category());
            if !valid_mapping || matches.next().is_some() {
                return Err(format!("Invalid one-shot event mapping: {}", cue.id()));
            }
        }
        Ok(manifest)
    }
}
