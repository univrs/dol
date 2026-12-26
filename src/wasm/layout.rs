//! Gene memory layout computation for WASM compilation.
//!
//! This module computes the memory layout of DOL genes (struct-like types)
//! for WebAssembly linear memory, following C-like alignment rules.
//!
//! ## Overview
//!
//! DOL genes are the atomic units of the ontology, similar to structs in C or Rust.
//! When compiled to WASM, genes are laid out in linear memory with C-like layout
//! rules (size, alignment, padding).
//!
//! ## Type Mapping
//!
//! | DOL Type     | WASM Type | Size (bytes) | Alignment |
//! |--------------|-----------|--------------|-----------|
//! | `Int32`      | `i32`     | 4            | 4         |
//! | `Int64`      | `i64`     | 8            | 8         |
//! | `u64`        | `i64`     | 8            | 8         |
//! | `Float32`    | `f32`     | 4            | 4         |
//! | `Float64`    | `f64`     | 8            | 8         |
//! | `Bool`       | `i32`     | 4            | 4         |
//! | `Char`       | `i32`     | 4            | 4         |
//! | `Gene` (ref) | `i32`     | 4            | 4         |
//! | `string`     | `i32`     | 4            | 4         |
//!
//! A `string` field holds a pointer to `[len: u32 LE][utf-8 bytes]` in linear
//! memory (the format of the compiler's string pool). Host calls receive it as
//! the ABI pair `(ptr + 4, len)`. A `u64` field stores the raw 64 bits in an
//! `i64` slot; it is never narrowed to `i32`.
//!
//! ## Layout Rules
//!
//! 1. Each field is placed at the lowest offset that satisfies its alignment
//! 2. The struct's alignment is the maximum alignment of all fields
//! 3. The struct is padded at the end to be a multiple of its alignment
//! 4. Fields are laid out in declaration order (no reordering)
//!
//! ## Example
//!
//! ```rust,ignore
//! use metadol::wasm::layout::{GeneLayoutRegistry, compute_gene_layout};
//!
//! let mut registry = GeneLayoutRegistry::new();
//! let layout = compute_gene_layout(&gene, &registry)?;
//!
//! assert_eq!(layout.total_size, 16);  // For a Point with two f64 fields
//! assert_eq!(layout.alignment, 8);
//! ```

use std::collections::HashMap;

use crate::wasm::WasmError;

/// WASM type information for field access.
///
/// Represents the primitive types available in WebAssembly,
/// plus a `Ptr` variant for pointer values (which are i32 in WASM).
///
/// # Example
///
/// ```rust,ignore
/// use metadol::wasm::layout::WasmFieldType;
///
/// let field_type = WasmFieldType::F64;
/// assert_eq!(field_type.size(), 8);
/// assert_eq!(field_type.alignment(), 8);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WasmFieldType {
    /// 32-bit integer
    I32,
    /// 64-bit integer
    I64,
    /// 32-bit float
    F32,
    /// 64-bit float
    F64,
    /// Pointer (i32 address in linear memory)
    Ptr,
}

impl WasmFieldType {
    /// Convert to wasm_encoder ValType.
    ///
    /// This is used when generating WASM function signatures and locals.
    #[cfg(feature = "wasm-compile")]
    pub fn to_val_type(self) -> wasm_encoder::ValType {
        match self {
            WasmFieldType::I32 | WasmFieldType::Ptr => wasm_encoder::ValType::I32,
            WasmFieldType::I64 => wasm_encoder::ValType::I64,
            WasmFieldType::F32 => wasm_encoder::ValType::F32,
            WasmFieldType::F64 => wasm_encoder::ValType::F64,
        }
    }

    /// Get the size in bytes.
    ///
    /// Returns the number of bytes this type occupies in memory.
    pub fn size(self) -> u32 {
        match self {
            WasmFieldType::I32 | WasmFieldType::F32 | WasmFieldType::Ptr => 4,
            WasmFieldType::I64 | WasmFieldType::F64 => 8,
        }
    }

    /// Get the alignment requirement.
    ///
    /// For WASM, alignment equals size for primitive types.
    pub fn alignment(self) -> u32 {
        self.size() // For WASM, alignment == size for primitive types
    }

    /// Get the alignment as a log2 value for WASM MemArg.
    ///
    /// WASM memory instructions use log2(alignment) as their alignment parameter.
    pub fn alignment_log2(self) -> u32 {
        self.alignment().trailing_zeros()
    }
}

impl std::fmt::Display for WasmFieldType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WasmFieldType::I32 => write!(f, "i32"),
            WasmFieldType::I64 => write!(f, "i64"),
            WasmFieldType::F32 => write!(f, "f32"),
            WasmFieldType::F64 => write!(f, "f64"),
            WasmFieldType::Ptr => write!(f, "ptr"),
        }
    }
}

/// Describes a single field within a gene layout.
///
/// Contains all the information needed to generate WASM load/store
/// instructions for accessing this field.
///
/// # Example
///
/// ```rust,ignore
/// use metadol::wasm::layout::{FieldLayout, WasmFieldType};
///
/// let field = FieldLayout {
///     name: "x".to_string(),
///     offset: 0,
///     size: 8,
///     alignment: 8,
///     wasm_type: WasmFieldType::F64,
///     is_reference: false,
///     nested_layout: None,
/// };
/// ```
#[derive(Debug, Clone)]
pub struct FieldLayout {
    /// Field name
    pub name: String,

    /// Byte offset from struct base address
    pub offset: u32,

    /// Size in bytes
    pub size: u32,

    /// Alignment requirement in bytes
    pub alignment: u32,

    /// WASM value type for load/store instructions
    pub wasm_type: WasmFieldType,

    /// True if this field is a pointer to another gene
    pub is_reference: bool,

    /// For inline genes, the nested layout; None for primitives
    pub nested_layout: Option<Box<GeneLayout>>,
}

impl FieldLayout {
    /// Create a new field layout for a primitive type.
    pub fn primitive(name: impl Into<String>, offset: u32, wasm_type: WasmFieldType) -> Self {
        Self {
            name: name.into(),
            offset,
            size: wasm_type.size(),
            alignment: wasm_type.alignment(),
            wasm_type,
            is_reference: false,
            nested_layout: None,
        }
    }

    /// Create a new field layout for a reference (pointer) type.
    pub fn reference(name: impl Into<String>, offset: u32) -> Self {
        Self {
            name: name.into(),
            offset,
            size: 4,
            alignment: 4,
            wasm_type: WasmFieldType::Ptr,
            is_reference: true,
            nested_layout: None,
        }
    }

    /// Create a new field layout for an inline (embedded) gene.
    pub fn inline(name: impl Into<String>, offset: u32, layout: GeneLayout) -> Self {
        Self {
            name: name.into(),
            offset,
            size: layout.total_size,
            alignment: layout.alignment,
            // For inline genes, we use I32 as a placeholder type.
            // Field access will traverse nested_layout for actual fields.
            wasm_type: WasmFieldType::I32,
            is_reference: false,
            nested_layout: Some(Box::new(layout)),
        }
    }
}

/// Describes the memory layout of a gene (struct-like type).
///
/// Contains the complete layout information needed to allocate
/// memory for a gene instance and access its fields.
///
/// # Example
///
/// ```rust,ignore
/// use metadol::wasm::layout::GeneLayout;
///
/// // Layout for a Point gene with x: f64, y: f64
/// let layout = GeneLayout {
///     name: "Point".to_string(),
///     fields: vec![/* ... */],
///     total_size: 16,
///     alignment: 8,
/// };
/// ```
#[derive(Debug, Clone)]
pub struct GeneLayout {
    /// Fully qualified gene name (e.g., "geometry.Point")
    pub name: String,

    /// Fields in declaration order with computed offsets
    pub fields: Vec<FieldLayout>,

    /// Total size in bytes (including padding)
    pub total_size: u32,

    /// Alignment requirement in bytes
    pub alignment: u32,
}

impl GeneLayout {
    /// Create a new empty gene layout.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            fields: Vec::new(),
            total_size: 0,
            alignment: 1,
        }
    }

    /// Get a field by name.
    ///
    /// Returns `None` if no field with the given name exists.
    pub fn get_field(&self, name: &str) -> Option<&FieldLayout> {
        self.fields.iter().find(|f| f.name == name)
    }

    /// Get a field's offset by name.
    ///
    /// Returns `None` if no field with the given name exists.
    pub fn get_field_offset(&self, name: &str) -> Option<u32> {
        self.get_field(name).map(|f| f.offset)
    }

    /// Get the type ID for this gene.
    ///
    /// This is a hash of the gene name, used for runtime type identification.
    /// In practice, a type registry with sequential IDs would be more efficient.
    pub fn type_id(&self) -> u32 {
        let mut hash = 0u32;
        for byte in self.name.bytes() {
            hash = hash.wrapping_mul(31).wrapping_add(byte as u32);
        }
        hash
    }

    /// Returns true if this gene has any reference (pointer) fields.
    ///
    /// This is useful for GC root tracking.
    pub fn has_references(&self) -> bool {
        self.fields.iter().any(|f| f.is_reference)
    }

    /// Get the offsets of all pointer fields.
    ///
    /// Returns a vector of offsets for fields that contain pointers,
    /// useful for garbage collection traversal.
    pub fn pointer_offsets(&self) -> Vec<u32> {
        self.fields
            .iter()
            .filter(|f| f.is_reference)
            .map(|f| f.offset)
            .collect()
    }

    /// Get the number of fields.
    pub fn field_count(&self) -> usize {
        self.fields.len()
    }

    /// Check if the gene has no fields.
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }
}

impl Default for GeneLayout {
    fn default() -> Self {
        Self::new("")
    }
}

/// Registry for looking up gene layouts by name.
///
/// Maintains a collection of computed gene layouts that can be
/// referenced when computing layouts for genes with nested types.
///
/// # Example
///
/// ```rust,ignore
/// use metadol::wasm::layout::GeneLayoutRegistry;
///
/// let mut registry = GeneLayoutRegistry::new();
///
/// // Register a Point layout
/// registry.register(point_layout);
///
/// // Later, when computing Rectangle layout, we can look up Point
/// let point = registry.get("Point");
/// ```
#[derive(Debug, Default, Clone)]
pub struct GeneLayoutRegistry {
    layouts: HashMap<String, GeneLayout>,
    /// `gen`s that are enums (`gen X { type: enum { ... } }`), and whether
    /// a variant carries data. A field of such a type holds a 4-byte value,
    /// not an inline copy: the pointer to a sum value, or the tag.
    enums: HashMap<String, bool>,
}

impl GeneLayoutRegistry {
    /// Create a new empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a layout in the registry.
    ///
    /// If a layout with the same name already exists, it will be replaced.
    pub fn register(&mut self, layout: GeneLayout) {
        self.layouts.insert(layout.name.clone(), layout);
    }

    /// Get a layout by name.
    ///
    /// Returns `None` if no layout with the given name has been registered.
    pub fn get(&self, name: &str) -> Option<&GeneLayout> {
        self.layouts.get(name)
    }

    /// Check if a layout with the given name exists.
    pub fn contains(&self, name: &str) -> bool {
        self.layouts.contains_key(name)
    }

    /// Get the number of registered layouts.
    pub fn len(&self) -> usize {
        self.layouts.len()
    }

    /// Check if the registry is empty.
    pub fn is_empty(&self) -> bool {
        self.layouts.is_empty()
    }

    /// Iterate over all registered layouts.
    pub fn iter(&self) -> impl Iterator<Item = (&String, &GeneLayout)> {
        self.layouts.iter()
    }

    /// All registered layout names, sorted, so that emitted modules do not
    /// depend on hash order.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.layouts.keys().cloned().collect();
        names.sort();
        names
    }

    /// Remove a layout from the registry.
    ///
    /// Returns the removed layout if it existed.
    pub fn remove(&mut self, name: &str) -> Option<GeneLayout> {
        self.layouts.remove(name)
    }

    /// Clear all registered layouts.
    pub fn clear(&mut self) {
        self.layouts.clear();
        self.enums.clear();
    }

    /// Record that the `gen` `name` is an enum; `carries_data` when a
    /// variant has fields (a sum type, stored behind a pointer).
    pub fn mark_enum(&mut self, name: &str, carries_data: bool) {
        self.enums.insert(name.to_string(), carries_data);
    }
}

// ============================================================================
// Enum Registry - For tracking enum definitions and variant indices
// ============================================================================

/// Definition of an enum type with its variants.
///
/// Simple enums (no payload) are represented as i32 discriminants in WASM.
/// This struct tracks variant names and their indices for compilation.
///
/// # Example
///
/// ```rust,ignore
/// // DOL:
/// // gene AccountType {
/// //     type: enum { Node, RevivalPool, Treasury }
/// // }
///
/// // Becomes:
/// // EnumDef {
/// //     name: "AccountType",
/// //     variants: [
/// //         EnumVariantDef { name: "Node", index: 0 },
/// //         EnumVariantDef { name: "RevivalPool", index: 1 },
/// //         EnumVariantDef { name: "Treasury", index: 2 },
/// //     ]
/// // }
/// ```
#[derive(Debug, Clone)]
pub struct EnumDef {
    /// Name of the enum type
    pub name: String,
    /// Ordered list of variants with their discriminant indices
    pub variants: Vec<EnumVariantDef>,
}

/// A single enum variant with its discriminant index.
#[derive(Debug, Clone)]
pub struct EnumVariantDef {
    /// Name of the variant
    pub name: String,
    /// Discriminant value (i32 in WASM)
    pub index: i32,
}

impl EnumDef {
    /// Create a new enum definition from variant names.
    ///
    /// Variants are assigned sequential indices starting from 0.
    pub fn new(name: String, variant_names: Vec<String>) -> Self {
        let variants = variant_names
            .into_iter()
            .enumerate()
            .map(|(i, name)| EnumVariantDef {
                name,
                index: i as i32,
            })
            .collect();
        Self { name, variants }
    }

    /// Create a new enum definition with explicit discriminant values.
    pub fn with_discriminants(name: String, variants: Vec<(String, i32)>) -> Self {
        let variants = variants
            .into_iter()
            .map(|(name, index)| EnumVariantDef { name, index })
            .collect();
        Self { name, variants }
    }

    /// Get the index for a variant by name.
    pub fn get_variant_index(&self, variant_name: &str) -> Option<i32> {
        self.variants
            .iter()
            .find(|v| v.name == variant_name)
            .map(|v| v.index)
    }

    /// Check if this enum has a variant with the given name.
    pub fn has_variant(&self, variant_name: &str) -> bool {
        self.variants.iter().any(|v| v.name == variant_name)
    }

    /// Get the number of variants in this enum.
    pub fn variant_count(&self) -> usize {
        self.variants.len()
    }
}

/// Registry for enum type definitions.
///
/// Tracks all enum types encountered during compilation, mapping enum names
/// to their variant definitions. This enables:
///
/// 1. Type checking enum variant access (e.g., `AccountType.Node`)
/// 2. Emitting correct i32 constants for enum variants
/// 3. Pattern matching exhaustiveness checking (future)
///
/// # Example
///
/// ```rust,ignore
/// use metadol::wasm::layout::{EnumRegistry, EnumDef};
///
/// let mut registry = EnumRegistry::new();
///
/// // Register an enum from AST
/// let enum_def = EnumDef::new(
///     "AccountType".to_string(),
///     vec!["Node".to_string(), "RevivalPool".to_string(), "Treasury".to_string()],
/// );
/// registry.register(enum_def);
///
/// // Later, resolve enum variant access
/// let index = registry.get_variant_index("AccountType", "Node");
/// assert_eq!(index, Some(0));
/// ```
#[derive(Debug, Default, Clone)]
pub struct EnumRegistry {
    enums: HashMap<String, EnumDef>,
}

impl EnumRegistry {
    /// Create a new empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register an enum definition.
    ///
    /// If an enum with the same name already exists, it will be replaced.
    pub fn register(&mut self, enum_def: EnumDef) {
        self.enums.insert(enum_def.name.clone(), enum_def);
    }

    /// Register an enum from its name and variant names.
    pub fn register_enum(&mut self, name: &str, variant_names: Vec<String>) {
        self.register(EnumDef::new(name.to_string(), variant_names));
    }

    /// Get an enum definition by name.
    pub fn get(&self, name: &str) -> Option<&EnumDef> {
        self.enums.get(name)
    }

    /// Check if an enum with the given name exists.
    pub fn contains(&self, name: &str) -> bool {
        self.enums.contains_key(name)
    }

    /// Get the variant index for an enum variant.
    ///
    /// Returns `None` if the enum or variant doesn't exist.
    pub fn get_variant_index(&self, enum_name: &str, variant_name: &str) -> Option<i32> {
        self.enums
            .get(enum_name)
            .and_then(|e| e.get_variant_index(variant_name))
    }

    /// Check if a variant exists in an enum.
    pub fn has_variant(&self, enum_name: &str, variant_name: &str) -> bool {
        self.enums
            .get(enum_name)
            .map(|e| e.has_variant(variant_name))
            .unwrap_or(false)
    }

    /// Get the number of registered enums.
    pub fn len(&self) -> usize {
        self.enums.len()
    }

    /// Check if the registry is empty.
    pub fn is_empty(&self) -> bool {
        self.enums.is_empty()
    }

    /// Iterate over all registered enum definitions.
    pub fn iter(&self) -> impl Iterator<Item = (&String, &EnumDef)> {
        self.enums.iter()
    }

    /// Clear all registered enums.
    pub fn clear(&mut self) {
        self.enums.clear();
    }
}

/// Align an offset up to the specified alignment.
///
/// Returns the smallest value >= offset that is a multiple of alignment.
///
/// # Arguments
///
/// * `offset` - The current byte offset
/// * `alignment` - The required alignment (must be a power of 2)
///
/// # Example
///
/// ```rust,ignore
/// use metadol::wasm::layout::align_up;
///
/// assert_eq!(align_up(5, 4), 8);  // 5 -> 8 (next multiple of 4)
/// assert_eq!(align_up(8, 4), 8);  // 8 -> 8 (already aligned)
/// assert_eq!(align_up(0, 8), 0);  // 0 -> 0 (already aligned)
/// ```
#[inline]
pub fn align_up(offset: u32, alignment: u32) -> u32 {
    debug_assert!(
        alignment.is_power_of_two(),
        "alignment must be a power of 2"
    );
    (offset + alignment - 1) & !(alignment - 1)
}

/// Information about a DOL type for layout computation.
#[derive(Debug, Clone)]
struct TypeInfo {
    wasm_type: WasmFieldType,
    size: u32,
    alignment: u32,
    is_reference: bool,
    nested_layout: Option<Box<GeneLayout>>,
}

/// Get type information from a DOL type expression.
///
/// Maps DOL type names to their WASM representation, size, and alignment.
fn type_to_wasm_info(
    type_expr: &crate::ast::TypeExpr,
    registry: &GeneLayoutRegistry,
) -> Result<TypeInfo, WasmError> {
    use crate::ast::TypeExpr;

    match type_expr {
        TypeExpr::Named(name) => match name.as_str() {
            // Primitive integer types
            "Int32" | "i32" => Ok(TypeInfo {
                wasm_type: WasmFieldType::I32,
                size: 4,
                alignment: 4,
                is_reference: false,
                nested_layout: None,
            }),
            // `u64` shares i64's 8-byte slot; the 64 bits are stored verbatim
            // (WASM has no unsigned types, only unsigned operators).
            "Int64" | "i64" | "UInt64" | "u64" => Ok(TypeInfo {
                wasm_type: WasmFieldType::I64,
                size: 8,
                alignment: 8,
                is_reference: false,
                nested_layout: None,
            }),
            // Floating point types
            "Float32" | "f32" => Ok(TypeInfo {
                wasm_type: WasmFieldType::F32,
                size: 4,
                alignment: 4,
                is_reference: false,
                nested_layout: None,
            }),
            "Float64" | "f64" => Ok(TypeInfo {
                wasm_type: WasmFieldType::F64,
                size: 8,
                alignment: 8,
                is_reference: false,
                nested_layout: None,
            }),
            // Boolean and character (represented as i32)
            "Bool" | "bool" => Ok(TypeInfo {
                wasm_type: WasmFieldType::I32,
                size: 4,
                alignment: 4,
                is_reference: false,
                nested_layout: None,
            }),
            "Char" | "char" => Ok(TypeInfo {
                wasm_type: WasmFieldType::I32,
                size: 4,
                alignment: 4,
                is_reference: false,
                nested_layout: None,
            }),
            // String is an i32 pointer to a length-prefixed buffer
            // `[len: u32 LE][utf-8 bytes]` (the compiler's string pool format).
            "String" | "string" | "str" => Ok(TypeInfo {
                wasm_type: WasmFieldType::Ptr,
                size: 4,
                alignment: 4,
                is_reference: true,
                nested_layout: None,
            }),
            // Check if it's a reference type (starts with &)
            _ if name.starts_with('&') => {
                // Reference to another gene - always a pointer
                Ok(TypeInfo {
                    wasm_type: WasmFieldType::Ptr,
                    size: 4,
                    alignment: 4,
                    is_reference: true,
                    nested_layout: None,
                })
            }
            // An enum `gen`: a sum value is an `i32` pointer, a plain enum
            // an `i32` tag.
            gene_name if registry.enums.contains_key(gene_name) => Ok(TypeInfo {
                wasm_type: if registry.enums[gene_name] {
                    WasmFieldType::Ptr
                } else {
                    WasmFieldType::I32
                },
                size: 4,
                alignment: 4,
                is_reference: registry.enums[gene_name],
                nested_layout: None,
            }),
            // Look up as gene type (inline embedding)
            gene_name => {
                if let Some(layout) = registry.get(gene_name) {
                    // Inline embedding - the gene's fields are embedded directly
                    Ok(TypeInfo {
                        wasm_type: WasmFieldType::I32, // Placeholder for nested
                        size: layout.total_size,
                        alignment: layout.alignment,
                        is_reference: false,
                        nested_layout: Some(Box::new(layout.clone())),
                    })
                } else {
                    Err(WasmError::new(format!("Unknown type: {}", gene_name)))
                }
            }
        },
        TypeExpr::Generic { name, args: _ } => {
            // Handle reference types like &Point or List<T>
            if name.starts_with('&') {
                Ok(TypeInfo {
                    wasm_type: WasmFieldType::Ptr,
                    size: 4,
                    alignment: 4,
                    is_reference: true,
                    nested_layout: None,
                })
            } else if name == "List" || name == "Vec" || name == "Option" || name == "Map" {
                // Collection types are pointers
                Ok(TypeInfo {
                    wasm_type: WasmFieldType::Ptr,
                    size: 4,
                    alignment: 4,
                    is_reference: true,
                    nested_layout: None,
                })
            } else {
                Err(WasmError::new(format!(
                    "Generic types not yet fully supported: {}",
                    name
                )))
            }
        }
        TypeExpr::Function { .. } => {
            // Function types are represented as function table indices (i32)
            Ok(TypeInfo {
                wasm_type: WasmFieldType::I32,
                size: 4,
                alignment: 4,
                is_reference: false,
                nested_layout: None,
            })
        }
        TypeExpr::Tuple(types) => {
            // Tuples need special handling - for now, treat as inline
            // TODO: Implement proper tuple layout
            if types.is_empty() {
                Ok(TypeInfo {
                    wasm_type: WasmFieldType::I32,
                    size: 0,
                    alignment: 1,
                    is_reference: false,
                    nested_layout: None,
                })
            } else {
                Err(WasmError::new("Tuple types not yet supported".to_string()))
            }
        }
        TypeExpr::Never => {
            // Never type has no runtime representation
            Err(WasmError::new(
                "Never type cannot have a memory layout".to_string(),
            ))
        }
        TypeExpr::Enum { .. } => {
            // Enums are represented as i32 discriminants (for now)
            // TODO: Implement proper enum layout with variant data
            Ok(TypeInfo {
                wasm_type: WasmFieldType::I32,
                size: 4,
                alignment: 4,
                is_reference: false,
                nested_layout: None,
            })
        }
    }
}

/// Compute the memory layout for a gene.
///
/// Processes the gene's field declarations and computes offsets,
/// following C-like struct layout rules with proper alignment and padding.
///
/// # Inheritance
///
/// If the gene extends another gene, the parent's fields are included first
/// (at the same offsets as in the parent), followed by the child's own fields.
/// This ensures that a child gene pointer can be safely cast to a parent
/// gene pointer.
///
/// # Arguments
///
/// * `gene` - The gene AST node to compute layout for
/// * `registry` - Registry of previously computed gene layouts (for nested types)
///
/// # Returns
///
/// Returns a `GeneLayout` containing the computed field offsets and total size.
///
/// # Errors
///
/// Returns an error if:
/// - A field references an unknown type
/// - A type cannot be represented in WASM memory
/// - The gene extends a parent that is not in the registry
///
/// # Example
///
/// ```rust,ignore
/// use metadol::wasm::layout::{compute_gene_layout, GeneLayoutRegistry};
///
/// let registry = GeneLayoutRegistry::new();
/// let layout = compute_gene_layout(&point_gene, &registry)?;
///
/// // Point { x: f64, y: f64 }
/// assert_eq!(layout.total_size, 16);
/// assert_eq!(layout.alignment, 8);
/// assert_eq!(layout.get_field("x").unwrap().offset, 0);
/// assert_eq!(layout.get_field("y").unwrap().offset, 8);
/// ```
pub fn compute_gene_layout(
    gene: &crate::ast::Gen,
    registry: &GeneLayoutRegistry,
) -> Result<GeneLayout, WasmError> {
    use crate::ast::Statement;

    let mut fields = Vec::new();
    let mut current_offset = 0u32;
    let mut max_alignment = 1u32;

    // If this gene extends another, start with parent's fields
    if let Some(parent_name) = &gene.extends {
        let parent_layout = registry.get(parent_name).ok_or_else(|| {
            WasmError::new(format!(
                "Gene '{}' extends unknown parent '{}'",
                gene.name, parent_name
            ))
        })?;

        // Copy all parent fields (preserving their offsets)
        for parent_field in &parent_layout.fields {
            fields.push(parent_field.clone());
        }

        // Continue from where parent left off
        current_offset = parent_layout.total_size;
        max_alignment = parent_layout.alignment;
    }

    // Process each statement in the gene (child's own fields)
    for stmt in &gene.statements {
        // Only process HasField statements (typed fields)
        if let Statement::HasField(field_box) = stmt {
            let field = field_box.as_ref();

            // Get type information for this field
            let type_info = type_to_wasm_info(&field.type_, registry)?;

            // Align current offset to field's required alignment
            current_offset = align_up(current_offset, type_info.alignment);

            // Create the field layout
            let field_layout = FieldLayout {
                name: field.name.clone(),
                offset: current_offset,
                size: type_info.size,
                alignment: type_info.alignment,
                wasm_type: type_info.wasm_type,
                is_reference: type_info.is_reference,
                nested_layout: type_info.nested_layout,
            };

            fields.push(field_layout);

            // Advance offset and track max alignment
            current_offset += type_info.size;
            max_alignment = max_alignment.max(type_info.alignment);
        }
    }

    // Pad struct to alignment (for arrays of structs)
    let total_size = if max_alignment > 0 {
        align_up(current_offset, max_alignment)
    } else {
        current_offset
    };

    Ok(GeneLayout {
        name: gene.name.clone(),
        fields,
        total_size,
        alignment: max_alignment,
    })
}

/// Type descriptor for GC traversal.
///
/// Provides information needed by a garbage collector to traverse
/// and manage gene instances in memory.
#[derive(Debug, Clone)]
pub struct GeneTypeDescriptor {
    /// Total size of the gene in bytes
    pub size: u32,

    /// Offsets of pointer fields (for GC traversal)
    pub pointer_offsets: Vec<u32>,

    /// Whether this type contains any references
    pub has_references: bool,
}

impl GeneLayout {
    /// Convert to a GC type descriptor.
    ///
    /// Creates a descriptor that can be used by a garbage collector
    /// to properly traverse and manage gene instances.
    pub fn to_gc_descriptor(&self) -> GeneTypeDescriptor {
        let pointer_offsets = self.pointer_offsets();
        GeneTypeDescriptor {
            size: self.total_size,
            has_references: !pointer_offsets.is_empty(),
            pointer_offsets,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::{Gen, HasField, Span, Statement, TypeExpr, Visibility};

    fn make_field(name: &str, type_name: &str) -> Statement {
        Statement::HasField(Box::new(HasField {
            name: name.to_string(),
            type_: TypeExpr::Named(type_name.to_string()),
            default: None,
            constraint: None,
            crdt_annotation: None,
            personal: false,
            span: Span::default(),
        }))
    }

    fn make_gene(name: &str, statements: Vec<Statement>) -> Gen {
        Gen {
            type_params: None,
            name: name.to_string(),
            visibility: Visibility::Private,
            extends: None,
            statements,
            exegesis: "Test gene".to_string(),
            span: Span::default(),
        }
    }

    #[test]
    fn test_wasm_field_type_sizes() {
        assert_eq!(WasmFieldType::I32.size(), 4);
        assert_eq!(WasmFieldType::I64.size(), 8);
        assert_eq!(WasmFieldType::F32.size(), 4);
        assert_eq!(WasmFieldType::F64.size(), 8);
        assert_eq!(WasmFieldType::Ptr.size(), 4);
    }

    #[test]
    fn test_wasm_field_type_alignments() {
        assert_eq!(WasmFieldType::I32.alignment(), 4);
        assert_eq!(WasmFieldType::I64.alignment(), 8);
        assert_eq!(WasmFieldType::F32.alignment(), 4);
        assert_eq!(WasmFieldType::F64.alignment(), 8);
        assert_eq!(WasmFieldType::Ptr.alignment(), 4);
    }

    #[test]
    fn test_align_up() {
        assert_eq!(align_up(0, 4), 0);
        assert_eq!(align_up(1, 4), 4);
        assert_eq!(align_up(4, 4), 4);
        assert_eq!(align_up(5, 4), 8);
        assert_eq!(align_up(0, 8), 0);
        assert_eq!(align_up(4, 8), 8);
        assert_eq!(align_up(8, 8), 8);
        assert_eq!(align_up(9, 8), 16);
    }

    #[test]
    fn test_simple_point_layout() {
        // gene Point { has x: Float64, has y: Float64 }
        let gene = make_gene(
            "Point",
            vec![make_field("x", "Float64"), make_field("y", "Float64")],
        );

        let registry = GeneLayoutRegistry::new();
        let layout = compute_gene_layout(&gene, &registry).unwrap();

        assert_eq!(layout.name, "Point");
        assert_eq!(layout.total_size, 16);
        assert_eq!(layout.alignment, 8);
        assert_eq!(layout.fields.len(), 2);

        assert_eq!(layout.fields[0].name, "x");
        assert_eq!(layout.fields[0].offset, 0);
        assert_eq!(layout.fields[0].wasm_type, WasmFieldType::F64);

        assert_eq!(layout.fields[1].name, "y");
        assert_eq!(layout.fields[1].offset, 8);
        assert_eq!(layout.fields[1].wasm_type, WasmFieldType::F64);
    }

    #[test]
    fn test_mixed_types_with_padding() {
        // gene Entity {
        //   has id: Int32
        //   has position: Float64  // Requires 8-byte alignment
        //   has active: Bool
        //   has score: Int32
        // }
        let gene = make_gene(
            "Entity",
            vec![
                make_field("id", "Int32"),
                make_field("position", "Float64"),
                make_field("active", "Bool"),
                make_field("score", "Int32"),
            ],
        );

        let registry = GeneLayoutRegistry::new();
        let layout = compute_gene_layout(&gene, &registry).unwrap();

        assert_eq!(layout.name, "Entity");
        assert_eq!(layout.alignment, 8);

        // id at offset 0 (4 bytes)
        assert_eq!(layout.fields[0].offset, 0);
        // position at offset 8 (aligned to 8, not 4)
        assert_eq!(layout.fields[1].offset, 8);
        // active at offset 16 (4 bytes)
        assert_eq!(layout.fields[2].offset, 16);
        // score at offset 20 (4 bytes)
        assert_eq!(layout.fields[3].offset, 20);

        // Total: 24 bytes (20 + 4, padded to 8-byte alignment)
        assert_eq!(layout.total_size, 24);
    }

    #[test]
    fn test_gene_layout_registry() {
        let mut registry = GeneLayoutRegistry::new();

        let point_layout = GeneLayout {
            name: "Point".to_string(),
            fields: vec![],
            total_size: 16,
            alignment: 8,
        };

        registry.register(point_layout);

        assert!(registry.contains("Point"));
        assert!(!registry.contains("Rectangle"));
        assert_eq!(registry.len(), 1);

        let retrieved = registry.get("Point").unwrap();
        assert_eq!(retrieved.total_size, 16);
    }

    #[test]
    fn test_nested_gene_layout() {
        // First, create and register Point
        let point_gene = make_gene(
            "Point",
            vec![make_field("x", "Float64"), make_field("y", "Float64")],
        );

        let mut registry = GeneLayoutRegistry::new();
        let point_layout = compute_gene_layout(&point_gene, &registry).unwrap();
        registry.register(point_layout);

        // Now create Rectangle with inline Point
        let rect_gene = make_gene(
            "Rectangle",
            vec![
                make_field("top_left", "Point"),
                make_field("width", "Float64"),
                make_field("height", "Float64"),
            ],
        );

        let rect_layout = compute_gene_layout(&rect_gene, &registry).unwrap();

        assert_eq!(rect_layout.name, "Rectangle");
        assert_eq!(rect_layout.alignment, 8);
        // Point (16) + width (8) + height (8) = 32
        assert_eq!(rect_layout.total_size, 32);

        // top_left at offset 0
        assert_eq!(rect_layout.fields[0].offset, 0);
        assert_eq!(rect_layout.fields[0].size, 16);
        assert!(rect_layout.fields[0].nested_layout.is_some());

        // width at offset 16
        assert_eq!(rect_layout.fields[1].offset, 16);

        // height at offset 24
        assert_eq!(rect_layout.fields[2].offset, 24);
    }

    #[test]
    fn test_reference_type_layout() {
        // gene Node {
        //   has value: Int64
        //   has next: &Node  (reference)
        // }
        let gene = Gen {
            type_params: None,
            name: "Node".to_string(),
            visibility: Visibility::Private,
            extends: None,
            statements: vec![
                make_field("value", "Int64"),
                Statement::HasField(Box::new(HasField {
                    name: "next".to_string(),
                    type_: TypeExpr::Named("&Node".to_string()),
                    default: None,
                    constraint: None,
                    crdt_annotation: None,
                    personal: false,
                    span: Span::default(),
                })),
            ],
            exegesis: "Test".to_string(),
            span: Span::default(),
        };

        let registry = GeneLayoutRegistry::new();
        let layout = compute_gene_layout(&gene, &registry).unwrap();

        assert_eq!(layout.fields[0].name, "value");
        assert_eq!(layout.fields[0].offset, 0);
        assert_eq!(layout.fields[0].wasm_type, WasmFieldType::I64);
        assert!(!layout.fields[0].is_reference);

        assert_eq!(layout.fields[1].name, "next");
        assert_eq!(layout.fields[1].offset, 8);
        assert_eq!(layout.fields[1].wasm_type, WasmFieldType::Ptr);
        assert!(layout.fields[1].is_reference);

        // Total: 12 bytes, but padded to 16 for 8-byte alignment
        assert_eq!(layout.total_size, 16);
    }

    #[test]
    fn test_gc_descriptor() {
        let layout = GeneLayout {
            name: "Node".to_string(),
            fields: vec![
                FieldLayout {
                    name: "value".to_string(),
                    offset: 0,
                    size: 8,
                    alignment: 8,
                    wasm_type: WasmFieldType::I64,
                    is_reference: false,
                    nested_layout: None,
                },
                FieldLayout {
                    name: "next".to_string(),
                    offset: 8,
                    size: 4,
                    alignment: 4,
                    wasm_type: WasmFieldType::Ptr,
                    is_reference: true,
                    nested_layout: None,
                },
                FieldLayout {
                    name: "prev".to_string(),
                    offset: 12,
                    size: 4,
                    alignment: 4,
                    wasm_type: WasmFieldType::Ptr,
                    is_reference: true,
                    nested_layout: None,
                },
            ],
            total_size: 16,
            alignment: 8,
        };

        let descriptor = layout.to_gc_descriptor();
        assert_eq!(descriptor.size, 16);
        assert!(descriptor.has_references);
        assert_eq!(descriptor.pointer_offsets, vec![8, 12]);
    }

    #[test]
    fn test_string_and_u64_layout() {
        // gen Msg { has flag: Bool  has body: string  has ts: u64 }
        let gene = make_gene(
            "Msg",
            vec![
                make_field("flag", "Bool"),
                make_field("body", "string"),
                make_field("ts", "u64"),
            ],
        );
        let layout = compute_gene_layout(&gene, &GeneLayoutRegistry::new()).unwrap();
        let body = layout.get_field("body").unwrap();
        assert_eq!((body.offset, body.size), (4, 4));
        assert_eq!(body.wasm_type, WasmFieldType::Ptr);
        let ts = layout.get_field("ts").unwrap();
        // u64 is a full 8-byte, 8-aligned i64 slot (never narrowed to i32)
        assert_eq!((ts.offset, ts.size, ts.alignment), (8, 8, 8));
        assert_eq!(ts.wasm_type, WasmFieldType::I64);
        assert_eq!((layout.total_size, layout.alignment), (16, 8));
    }

    #[test]
    fn test_empty_gene() {
        let gene = make_gene("Empty", vec![]);
        let registry = GeneLayoutRegistry::new();
        let layout = compute_gene_layout(&gene, &registry).unwrap();

        assert_eq!(layout.total_size, 0);
        assert_eq!(layout.alignment, 1);
        assert!(layout.is_empty());
    }

    #[test]
    fn test_field_layout_constructors() {
        let primitive = FieldLayout::primitive("x", 0, WasmFieldType::F64);
        assert_eq!(primitive.size, 8);
        assert_eq!(primitive.alignment, 8);
        assert!(!primitive.is_reference);

        let reference = FieldLayout::reference("next", 8);
        assert_eq!(reference.size, 4);
        assert_eq!(reference.wasm_type, WasmFieldType::Ptr);
        assert!(reference.is_reference);
    }

    #[test]
    fn test_gene_inheritance_layout() {
        // gene Animal { has age: Int64 }
        let animal_gene = make_gene("Animal", vec![make_field("age", "Int64")]);

        let mut registry = GeneLayoutRegistry::new();
        let animal_layout = compute_gene_layout(&animal_gene, &registry).unwrap();

        assert_eq!(animal_layout.name, "Animal");
        assert_eq!(animal_layout.total_size, 8);
        assert_eq!(animal_layout.fields.len(), 1);
        assert_eq!(animal_layout.fields[0].name, "age");
        assert_eq!(animal_layout.fields[0].offset, 0);

        registry.register(animal_layout);

        // gene Dog extends Animal { has breed_id: Int64 }
        let dog_gene = Gen {
            type_params: None,
            name: "Dog".to_string(),
            visibility: Visibility::Private,
            extends: Some("Animal".to_string()),
            statements: vec![make_field("breed_id", "Int64")],
            exegesis: "Test gene".to_string(),
            span: Span::default(),
        };

        let dog_layout = compute_gene_layout(&dog_gene, &registry).unwrap();

        assert_eq!(dog_layout.name, "Dog");
        assert_eq!(dog_layout.total_size, 16); // 8 (age) + 8 (breed_id)
        assert_eq!(dog_layout.alignment, 8);
        assert_eq!(dog_layout.fields.len(), 2);

        // First field is inherited from Animal
        assert_eq!(dog_layout.fields[0].name, "age");
        assert_eq!(dog_layout.fields[0].offset, 0);

        // Second field is Dog's own
        assert_eq!(dog_layout.fields[1].name, "breed_id");
        assert_eq!(dog_layout.fields[1].offset, 8);
    }

    #[test]
    fn test_gene_inheritance_unknown_parent() {
        // gene Dog extends Animal { has breed_id: Int64 }
        // But Animal is not in the registry
        let dog_gene = Gen {
            type_params: None,
            name: "Dog".to_string(),
            visibility: Visibility::Private,
            extends: Some("Animal".to_string()),
            statements: vec![make_field("breed_id", "Int64")],
            exegesis: "Test gene".to_string(),
            span: Span::default(),
        };

        let registry = GeneLayoutRegistry::new();
        let result = compute_gene_layout(&dog_gene, &registry);

        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.message.contains("extends unknown parent"));
        assert!(err.message.contains("Animal"));
    }
}
