//! TypeScript code generation from Metal DOL declarations.
//!
//! Generates TypeScript interfaces, types, and type guards from DOL declarations.
//!
//! # Type Mapping
//!
//! | DOL Type | TypeScript Type |
//! |----------|-----------------|
//! | `Int8` | `number` |
//! | `Int16` | `number` |
//! | `Int32` | `number` |
//! | `Int64` | `number` |
//! | `UInt8` | `number` |
//! | `UInt16` | `number` |
//! | `UInt32` | `number` |
//! | `UInt64` | `number` |
//! | `Float32` | `number` |
//! | `Float64` | `number` |
//! | `String` | `string` |
//! | `Bool` | `boolean` |
//! | `Void` | `void` |
//! | `Option<T>` | `T \| undefined` |
//! | `Result<T, E>` | `{ ok: true; value: T } \| { ok: false; error: E }` |
//! | `List<T>` | `T[]` |
//! | `Map<K, V>` | `Map<K, V>` or `Record<K, V>` |
//! | `Tuple(A, B)` | `[A, B]` |
//! | `Function` | `(args) => ReturnType` |

use crate::ast::{Declaration, Evo, Gen, Rule, Statement, System, Trait, TypeExpr};
use crate::typechecker::Type;

use super::{to_pascal_case, CodegenOptions, TypeMapper};

/// Convert a DOL identifier to camelCase for TypeScript.
fn to_camel_case(s: &str) -> String {
    let pascal = to_pascal_case(s);
    let mut chars = pascal.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first.to_lowercase().chain(chars).collect(),
    }
}

/// TypeScript code generator.
///
/// Transforms DOL declarations into TypeScript source code.
#[derive(Debug, Clone, Default)]
pub struct TypeScriptCodegen {
    options: CodegenOptions,
}

impl TypeScriptCodegen {
    /// Create a new TypeScript code generator with default options.
    pub fn new() -> Self {
        Self::default()
    }

    /// Create a new TypeScript code generator with custom options.
    pub fn with_options(options: CodegenOptions) -> Self {
        Self { options }
    }

    /// Generate TypeScript code from a declaration.
    pub fn generate(decl: &Declaration) -> String {
        Self::new().generate_declaration(decl)
    }

    /// Generate TypeScript code from multiple declarations.
    pub fn generate_all(decls: &[Declaration]) -> String {
        let generator = Self::new();
        decls
            .iter()
            .map(|d| generator.generate_declaration(d))
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// Generate code for a single declaration.
    fn generate_declaration(&self, decl: &Declaration) -> String {
        match decl {
            Declaration::Gene(gene) => self.generate_gene(gene),
            Declaration::Trait(trait_decl) => self.generate_trait(trait_decl),
            Declaration::Constraint(constraint) => self.generate_constraint(constraint),
            Declaration::System(system) => self.generate_system(system),
            Declaration::Evolution(evolution) => self.generate_evolution(evolution),
            Declaration::Function(func) => self.generate_function(func),
            Declaration::Const(c) => self.generate_const(c),
            Declaration::SexVar(v) => self.generate_sex_var(v),
            Declaration::Role(_) | Declaration::Action(_) | Declaration::Norm(_) => {
                let mut output = self.format_jsdoc(decl.exegesis());
                output.push_str(&format!(
                    "// `{}`: roles, actions and norms are enforced only in WASM worlds (RFC 0008)\n",
                    decl.name()
                ));
                output
            }
        }
    }

    /// Generate a TypeScript constant declaration.
    fn generate_const(&self, c: &crate::ast::ConstDecl) -> String {
        let name = c.name.to_uppercase().replace('.', "_");
        let type_str = c
            .type_ann
            .as_ref()
            .map(Self::map_type_expr)
            .unwrap_or_else(|| "number".to_string());
        // For now, just use a placeholder value - full expression codegen not implemented
        let value = "0 /* TODO: const expression */".to_string();
        format!("export const {}: {} = {};", name, type_str, value)
    }

    /// Generate a TypeScript mutable variable for SEX variables.
    fn generate_sex_var(&self, v: &crate::ast::VarDecl) -> String {
        let name = v.name.to_uppercase().replace('.', "_");
        let type_str = v
            .type_ann
            .as_ref()
            .map(Self::map_type_expr)
            .unwrap_or_else(|| "number".to_string());
        let value = "0 /* TODO: sex var expression */".to_string();
        format!("export let {}: {} = {};", name, type_str, value)
    }

    /// Generate a TypeScript function from a function declaration.
    fn generate_function(&self, func: &crate::ast::FunctionDecl) -> String {
        let mut output = String::new();

        // JSDoc comment from exegesis
        if !func.exegesis.is_empty() {
            output.push_str(&self.format_jsdoc(&func.exegesis));
        }

        // Function signature
        output.push_str(&format!("export function {}(", func.name));

        // Parameters
        let params: Vec<String> = func
            .params
            .iter()
            .map(|p| format!("{}: {}", p.name, Self::map_type_expr(&p.type_ann)))
            .collect();
        output.push_str(&params.join(", "));
        output.push(')');

        // Return type
        if let Some(ret_ty) = &func.return_type {
            output.push_str(": ");
            output.push_str(&Self::map_type_expr(ret_ty));
        }

        output.push_str(" {\n");
        output.push_str("    // TODO: implement\n");
        output.push_str("}\n");

        output
    }

    /// Generate a TypeScript interface from a gene declaration.
    fn generate_gene(&self, gene: &Gen) -> String {
        let interface_name = to_pascal_case(&gene.name);

        // Collect properties from "has" statements
        let fields = self.extract_fields(&gene.statements);

        let mut output = String::new();

        // JSDoc comment from exegesis
        output.push_str(&self.format_jsdoc(&gene.exegesis));

        // Export keyword
        let export = if self.is_public() { "export " } else { "" };

        // Interface definition
        output.push_str(&format!("{export}interface {interface_name} {{\n"));

        for (field_name, field_type) in &fields {
            let ts_field = to_camel_case(field_name);
            output.push_str(&format!("  {ts_field}: {field_type};\n"));
        }

        output.push_str("}\n");

        output
    }

    /// Generate a TypeScript interface from a trait declaration.
    fn generate_trait(&self, trait_decl: &Trait) -> String {
        let interface_name = to_pascal_case(&trait_decl.name);

        // Find "uses" statements for extends clause
        let extends: Vec<String> = trait_decl
            .statements
            .iter()
            .filter_map(|stmt| {
                if let Statement::Uses { reference, .. } = stmt {
                    Some(to_pascal_case(reference))
                } else {
                    None
                }
            })
            .collect();

        // Method signatures from the trait's `fun` declarations
        let methods = self.extract_methods(&trait_decl.statements);

        let mut output = String::new();

        // JSDoc comment from exegesis
        output.push_str(&self.format_jsdoc(&trait_decl.exegesis));

        // Export keyword
        let export = if self.is_public() { "export " } else { "" };

        // Interface with extends
        if extends.is_empty() {
            output.push_str(&format!("{export}interface {interface_name} {{\n"));
        } else {
            output.push_str(&format!(
                "{export}interface {interface_name} extends {} {{\n",
                extends.join(", ")
            ));
        }

        // Generate method signatures
        for (method_name, params, return_type) in &methods {
            let ts_method = to_camel_case(method_name);
            output.push_str(&format!("  {ts_method}({params}): {return_type};\n"));
        }

        output.push_str("}\n");

        output
    }

    /// A rule as TypeScript: its docs only. Its `holds { … }` checks run
    /// over world state inside the world, which TypeScript does not model,
    /// so no validator is generated that could only pretend to check.
    fn generate_constraint(&self, constraint: &Rule) -> String {
        let mut output = self.format_jsdoc(&constraint.exegesis);
        output.push_str(&format!(
            "// rule {}: {} check(s), run in the world after each tick\n",
            constraint.name,
            constraint.checks.len()
        ));
        output
    }

    /// Generate a TypeScript module from a system declaration.
    fn generate_system(&self, system: &System) -> String {
        let namespace_name = to_pascal_case(&system.name);

        let mut output = String::new();

        // JSDoc comment from exegesis
        output.push_str(&self.format_jsdoc(&system.exegesis));

        // Export keyword
        let export = if self.is_public() { "export " } else { "" };

        // Namespace declaration
        output.push_str(&format!("{export}namespace {namespace_name} {{\n"));
        output.push_str(&format!("  export const VERSION = '{}';\n", system.version));

        if !system.requirements.is_empty() {
            output.push_str("\n  // Requirements:\n");
            for req in &system.requirements {
                output.push_str(&format!(
                    "  // - {} {} {}\n",
                    req.name, req.constraint, req.version
                ));
            }
        }

        output.push_str("}\n");

        output
    }

    /// Generate TypeScript documentation from an evolution declaration.
    fn generate_evolution(&self, evolution: &Evo) -> String {
        let type_name = to_pascal_case(&evolution.name);

        let mut output = String::new();

        // JSDoc block as changelog
        output.push_str("/**\n");
        output.push_str(&format!(
            " * Evolution: {} -> {}\n",
            evolution.parent_version, evolution.version
        ));
        output.push_str(" *\n");

        for line in evolution.exegesis.lines() {
            output.push_str(&format!(" * {}\n", line.trim()));
        }

        if !evolution.additions.is_empty() {
            output.push_str(" *\n");
            output.push_str(" * Additions:\n");
            for addition in &evolution.additions {
                match addition {
                    Statement::HasField(field) => {
                        output.push_str(&format!(" * - field {}\n", field.name));
                    }
                    Statement::Function(func) => {
                        output.push_str(&format!(" * - fun {}\n", func.name));
                    }
                    Statement::Uses { reference, .. } => {
                        output.push_str(&format!(" * - uses {}\n", reference));
                    }
                }
            }
        }

        output.push_str(" */\n");

        // Export a type alias for documentation purposes
        let export = if self.is_public() { "export " } else { "" };
        output.push_str(&format!(
            "{export}type {type_name}Evolution = '{}';\n",
            evolution.version
        ));

        output
    }

    /// Extract fields, in source order.
    fn extract_fields(&self, statements: &[Statement]) -> Vec<(String, String)> {
        statements
            .iter()
            .filter_map(|stmt| match stmt {
                Statement::HasField(field) => {
                    Some((field.name.clone(), Self::map_type_expr(&field.type_)))
                }
                _ => None,
            })
            .collect()
    }

    /// Method signatures from `fun` declarations: name, parameter list
    /// and return type.
    fn extract_methods(&self, statements: &[Statement]) -> Vec<(String, String, String)> {
        statements
            .iter()
            .filter_map(|stmt| match stmt {
                Statement::Function(func) => {
                    let params = func
                        .params
                        .iter()
                        .map(|p| {
                            format!(
                                "{}: {}",
                                to_camel_case(&p.name),
                                Self::map_type_expr(&p.type_ann)
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(", ");
                    let ret = func
                        .return_type
                        .as_ref()
                        .map_or_else(|| "void".to_string(), Self::map_type_expr);
                    Some((func.name.clone(), params, ret))
                }
                _ => None,
            })
            .collect()
    }

    /// Format exegesis as JSDoc comment.
    fn format_jsdoc(&self, exegesis: &str) -> String {
        let mut output = String::new();
        output.push_str("/**\n");
        for line in exegesis.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                output.push_str(" *\n");
            } else {
                output.push_str(&format!(" * {}\n", trimmed));
            }
        }
        output.push_str(" */\n");
        output
    }

    /// Check if we should export items.
    fn is_public(&self) -> bool {
        matches!(
            self.options.visibility,
            super::Visibility::Public | super::Visibility::Crate
        )
    }
}

impl TypeMapper for TypeScriptCodegen {
    fn map_type(ty: &Type) -> String {
        match ty {
            Type::Void => "void".to_string(),
            // No target has propositions: a Prop is emitted as its decision.
            Type::Bool | Type::Prop => "boolean".to_string(),
            Type::Int8 | Type::Int16 | Type::Int32 | Type::Int64 => "number".to_string(),
            Type::UInt8 | Type::UInt16 | Type::UInt32 | Type::UInt64 => "number".to_string(),
            Type::Float32 | Type::Float64 => "number".to_string(),
            Type::String => "string".to_string(),
            Type::Function {
                params,
                return_type,
                ..
            } => {
                let param_types: Vec<_> = params
                    .iter()
                    .enumerate()
                    .map(|(i, t)| format!("arg{}: {}", i, Self::map_type(t)))
                    .collect();
                let ret = Self::map_type(return_type);
                format!("({}) => {}", param_types.join(", "), ret)
            }
            Type::Tuple(types) => {
                let mapped: Vec<_> = types.iter().map(Self::map_type).collect();
                format!("[{}]", mapped.join(", "))
            }
            Type::Generic { name, args } => {
                let mapped_args: Vec<_> = args.iter().map(Self::map_type).collect();
                // Map DOL generic types to TypeScript equivalents
                match name.as_str() {
                    "List" => {
                        if args.len() == 1 {
                            format!("{}[]", mapped_args[0])
                        } else {
                            "unknown[]".to_string()
                        }
                    }
                    "Map" => {
                        if args.len() == 2 {
                            format!("Map<{}, {}>", mapped_args[0], mapped_args[1])
                        } else {
                            "Map<unknown, unknown>".to_string()
                        }
                    }
                    "Option" => {
                        if args.len() == 1 {
                            format!("{} | undefined", mapped_args[0])
                        } else {
                            "unknown | undefined".to_string()
                        }
                    }
                    "Result" => {
                        if args.len() == 2 {
                            format!(
                                "{{ ok: true; value: {} }} | {{ ok: false; error: {} }}",
                                mapped_args[0], mapped_args[1]
                            )
                        } else {
                            "{ ok: boolean; value?: unknown; error?: unknown }".to_string()
                        }
                    }
                    _ => {
                        if args.is_empty() {
                            to_pascal_case(name)
                        } else {
                            format!("{}<{}>", to_pascal_case(name), mapped_args.join(", "))
                        }
                    }
                }
            }
            Type::Var(id) => format!("T{}", id),
            Type::Param { name, .. } => name.clone(),
            Type::Any => "any".to_string(),
            Type::Unknown => "unknown".to_string(),
            Type::Never => "never".to_string(),
            Type::Error => "never".to_string(),
        }
    }

    fn map_type_expr(ty: &TypeExpr) -> String {
        match ty {
            TypeExpr::Named(name) => match name.as_str() {
                "Int8" | "Int16" | "Int32" | "Int64" => "number".to_string(),
                "UInt8" | "UInt16" | "UInt32" | "UInt64" => "number".to_string(),
                "Float32" | "Float64" => "number".to_string(),
                "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "f32" | "f64" => {
                    "number".to_string()
                }
                "String" | "string" => "string".to_string(),
                "Bool" | "bool" => "boolean".to_string(),
                "Void" => "void".to_string(),
                "Any" => "any".to_string(),
                _ => to_pascal_case(name),
            },
            TypeExpr::Generic { name, args } => {
                let mapped_args: Vec<_> = args.iter().map(Self::map_type_expr).collect();
                match name.as_str() {
                    "List" | "Vec" => {
                        if args.len() == 1 {
                            format!("{}[]", mapped_args[0])
                        } else {
                            "unknown[]".to_string()
                        }
                    }
                    "Map" => {
                        if args.len() == 2 {
                            format!("Map<{}, {}>", mapped_args[0], mapped_args[1])
                        } else {
                            "Map<unknown, unknown>".to_string()
                        }
                    }
                    "Option" => {
                        if args.len() == 1 {
                            format!("{} | undefined", mapped_args[0])
                        } else {
                            "unknown | undefined".to_string()
                        }
                    }
                    "Result" => {
                        if args.len() == 2 {
                            format!(
                                "{{ ok: true; value: {} }} | {{ ok: false; error: {} }}",
                                mapped_args[0], mapped_args[1]
                            )
                        } else {
                            "{ ok: boolean; value?: unknown; error?: unknown }".to_string()
                        }
                    }
                    _ => format!("{}<{}>", to_pascal_case(name), mapped_args.join(", ")),
                }
            }
            TypeExpr::Function {
                params,
                return_type,
                ..
            } => {
                let param_types: Vec<_> = params
                    .iter()
                    .enumerate()
                    .map(|(i, t)| format!("arg{}: {}", i, Self::map_type_expr(t)))
                    .collect();
                let ret = Self::map_type_expr(return_type);
                format!("({}) => {}", param_types.join(", "), ret)
            }
            TypeExpr::Tuple(types) => {
                let mapped: Vec<_> = types.iter().map(Self::map_type_expr).collect();
                format!("[{}]", mapped.join(", "))
            }
            TypeExpr::Never => "never".to_string(),
            TypeExpr::Enum { variants } => {
                // TypeScript union type of string literals
                variants
                    .iter()
                    .map(|v| format!("\"{}\"", v.name))
                    .collect::<Vec<_>>()
                    .join(" | ")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::{Span, Visibility};

    #[test]
    fn test_generate_gene_interface() {
        let gene = Gen {
            type_params: None,
            visibility: Visibility::default(),
            name: "container.exists".to_string(),
            extends: None,
            statements: vec![
                Statement::HasField(Box::new(crate::ast::HasField::new(
                    "id".to_string(),
                    crate::ast::TypeExpr::Named("string".to_string()),
                ))),
                Statement::HasField(Box::new(crate::ast::HasField::new(
                    "image".to_string(),
                    crate::ast::TypeExpr::Named("string".to_string()),
                ))),
            ],
            exegesis: "A container is the fundamental unit.".to_string(),
            span: Span::default(),
        };

        let code = TypeScriptCodegen::generate(&Declaration::Gene(gene));

        assert!(code.contains("export interface ContainerExists"));
        assert!(code.contains("id: string;"), "{code}");
        assert!(code.contains("image: string;"), "{code}");
    }

    #[test]
    fn test_generate_trait_interface() {
        let trait_decl = Trait {
            type_params: None,
            visibility: Visibility::default(),
            name: "container.lifecycle".to_string(),
            statements: vec![
                Statement::Uses {
                    reference: "container.exists".to_string(),
                    span: Span::default(),
                },
                Statement::Function(Box::new(crate::ast::FunctionDecl::signature(
                    "is_created",
                    crate::ast::TypeExpr::Named("bool".to_string()),
                ))),
            ],
            laws: vec![],
            exegesis: "Container lifecycle management.".to_string(),
            span: Span::default(),
        };

        let code = TypeScriptCodegen::generate(&Declaration::Trait(trait_decl));

        assert!(code.contains("export interface ContainerLifecycle extends ContainerExists"));
        assert!(code.contains("isCreated(): boolean;"), "{code}");
    }

    #[test]
    fn test_map_type() {
        assert_eq!(TypeScriptCodegen::map_type(&Type::Int32), "number");
        assert_eq!(TypeScriptCodegen::map_type(&Type::String), "string");
        assert_eq!(TypeScriptCodegen::map_type(&Type::Bool), "boolean");
        assert_eq!(
            TypeScriptCodegen::map_type(&Type::Generic {
                name: "Option".to_string(),
                args: vec![Type::String]
            }),
            "string | undefined"
        );
        assert_eq!(
            TypeScriptCodegen::map_type(&Type::Generic {
                name: "List".to_string(),
                args: vec![Type::Int32]
            }),
            "number[]"
        );
        assert_eq!(
            TypeScriptCodegen::map_type(&Type::Generic {
                name: "Map".to_string(),
                args: vec![Type::String, Type::Int64]
            }),
            "Map<string, number>"
        );
    }

    #[test]
    fn test_map_type_expr() {
        assert_eq!(
            TypeScriptCodegen::map_type_expr(&TypeExpr::Named("Int32".to_string())),
            "number"
        );
        assert_eq!(
            TypeScriptCodegen::map_type_expr(&TypeExpr::Generic {
                name: "List".to_string(),
                args: vec![TypeExpr::Named("String".to_string())]
            }),
            "string[]"
        );
        assert_eq!(
            TypeScriptCodegen::map_type_expr(&TypeExpr::Generic {
                name: "Result".to_string(),
                args: vec![
                    TypeExpr::Named("String".to_string()),
                    TypeExpr::Named("String".to_string())
                ]
            }),
            "{ ok: true; value: string } | { ok: false; error: string }"
        );
    }

    #[test]
    fn test_generate_constraint_type_guard() {
        let constraint = Rule {
            visibility: Visibility::default(),
            name: "container.integrity".to_string(),
            checks: vec![crate::ast::Expr::Literal(crate::ast::Literal::Bool(true))],
            exegesis: "Container integrity constraints.".to_string(),
            span: Span::default(),
        };

        let code = TypeScriptCodegen::generate(&Declaration::Constraint(constraint));

        // No validator that could only pretend to check.
        assert!(!code.contains("function validate"), "{code}");
        assert!(code.contains("// rule container.integrity: 1 check(s)"));
    }

    #[test]
    fn test_generate_system_namespace() {
        let system = System {
            visibility: Visibility::default(),
            name: "container.runtime".to_string(),
            version: "1.0.0".to_string(),
            requirements: vec![],
            statements: vec![],
            exegesis: "Container runtime system.".to_string(),
            span: Span::default(),
        };

        let code = TypeScriptCodegen::generate(&Declaration::System(system));

        assert!(code.contains("export namespace ContainerRuntime"));
        assert!(code.contains("VERSION = '1.0.0'"));
    }

    #[test]
    fn test_to_camel_case() {
        assert_eq!(to_camel_case("container.exists"), "containerExists");
        assert_eq!(
            to_camel_case("identity.cryptographic"),
            "identityCryptographic"
        );
        assert_eq!(to_camel_case("Simple"), "simple");
    }
}
