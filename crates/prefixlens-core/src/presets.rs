use crate::ir::{HardwarePreset, ModelPreset, PrefixLensError, PresetCatalog, PricingPreset, Result};
use serde::Deserialize;

const MODELS_JSON: &str = include_str!("../../../presets/models/models.json");
const GPUS_TOML: &str = include_str!("../../../presets/hardware/gpus.toml");
const PRICING_TOML: &str = include_str!("../../../presets/pricing/pricing.toml");

#[derive(Deserialize)]
struct GpusFile {
    gpus: Vec<HardwarePreset>,
}

#[derive(Deserialize)]
struct PricingFile {
    profiles: Vec<PricingPreset>,
}

pub fn load_catalog() -> Result<PresetCatalog> {
    let models: Vec<ModelPreset> = serde_json::from_str(MODELS_JSON)?;
    let gpus_file: GpusFile = toml::from_str(GPUS_TOML)?;
    let pricing_file: PricingFile = toml::from_str(PRICING_TOML)?;
    Ok(PresetCatalog {
        models,
        hardware: gpus_file.gpus,
        pricing: pricing_file.profiles,
    })
}

pub fn get_model(id: &str) -> Result<ModelPreset> {
    let catalog = load_catalog()?;
    catalog
        .models
        .into_iter()
        .find(|m| m.id == id || m.display_name.eq_ignore_ascii_case(id))
        .ok_or_else(|| PrefixLensError::UnknownPreset {
            kind: "model",
            id: id.to_string(),
        })
}

pub fn get_hardware(id: &str) -> Result<HardwarePreset> {
    let catalog = load_catalog()?;
    catalog
        .hardware
        .into_iter()
        .find(|h| h.id == id)
        .ok_or_else(|| PrefixLensError::UnknownPreset {
            kind: "hardware",
            id: id.to_string(),
        })
}

pub fn get_pricing(id: &str) -> Result<PricingPreset> {
    let catalog = load_catalog()?;
    catalog
        .pricing
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| PrefixLensError::UnknownPreset {
            kind: "pricing",
            id: id.to_string(),
        })
}

pub fn parse_pricing_toml(content: &str) -> Result<Vec<PricingPreset>> {
    let pricing_file: PricingFile = toml::from_str(content)?;
    Ok(pricing_file.profiles)
}

pub fn parse_hardware_toml(content: &str) -> Result<Vec<HardwarePreset>> {
    let gpus_file: GpusFile = toml::from_str(content)?;
    Ok(gpus_file.gpus)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cost::kv_bytes_per_token;
    use crate::ir::KvPrecision;

    #[test]
    fn embedded_presets_parse_and_match_verified_math() {
        let cat = load_catalog().expect("catalog should load");
        assert!(cat.models.len() >= 7);
        assert!(cat.hardware.len() >= 5);
        assert!(cat.pricing.len() >= 4);

        let llama8b = get_model("llama-3.1-8b").unwrap();
        assert_eq!(kv_bytes_per_token(&llama8b, KvPrecision::Bf16, 4096) as u64, 131_072);

        let llama70b = get_model("llama-3.1-70b").unwrap();
        assert_eq!(kv_bytes_per_token(&llama70b, KvPrecision::Bf16, 4096) as u64, 327_680);
        assert_eq!(kv_bytes_per_token(&llama70b, KvPrecision::Fp8, 4096) as u64, 163_840);

        let qwen7b = get_model("qwen-2.5-7b").unwrap();
        assert_eq!(kv_bytes_per_token(&qwen7b, KvPrecision::Bf16, 4096) as u64, 57_344);

        let dsv3 = get_model("deepseek-v3").unwrap();
        assert_eq!(kv_bytes_per_token(&dsv3, KvPrecision::Bf16, 4096) as u64, 70_272);

        let hybrid = get_model("hybrid-ssm-ref").unwrap();
        assert_eq!(kv_bytes_per_token(&hybrid, KvPrecision::Bf16, 4096) as u64, 16_384);
    }
}
