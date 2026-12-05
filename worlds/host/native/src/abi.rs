//! Loads `worlds/abi/vudo-world-v1.toml`, the ABI source of truth (§20.1).
//!
//! The file is embedded at build time with `include_str!`, so a stale build
//! cannot run against a different ABI file: editing the TOML rebuilds this
//! crate, and the linker check in [`crate::linker::new_linker`] then fails
//! on any divergence.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

/// The raw ABI TOML.
pub const ABI_TOML: &str = include_str!("../../../abi/vudo-world-v1.toml");

/// The parsed ABI file. Only the `[world_v1]` namespace is used here.
#[derive(Debug, Deserialize)]
pub struct AbiFile {
    /// The `vudo_world_v1` namespace.
    pub world_v1: WorldV1,
}

/// `[world_v1]` and everything under it.
#[derive(Debug, Deserialize)]
pub struct WorldV1 {
    /// Import module name (`vudo_world_v1`).
    pub module: String,
    /// Contract status (`proposed` until Freeze C).
    pub status: String,
    /// Number of functions.
    pub count: usize,
    /// Capability families.
    pub families: Vec<FamilySpec>,
    /// The five §11.1 states plus UNKNOWN.
    pub capability_states: Vec<CapStateSpec>,
    /// Ordered validation steps.
    pub validation: Vec<ValidationStep>,
    /// Handle bit layout.
    pub handles: HandleSpec,
    /// Handle resource families.
    pub handle_families: Vec<HandleFamilySpec>,
    /// Async lifecycle.
    #[serde(rename = "async")]
    pub async_ops: AsyncSpec,
    /// ABI maxima.
    pub limits: BTreeMap<String, u64>,
    /// Record layouts.
    pub records: Vec<RecordSpec>,
    /// Function signatures.
    pub functions: Vec<FnSpec>,
    /// §10.5 status codes.
    pub status_codes: Vec<StatusSpec>,
}

/// One `[[world_v1.families]]` entry.
#[derive(Debug, Deserialize)]
pub struct FamilySpec {
    /// Versioned family name, e.g. `world.render.v1`.
    pub name: String,
    /// Name passed to `host_capability_query`, e.g. `world.render`.
    pub query_name: String,
    /// Major version.
    pub version: u32,
    /// 0 if policy can never deny it.
    pub deniable: u32,
}

/// One `[[world_v1.capability_states]]` entry.
#[derive(Debug, Deserialize)]
pub struct CapStateSpec {
    /// Wire code in `CapabilityInfo.state`.
    pub code: u32,
    /// State name.
    pub name: String,
    /// Status name a call returns in this state.
    pub call_status: String,
}

/// One `[[world_v1.validation]]` entry.
#[derive(Debug, Deserialize)]
pub struct ValidationStep {
    /// 1-based order.
    pub step: u32,
    /// What is checked.
    pub check: String,
    /// Status on failure.
    pub status: String,
}

/// `[world_v1.handles]`.
#[derive(Debug, Deserialize)]
pub struct HandleSpec {
    /// Total bits.
    pub width: u32,
    /// `name:uN@shift` fields.
    pub fields: Vec<String>,
    /// The null handle.
    pub null: u32,
    /// Highest generation before a slot is retired.
    pub max_generation: u32,
    /// Highest instance tag.
    pub max_instance_tags: u32,
    /// Highest slot index.
    pub max_index: u32,
}

/// One `[[world_v1.handle_families]]` entry.
#[derive(Debug, Deserialize)]
pub struct HandleFamilySpec {
    /// Family field value.
    pub code: u32,
    /// Resource name.
    pub name: String,
    /// Capability family that owns it.
    pub family: String,
}

/// `[world_v1.async]`.
#[derive(Debug, Deserialize)]
pub struct AsyncSpec {
    /// State names.
    pub states: Vec<String>,
    /// Wire codes for `states`, in the same order.
    pub state_codes: Vec<u32>,
    /// Allowed `FROM>TO` transitions.
    pub transitions: Vec<String>,
    /// Default request deadline.
    pub default_timeout_us: i64,
    /// Status of a timed-out request.
    pub timeout_status: String,
    /// ResultRecord header flag bit that cancels a request.
    pub cancel_flag: u16,
}

/// One `[[world_v1.records]]` entry.
#[derive(Debug, Deserialize)]
pub struct RecordSpec {
    /// Record name.
    pub name: String,
    /// Record version (0 for the Header itself).
    pub version: u16,
    /// Fixed-part size in bytes.
    pub size: usize,
    /// Required alignment of the record start.
    pub align: usize,
    /// 1 if a variable tail follows the fixed part.
    pub variable: u32,
    /// `in`, `out` or `both`.
    pub direction: String,
    /// `name:type@offset` field list.
    pub fields: Vec<String>,
}

/// One parsed record field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    /// Field name.
    pub name: String,
    /// Element type (`u32`, `f32`, `Header`, ...).
    pub ty: String,
    /// Array length (1 for scalars).
    pub count: usize,
    /// Byte offset.
    pub offset: usize,
}

impl Field {
    /// Size and alignment of one element of this field's type.
    pub fn elem_size_align(&self) -> Option<(usize, usize)> {
        Some(match self.ty.as_str() {
            "u8" => (1, 1),
            "u16" => (2, 2),
            "u32" | "i32" | "f32" => (4, 4),
            "u64" | "i64" => (8, 8),
            "Header" => (8, 4),
            _ => return None,
        })
    }
}

impl RecordSpec {
    /// Parses the `fields` strings.
    pub fn parsed_fields(&self) -> Result<Vec<Field>, String> {
        self.fields
            .iter()
            .map(|f| {
                let (name, rest) = f.split_once(':').ok_or(format!("{f}: no `:`"))?;
                let (ty, off) = rest.split_once('@').ok_or(format!("{f}: no `@`"))?;
                let (ty, count) = match ty.split_once('[') {
                    Some((t, n)) => {
                        let n = n.strip_suffix(']').ok_or(format!("{f}: bad array"))?;
                        (t, n.parse().map_err(|_| format!("{f}: bad count"))?)
                    }
                    None => (ty, 1),
                };
                Ok(Field {
                    name: name.to_string(),
                    ty: ty.to_string(),
                    count,
                    offset: off.parse().map_err(|_| format!("{f}: bad offset"))?,
                })
            })
            .collect()
    }

    /// Checks the offset table: fields are in order, naturally aligned, do
    /// not overlap, leave no gaps, and end exactly at `size`. Records other
    /// than the Header and the array elements start with a `Header`.
    pub fn check_layout(&self) -> Result<(), String> {
        let fields = self.parsed_fields()?;
        let mut end = 0;
        let mut max_align = 1;
        for f in &fields {
            let (size, align) = f
                .elem_size_align()
                .ok_or(format!("{}.{}: unknown type {}", self.name, f.name, f.ty))?;
            if f.offset != end {
                return Err(format!(
                    "{}.{} at {} but previous field ends at {end} (gap or overlap)",
                    self.name, f.name, f.offset
                ));
            }
            if f.offset % align != 0 {
                return Err(format!("{}.{} misaligned", self.name, f.name));
            }
            max_align = max_align.max(align);
            end = f.offset + size * f.count;
        }
        if end != self.size {
            return Err(format!(
                "{}: fields end at {end}, size {}",
                self.name, self.size
            ));
        }
        if !self.size.is_multiple_of(max_align)
            || self.align < max_align
            || !self.size.is_multiple_of(self.align)
        {
            return Err(format!("{}: size/align inconsistent", self.name));
        }
        let element = ["Header", "InputEvent", "RenderItem", "RenderLight"];
        if !element.contains(&self.name.as_str())
            && fields.first().map(|f| f.ty.as_str()) != Some("Header")
        {
            return Err(format!("{}: does not start with Header", self.name));
        }
        Ok(())
    }
}

/// One `[[world_v1.functions]]` entry.
#[derive(Debug, Deserialize)]
pub struct FnSpec {
    /// Import name.
    pub name: String,
    /// Capability family.
    pub family: String,
    /// `proposed` until frozen.
    pub status: String,
    /// WASM param types.
    pub params: Vec<String>,
    /// WASM result type.
    pub result: String,
    /// Param names.
    pub param_names: Vec<String>,
    /// Records at the input pointer params.
    pub records_in: Vec<String>,
    /// Records at the output pointer params.
    pub records_out: Vec<String>,
    /// Status names the function may return.
    pub statuses: Vec<String>,
}

/// One `[[world_v1.status_codes]]` entry.
#[derive(Debug, Deserialize)]
pub struct StatusSpec {
    /// Numeric code.
    pub code: i32,
    /// Name.
    pub name: String,
}

impl WorldV1 {
    /// Looks up a record by name.
    pub fn record(&self, name: &str) -> Option<&RecordSpec> {
        self.records.iter().find(|r| r.name == name)
    }

    /// Looks up a function by name.
    pub fn function(&self, name: &str) -> Option<&FnSpec> {
        self.functions.iter().find(|f| f.name == name)
    }
}

/// Parses an ABI TOML document.
pub fn parse(src: &str) -> Result<AbiFile, toml::de::Error> {
    toml::from_str(src)
}

/// The embedded ABI, parsed once.
///
/// # Panics
///
/// Panics if the embedded TOML does not parse. The crate's tests catch
/// that before anything ships.
pub fn spec() -> &'static WorldV1 {
    static SPEC: OnceLock<AbiFile> = OnceLock::new();
    &SPEC
        .get_or_init(|| parse(ABI_TOML).expect("worlds/abi/vudo-world-v1.toml must parse"))
        .world_v1
}
