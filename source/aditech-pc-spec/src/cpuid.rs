//! CPU details straight from the CPUID instruction (works without admin, on any OS).

#[derive(Default, Clone, Debug)]
pub struct CpuIdInfo {
    pub vendor: String,
    pub brand: String,
    pub family: u8,
    pub model: u8,
    pub stepping: u8,
    pub l1d_kb: u64,
    pub l1i_kb: u64,
    pub l2_kb: u64,
    pub l3_kb: u64,
    pub l1d_shared_by: usize,
    pub l2_shared_by: usize,
    pub features: Vec<&'static str>,
    pub virtualization: Option<&'static str>,
    pub hypervisor: Option<String>,
    pub x64: bool,
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub fn read() -> CpuIdInfo {
    use raw_cpuid::{CacheType, CpuId};
    let c = CpuId::new();
    let mut i = CpuIdInfo::default();
    if let Some(v) = c.get_vendor_info() {
        i.vendor = v.as_str().to_string();
    }
    if let Some(b) = c.get_processor_brand_string() {
        i.brand = b.as_str().trim().to_string();
    }
    let mut f = Vec::new();
    if let Some(fi) = c.get_feature_info() {
        i.family = fi.family_id();
        i.model = fi.model_id();
        i.stepping = fi.stepping_id();
        for (on, name) in [
            (fi.has_mmx(), "MMX"),
            (fi.has_sse(), "SSE"),
            (fi.has_sse2(), "SSE2"),
            (fi.has_sse3(), "SSE3"),
            (fi.has_ssse3(), "SSSE3"),
            (fi.has_sse41(), "SSE4.1"),
            (fi.has_sse42(), "SSE4.2"),
            (fi.has_avx(), "AVX"),
            (fi.has_fma(), "FMA3"),
            (fi.has_aesni(), "AES-NI"),
            (fi.has_pclmulqdq(), "CLMUL"),
            (fi.has_f16c(), "F16C"),
            (fi.has_popcnt(), "POPCNT"),
            (fi.has_rdrand(), "RDRAND"),
        ] {
            if on {
                f.push(name);
            }
        }
        if fi.has_vmx() {
            i.virtualization = Some("Intel VT-x");
        }
    }
    if let Some(ef) = c.get_extended_feature_info() {
        for (on, name) in [
            (ef.has_avx2(), "AVX2"),
            (ef.has_bmi1(), "BMI1"),
            (ef.has_bmi2(), "BMI2"),
            (ef.has_adx(), "ADX"),
            (ef.has_sha(), "SHA"),
            (ef.has_rdseed(), "RDSEED"),
            (ef.has_vaes(), "VAES"),
            (ef.has_gfni(), "GFNI"),
            (ef.has_avx512f(), "AVX-512F"),
            (ef.has_avx512dq(), "AVX-512DQ"),
            (ef.has_avx512cd(), "AVX-512CD"),
            (ef.has_avx512bw(), "AVX-512BW"),
            (ef.has_avx512vl(), "AVX-512VL"),
            (ef.has_avx512vnni(), "AVX-512 VNNI"),
            (ef.has_avx512_bf16(), "AVX-512 BF16"),
            (ef.has_avx_vnni(), "AVX-VNNI"),
            (ef.has_amx_tile(), "AMX"),
            (ef.has_sgx(), "SGX"),
        ] {
            if on {
                f.push(name);
            }
        }
    }
    if let Some(ext) = c.get_extended_processor_and_feature_identifiers() {
        i.x64 = ext.has_64bit_mode();
        if ext.has_svm() {
            i.virtualization = Some("AMD-V (SVM)");
        }
        if ext.has_sse4a() {
            f.push("SSE4A");
        }
        if ext.has_lzcnt() {
            f.push("LZCNT/ABM");
        }
    }
    if i.x64 {
        f.insert(0, "x86-64");
    }
    i.features = f;

    // caches: deterministic cache parameters (Intel leaf 4, AMD leaf 0x8000001D)
    if let Some(caches) = c.get_cache_parameters() {
        for cp in caches {
            let size = (cp.associativity() * cp.physical_line_partitions() * cp.coherency_line_size() * cp.sets()) as u64 / 1024;
            match (cp.level(), cp.cache_type()) {
                (1, CacheType::Data) => {
                    i.l1d_kb = size;
                    i.l1d_shared_by = cp.max_cores_for_cache();
                }
                (1, CacheType::Instruction) => i.l1i_kb = size,
                (2, _) => {
                    i.l2_kb = size;
                    i.l2_shared_by = cp.max_cores_for_cache();
                }
                (3, _) => i.l3_kb = size,
                _ => {}
            }
        }
    }
    // AMD legacy leaves as a fallback
    if i.l1d_kb == 0 {
        if let Some(l1) = c.get_l1_cache_and_tlb_info() {
            i.l1d_kb = l1.dcache_size() as u64;
            i.l1i_kb = l1.icache_size() as u64;
        }
    }
    if i.l2_kb == 0 {
        if let Some(l23) = c.get_l2_l3_cache_and_tlb_info() {
            i.l2_kb = l23.l2cache_size() as u64;
            i.l3_kb = l23.l3cache_size() as u64 * 512;
        }
    }
    if let Some(h) = c.get_hypervisor_info() {
        i.hypervisor = Some(format!("{:?}", h.identify()));
    }
    i
}

#[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
pub fn read() -> CpuIdInfo {
    CpuIdInfo::default()
}

/// Best-effort codename / generation from the CPU name, for the summary line.
pub fn generation_hint(brand: &str) -> Option<String> {
    let b = brand.to_ascii_lowercase();
    if b.contains("core(tm) ultra") || b.contains("core ultra") {
        // "Ultra 7 155H" → 155, "Ultra 9 285K" → 285 (skip the tier digit)
        let n = b.split("ultra").nth(1)?.split_whitespace().find_map(|w| {
            let d: String = w.chars().take_while(|c| c.is_ascii_digit()).collect();
            if d.len() >= 3 { d.parse::<u32>().ok() } else { None }
        })?;
        return Some(if n >= 200 { "Intel Core Ultra (Series 2)".into() } else { "Intel Core Ultra (Series 1, Meteor Lake)".into() });
    }
    if b.contains("intel") && b.contains("core") {
        // i7-12700K → 12, i5-8250U → 8, i7-1165G7 → 11
        // the model number is the first token with 4+ leading digits (skips "12th", "i7")
        let digits: String = b
            .split(|c: char| c == '-' || c == ' ')
            .map(|t| t.chars().take_while(|c| c.is_ascii_digit()).collect::<String>())
            .find(|d| d.len() >= 4)?;
        let gen = if digits.len() >= 5 { digits[..2].parse::<u32>().ok()? } else if digits.len() == 4 {
            let two = digits[..2].parse::<u32>().ok()?;
            if (10..=14).contains(&two) { two } else { digits[..1].parse::<u32>().ok()? }
        } else { return None };
        return Some(crate::i18n::tf("Intel Core รุ่นที่ {0}", &[(gen).to_string()]));
    }
    if b.contains("ryzen") {
        let tok = b.split_whitespace().find(|t| t.chars().take_while(|c| c.is_ascii_digit()).count() >= 4)?;
        let first = tok.chars().next()?.to_digit(10)?;
        let arch = match first {
            1 => "Zen / Zen+",
            2 => "Zen+",
            3 => "Zen 2",
            4 | 5 => "Zen 3",
            7 => "Zen 2 – Zen 4",
            8 => "Zen 4",
            9 => "Zen 5",
            _ => return None,
        };
        return Some(crate::i18n::tf("AMD Ryzen ซีรีส์ {0}000 ({1})", &[(first).to_string(), (arch).to_string()]));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::generation_hint as g;
    #[test]
    fn intel_generations() {
        assert_eq!(g("12th Gen Intel(R) Core(TM) i7-12700K").as_deref(), Some(crate::i18n::t("Intel Core รุ่นที่ 12")));
        assert_eq!(g("13th Gen Intel(R) Core(TM) i9-13900K").as_deref(), Some(crate::i18n::t("Intel Core รุ่นที่ 13")));
        assert_eq!(g("11th Gen Intel(R) Core(TM) i7-1165G7 @ 2.80GHz").as_deref(), Some(crate::i18n::t("Intel Core รุ่นที่ 11")));
        assert_eq!(g("Intel(R) Core(TM) i7-10700 CPU @ 2.90GHz").as_deref(), Some(crate::i18n::t("Intel Core รุ่นที่ 10")));
        assert_eq!(g("Intel(R) Core(TM) i5-8250U CPU @ 1.60GHz").as_deref(), Some(crate::i18n::t("Intel Core รุ่นที่ 8")));
        assert_eq!(g("Intel(R) Core(TM) i5-4590 CPU @ 3.30GHz").as_deref(), Some(crate::i18n::t("Intel Core รุ่นที่ 4")));
        assert_eq!(g("Intel(R) Core(TM) Ultra 7 155H").as_deref(), Some("Intel Core Ultra (Series 1, Meteor Lake)"));
        assert_eq!(g("Intel(R) Core(TM) Ultra 7 265K").as_deref(), Some("Intel Core Ultra (Series 2)"));
        assert_eq!(g("Intel(R) Celeron(R) N4020 CPU @ 1.10GHz"), None);
    }
    #[test]
    fn amd_generations() {
        assert_eq!(g("AMD Ryzen 5 5600X 6-Core Processor").as_deref(), Some(crate::i18n::t("AMD Ryzen ซีรีส์ 5000 (Zen 3)")));
        assert_eq!(g("AMD Ryzen 7 3700X 8-Core Processor").as_deref(), Some(crate::i18n::t("AMD Ryzen ซีรีส์ 3000 (Zen 2)")));
        assert_eq!(g("AMD Ryzen 9 9950X 16-Core Processor").as_deref(), Some(crate::i18n::t("AMD Ryzen ซีรีส์ 9000 (Zen 5)")));
        assert_eq!(g("AMD Ryzen 5 1600 Six-Core Processor").as_deref(), Some(crate::i18n::t("AMD Ryzen ซีรีส์ 1000 (Zen / Zen+)")));
    }
}
