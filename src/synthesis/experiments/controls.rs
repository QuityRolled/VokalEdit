use serde::{Deserialize, Deserializer, Serialize};
use crate::model::{Extra, PublicModeMap};
use crate::synthesis::{settings::VoiceSelection, voice::{Result,VoiceError}};

#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub struct ExperimentControls {
    pub extended_expression: bool,
    pub random_enabled: bool,
    pub random_seed: u32,
    pub random_amount: f64,
    pub random_signed: bool,
    pub random_lanes: [bool;3],
    pub acoustic_blend: bool,
    pub voices: Vec<BlendTarget>,
    pub harmonic_gain: f32,
    pub aspiration_gain: f32,
    pub ring_depth: f32,
    pub ring_frequency: f32,
    pub growl: Option<GrowlControls>,
    pub dds:super::DdsControls,
    pub random_voice_enabled:bool,
    pub random_voice_seed:u32,
    pub random_voice_amount:f32,
}
impl Default for ExperimentControls {
    fn default()->Self { Self {extended_expression:false,random_enabled:false,random_seed:0,random_amount:100.0,random_signed:false,
        random_lanes:[true;3],acoustic_blend:true,voices:Vec::new(),harmonic_gain:0.0,
        aspiration_gain:0.0,ring_depth:0.0,ring_frequency:60.0,growl:None,dds:Default::default(),
        random_voice_enabled:false,random_voice_seed:0,random_voice_amount:1.0} }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrowlPreset {
    Light,
    Medium,
    Heavy,
    FalseCord,
}
impl GrowlPreset {
    pub const ALL: [Self; 4] = [Self::Light, Self::Medium, Self::Heavy, Self::FalseCord];
    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::Medium => "Medium",
            Self::Heavy => "Heavy",
            Self::FalseCord => "False-cord",
        }
    }
    pub fn controls(self) -> GrowlControls {
        match self {
            Self::Light => GrowlControls { amount: 30.0, roughness: 25.0, pitch_depth: 30.0, mix: 40.0 },
            Self::Medium => GrowlControls { amount: 55.0, roughness: 45.0, pitch_depth: 55.0, mix: 70.0 },
            Self::Heavy => GrowlControls { amount: 80.0, roughness: 70.0, pitch_depth: 80.0, mix: 90.0 },
            Self::FalseCord => GrowlControls { amount: 95.0, roughness: 95.0, pitch_depth: 75.0, mix: 100.0 },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(default)]
pub struct GrowlControls {
    pub amount: f32,
    pub roughness: f32,
    pub pitch_depth: f32,
    pub mix: f32,
}
impl Default for GrowlControls {
    fn default() -> Self {
        Self { amount: 0.0, roughness: 50.0, pitch_depth: 50.0, mix: 100.0 }
    }
}
impl<'de> Deserialize<'de> for GrowlControls {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        #[derive(Default, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        struct Raw {
            amount: Option<f32>,
            roughness: Option<f32>,
            pitch_depth: Option<f32>,
            mix: Option<f32>,
            amplitude: Option<f32>,
            #[serde(rename = "frequency")]
            _frequency: Option<f32>,
        }
        let raw = Raw::deserialize(deserializer)?;
        let default = GrowlControls::default();
        Ok(Self {
            amount: raw.amount.or(raw.amplitude.map(|value| value * 100.0)).unwrap_or(default.amount),
            roughness: raw.roughness.unwrap_or(default.roughness),
            pitch_depth: raw.pitch_depth.unwrap_or(default.pitch_depth),
            mix: raw.mix.unwrap_or(default.mix),
        })
    }
}
impl GrowlControls {
    pub fn valid(self) -> bool {
        [self.amount, self.roughness, self.pitch_depth, self.mix]
            .into_iter()
            .all(|value| value.is_finite() && (0.0..=100.0).contains(&value))
    }
    pub fn from_voice(voice: &crate::synthesis::plan::VoiceInput) -> Result<Self> {
        let local = ExperimentControls::from_extra(&voice.instance_options)?;
        let value = match local.growl {
            Some(value) => value,
            None => ExperimentControls::from_extra(&voice.track_default_options)?.growl.unwrap_or_default(),
        };
        if !value.valid() { return Err(VoiceError::new("Invalid growl controls")); }
        Ok(value)
    }
}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlendTarget {
    pub voice: VoiceSelection,
    pub weight: f32,
    #[serde(default)] pub transpose: i32,
    #[serde(default)] pub inherit_modes: bool,
    #[serde(default)] pub speaker_id: Option<i32>,
}
impl BlendTarget {
    pub fn active<'a>(&self,curves:&std::collections::BTreeMap<String,crate::model::Automation>,notes:impl IntoIterator<Item=&'a Extra>)->Result<bool> {
        if self.weight!=0.0 {return Ok(true);}
        let key=format!("{}:{}",self.voice.database_id,self.voice.revision);
        if curves.get(&format!("voiceBlend_{key}")).is_some_and(|c|c.points.iter().any(|(_,v)|*v>0.0)) {return Ok(true);}
        for note in notes {
            let local=LocalBlendWeight::read(note,&key)?;
            if local.note.is_some_and(|v|v>0.0) || local.phones.values().any(|v|*v>0.0) {return Ok(true);}
        }
        Ok(false)
    }
}
#[derive(Clone,Debug,Default,PartialEq,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub struct LocalBlendWeight {
    pub note: Option<f32>,
    pub phones: std::collections::BTreeMap<usize,f32>,
}
impl LocalBlendWeight {
    pub fn read(extra:&Extra,key:&str)->Result<Self> {
        let values=extra.get("rynthvBlendWeights").map(|v|v.as_object().ok_or_else(||VoiceError::new("Invalid local blend weight object"))).transpose()?;
        let value=values.and_then(|v|v.get(key));
        let result:Self=value.map_or_else(||Ok(Self::default()),|v|serde_json::from_value(v.clone()).map_err(|e|VoiceError::new(e.to_string())))?;
        if result.note.into_iter().chain(result.phones.values().copied()).any(|v|!v.is_finite() || !(0.0..=1.0).contains(&v)) {
            return Err(VoiceError::new("Local blend weight is outside 0..1"));
        }
        Ok(result)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn growl_controls_roundtrip_in_project_extra() {
        let controls = ExperimentControls {
            growl: Some(GrowlControls { amount: 65.0, roughness: 42.0, pitch_depth: 58.0, mix: 77.0 }),
            ..Default::default()
        };
        controls.validate().unwrap();
        let value = serde_json::to_value(&controls).unwrap();
        let mut extra = Extra::new();
        extra.insert("rynthvExperiments".into(), value);
        let parsed = ExperimentControls::from_extra(&extra).unwrap();
        assert_eq!(parsed, controls);
        let growl = parsed.growl.unwrap();
        assert_eq!((growl.amount, growl.roughness, growl.pitch_depth, growl.mix), (65.0, 42.0, 58.0, 77.0));
    }
    #[test]
    fn legacy_growl_controls_load_into_v2_controls() {
        let legacy: GrowlControls = serde_json::from_value(serde_json::json!({"frequency": 55.0, "amplitude": 0.75})).unwrap();
        assert_eq!(legacy, GrowlControls { amount: 75.0, roughness: 50.0, pitch_depth: 50.0, mix: 100.0 });
        assert!(legacy.valid());
    }
    #[test]
    fn growl_presets_map_to_all_four_controls() {
        assert_eq!(GrowlPreset::ALL.map(GrowlPreset::label), ["Light", "Medium", "Heavy", "False-cord"]);
        let light = GrowlPreset::Light.controls();
        let medium = GrowlPreset::Medium.controls();
        let heavy = GrowlPreset::Heavy.controls();
        let false_cord = GrowlPreset::FalseCord.controls();
        assert_eq!(light, GrowlControls { amount: 30.0, roughness: 25.0, pitch_depth: 30.0, mix: 40.0 });
        assert_eq!(medium, GrowlControls { amount: 55.0, roughness: 45.0, pitch_depth: 55.0, mix: 70.0 });
        assert_eq!(heavy, GrowlControls { amount: 80.0, roughness: 70.0, pitch_depth: 80.0, mix: 90.0 });
        assert_eq!(false_cord, GrowlControls { amount: 95.0, roughness: 95.0, pitch_depth: 75.0, mix: 100.0 });
        for preset in GrowlPreset::ALL {
            assert!(preset.controls().valid());
        }
        assert!(light.amount < medium.amount && medium.amount < heavy.amount && heavy.amount < false_cord.amount);
        assert!(light.roughness < medium.roughness && medium.roughness < heavy.roughness && heavy.roughness < false_cord.roughness);
    }
}

impl ExperimentControls {
    pub fn effective(extra:&Extra,settings:super::ExperimentalSettings)->Result<Self> {
        let mut value=Self::from_extra(extra)?;
        value.validate()?;
        if settings.active(settings.random_voices) && settings.voice_blending && value.random_voice_enabled {
            use sha2::{Digest,Sha256};
            let weights:Vec<_>=value.voices.iter().map(|voice| {
                let digest=Sha256::digest(format!("{}/{}/{}",value.random_voice_seed,voice.voice.database_id,voice.voice.revision).as_bytes());
                (f64::from(u32::from_be_bytes(digest[..4].try_into().unwrap()))+1.0)/(f64::from(u32::MAX)+1.0)
            }).collect();
            let total:f64=weights.iter().sum();
            if total>0.0 {for (target,weight) in value.voices.iter_mut().zip(weights) {target.weight=(weight/total*f64::from(value.random_voice_amount)) as f32;}}
        }
        Ok(value)
    }
    pub fn from_extra(extra:&Extra)->Result<Self> {
        extra.get("rynthvExperiments").map_or_else(||Ok(Self::default()),|v|
            serde_json::from_value(v.clone()).map_err(|e|VoiceError::new(format!("Invalid experimental controls: {e}"))))
    }
    pub fn validate(&self)->Result<()> {
        self.dds.validate()?;
        if !self.random_voice_amount.is_finite() || !(0.0..=1.0).contains(&self.random_voice_amount) {return Err(VoiceError::new("Random voice mix amount is outside 0..1"));}
        if !self.random_amount.is_finite() || !(0.0..=300.0).contains(&self.random_amount)
            || self.voices.len()>3 || self.voices.iter().any(|v|!v.weight.is_finite() || !(0.0..=1.0).contains(&v.weight) || !(-24..=24).contains(&v.transpose))
            || !self.harmonic_gain.is_finite() || self.harmonic_gain.abs()>24.0
            || !self.aspiration_gain.is_finite() || self.aspiration_gain.abs()>24.0
            || !self.ring_depth.is_finite() || !(0.0..=1.0).contains(&self.ring_depth)
            || !self.ring_frequency.is_finite() || !(20.0..=150.0).contains(&self.ring_frequency)
            || self.growl.is_some_and(|v|!v.valid()) {
            return Err(VoiceError::new("Experimental controls are outside their supported ranges"));
        }
        for (i,target) in self.voices.iter().enumerate() {
            if self.voices[..i].iter().any(|v|v.voice==target.voice) {return Err(VoiceError::new("Duplicate blend voice revision"));}
        }
        Ok(())
    }
    pub fn random_modes(&self,names:&[String])->PublicModeMap {
        use sha2::{Digest,Sha256};
        let mut sorted=names.to_vec();sorted.sort();sorted.dedup();
        let values:Vec<_>=sorted.iter().map(|name| {
            let hash=Sha256::digest(format!("{}/{name}",self.random_seed).as_bytes());
            let value=u32::from_be_bytes(hash[..4].try_into().unwrap()) as f64/u32::MAX as f64;
            if self.random_signed {value*2.0-1.0}else{value}
        }).collect();
        let total:f64=values.iter().map(|v|v.abs()).sum();
        if total==0.0 {return PublicModeMap::new();}
        sorted.into_iter().zip(values).map(|(name,value)| {
            let lane=|i|Some(if self.random_lanes[i] {value/total*self.random_amount}else{0.0});
            (name,crate::model::PublicModeControl{pitch:lane(0),timbre:lane(1),pronunciation:lane(2)})
        }).collect()
    }
}
