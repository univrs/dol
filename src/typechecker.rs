//! DOL 2.0 Type Checker
//!
//! This module implements type inference and checking for DOL 2.0 expressions.
//! It validates type consistency, infers types for expressions, and ensures
//! type annotations match actual types.
//!
//! # Architecture
//!
//! The type checker uses bidirectional type checking:
//! - **Inference mode**: Synthesizes types from expressions
//! - **Checking mode**: Verifies expressions against expected types
//!
//! # Example
//!
//! ```rust
//! use metadol::typechecker::{TypeChecker, Type};
//! use metadol::ast::{Expr, Literal};
//!
//! let mut checker = TypeChecker::new();
//! let expr = Expr::Literal(Literal::Int(42));
//! let ty = checker.infer(&expr).unwrap();
//! assert_eq!(ty, Type::Int64);
//! ```

#[cfg(test)]
use crate::ast::Span;
use crate::ast::{BinaryOp, Block, Expr, Literal, Pattern, Stmt, TypeExpr, UnaryOp};
use std::collections::HashMap;

/// Semantic types used during type checking.
///
/// Unlike `TypeExpr` which represents syntax, `Type` represents
/// the actual semantic types used for type checking.
#[derive(Debug, Clone, PartialEq)]
pub enum Type {
    /// Void type (no value)
    Void,

    /// Boolean type
    Bool,
    /// Proposition (Lean plan L0.6): what `forall`, `exists`, `implies` and
    /// laws state. A `Bool` is accepted where a `Prop` is expected; a `Prop`
    /// becomes a `Bool` only through `decide(...)`.
    Prop,

    /// 8-bit signed integer
    Int8,
    /// 16-bit signed integer
    Int16,
    /// 32-bit signed integer
    Int32,
    /// 64-bit signed integer
    Int64,

    /// 8-bit unsigned integer
    UInt8,
    /// 16-bit unsigned integer
    UInt16,
    /// 32-bit unsigned integer
    UInt32,
    /// 64-bit unsigned integer
    UInt64,

    /// 32-bit floating point
    Float32,
    /// 64-bit floating point
    Float64,

    /// String type
    String,

    /// Function type
    Function {
        /// Parameter types
        params: Vec<Type>,
        /// Return type
        return_type: Box<Type>,
        /// `sex (A) -> B`: calling a value of this type may perform effects
        /// (ADR-019). A pure function type is accepted where an effectful
        /// one is expected, never the reverse.
        effectful: bool,
    },

    /// Tuple type
    Tuple(Vec<Type>),

    /// Generic/parametric type
    Generic {
        /// Type constructor name
        name: String,
        /// Type arguments
        args: Vec<Type>,
    },

    /// Type variable (for inference)
    Var(usize),

    /// A type parameter of the generic function being checked (`T` in
    /// `fun f<T: Ord>(x: T)`). Rigid, as in Rust: it matches only itself, and
    /// its bounds decide which operators it allows (`Eq`: `==`, `!=`; `Ord`:
    /// those and `<`, `<=`, `>`, `>=`). At a call it is replaced by the
    /// type the call gives it.
    Param {
        /// Parameter name
        name: String,
        /// The strongest bound (`Ord` includes `Eq`)
        bound: ParamBound,
    },

    /// Unknown type (inference placeholder)
    Unknown,

    /// Any type (compatible with everything - for gradual typing)
    Any,

    /// Never type (function never returns)
    Never,

    /// Error type (propagates type errors)
    Error,
}

impl Type {
    /// Returns true if this is a numeric type.
    pub fn is_numeric(&self) -> bool {
        matches!(
            self,
            Type::Int8
                | Type::Int16
                | Type::Int32
                | Type::Int64
                | Type::UInt8
                | Type::UInt16
                | Type::UInt32
                | Type::UInt64
                | Type::Float32
                | Type::Float64
        )
    }

    /// Returns true if this is an integer type.
    pub fn is_integer(&self) -> bool {
        matches!(
            self,
            Type::Int8
                | Type::Int16
                | Type::Int32
                | Type::Int64
                | Type::UInt8
                | Type::UInt16
                | Type::UInt32
                | Type::UInt64
        )
    }

    /// Returns true if this is a floating point type.
    pub fn is_float(&self) -> bool {
        matches!(self, Type::Float32 | Type::Float64)
    }

    /// Returns true if this is a signed type.
    pub fn is_signed(&self) -> bool {
        matches!(
            self,
            Type::Int8 | Type::Int16 | Type::Int32 | Type::Int64 | Type::Float32 | Type::Float64
        )
    }

    /// Returns the bit width of numeric types.
    pub fn bit_width(&self) -> Option<usize> {
        match self {
            Type::Int8 | Type::UInt8 => Some(8),
            Type::Int16 | Type::UInt16 => Some(16),
            Type::Int32 | Type::UInt32 | Type::Float32 => Some(32),
            Type::Int64 | Type::UInt64 | Type::Float64 => Some(64),
            _ => None,
        }
    }

    /// Creates a type from a TypeExpr.
    pub fn from_type_expr(expr: &TypeExpr) -> Type {
        match expr {
            TypeExpr::Named(name) => match name.as_str() {
                "Void" => Type::Void,
                "Bool" => Type::Bool,
                "Prop" | "prop" => Type::Prop,
                "Int8" => Type::Int8,
                "Int16" => Type::Int16,
                "Int32" => Type::Int32,
                "Int64" => Type::Int64,
                "UInt8" => Type::UInt8,
                "UInt16" => Type::UInt16,
                "UInt32" => Type::UInt32,
                "UInt64" => Type::UInt64,
                "Float32" => Type::Float32,
                "Float64" => Type::Float64,
                "String" => Type::String,
                // Lowercase names are what the v0.8 parser actually emits
                // (it normalises the deprecated PascalCase keywords to these).
                "bool" => Type::Bool,
                "i8" => Type::Int8,
                "i16" => Type::Int16,
                "i32" => Type::Int32,
                "i64" => Type::Int64,
                // No 128-bit variants: checked as 64-bit. Numeric types are
                // mutually compatible, so this does not change any verdict.
                "i128" => Type::Int64,
                "u8" => Type::UInt8,
                "u16" => Type::UInt16,
                "u32" => Type::UInt32,
                "u64" => Type::UInt64,
                "u128" => Type::UInt64,
                "f32" => Type::Float32,
                "f64" => Type::Float64,
                "string" => Type::String,
                _ => Type::Generic {
                    name: name.clone(),
                    args: vec![],
                },
            },
            TypeExpr::Generic { name, args } => Type::Generic {
                name: name.clone(),
                args: args.iter().map(Type::from_type_expr).collect(),
            },
            TypeExpr::Function {
                params,
                return_type,
                effectful,
            } => Type::Function {
                params: params.iter().map(Type::from_type_expr).collect(),
                return_type: Box::new(Type::from_type_expr(return_type)),
                effectful: *effectful,
            },
            // `()` (and the deprecated `Void`, which the parser maps to `()`)
            TypeExpr::Tuple(types) if types.is_empty() => Type::Void,
            TypeExpr::Tuple(types) => Type::Tuple(types.iter().map(Type::from_type_expr).collect()),
            TypeExpr::Never => Type::Never,
            TypeExpr::Enum { variants } => Type::Generic {
                name: "Enum".to_string(),
                args: variants
                    .iter()
                    .map(|v| Type::Generic {
                        name: v.name.clone(),
                        args: vec![],
                    })
                    .collect(),
            },
        }
    }
}

impl Type {
    /// Like [`Type::from_type_expr`], but keeps only the types the checker can
    /// enforce today: numeric types, `bool`, `string` and `()`. Every other
    /// type (user-defined, generic, tuple, function, enum) becomes
    /// [`Type::Unknown`], which is compatible with everything.
    ///
    /// Used for annotations in gradual mode, where comparing user-defined or
    /// generic types structurally would give false errors.
    pub fn primitive_or_unknown(expr: &TypeExpr) -> Type {
        // The built-in enums stay known, so `?` on a call is checked.
        if let TypeExpr::Generic { name, args } = expr {
            if (name == "Option" && args.len() == 1) || (name == "Result" && args.len() == 2) {
                return Type::Generic {
                    name: name.clone(),
                    args: args.iter().map(Type::primitive_or_unknown).collect(),
                };
            }
        }
        // A function type stays known, with each part resolved the same way,
        // so a function passed as a value is checked (ADR-018).
        if let TypeExpr::Function {
            params,
            return_type,
            effectful,
        } = expr
        {
            return Type::Function {
                params: params.iter().map(Type::primitive_or_unknown).collect(),
                return_type: Box::new(Type::primitive_or_unknown(return_type)),
                effectful: *effectful,
            };
        }
        match Type::from_type_expr(expr) {
            t if t.is_numeric() => t,
            t @ (Type::Bool | Type::Prop | Type::String | Type::Void) => t,
            _ => Type::Unknown,
        }
    }

    /// True for types that carry no information (unknown, any, error, type
    /// variables). Operators on these are not reported.
    fn is_indeterminate(&self) -> bool {
        matches!(self, Type::Unknown | Type::Any | Type::Error | Type::Var(_))
    }
}

/// Explains a `Prop` found where a `Bool` is needed (Lean plan L0.6).
fn prop_hint(expected: &Type, actual: &Type) -> &'static str {
    if *expected == Type::Bool && *actual == Type::Prop {
        "; a prop becomes a bool only through decide(...)"
    } else {
        ""
    }
}

/// What a type parameter's bounds allow. `Ord` includes `Eq`, so one value
/// says it all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ParamBound {
    /// No bound: the value can only be passed, returned, stored and matched
    None,
    /// `T: Eq`: also `==` and `!=`
    Eq,
    /// `T: Ord`: also `<`, `<=`, `>` and `>=`
    Ord,
}

impl ParamBound {
    /// The strongest of the bounds `type_param_bounds` returned.
    pub fn of(bounds: &[String]) -> Self {
        if bounds.iter().any(|b| b == "Ord") {
            ParamBound::Ord
        } else if bounds.iter().any(|b| b == "Eq") {
            ParamBound::Eq
        } else {
            ParamBound::None
        }
    }

    /// The bound's name, `None` for no bound.
    pub fn name(self) -> Option<&'static str> {
        match self {
            ParamBound::None => None,
            ParamBound::Eq => Some("Eq"),
            ParamBound::Ord => Some("Ord"),
        }
    }
}

/// The bounds of a function's type parameter: `Eq`, `Ord`, or none. Any
/// other bound, or a default type, is an error (generics, 2026-12-24).
pub fn type_param_bounds(p: &crate::ast::TypeParam) -> Result<Vec<String>, String> {
    if p.default.is_some() {
        return Err(format!(
            "type parameter `{}` of a function cannot have a default type",
            p.name
        ));
    }
    p.bounds
        .iter()
        .map(|b| match b {
            TypeExpr::Named(n) if n == "Eq" || n == "Ord" => Ok(n.clone()),
            other => Err(format!(
                "unsupported bound `{}` on type parameter `{}`: only `Eq` and `Ord` are \
                 supported",
                crate::typechecker::type_expr_text(other),
                p.name
            )),
        })
        .collect()
}

/// Source-like text of a type expression, for messages.
pub(crate) fn type_expr_text(t: &TypeExpr) -> String {
    Type::from_type_expr(t).to_string()
}

/// Whether `ty` meets `bound` (`Eq` or `Ord`). Numbers meet both; `bool`
/// and `string` meet `Eq`; a type parameter meets what its bounds give
/// (`Ord` includes `Eq`). Unknown types are not reported.
pub(crate) fn meets_bound(ty: &Type, bound: &str) -> bool {
    match ty {
        t if t.is_numeric() => true,
        Type::Bool | Type::String => bound == "Eq",
        Type::Param { bound: have, .. } => match bound {
            "Ord" => *have == ParamBound::Ord,
            _ => *have >= ParamBound::Eq,
        },
        t => t.is_indeterminate(),
    }
}

/// The symbol of a comparison operator, for messages.
fn comparison_symbol(op: &BinaryOp) -> &'static str {
    match op {
        BinaryOp::Eq => "==",
        BinaryOp::Ne => "!=",
        BinaryOp::Lt => "<",
        BinaryOp::Le => "<=",
        BinaryOp::Gt => ">",
        _ => ">=",
    }
}

/// Whether a logical operand is a truth value: `Bool`, `Prop`, or not yet known.
fn is_truth(ty: &Type) -> bool {
    matches!(ty, Type::Bool | Type::Prop) || ty.is_indeterminate()
}

/// The result of a logical operator: `Prop` if any operand is one.
fn truth_join(types: &[&Type]) -> Type {
    if types.iter().any(|t| **t == Type::Prop) {
        Type::Prop
    } else {
        Type::Bool
    }
}

impl std::fmt::Display for Type {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Type::Void => write!(f, "Void"),
            Type::Bool => write!(f, "Bool"),
            Type::Prop => write!(f, "Prop"),
            Type::Int8 => write!(f, "Int8"),
            Type::Int16 => write!(f, "Int16"),
            Type::Int32 => write!(f, "Int32"),
            Type::Int64 => write!(f, "Int64"),
            Type::UInt8 => write!(f, "UInt8"),
            Type::UInt16 => write!(f, "UInt16"),
            Type::UInt32 => write!(f, "UInt32"),
            Type::UInt64 => write!(f, "UInt64"),
            Type::Float32 => write!(f, "Float32"),
            Type::Float64 => write!(f, "Float64"),
            Type::String => write!(f, "String"),
            Type::Function {
                params,
                return_type,
                effectful,
            } => {
                if *effectful {
                    write!(f, "sex ")?;
                }
                write!(f, "(")?;
                for (i, p) in params.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", p)?;
                }
                write!(f, ") -> {}", return_type)
            }
            Type::Tuple(types) => {
                write!(f, "(")?;
                for (i, t) in types.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", t)?;
                }
                write!(f, ")")
            }
            Type::Generic { name, args } => {
                write!(f, "{}", name)?;
                if !args.is_empty() {
                    write!(f, "<")?;
                    for (i, arg) in args.iter().enumerate() {
                        if i > 0 {
                            write!(f, ", ")?;
                        }
                        write!(f, "{}", arg)?;
                    }
                    write!(f, ">")?;
                }
                Ok(())
            }
            Type::Var(id) => write!(f, "?{}", id),
            Type::Param { name, .. } => write!(f, "{}", name),
            Type::Unknown => write!(f, "?"),
            Type::Any => write!(f, "Any"),
            Type::Never => write!(f, "!"),
            Type::Error => write!(f, "Error"),
        }
    }
}

/// Effect context for tracking purity during type checking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EffectContext {
    /// Pure context - no side effects allowed (default)
    #[default]
    Pure,
    /// Sex context - side effects permitted
    Sex,
}

/// Type checking error.
#[derive(Debug, Clone, PartialEq)]
pub struct TypeError {
    /// Error message
    pub message: String,
    /// Expected type (if applicable)
    pub expected: Option<Type>,
    /// Actual type (if applicable)
    pub actual: Option<Type>,
}

impl TypeError {
    /// Creates a new type error.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            expected: None,
            actual: None,
        }
    }

    /// Creates a type mismatch error.
    pub fn mismatch(expected: Type, actual: Type) -> Self {
        Self {
            message: format!(
                "type mismatch: expected {}, found {}{}",
                expected,
                actual,
                prop_hint(&expected, &actual)
            ),
            expected: Some(expected),
            actual: Some(actual),
        }
    }

    /// Creates an undefined variable error.
    pub fn undefined(name: &str) -> Self {
        Self {
            message: format!("undefined variable: {}", name),
            expected: None,
            actual: None,
        }
    }
}

impl std::fmt::Display for TypeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for TypeError {}

/// Type environment for tracking variable bindings.
#[derive(Debug, Clone, Default)]
pub struct TypeEnv {
    /// Variable bindings in current scope
    bindings: HashMap<String, Type>,
    /// Parent scope (for nested scopes)
    parent: Option<Box<TypeEnv>>,
}

impl TypeEnv {
    /// Creates a new empty environment.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a child environment with this as parent.
    pub fn child(&self) -> Self {
        Self {
            bindings: HashMap::new(),
            parent: Some(Box::new(self.clone())),
        }
    }

    /// Binds a variable to a type.
    pub fn bind(&mut self, name: impl Into<String>, ty: Type) {
        self.bindings.insert(name.into(), ty);
    }

    /// Looks up a variable's type.
    pub fn lookup(&self, name: &str) -> Option<&Type> {
        self.bindings
            .get(name)
            .or_else(|| self.parent.as_ref().and_then(|p| p.lookup(name)))
    }

    /// Whether `name` resolves to the outermost scope (a file-level name),
    /// not to a local or parameter that shadows it.
    fn is_global(&self, name: &str) -> bool {
        match (&self.parent, self.bindings.contains_key(name)) {
            (Some(_), true) => false,
            (None, found) => found,
            (Some(parent), false) => parent.is_global(name),
        }
    }
}

/// The type checker.
#[derive(Debug)]
pub struct TypeChecker {
    /// Current type environment
    env: TypeEnv,
    /// Counter for generating fresh type variables
    var_counter: usize,
    /// Collected type errors
    errors: Vec<TypeError>,
    /// Current effect context
    effect_context: EffectContext,
    /// Effect context stack for nested contexts
    effect_stack: Vec<EffectContext>,
    /// Gradual mode: unbound identifiers (and `this`) infer as `Unknown`
    /// instead of failing, operators on unknown operands are not reported,
    /// and annotations are resolved with [`Type::primitive_or_unknown`].
    gradual: bool,
    /// Declared return type of the function body being checked, if any.
    return_type: Option<Type>,
    /// Type parameters of the function being checked, with their bounds.
    type_params: HashMap<String, Vec<String>>,
    /// The type a `let` annotation or `return` expects of the call being
    /// inferred, so a generic call can take its type arguments from it.
    call_expected: Option<Type>,
    /// File-level `sex var`s: reading or writing one is an effect (ADR-019).
    sex_vars: std::collections::HashSet<String>,
    /// Lambdas being inferred, innermost last.
    lambda_depth: usize,
    /// Whether the innermost lambda's body performs an effect so far.
    effect_seen: bool,
}

impl Default for TypeChecker {
    fn default() -> Self {
        Self::new()
    }
}

impl TypeChecker {
    /// Creates a new type checker.
    pub fn new() -> Self {
        Self {
            env: TypeEnv::new(),
            var_counter: 0,
            errors: Vec::new(),
            effect_context: EffectContext::Pure,
            effect_stack: Vec::new(),
            gradual: false,
            return_type: None,
            type_params: HashMap::new(),
            call_expected: None,
            sex_vars: std::collections::HashSet::new(),
            lambda_depth: 0,
            effect_seen: false,
        }
    }

    /// Creates a type checker in gradual mode.
    ///
    /// This is what the validator uses: a single declaration cannot resolve
    /// builtins, host functions or imports, so those names are typed as
    /// `Unknown` rather than reported as undefined. Only mismatches between
    /// known types are errors.
    pub fn gradual() -> Self {
        Self {
            gradual: true,
            ..Self::new()
        }
    }

    /// Binds a name in the current scope.
    pub fn bind(&mut self, name: impl Into<String>, ty: Type) {
        self.env.bind(name, ty);
    }

    /// Binds a file-level `sex var`. A lambda that reads or writes it
    /// performs an effect (ADR-019).
    pub fn bind_sex_var(&mut self, name: impl Into<String>, ty: Type) {
        let name = name.into();
        self.sex_vars.insert(name.clone());
        self.env.bind(name, ty);
    }

    /// A call through `callee`, of type `ty`, happens here (ADR-019). Inside
    /// a lambda an effectful callee makes the lambda effectful. In the body
    /// of a pure function, calling an effectful function *value* (a
    /// parameter or local of type `sex (A) -> B`) is an error. A direct call
    /// to a `sex fun` by name is not checked here (ADR-006).
    fn note_call(&mut self, callee: &Expr, ty: &Type) {
        if !matches!(
            ty,
            Type::Function {
                effectful: true,
                ..
            }
        ) {
            return;
        }
        if self.lambda_depth > 0 {
            self.effect_seen = true;
            return;
        }
        let by_name = matches!(callee, Expr::Identifier(n) if self.env.is_global(n));
        if !by_name && !self.in_sex_context() {
            let what = match callee {
                Expr::Identifier(n) => format!("`{n}`"),
                _ => "a function value".to_string(),
            };
            self.error(TypeError::new(format!(
                "pure function calls {what} of effectful type {ty}; declare the function \
                 `sex fun` to perform effects (ADR-019)"
            )));
        }
    }

    /// Resolves a type annotation (see the `gradual` field).
    fn annotation_type(&self, ty: &TypeExpr) -> Type {
        if let TypeExpr::Named(name) = ty {
            if let Some(bounds) = self.type_params.get(name) {
                return Type::Param {
                    name: name.clone(),
                    bound: ParamBound::of(bounds),
                };
            }
        }
        // The built-in enums stay known in gradual mode, so `?` is checked.
        if let TypeExpr::Generic { name, args } = ty {
            if (name == "Option" && args.len() == 1) || (name == "Result" && args.len() == 2) {
                return Type::Generic {
                    name: name.clone(),
                    args: args.iter().map(|a| self.annotation_type(a)).collect(),
                };
            }
        }
        if self.gradual {
            Type::primitive_or_unknown(ty)
        } else {
            Type::from_type_expr(ty)
        }
    }

    /// Records an error unless the checker is in gradual mode and one of the
    /// operand types is indeterminate.
    fn operand_error(&mut self, types: &[&Type], err: TypeError) {
        if !(self.gradual && types.iter().any(|t| t.is_indeterminate())) {
            self.error(err);
        }
    }

    /// Makes the type parameters of a generic function (`<T, U: Ord>`) the
    /// parameters in scope for the next [`check_function`](Self::check_function).
    /// A bound other than `Eq` or `Ord`, or a default type, is an error.
    /// `None` clears them.
    pub fn set_type_params(&mut self, params: Option<&crate::ast::TypeParams>) {
        self.type_params.clear();
        for p in params.iter().flat_map(|tp| tp.params.iter()) {
            match type_param_bounds(p) {
                Ok(bounds) => {
                    self.type_params.insert(p.name.clone(), bounds);
                }
                Err(e) => {
                    self.error(TypeError::new(e));
                    self.type_params.insert(p.name.clone(), Vec::new());
                }
            }
        }
    }

    /// Type-checks a function body against its signature.
    ///
    /// Parameters are bound to their annotated types, `let` annotations and
    /// `return` expressions are checked against the declared types, and all
    /// errors are collected (see [`TypeChecker::errors`]).
    pub fn check_function(
        &mut self,
        params: &[crate::ast::FunctionParam],
        return_type: Option<&TypeExpr>,
        body: &[Stmt],
    ) {
        let old_env = std::mem::take(&mut self.env);
        self.env = old_env.child();
        for p in params {
            let ty = self.annotation_type(&p.type_ann);
            self.env.bind(p.name.clone(), ty);
        }
        let declared = return_type.map(|t| self.annotation_type(t));
        let old_ret = std::mem::replace(&mut self.return_type, declared);

        for stmt in body {
            if let Err(e) = self.check_stmt(stmt) {
                self.error(e);
            }
        }

        self.return_type = old_ret;
        self.env = old_env;
    }

    /// Checks a `law`: its body, with the parameters in scope, must be a
    /// `Prop` (a `Bool` is accepted, as everywhere a `Prop` is expected).
    pub fn check_law(&mut self, law: &crate::ast::LawDecl) {
        let old_env = std::mem::take(&mut self.env);
        self.env = old_env.child();
        for p in &law.params {
            let ty = self.annotation_type(&p.type_ann);
            self.env.bind(p.name.clone(), ty);
        }
        match self.infer(&law.body) {
            Ok(ty) if is_truth(&ty) => {}
            Ok(ty) => self.error(TypeError::new(format!(
                "law `{}` must state a Prop or Bool, found {ty}",
                law.name
            ))),
            Err(e) => self.error(e),
        }
        self.env = old_env;
    }

    /// Returns collected errors.
    pub fn errors(&self) -> &[TypeError] {
        &self.errors
    }

    /// Returns true if type checking passed without errors.
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }

    /// Clears collected errors.
    pub fn clear_errors(&mut self) {
        self.errors.clear();
    }

    /// Generates a fresh type variable.
    fn fresh_var(&mut self) -> Type {
        let id = self.var_counter;
        self.var_counter += 1;
        Type::Var(id)
    }

    /// Adds a type error.
    fn error(&mut self, err: TypeError) {
        self.errors.push(err);
    }

    /// Enter a sex context (e.g., for sex blocks or sex functions)
    pub fn enter_sex_context(&mut self) {
        self.effect_stack.push(self.effect_context);
        self.effect_context = EffectContext::Sex;
    }

    /// Exit the current effect context
    pub fn exit_sex_context(&mut self) {
        self.effect_context = self.effect_stack.pop().unwrap_or(EffectContext::Pure);
    }

    /// Check if currently in a sex context
    pub fn in_sex_context(&self) -> bool {
        self.effect_context == EffectContext::Sex
    }

    /// Get the current effect context
    pub fn current_effect_context(&self) -> EffectContext {
        self.effect_context
    }

    /// Infers the type of an expression.
    pub fn infer(&mut self, expr: &Expr) -> Result<Type, TypeError> {
        match expr {
            // Literals
            Expr::Literal(lit) => match lit {
                Literal::Int(_) => Ok(Type::Int64),
                Literal::Float(_) => Ok(Type::Float64),
                Literal::Bool(_) => Ok(Type::Bool),
                Literal::String(_) => Ok(Type::String),
                Literal::Char(_) => Ok(Type::String), // Char treated as String
                Literal::Null => Ok(Type::Unknown),   // Null is polymorphic
            },

            // Identifiers
            Expr::Identifier(name) => match self.env.lookup(name) {
                Some(ty) => {
                    if self.lambda_depth > 0
                        && self.sex_vars.contains(name)
                        && self.env.is_global(name)
                    {
                        self.effect_seen = true;
                    }
                    Ok(ty.clone())
                }
                None if self.gradual => Ok(Type::Unknown),
                None => Err(TypeError::undefined(name)),
            },

            // Unary expressions
            Expr::Unary { op, operand } => self.infer_unary(op, operand),

            // Binary expressions
            Expr::Binary { op, left, right } => self.infer_binary(op, left, right),

            // Function calls
            Expr::Call { callee, args } => self.infer_call(callee, args),

            // Lambdas
            Expr::Lambda {
                params,
                body,
                return_type,
            } => self.infer_lambda(params, body, return_type.as_ref()),

            // If expressions
            Expr::If {
                condition,
                then_branch,
                else_branch,
            } => self.infer_if(condition, then_branch, else_branch.as_deref()),

            // Match expressions
            Expr::Match { scrutinee, arms } => self.infer_match(scrutinee, arms),

            // Block expressions
            Expr::Block(Block {
                statements,
                final_expr,
                ..
            }) => self.infer_block(statements, final_expr.as_deref()),

            // Member/Field access
            Expr::Member { object, field } => {
                let _obj_type = self.infer(object)?;
                if let Type::Param { name, .. } = &_obj_type {
                    self.error(TypeError::new(format!(
                        "no field or method `{field}` on type parameter `{name}`"
                    )));
                    return Ok(Type::Error);
                }
                // For now, field access returns Unknown (structural typing TBD)
                let _ = field;
                Ok(Type::Unknown)
            }

            // Quote/Eval/Reflect - return special types
            Expr::Quote(inner) => {
                let inner_type = self.infer(inner)?;
                Ok(Type::Generic {
                    name: "Quoted".to_string(),
                    args: vec![inner_type],
                })
            }
            Expr::Eval(inner) => {
                let inner_type = self.infer(inner)?;
                match inner_type {
                    Type::Generic { name, args } if name == "Quoted" && !args.is_empty() => {
                        // Eval of Quoted<T> returns T
                        Ok(args.into_iter().next().unwrap())
                    }
                    Type::Generic { name, .. } if name == "Quoted" => {
                        // Quoted without type param - return Unknown
                        Ok(Type::Unknown)
                    }
                    Type::Unknown => Ok(Type::Unknown),
                    _ => {
                        self.error(TypeError::new(format!(
                            "cannot eval non-quoted type: {}",
                            inner_type
                        )));
                        Ok(Type::Error)
                    }
                }
            }
            Expr::Reflect(_type_expr) => {
                // Type reflection returns type metadata
                Ok(Type::Generic {
                    name: "TypeInfo".to_string(),
                    args: vec![],
                })
            }
            Expr::IdiomBracket { func, args } => {
                // Idiom brackets [| f a b |] desugar to f <$> a <*> b
                // For typing, we check that func is a function and args are applicative contexts
                let func_type = self.infer(func)?;

                // Infer types of all arguments
                for arg in args {
                    self.infer(arg)?;
                }

                // The result type depends on the function's return type wrapped in the applicative
                // For now, return the function's return type (simplified)
                match func_type {
                    Type::Function {
                        ref return_type, ..
                    } => Ok((**return_type).clone()),
                    _ => Ok(Type::Unknown),
                }
            }
            Expr::Unquote(inner) => {
                // Unquote inside a quote evaluates the inner expression
                self.infer(inner)
            }
            Expr::QuasiQuote(inner) => {
                // QuasiQuote is like Quote but allows splicing via Unquote
                let inner_type = self.infer(inner)?;
                Ok(Type::Generic {
                    name: "Quoted".to_string(),
                    args: vec![inner_type],
                })
            }
            // Logic expressions
            Expr::Forall(forall_expr) => {
                let body = self.infer(&forall_expr.body)?;
                if !is_truth(&body) {
                    self.error(TypeError::new(format!(
                        "forall body must be Bool or Prop, found {}",
                        body
                    )));
                }
                Ok(Type::Prop)
            }
            Expr::Exists(exists_expr) => {
                let body = self.infer(&exists_expr.body)?;
                if !is_truth(&body) {
                    self.error(TypeError::new(format!(
                        "exists body must be Bool or Prop, found {}",
                        body
                    )));
                }
                Ok(Type::Prop)
            }
            Expr::Implies { left, right, .. } => {
                let left_type = self.infer(left)?;
                let right_type = self.infer(right)?;
                if !is_truth(&left_type) || !is_truth(&right_type) {
                    self.error(TypeError::new(format!(
                        "implication requires Bool or Prop, found {} and {}",
                        left_type, right_type
                    )));
                }
                Ok(Type::Prop)
            }
            // Sex block - enter sex context, infer type, exit context
            Expr::SexBlock(Block {
                statements,
                final_expr,
                ..
            }) => {
                self.enter_sex_context();
                let result = self.infer_block(statements, final_expr.as_deref());
                self.exit_sex_context();
                result
            }
            // List literal
            Expr::List(elements) => {
                if elements.is_empty() {
                    // Empty list: List<Unknown>
                    Ok(Type::Generic {
                        name: "List".to_string(),
                        args: vec![Type::Unknown],
                    })
                } else {
                    // Infer element type from first element
                    let elem_type = self.infer(&elements[0])?;
                    // Check that all elements have the same type
                    for elem in elements.iter().skip(1) {
                        let t = self.infer(elem)?;
                        if t != elem_type {
                            self.error(TypeError::new(format!(
                                "list elements have inconsistent types: {} vs {}",
                                elem_type, t
                            )));
                        }
                    }
                    Ok(Type::Generic {
                        name: "List".to_string(),
                        args: vec![elem_type],
                    })
                }
            }
            // Tuple literal
            Expr::Tuple(elements) => {
                let mut elem_types = Vec::new();
                for elem in elements {
                    elem_types.push(self.infer(elem)?);
                }
                Ok(Type::Tuple(elem_types))
            }

            // Type cast - the result is the target type
            Expr::Cast { expr, target_type } => {
                // Type-check the expression being cast
                let _expr_type = self.infer(expr)?;
                if let Type::Param { name, .. } = &_expr_type {
                    self.error(TypeError::new(format!(
                        "cannot cast a value of type parameter `{name}` with `as`"
                    )));
                }
                // The result type is the target type
                Ok(Type::from_type_expr(target_type))
            }

            // Struct literal - the result is the struct type
            Expr::StructLiteral { type_name, fields } => {
                // Type-check all field expressions
                for (_, field_expr) in fields {
                    self.infer(field_expr)?;
                }
                // The result type is the struct type (represented as a generic with no args)
                Ok(Type::Generic {
                    name: type_name.clone(),
                    args: vec![],
                })
            }

            // Try expression - propagates errors, returns inner type on success
            // `e?`, as in Rust: `e` is an `Option<T>` in a function that
            // returns an `Option`, or a `Result<T, E>` in one that returns a
            // `Result` with the same `E` (no conversion); the value is `T`.
            Expr::Try(inner) => {
                let inner_type = self.infer(inner)?;
                let ret = self.return_type.clone();
                let generic = |t: &Type, n: &str, k: usize| match t {
                    Type::Generic { name, args } if name == n && args.len() == k => {
                        Some(args.clone())
                    }
                    _ => None,
                };
                if let Some(args) = generic(&inner_type, "Option", 1) {
                    if let Some(r) = ret.as_ref().filter(|r| generic(r, "Option", 1).is_none()) {
                        self.error(TypeError::new(format!(
                            "`?` on an `Option` needs a function that returns an `Option`; \
                             this one returns {r}"
                        )));
                    }
                    return Ok(args[0].clone());
                }
                if let Some(args) = generic(&inner_type, "Result", 2) {
                    match ret.as_ref().map(|r| (r, generic(r, "Result", 2))) {
                        Some((_, Some(ra))) if ra[1] != args[1] => {
                            self.error(TypeError::new(format!(
                                "`?` cannot turn the error type {} into {}: errors are not \
                                 converted",
                                args[1], ra[1]
                            )));
                        }
                        Some((r, None)) => {
                            self.error(TypeError::new(format!(
                                "`?` on a `Result` needs a function that returns a `Result`; \
                                 this one returns {r}"
                            )));
                        }
                        _ => {}
                    }
                    return Ok(args[0].clone());
                }
                match inner_type {
                    Type::Unknown | Type::Any | Type::Error | Type::Var(_) => Ok(Type::Unknown),
                    other => {
                        self.error(TypeError::new(format!(
                            "`?` needs an `Option` or a `Result`, found {other}"
                        )));
                        Ok(Type::Error)
                    }
                }
            }

            // This - reference to current instance
            Expr::This => {
                // Look up 'this' type in the environment
                match self.env.lookup("this") {
                    Some(ty) => Ok(ty.clone()),
                    None if self.gradual => Ok(Type::Unknown),
                    None => Err(TypeError::new(
                        "'this' used outside of method context".to_string(),
                    )),
                }
            }
        }
    }

    /// Infers type for unary expressions.
    fn infer_unary(&mut self, op: &UnaryOp, operand: &Expr) -> Result<Type, TypeError> {
        let operand_type = self.infer(operand)?;

        match op {
            UnaryOp::Neg => {
                if !operand_type.is_numeric() {
                    let err =
                        TypeError::new(format!("cannot negate non-numeric type {}", operand_type));
                    self.operand_error(&[&operand_type], err);
                    Ok(Type::Error)
                } else {
                    Ok(operand_type)
                }
            }
            UnaryOp::Not => {
                if operand_type == Type::Prop {
                    Ok(Type::Prop)
                } else if operand_type != Type::Bool {
                    let err = TypeError::new(format!(
                        "logical not requires Bool, found {}",
                        operand_type
                    ));
                    self.operand_error(&[&operand_type], err);
                    Ok(Type::Error)
                } else {
                    Ok(Type::Bool)
                }
            }
            UnaryOp::Quote => {
                // The operand was already inferred, pass its type to Quoted
                Ok(Type::Generic {
                    name: "Quoted".to_string(),
                    args: vec![operand_type],
                })
            }
            UnaryOp::Reflect => Ok(Type::Generic {
                name: "TypeInfo".to_string(),
                args: vec![],
            }),
            UnaryOp::Deref => {
                // Dereference - for now just return the operand type
                // Full implementation would unwrap pointer/reference types
                Ok(operand_type)
            }
        }
    }

    /// Infers type for binary expressions.
    fn infer_binary(
        &mut self,
        op: &BinaryOp,
        left: &Expr,
        right: &Expr,
    ) -> Result<Type, TypeError> {
        let left_type = self.infer(left)?;
        let right_type = self.infer(right)?;

        match op {
            // Arithmetic operators
            // String concatenation: `"n = " + n` (supported by the backends)
            BinaryOp::Add
                if self.gradual && (left_type == Type::String || right_type == Type::String) =>
            {
                Ok(Type::String)
            }
            BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Mod => {
                if !left_type.is_numeric() || !right_type.is_numeric() {
                    let err = TypeError::new(format!(
                        "arithmetic requires numeric types, found {} and {}",
                        left_type, right_type
                    ));
                    if self.gradual
                        && (left_type.is_indeterminate() || right_type.is_indeterminate())
                    {
                        return Ok(Type::Unknown);
                    }
                    self.error(err);
                    return Ok(Type::Error);
                }
                Ok(self.numeric_operands(left, &left_type, right, &right_type))
            }

            // Comparison operators
            BinaryOp::Eq | BinaryOp::Ne => {
                if left_type.is_numeric() && right_type.is_numeric() {
                    self.numeric_operands(left, &left_type, right, &right_type);
                    return Ok(Type::Bool);
                }
                // Equality works on any matching types
                if !self.types_compatible(&left_type, &right_type) {
                    self.error(TypeError::new(format!(
                        "cannot compare {} with {}",
                        left_type, right_type
                    )));
                } else if let Type::Param { name, .. } = &left_type {
                    if !meets_bound(&left_type, "Eq") {
                        self.error(TypeError::new(format!(
                            "`{}` on type parameter `{name}` needs the bound `{name}: Eq`",
                            comparison_symbol(op)
                        )));
                    }
                }
                Ok(Type::Bool)
            }

            BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
                if let (Type::Param { name, .. }, true) =
                    (&left_type, self.types_compatible(&left_type, &right_type))
                {
                    if !meets_bound(&left_type, "Ord") {
                        self.error(TypeError::new(format!(
                            "`{}` on type parameter `{name}` needs the bound `{name}: Ord`",
                            comparison_symbol(op)
                        )));
                    }
                } else if !left_type.is_numeric() || !right_type.is_numeric() {
                    let err = TypeError::new(format!(
                        "comparison requires numeric types, found {} and {}",
                        left_type, right_type
                    ));
                    self.operand_error(&[&left_type, &right_type], err);
                } else {
                    self.numeric_operands(left, &left_type, right, &right_type);
                }
                Ok(Type::Bool)
            }

            // Rust's `&`: bitwise and on two integers of one type, and a
            // non-short-circuit and on two bools.
            BinaryOp::BitAnd => {
                if left_type.is_integer() && right_type.is_integer() {
                    return Ok(self.int_operands(left, &left_type, right, &right_type));
                }
                let same = left_type == right_type;
                if !(same && (left_type.is_integer() || left_type == Type::Bool)) {
                    let unknown = left_type.is_indeterminate() || right_type.is_indeterminate();
                    if !unknown {
                        self.error(TypeError::new(format!(
                            "`&` requires two integers of one type or two bools, \
                             found {} and {}",
                            left_type, right_type
                        )));
                    }
                }
                Ok(if left_type.is_indeterminate() {
                    right_type
                } else {
                    left_type
                })
            }

            // Logical operators
            BinaryOp::And | BinaryOp::Or => {
                if left_type != Type::Bool || right_type != Type::Bool {
                    let hint = if op == &BinaryOp::And
                        && left_type.is_integer()
                        && right_type.is_integer()
                    {
                        "; use `&` for bitwise and"
                    } else {
                        ""
                    };
                    let err = TypeError::new(format!(
                        "logical operators require Bool, found {} and {}{}",
                        left_type, right_type, hint
                    ));
                    // Only report an operand that is known not to be a truth
                    // value; a Prop operand makes the result a Prop.
                    let bad = [&left_type, &right_type].into_iter().any(|t| !is_truth(t));
                    let prop = left_type == Type::Prop || right_type == Type::Prop;
                    if bad || (!self.gradual && !prop) {
                        self.error(err);
                    }
                }
                Ok(truth_join(&[&left_type, &right_type]))
            }

            // Pipe operator: a |> f means f(a)
            BinaryOp::Pipe => {
                self.note_call(right, &right_type);
                // Right must be a function that accepts left
                match right_type {
                    Type::Function {
                        params,
                        return_type,
                        ..
                    } => {
                        if params.is_empty() {
                            self.error(TypeError::new(
                                "pipe target function must accept at least one argument",
                            ));
                            Ok(Type::Error)
                        } else if !self.types_compatible(&left_type, &params[0]) {
                            self.error(TypeError::mismatch(params[0].clone(), left_type));
                            Ok(Type::Error)
                        } else {
                            Ok(*return_type)
                        }
                    }
                    Type::Unknown | Type::Any => Ok(Type::Unknown),
                    _ => {
                        // For untyped identifiers, assume it works
                        Ok(Type::Unknown)
                    }
                }
            }

            // Compose operator: f >> g means g(f(x))
            BinaryOp::Compose => {
                // Both must be functions
                match (&left_type, &right_type) {
                    (
                        Type::Function {
                            return_type: left_ret,
                            params: left_params,
                            effectful: left_effect,
                        },
                        Type::Function {
                            params: right_params,
                            return_type: right_ret,
                            effectful: right_effect,
                        },
                    ) => {
                        // f's return type must match g's first param
                        if !right_params.is_empty()
                            && !self.types_compatible(left_ret, &right_params[0])
                        {
                            self.error(TypeError::new(format!(
                                "cannot compose: {} does not match {}",
                                left_ret, right_params[0]
                            )));
                        }
                        Ok(Type::Function {
                            params: left_params.clone(),
                            return_type: right_ret.clone(),
                            effectful: *left_effect || *right_effect,
                        })
                    }
                    (Type::Unknown, _) | (_, Type::Unknown) => Ok(Type::Unknown),
                    _ => {
                        // Assume identifier composition works
                        Ok(Type::Unknown)
                    }
                }
            }

            // Exponentiation
            BinaryOp::Pow => {
                if !left_type.is_numeric() || !right_type.is_numeric() {
                    self.error(TypeError::new(format!(
                        "exponentiation requires numeric types, found {} and {}",
                        left_type, right_type
                    )));
                    return Ok(Type::Error);
                }
                Ok(self.promote_numeric(&left_type, &right_type))
            }

            // Function application
            BinaryOp::Apply => {
                self.note_call(right, &right_type);
                // Similar to pipe but different syntax
                match right_type {
                    Type::Function {
                        params,
                        return_type,
                        ..
                    } => {
                        if params.is_empty() {
                            self.error(TypeError::new(
                                "apply target function must accept at least one argument",
                            ));
                            Ok(Type::Error)
                        } else if !self.types_compatible(&left_type, &params[0]) {
                            self.error(TypeError::mismatch(params[0].clone(), left_type));
                            Ok(Type::Error)
                        } else {
                            Ok(*return_type)
                        }
                    }
                    Type::Unknown | Type::Any => Ok(Type::Unknown),
                    _ => Ok(Type::Unknown),
                }
            }

            // Bind operator (assignment-like)
            BinaryOp::Bind => {
                // Bind returns the right-hand side type
                Ok(right_type)
            }

            // Member access operator
            BinaryOp::Member => {
                // Member access returns unknown (structural typing TBD)
                Ok(Type::Unknown)
            }

            // Functor map operator <$>
            BinaryOp::Map => {
                // Map applies a function to a value inside a functor
                // Type: (a -> b) -> f a -> f b
                // For now, return Unknown (full functor support TBD)
                Ok(Type::Unknown)
            }

            // Applicative apply operator <*>
            BinaryOp::Ap => {
                // Ap applies a wrapped function to a wrapped value
                // Type: f (a -> b) -> f a -> f b
                // For now, return Unknown (full applicative support TBD)
                Ok(Type::Unknown)
            }

            // Logical implication
            BinaryOp::Implies => {
                if !is_truth(&left_type) || !is_truth(&right_type) {
                    self.error(TypeError::new(format!(
                        "implication requires Bool or Prop, found {} and {}",
                        left_type, right_type
                    )));
                }
                Ok(Type::Prop)
            }

            // Range operator
            BinaryOp::Range => {
                if !left_type.is_numeric() || !right_type.is_numeric() {
                    let err = TypeError::new(format!(
                        "range requires numeric types, found {} and {}",
                        left_type, right_type
                    ));
                    self.operand_error(&[&left_type, &right_type], err);
                }
                // Return a Range type (for now, use a tuple representation)
                Ok(Type::Tuple(vec![left_type, right_type]))
            }
        }
    }

    /// Infers type for function calls.
    /// A call to a generic function. Its type parameters take their types
    /// from, in order: the type the call is expected to have (a `let`
    /// annotation or the enclosing `return`), the arguments that are not
    /// literals, and then the literal arguments (an integer literal takes a
    /// type already chosen, else `i64`). An argument that disagrees with the
    /// type chosen, or a type that does not meet a bound, is an error.
    fn infer_generic_call(
        &mut self,
        callee: &str,
        args: &[Expr],
        params: &[Type],
        return_type: &Type,
        expected: Option<Type>,
    ) -> Result<Type, TypeError> {
        if args.len() != params.len() {
            self.error(TypeError::new(format!(
                "expected {} arguments{}, found {}",
                params.len(),
                callee,
                args.len()
            )));
            return Ok(Type::Unknown);
        }
        let mut chosen: HashMap<String, Type> = HashMap::new();
        if let (Type::Param { name, .. }, Some(exp)) = (return_type, expected) {
            if !exp.is_indeterminate() {
                chosen.insert(name.clone(), exp);
            }
        }
        let arg_types = args
            .iter()
            .map(|a| self.infer(a))
            .collect::<Result<Vec<_>, _>>()?;
        let is_literal = |e: &Expr| int_literal(e).is_some();
        // Non-literal arguments first, then literals.
        let order = (0..args.len())
            .filter(|&i| !is_literal(&args[i]))
            .chain((0..args.len()).filter(|&i| is_literal(&args[i])));
        for i in order {
            let (arg, arg_type, param) = (&args[i], &arg_types[i], &params[i]);
            let what = format!("argument {i}{callee}");
            let param = match param {
                Type::Param { name, .. } => match chosen.get(name) {
                    Some(t) => t.clone(),
                    None => {
                        if !arg_type.is_indeterminate() {
                            chosen.insert(name.clone(), arg_type.clone());
                        }
                        continue;
                    }
                },
                other => other.clone(),
            };
            if self.int_meets_declared(arg, arg_type, &param, &what) {
            } else if !self.types_compatible(arg_type, &param) {
                let why = match &params[i] {
                    Type::Param { name, .. } => format!(" (`{name}` is {param} in this call)"),
                    _ => String::new(),
                };
                self.error(TypeError::new(format!(
                    "argument {i}{callee} has type {arg_type}, expected {param}{why}"
                )));
            }
        }
        // Bounds hold for the types chosen.
        let mut checked = Vec::new();
        for p in params.iter().chain([return_type]) {
            let Type::Param { name, bound } = p else {
                continue;
            };
            if checked.contains(name) {
                continue;
            }
            checked.push(name.clone());
            let Some(ty) = chosen.get(name) else { continue };
            if let Some(bound) = bound.name() {
                if !meets_bound(ty, bound) {
                    self.error(TypeError::new(format!(
                        "{ty} does not meet the bound `{name}: {bound}`{callee}"
                    )));
                }
            }
        }
        Ok(match return_type {
            Type::Param { name, .. } => chosen.get(name).cloned().unwrap_or(Type::Unknown),
            other => other.clone(),
        })
    }

    fn infer_call(&mut self, function: &Expr, args: &[Expr]) -> Result<Type, TypeError> {
        // The expected type belongs to this call, not to calls in its
        // arguments.
        let expected = self.call_expected.take();
        // `decide(p)`: the one way from a Prop to a Bool (Lean plan L0.6),
        // unless a user binding shadows the name.
        if let Expr::Identifier(name) = function {
            if name == "decide" && self.env.lookup(name).is_none() {
                if args.len() != 1 {
                    self.error(TypeError::new(format!(
                        "decide takes 1 argument, found {}",
                        args.len()
                    )));
                }
                for arg in args {
                    let ty = self.infer(arg)?;
                    if !is_truth(&ty) {
                        self.error(TypeError::new(format!(
                            "decide requires Bool or Prop, found {}",
                            ty
                        )));
                    }
                }
                return Ok(Type::Bool);
            }
            // `str_len(s)` and `str_byte(s, i)` (ADR-016): a string's length
            // and bytes, unless a user binding shadows the name.
            let want: Option<&[Type]> = match name.as_str() {
                "str_len" => Some(&[Type::String]),
                "str_byte" => Some(&[Type::String, Type::Int64]),
                _ => None,
            };
            if let Some(want) = want.filter(|_| self.env.lookup(name).is_none()) {
                if args.len() != want.len() {
                    self.error(TypeError::new(format!(
                        "{name} takes {} argument(s), found {}",
                        want.len(),
                        args.len()
                    )));
                }
                for (arg, ty) in args.iter().zip(want) {
                    let got = self.infer(arg)?;
                    if got != *ty && !got.is_indeterminate() {
                        self.error(TypeError::new(format!("{name} requires {ty}, found {got}")));
                    }
                }
                return Ok(Type::Int64);
            }
        }
        let func_type = self.infer(function)?;
        self.note_call(function, &func_type);
        // Name the callee in argument errors when it is a plain name.
        let callee = match function {
            Expr::Identifier(name) => format!(" of `{name}`"),
            _ => String::new(),
        };

        match func_type {
            Type::Function {
                params,
                return_type,
                ..
            } if params
                .iter()
                .chain([&*return_type])
                .any(|t| matches!(t, Type::Param { .. })) =>
            {
                self.infer_generic_call(&callee, args, &params, &return_type, expected)
            }
            Type::Param { name, .. } => {
                for arg in args {
                    let _ = self.infer(arg)?;
                }
                self.error(TypeError::new(format!(
                    "a value of type parameter `{name}` cannot be called or indexed"
                )));
                Ok(Type::Error)
            }
            Type::Function {
                params,
                return_type,
                ..
            } => {
                // Check argument count
                if args.len() != params.len() {
                    self.error(TypeError::new(format!(
                        "expected {} arguments{}, found {}",
                        params.len(),
                        callee,
                        args.len()
                    )));
                    return Ok(*return_type);
                }

                // Check argument types
                for (i, (arg, param)) in args.iter().zip(params.iter()).enumerate() {
                    let arg_type = self.infer(arg)?;
                    let what = format!("argument {i}{callee}");
                    if self.int_meets_declared(arg, &arg_type, param, &what) {
                    } else if let (
                        Type::Function {
                            effectful: true, ..
                        },
                        Type::Function {
                            effectful: false, ..
                        },
                    ) = (&arg_type, param)
                    {
                        self.error(TypeError::new(format!(
                            "argument {i}{callee} performs an effect ({arg_type}), but the \
                             parameter type {param} is pure; write `sex {param}` to accept \
                             effects (ADR-019)"
                        )));
                    } else if !self.types_compatible(&arg_type, param) {
                        self.error(TypeError::new(format!(
                            "argument {}{} has type {}, expected {}{}",
                            i,
                            callee,
                            arg_type,
                            param,
                            prop_hint(param, &arg_type)
                        )));
                    }
                }

                Ok(*return_type)
            }
            Type::Unknown | Type::Any => {
                // Infer all arguments for side effects, return unknown
                for arg in args {
                    let _ = self.infer(arg)?;
                }
                Ok(Type::Unknown)
            }
            // The parser represents indexing (`xs[i]`) as a call, so in gradual
            // mode a non-function callee is not an error.
            _ if self.gradual => {
                for arg in args {
                    let _ = self.infer(arg)?;
                }
                Ok(Type::Unknown)
            }
            _ => {
                self.error(TypeError::new(format!(
                    "cannot call non-function type {}",
                    func_type
                )));
                Ok(Type::Error)
            }
        }
    }

    /// Infers type for lambda expressions.
    fn infer_lambda(
        &mut self,
        params: &[(String, Option<TypeExpr>)],
        body: &Expr,
        return_type: Option<&TypeExpr>,
    ) -> Result<Type, TypeError> {
        // Create child environment with parameters
        let old_env = std::mem::take(&mut self.env);
        self.env = old_env.child();

        let param_types: Vec<Type> = params
            .iter()
            .map(|(name, ty_expr)| {
                let ty = ty_expr
                    .as_ref()
                    .map(Type::from_type_expr)
                    .unwrap_or_else(|| self.fresh_var());
                self.env.bind(name.clone(), ty.clone());
                ty
            })
            .collect();

        // Infer body type (a `return` inside the lambda is not the enclosing
        // function's return). The lambda is effectful if its body is
        // (ADR-019); creating it is not an effect of the enclosing code.
        let outer_ret = self.return_type.take();
        let outer_effect = std::mem::replace(&mut self.effect_seen, false);
        self.lambda_depth += 1;
        let body_type = self.infer(body);
        self.lambda_depth -= 1;
        let effectful = std::mem::replace(&mut self.effect_seen, outer_effect);
        self.return_type = outer_ret;
        let body_type = body_type?;

        // Restore environment
        self.env = old_env;

        // Check return type annotation if present
        let ret_type = if let Some(ret_expr) = return_type {
            let expected = Type::from_type_expr(ret_expr);
            if !self.types_compatible(&body_type, &expected) {
                self.error(TypeError::mismatch(expected.clone(), body_type));
            }
            expected
        } else {
            body_type
        };

        Ok(Type::Function {
            params: param_types,
            return_type: Box::new(ret_type),
            effectful,
        })
    }

    /// Infers type for if expressions.
    fn infer_if(
        &mut self,
        condition: &Expr,
        then_branch: &Expr,
        else_branch: Option<&Expr>,
    ) -> Result<Type, TypeError> {
        // Condition must be bool
        let cond_type = self.infer(condition)?;
        if cond_type != Type::Bool && !cond_type.is_indeterminate() {
            self.error(TypeError::mismatch(Type::Bool, cond_type));
        }

        // Infer branch types
        let then_type = self.infer(then_branch)?;

        if let Some(else_expr) = else_branch {
            let else_type = self.infer(else_expr)?;
            // Both branches should have compatible types
            if !self.types_compatible(&then_type, &else_type) {
                self.error(TypeError::new(format!(
                    "if branches have incompatible types: {} and {}",
                    then_type, else_type
                )));
            }
            Ok(then_type)
        } else {
            // No else branch, result is Void
            Ok(Type::Void)
        }
    }

    /// Infers type for match expressions.
    fn infer_match(
        &mut self,
        scrutinee: &Expr,
        arms: &[crate::ast::MatchArm],
    ) -> Result<Type, TypeError> {
        let scrutinee_type = self.infer(scrutinee)?;
        let _ = scrutinee_type; // Used for pattern checking (TODO)

        if arms.is_empty() {
            return Ok(Type::Void);
        }

        // Infer first arm's type
        let first_type = self.infer_match_arm(&arms[0])?;

        // Check all arms have compatible types
        for arm in arms.iter().skip(1) {
            let arm_type = self.infer_match_arm(arm)?;
            if !self.types_compatible(&first_type, &arm_type) {
                self.error(TypeError::new(format!(
                    "match arms have incompatible types: {} and {}",
                    first_type, arm_type
                )));
            }
        }

        Ok(first_type)
    }

    /// Infers type for a single match arm.
    fn infer_match_arm(&mut self, arm: &crate::ast::MatchArm) -> Result<Type, TypeError> {
        // Create child env for pattern bindings
        let old_env = std::mem::take(&mut self.env);
        self.env = old_env.child();

        // Bind pattern variables
        self.bind_pattern(&arm.pattern);

        // Check guard if present
        if let Some(guard) = &arm.guard {
            let guard_type = self.infer(guard)?;
            if guard_type != Type::Bool && guard_type != Type::Unknown {
                self.error(TypeError::mismatch(Type::Bool, guard_type));
            }
        }

        // Infer body type
        let body_type = self.infer(&arm.body)?;

        // Restore environment
        self.env = old_env;

        Ok(body_type)
    }

    /// Binds pattern variables to types.
    fn bind_pattern(&mut self, pattern: &Pattern) {
        match pattern {
            Pattern::Identifier(name) => {
                self.env.bind(name.clone(), Type::Unknown);
            }
            Pattern::Tuple(patterns) => {
                for p in patterns {
                    self.bind_pattern(p);
                }
            }
            Pattern::Constructor { fields, .. } => {
                for p in fields {
                    self.bind_pattern(p);
                }
            }
            Pattern::Or(patterns) => {
                // For or-patterns, bind variables from first pattern
                // (all patterns should bind the same variables)
                if let Some(p) = patterns.first() {
                    self.bind_pattern(p);
                }
            }
            Pattern::Literal(_) | Pattern::Wildcard => {}
        }
    }

    /// Infers type for block expressions.
    fn infer_block(
        &mut self,
        statements: &[Stmt],
        final_expr: Option<&Expr>,
    ) -> Result<Type, TypeError> {
        let old_env = std::mem::take(&mut self.env);
        self.env = old_env.child();

        // Type check statements
        for stmt in statements {
            self.check_stmt(stmt)?;
        }

        // Infer final expression type
        let result_type = if let Some(expr) = final_expr {
            self.infer(expr)?
        } else {
            Type::Void
        };

        self.env = old_env;
        Ok(result_type)
    }

    /// Type checks a statement.
    fn check_stmt(&mut self, stmt: &Stmt) -> Result<(), TypeError> {
        match stmt {
            Stmt::Let {
                name,
                type_ann,
                value,
            } => {
                if let (Some(ann), Expr::Call { .. }) = (type_ann, value) {
                    self.call_expected = Some(self.annotation_type(ann));
                }
                let inferred = self.infer(value)?;
                self.call_expected = None;
                let ty = match type_ann {
                    Some(ann) => {
                        let declared = self.annotation_type(ann);
                        let what = format!("let {name}");
                        if self.int_meets_declared(value, &inferred, &declared, &what) {
                        } else if !self.types_compatible(&inferred, &declared) {
                            self.error(TypeError::new(format!(
                                "type mismatch: let {}: expected {}, found {}",
                                name, declared, inferred
                            )));
                        }
                        declared
                    }
                    None => inferred,
                };
                self.env.bind(name.clone(), ty);
            }
            Stmt::Assign { target, value } => {
                let target_type = self.infer(target)?;
                let value_type = self.infer(value)?;
                if self.int_meets_declared(value, &value_type, &target_type, "assignment") {
                } else if !self.types_compatible(&value_type, &target_type) {
                    self.error(TypeError::mismatch(target_type, value_type));
                }
            }
            Stmt::Expr(expr) => {
                let _ = self.infer(expr)?;
            }
            Stmt::For {
                binding,
                iterable,
                body,
                ..
            } => {
                // Infer iterator type
                let iter_type = self.infer(iterable)?;

                // Create child env with binding
                let old_env = std::mem::take(&mut self.env);
                self.env = old_env.child();

                // Bind element type (extract from iterator)
                let elem_type = match iter_type {
                    Type::Generic { name, args } if name == "Array" && !args.is_empty() => {
                        args[0].clone()
                    }
                    _ => Type::Unknown,
                };
                self.env.bind(binding.clone(), elem_type);

                // Check body
                for s in body {
                    self.check_stmt(s)?;
                }

                self.env = old_env;
            }
            Stmt::While { condition, body } => {
                let cond_type = self.infer(condition)?;
                if cond_type != Type::Bool && !cond_type.is_indeterminate() {
                    self.error(TypeError::mismatch(Type::Bool, cond_type));
                }
                for s in body {
                    self.check_stmt(s)?;
                }
            }
            Stmt::Loop { body } => {
                for s in body {
                    self.check_stmt(s)?;
                }
            }
            Stmt::Break | Stmt::Continue => {}
            Stmt::Return(Some(e)) => {
                if let Expr::Call { .. } = e {
                    self.call_expected = self.return_type.clone();
                }
                let actual = self.infer(e)?;
                self.call_expected = None;
                if let Some(expected) = self.return_type.clone() {
                    if self.int_meets_declared(e, &actual, &expected, "return") {
                    } else if !self.types_compatible(&actual, &expected) {
                        self.error(TypeError::new(format!(
                            "return type mismatch: expected {}, found {}{}",
                            expected,
                            actual,
                            prop_hint(&expected, &actual)
                        )));
                    }
                }
            }
            Stmt::Return(None) => {}
        }
        Ok(())
    }

    /// Promotes two numeric types to their common supertype.
    /// Rust's rule where two integers meet at an operator: a literal takes
    /// the other side's type and must fit it; two different integer types
    /// do not mix (roadmap L1, decision 2026-12-21). Returns the type of the
    /// operands.
    fn int_operands(&mut self, left: &Expr, lt: &Type, right: &Expr, rt: &Type) -> Type {
        match (int_literal(left), int_literal(right)) {
            (Some(_), Some(_)) => Type::Int64,
            (Some(v), None) => {
                self.check_literal_fits(v, rt);
                rt.clone()
            }
            (None, Some(v)) => {
                self.check_literal_fits(v, lt);
                lt.clone()
            }
            (None, None) => {
                if lt != rt {
                    self.error(TypeError::new(format!(
                        "mismatched integer types {} and {}: convert one with `as`",
                        lt, rt
                    )));
                }
                lt.clone()
            }
        }
    }

    /// Rust's rule where two numbers meet at an operator: integers as in
    /// [`Self::int_operands`]; an integer never mixes with a float, nor
    /// `f32` with `f64`, and an integer literal is not a float literal
    /// (decision 2026-12-22: no implicit numeric conversion).
    fn numeric_operands(&mut self, left: &Expr, lt: &Type, right: &Expr, rt: &Type) -> Type {
        if lt.is_integer() && rt.is_integer() {
            return self.int_operands(left, lt, right, rt);
        }
        if lt.is_float() && rt.is_float() {
            if lt != rt {
                self.error(TypeError::new(format!(
                    "mismatched float types {lt} and {rt}: convert one with `as`"
                )));
            }
            return lt.clone();
        }
        // One integer, one float.
        let (int_expr, int_ty, float_ty) = if lt.is_integer() {
            (left, lt, rt)
        } else {
            (right, rt, lt)
        };
        self.error(TypeError::new(match int_literal(int_expr) {
            Some(v) => format!("integer literal {v} where {float_ty} is expected: write {v}.0"),
            None => format!("mixed {int_ty} and {float_ty}: convert one with `as`"),
        }));
        float_ty.clone()
    }

    /// Rust's rule where a number meets a declared numeric type (`let`,
    /// `return`, an argument). `true` when the rule decided the case.
    fn int_meets_declared(
        &mut self,
        expr: &Expr,
        actual: &Type,
        expected: &Type,
        what: &str,
    ) -> bool {
        if expected.is_float() {
            if let Some(v) = int_literal(expr) {
                self.error(TypeError::new(format!(
                    "{what}: integer literal {v} where {expected} is expected: write {v}.0"
                )));
                return true;
            }
            if actual.is_numeric() && actual != expected {
                self.error(TypeError::new(format!(
                    "{what}: expected {expected}, found {actual}: convert with `as`"
                )));
                return true;
            }
            return false;
        }
        if !expected.is_integer() {
            return false;
        }
        if actual.is_float() {
            self.error(TypeError::new(format!(
                "{what}: expected {expected}, found {actual}: convert with `as`"
            )));
            return true;
        }
        if let Some(v) = int_literal(expr) {
            self.check_literal_fits(v, expected);
            return true;
        }
        if actual.is_integer() && actual != expected {
            self.error(TypeError::new(format!(
                "{what}: expected {expected}, found {actual}: convert with `as`"
            )));
            return true;
        }
        false
    }

    fn check_literal_fits(&mut self, v: i128, ty: &Type) {
        if let Some((lo, hi)) = int_range(ty) {
            if v < lo || v > hi {
                self.error(TypeError::new(format!(
                    "literal {v} does not fit in {ty} ({lo}..={hi})"
                )));
            }
        }
    }

    fn promote_numeric(&self, left: &Type, right: &Type) -> Type {
        // Float > Int, larger width wins, signed > unsigned at same width
        let left_width = left.bit_width().unwrap_or(64);
        let right_width = right.bit_width().unwrap_or(64);

        if left.is_float() || right.is_float() {
            if left_width >= 64 || right_width >= 64 {
                Type::Float64
            } else {
                Type::Float32
            }
        } else {
            let max_width = left_width.max(right_width);
            let signed = left.is_signed() || right.is_signed();
            match (max_width, signed) {
                (8, true) => Type::Int8,
                (8, false) => Type::UInt8,
                (16, true) => Type::Int16,
                (16, false) => Type::UInt16,
                (32, true) => Type::Int32,
                (32, false) => Type::UInt32,
                (_, true) => Type::Int64,
                (_, false) => Type::UInt64,
            }
        }
    }

    /// Checks if two types are compatible.
    #[allow(clippy::only_used_in_recursion)]
    fn types_compatible(&self, ty1: &Type, ty2: &Type) -> bool {
        match (ty1, ty2) {
            (Type::Unknown, _) | (_, Type::Unknown) => true,
            (Type::Any, _) | (_, Type::Any) => true,
            (Type::Error, _) | (_, Type::Error) => true,
            (Type::Var(a), Type::Var(b)) => a == b,
            (a, b) if a == b => true,
            // Lean plan L0.6: a Bool may stand where a Prop is expected
            // (the first type is the actual one), never the reverse.
            (Type::Bool, Type::Prop) => true,
            // No numeric coercion: different number types are different
            // types, as in Rust (decision 2026-12-22); literals are handled
            // where they meet a type (`int_meets_declared`).
            // Generic types
            (Type::Generic { name: n1, args: a1 }, Type::Generic { name: n2, args: a2 }) => {
                n1 == n2
                    && a1.len() == a2.len()
                    && a1.iter().zip(a2).all(|(x, y)| self.types_compatible(x, y))
            }
            // Function types
            // A pure function is accepted where an effectful one is
            // expected, never the reverse (ADR-019).
            (
                Type::Function {
                    params: p1,
                    return_type: r1,
                    effectful: e1,
                },
                Type::Function {
                    params: p2,
                    return_type: r2,
                    effectful: e2,
                },
            ) => {
                (!e1 || *e2)
                    && p1.len() == p2.len()
                    && p1.iter().zip(p2).all(|(x, y)| self.types_compatible(x, y))
                    && self.types_compatible(r1, r2)
            }
            // Tuples
            (Type::Tuple(t1), Type::Tuple(t2)) => {
                t1.len() == t2.len() && t1.iter().zip(t2).all(|(x, y)| self.types_compatible(x, y))
            }
            _ => false,
        }
    }

    /// Checks an expression against an expected type.
    pub fn check(&mut self, expr: &Expr, expected: &Type) -> Result<(), TypeError> {
        let actual = self.infer(expr)?;
        if !self.types_compatible(&actual, expected) {
            self.error(TypeError::mismatch(expected.clone(), actual));
        }
        Ok(())
    }
}

/// The value of an integer literal, or of an expression made only of them
/// (`-1`, `2 * 8`): such an expression takes the type it meets, as in Rust.
fn int_literal(expr: &Expr) -> Option<i128> {
    match expr {
        Expr::Literal(Literal::Int(v)) => Some(i128::from(*v)),
        Expr::Unary {
            op: UnaryOp::Neg,
            operand,
        } => int_literal(operand).map(|v| -v),
        Expr::Binary { left, op, right } => {
            let (a, b) = (int_literal(left)?, int_literal(right)?);
            match op {
                BinaryOp::Add => a.checked_add(b),
                BinaryOp::Sub => a.checked_sub(b),
                BinaryOp::Mul => a.checked_mul(b),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The values an integer type holds.
fn int_range(ty: &Type) -> Option<(i128, i128)> {
    Some(match ty {
        Type::Int8 => (i8::MIN.into(), i8::MAX.into()),
        Type::Int16 => (i16::MIN.into(), i16::MAX.into()),
        Type::Int32 => (i32::MIN.into(), i32::MAX.into()),
        Type::Int64 => (i64::MIN.into(), i64::MAX.into()),
        Type::UInt8 => (0, u8::MAX.into()),
        Type::UInt16 => (0, u16::MAX.into()),
        Type::UInt32 => (0, u32::MAX.into()),
        Type::UInt64 => (0, u64::MAX.into()),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn int_lit(n: i64) -> Expr {
        Expr::Literal(Literal::Int(n))
    }

    fn float_lit(n: f64) -> Expr {
        Expr::Literal(Literal::Float(n))
    }

    fn bool_lit(b: bool) -> Expr {
        Expr::Literal(Literal::Bool(b))
    }

    fn string_lit(s: &str) -> Expr {
        Expr::Literal(Literal::String(s.to_string()))
    }

    #[test]
    fn test_infer_literals() {
        let mut checker = TypeChecker::new();

        assert_eq!(checker.infer(&int_lit(42)).unwrap(), Type::Int64);
        assert_eq!(checker.infer(&float_lit(1.5)).unwrap(), Type::Float64);
        assert_eq!(checker.infer(&bool_lit(true)).unwrap(), Type::Bool);
        assert_eq!(checker.infer(&string_lit("hello")).unwrap(), Type::String);
    }

    #[test]
    fn test_infer_arithmetic() {
        let mut checker = TypeChecker::new();

        let expr = Expr::Binary {
            op: BinaryOp::Add,
            left: Box::new(int_lit(1)),
            right: Box::new(int_lit(2)),
        };
        assert!(checker.infer(&expr).unwrap().is_integer());
    }

    #[test]
    fn test_infer_comparison() {
        let mut checker = TypeChecker::new();

        let expr = Expr::Binary {
            op: BinaryOp::Lt,
            left: Box::new(int_lit(1)),
            right: Box::new(int_lit(2)),
        };
        assert_eq!(checker.infer(&expr).unwrap(), Type::Bool);
    }

    #[test]
    fn test_infer_lambda() {
        let mut checker = TypeChecker::new();

        let lambda = Expr::Lambda {
            params: vec![("x".to_string(), Some(TypeExpr::Named("Int32".to_string())))],
            body: Box::new(Expr::Identifier("x".to_string())),
            return_type: None,
        };

        let ty = checker.infer(&lambda).unwrap();
        match ty {
            Type::Function { params, .. } => {
                assert_eq!(params.len(), 1);
                assert_eq!(params[0], Type::Int32);
            }
            _ => panic!("Expected function type"),
        }
    }

    #[test]
    fn test_infer_if() {
        let mut checker = TypeChecker::new();

        let if_expr = Expr::If {
            condition: Box::new(bool_lit(true)),
            then_branch: Box::new(int_lit(1)),
            else_branch: Some(Box::new(int_lit(2))),
        };

        let ty = checker.infer(&if_expr).unwrap();
        assert!(ty.is_integer());
    }

    #[test]
    fn test_type_mismatch_error() {
        let mut checker = TypeChecker::new();

        let if_expr = Expr::If {
            condition: Box::new(int_lit(42)), // Should be Bool!
            then_branch: Box::new(int_lit(1)),
            else_branch: None,
        };

        let _ = checker.infer(&if_expr);
        assert!(!checker.is_ok());
    }

    #[test]
    fn test_variable_binding() {
        let mut checker = TypeChecker::new();
        checker.env.bind("x", Type::Int32);

        let expr = Expr::Identifier("x".to_string());
        assert_eq!(checker.infer(&expr).unwrap(), Type::Int32);
    }

    #[test]
    fn test_undefined_variable() {
        let mut checker = TypeChecker::new();

        let expr = Expr::Identifier("undefined".to_string());
        assert!(checker.infer(&expr).is_err());
    }

    #[test]
    fn test_type_from_type_expr() {
        let type_expr = TypeExpr::Function {
            params: vec![TypeExpr::Named("Int32".to_string())],
            return_type: Box::new(TypeExpr::Named("Bool".to_string())),
            effectful: false,
        };

        let ty = Type::from_type_expr(&type_expr);
        match ty {
            Type::Function {
                params,
                return_type,
                ..
            } => {
                assert_eq!(params.len(), 1);
                assert_eq!(params[0], Type::Int32);
                assert_eq!(*return_type, Type::Bool);
            }
            _ => panic!("Expected function type"),
        }
    }

    #[test]
    fn test_quote_preserves_inner_type() {
        let mut checker = TypeChecker::new();

        // Quote of Int64 should return Quoted<Int64>
        let expr = Expr::Quote(Box::new(int_lit(42)));
        let ty = checker.infer(&expr).unwrap();

        match ty {
            Type::Generic { name, args } => {
                assert_eq!(name, "Quoted");
                assert_eq!(args.len(), 1);
                assert_eq!(args[0], Type::Int64);
            }
            _ => panic!("Expected Quoted<Int64>, found {}", ty),
        }
    }

    #[test]
    fn test_quote_bool() {
        let mut checker = TypeChecker::new();

        // Quote of Bool should return Quoted<Bool>
        let expr = Expr::Quote(Box::new(bool_lit(true)));
        let ty = checker.infer(&expr).unwrap();

        match ty {
            Type::Generic { name, args } => {
                assert_eq!(name, "Quoted");
                assert_eq!(args.len(), 1);
                assert_eq!(args[0], Type::Bool);
            }
            _ => panic!("Expected Quoted<Bool>, found {}", ty),
        }
    }

    #[test]
    fn test_eval_unwraps_quoted_type() {
        let mut checker = TypeChecker::new();

        // Eval of Quoted<Int64> should return Int64
        let quoted_expr = Expr::Quote(Box::new(int_lit(42)));
        let eval_expr = Expr::Eval(Box::new(quoted_expr));
        let ty = checker.infer(&eval_expr).unwrap();

        assert_eq!(ty, Type::Int64);
    }

    #[test]
    fn test_eval_of_non_quoted_type_errors() {
        let mut checker = TypeChecker::new();

        // Eval of Int64 (non-quoted) should produce error
        let eval_expr = Expr::Eval(Box::new(int_lit(42)));
        let ty = checker.infer(&eval_expr).unwrap();

        assert_eq!(ty, Type::Error);
        assert!(!checker.is_ok());
        assert!(!checker.errors().is_empty());
        assert!(checker.errors()[0]
            .message
            .contains("cannot eval non-quoted type"));
    }

    #[test]
    fn test_unary_quote_preserves_type() {
        let mut checker = TypeChecker::new();

        // Unary quote operator should also preserve type
        let expr = Expr::Unary {
            op: UnaryOp::Quote,
            operand: Box::new(string_lit("hello")),
        };
        let ty = checker.infer(&expr).unwrap();

        match ty {
            Type::Generic { name, args } => {
                assert_eq!(name, "Quoted");
                assert_eq!(args.len(), 1);
                assert_eq!(args[0], Type::String);
            }
            _ => panic!("Expected Quoted<String>, found {}", ty),
        }
    }

    #[test]
    fn test_quasiquote_preserves_type() {
        let mut checker = TypeChecker::new();

        // QuasiQuote should work like Quote
        let expr = Expr::QuasiQuote(Box::new(float_lit(1.5)));
        let ty = checker.infer(&expr).unwrap();

        match ty {
            Type::Generic { name, args } => {
                assert_eq!(name, "Quoted");
                assert_eq!(args.len(), 1);
                assert_eq!(args[0], Type::Float64);
            }
            _ => panic!("Expected Quoted<Float64>, found {}", ty),
        }
    }

    #[test]
    fn test_unquote_evaluates_inner_expr() {
        let mut checker = TypeChecker::new();

        // Unquote should return the type of the inner expression
        let expr = Expr::Unquote(Box::new(int_lit(42)));
        let ty = checker.infer(&expr).unwrap();

        assert_eq!(ty, Type::Int64);
    }

    #[test]
    fn test_nested_quote_eval() {
        let mut checker = TypeChecker::new();

        // Quote(Eval(Quote(42))) should be Quoted<Int64>
        let inner_quote = Expr::Quote(Box::new(int_lit(42)));
        let eval_expr = Expr::Eval(Box::new(inner_quote));
        let outer_quote = Expr::Quote(Box::new(eval_expr));
        let ty = checker.infer(&outer_quote).unwrap();

        match ty {
            Type::Generic { name, args } => {
                assert_eq!(name, "Quoted");
                assert_eq!(args.len(), 1);
                assert_eq!(args[0], Type::Int64);
            }
            _ => panic!("Expected Quoted<Int64>, found {}", ty),
        }
    }

    #[test]
    fn test_effect_context_default() {
        let checker = TypeChecker::new();
        assert_eq!(checker.current_effect_context(), EffectContext::Pure);
        assert!(!checker.in_sex_context());
    }

    #[test]
    fn test_effect_context_enter_exit() {
        let mut checker = TypeChecker::new();

        // Initially pure
        assert!(!checker.in_sex_context());

        // Enter sex context
        checker.enter_sex_context();
        assert!(checker.in_sex_context());
        assert_eq!(checker.current_effect_context(), EffectContext::Sex);

        // Exit sex context
        checker.exit_sex_context();
        assert!(!checker.in_sex_context());
        assert_eq!(checker.current_effect_context(), EffectContext::Pure);
    }

    #[test]
    fn test_nested_effect_contexts() {
        let mut checker = TypeChecker::new();

        // Pure -> Sex -> Sex -> Pure (stack)
        checker.enter_sex_context();
        assert!(checker.in_sex_context());

        checker.enter_sex_context();
        assert!(checker.in_sex_context());

        checker.exit_sex_context();
        assert!(checker.in_sex_context());

        checker.exit_sex_context();
        assert!(!checker.in_sex_context());
    }

    #[test]
    fn test_sex_block_inference() {
        let mut checker = TypeChecker::new();

        // Create a sex block with an integer literal
        let sex_block = Expr::SexBlock(Block {
            statements: vec![],
            final_expr: Some(Box::new(int_lit(42))),
            span: Span::default(),
        });

        let ty = checker.infer(&sex_block).unwrap();
        assert_eq!(ty, Type::Int64);

        // Should be back in pure context after inference
        assert!(!checker.in_sex_context());
    }

    /// Rust's rules: `&` is bitwise and on two integers of one type and a
    /// non-short-circuit and on two bools; `&&` is logical and on truth
    /// values only.
    #[test]
    fn bitwise_and_and_logical_and_are_different_operators() {
        let bin = |op, l, r| Expr::Binary {
            left: Box::new(l),
            op,
            right: Box::new(r),
        };
        let mut checker = TypeChecker::new();
        let ty = checker
            .infer(&bin(BinaryOp::BitAnd, int_lit(6), int_lit(3)))
            .unwrap();
        assert_eq!(ty, Type::Int64);
        assert!(checker.is_ok(), "{:?}", checker.errors());

        let mut checker = TypeChecker::new();
        let ty = checker
            .infer(&bin(BinaryOp::BitAnd, bool_lit(true), bool_lit(false)))
            .unwrap();
        assert_eq!(ty, Type::Bool, "& on bools is a bool, as in Rust");
        assert!(checker.is_ok(), "{:?}", checker.errors());

        for (op, l, r, why) in [
            (BinaryOp::And, int_lit(6), int_lit(3), "&& on integers"),
            (
                BinaryOp::BitAnd,
                string_lit("a"),
                string_lit("b"),
                "& on text",
            ),
            (BinaryOp::BitAnd, int_lit(6), bool_lit(true), "& mixed"),
            (BinaryOp::Or, int_lit(6), int_lit(3), "|| on integers"),
        ] {
            let mut checker = TypeChecker::new();
            let _ = checker.infer(&bin(op, l, r));
            assert!(!checker.is_ok(), "{why} must be a type error");
        }
    }
}
