use std::collections::BTreeMap;
use crate::{model::Automation, synthesis::plan::{GlobalBlick,OwnerInput,TempoMapping}};

#[derive(Clone,Debug,PartialEq)]
pub struct PreparedAutomation {
    curves: BTreeMap<String,Automation>,
    tempo: TempoMapping,
    offset: GlobalBlick,
}

impl PreparedAutomation {
    pub(super) fn add_growl(input:&OwnerInput,curves:&mut BTreeMap<String,Automation>)->crate::synthesis::voice::Result<()> {
        use crate::synthesis::{experiments::GrowlControls,voice::VoiceError};
        let controls=GrowlControls::from_voice(&input.voice)?;
        let legacy_amount=input.automation.get("growl_amplitude");
        let entries=[
            ("growl_amount",input.automation.get("growl_amount").or(legacy_amount),f64::from(controls.amount)/100.0,0.0),
            ("growl_roughness",input.automation.get("growl_roughness"),f64::from(controls.roughness)/100.0,0.5),
            ("growl_pitch_depth",input.automation.get("growl_pitch_depth"),f64::from(controls.pitch_depth)/100.0,0.5),
            ("growl_mix",input.automation.get("growl_mix"),f64::from(controls.mix)/100.0,1.0),
        ];
        for (key,source,constant,default) in entries {
            let mut curve=source.cloned().unwrap_or_default();
            curve.validate().map_err(VoiceError::new)?;
            if curve.points.len()>90000
                || curve.points.iter().any(|(_,v)|!(0.0..=1.0).contains(v)) {
                return Err(VoiceError::new("Invalid growl curve"));
            }
            if curve.points.is_empty() {curve.insert(0,constant);}
            else {for (_,value) in &mut curve.points {*value=(*value+constant-default).clamp(0.0,1.0);}}
            curves.insert(key.into(),curve);
        }
        Ok(())
    }
    pub fn for_experiments(input:&OwnerInput)->Option<Self> {Self::new(input)}
    pub(crate) fn new(input:&OwnerInput)->Option<Self> {
        input.automation.values().any(|curve|!curve.points.is_empty()).then(||Self {
            curves:input.automation.clone(),tempo:input.tempo.clone(),offset:input.content_offset,
        })
    }
    pub fn value(&self,key:&str,seconds:f64,default:f32)->f32 {
        let local=(i128::from(self.tempo.position_at(seconds).0)-i128::from(self.offset.0))
            .clamp(i128::from(i64::MIN),i128::from(i64::MAX)) as i64;
        self.curves.get(key).map_or(default,|curve|curve.sample(local,default))
    }
    pub fn has(&self,key:&str)->bool {
        self.curves.get(key).is_some_and(|curve|!curve.points.is_empty())
    }
    pub fn mode_names(&self)->impl Iterator<Item=&str> {
        self.curves.iter().filter(|(_,c)|!c.points.is_empty())
            .filter_map(|(key,_)|key.strip_prefix("vocalMode_").or_else(||key.strip_prefix("vocalModeComponent_").and_then(|v|v.split_once(':').filter(|(lane,_)| matches!(*lane,"pitch"|"timbre"|"pronunciation")).map(|(_,name)|name))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::QUARTER;
    use crate::synthesis::{
        experiments::{ExperimentControls, GrowlControls},
        plan::VoiceInput,
    };

    fn input(automation: BTreeMap<String, crate::model::Automation>, growl: GrowlControls) -> OwnerInput {
        let mut options = BTreeMap::new();
        options.insert(
            "rynthvExperiments".to_owned(),
            serde_json::to_value(ExperimentControls { growl: Some(growl), ..Default::default() }).unwrap(),
        );
        OwnerInput {
            experiments: Default::default(),
            group_id: String::new(),
            content_offset: GlobalBlick(0),
            visible_begin: GlobalBlick(0),
            visible_end: None,
            section_bounds: None,
            pitch_offset: 0,
            notes: Vec::new(),
            automation,
            pitch_controls: Vec::new(),
            system_pitch_delta: None,
            group_options: Default::default(),
            voice: VoiceInput {
                auto_pronunciation_adjustments: false,
                track_default_is_self: true,
                model_source_identity: None,
                database: Default::default(),
                instance_options: options,
                track_default_database: Default::default(),
                track_default_options: Default::default(),
                track_options: Default::default(),
                dictionary: None,
            },
            tempo: TempoMapping {
                origin_seconds: 0.0,
                points: vec![crate::synthesis::plan::TempoPoint {
                    position: GlobalBlick(0),
                    bpm: 120.0,
                }],
                extensions: Default::default(),
                event_extensions: Vec::new(),
            },
            sample_rate: crate::synthesis::score::SAMPLE_RATE,
            output_options: Default::default(),
            project_options: Default::default(),
        }
    }

    fn curve(points: Vec<(i64, f64)>) -> crate::model::Automation {
        crate::model::Automation { mode: "linear".into(), points, extra: Default::default() }
    }

    #[test]
    fn growl_automation_reads_all_four_controls_and_legacy_amount() {
        let controls = GrowlControls { amount: 40.0, roughness: 50.0, pitch_depth: 50.0, mix: 100.0 };
        let mut automation = BTreeMap::new();
        automation.insert("growl_amount".into(), curve(vec![(0, 0.25), (QUARTER, 0.5)]));
        automation.insert("growl_pitch_depth".into(), curve(vec![(0, 0.2), (QUARTER, 0.4)]));
        automation.insert("growl_mix".into(), curve(vec![(0, 0.3), (QUARTER, 0.7)]));
        let mut source = input(automation, controls);
        let mut prepared_curves = BTreeMap::new();
        PreparedAutomation::add_growl(&source, &mut prepared_curves).unwrap();
        source.automation = prepared_curves;
        let prepared = PreparedAutomation::new(&source).unwrap();
        assert!((prepared.value("growl_amount", 0.0, 0.0) - 0.65).abs() < 1e-5);
        assert!((prepared.value("growl_amount", 0.5, 0.0) - 0.9).abs() < 1e-5);
        assert!((prepared.value("growl_roughness", 0.0, 0.0) - 0.5).abs() < 1e-5);
        assert!((prepared.value("growl_pitch_depth", 0.0, 0.0) - 0.2).abs() < 1e-5);
        assert!((prepared.value("growl_pitch_depth", 0.5, 0.0) - 0.4).abs() < 1e-5);
        assert!((prepared.value("growl_mix", 0.0, 0.0) - 0.3).abs() < 1e-5);
        assert!((prepared.value("growl_mix", 0.5, 0.0) - 0.7).abs() < 1e-5);

        let mut legacy = BTreeMap::new();
        legacy.insert("growl_amplitude".into(), curve(vec![(0, 0.2), (QUARTER, 0.6)]));
        let mut legacy_source = input(legacy, controls);
        let mut legacy_curves = BTreeMap::new();
        PreparedAutomation::add_growl(&legacy_source, &mut legacy_curves).unwrap();
        assert!(legacy_curves.contains_key("growl_amount"));
        assert!(!legacy_curves.contains_key("growl_amplitude"));
        legacy_source.automation = legacy_curves;
        let prepared = PreparedAutomation::new(&legacy_source).unwrap();
        assert!((prepared.value("growl_amount", 0.0, 0.0) - 0.6).abs() < 1e-5);
        assert!((prepared.value("growl_amount", 0.5, 0.0) - 1.0).abs() < 1e-5);
    }
}
