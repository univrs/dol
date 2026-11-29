//! # HIR → WASM function-body emitter
//!
//! Lowers the body of a [`HirFunctionDecl`] to a WASM function. It covers
//! literals, variables, unary/binary operators, `if`, blocks, `loop`/`while`
//! (with `break`/`continue`), `return`, local bindings/assignment, direct
//! calls, and lambdas/closures.
//!
//! [`WasmCompiler::compile_file`](super::WasmCompiler::compile_file) routes
//! free functions (no gene context) through here. Anything outside the
//! subset — strings, match, `for`, fields, methods, globals, host imports,
//! collections — makes [`ModuleCtx::emit_function`] return an error and the
//! caller falls back to the AST emitter for that function.
//!
//! Unlike the AST emitter, types are tracked per value rather than guessed,
//! `let` bindings are block-scoped (shadowing gets a fresh local), unused
//! values of expression statements are dropped, and a value-returning body
//! that can fall off its end is terminated with `unreachable`.
//!
//! ## Closures
//!
//! A closure value is a single `i64`: the low 32 bits are its slot in the
//! module's `funcref` table, the high 32 bits are a pointer to its captured
//! environment (0 when nothing is captured). Every lambda is lifted to a
//! top-level function whose first parameter is that `i32` environment pointer;
//! a call through a closure value unpacks both halves and uses
//! `call_indirect`.
//!
//! Captures are by value: creating a capturing closure allocates an
//! environment record (8 bytes per captured value, via the module's bump
//! allocator, which forces linear memory) and copies the captured locals into
//! it. To keep by-value capture indistinguishable from by-reference capture, a
//! captured variable may not be assigned after it is captured — neither inside
//! the lambda nor later in the enclosing function.

use super::WasmError;
use crate::hir::{
    HirBinaryOp, HirBlockExpr, HirExpr, HirFunctionDecl, HirLambdaExpr, HirLiteral, HirPat,
    HirStmt, HirType, HirUnaryOp, Symbol, SymbolTable,
};
use std::collections::{HashMap, HashSet};
use wasm_encoder::{BlockType, Function, Instruction, MemArg, ValType};

/// Static type of a runtime value produced by HIR-emitted code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Val {
    /// A plain WASM scalar
    Wasm(ValType),
    /// A closure with the interned signature at this index of
    /// [`ModuleCtx`]'s signature table (a packed `i64` at runtime)
    Closure(u32),
}

impl Val {
    /// The WASM type that carries this value.
    fn wasm(self) -> ValType {
        match self {
            Val::Wasm(ty) => ty,
            Val::Closure(_) => ValType::I64,
        }
    }
}

/// Signature of a closure: parameter and result types.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ClosureSig {
    params: Vec<Val>,
    result: Option<Val>,
}

/// Signature of a callable local function.
#[derive(Debug, Clone)]
pub(crate) struct FuncSig {
    /// WASM function index
    pub index: u32,
    /// Parameter types
    pub params: Vec<Val>,
    /// Result type (`None` for void)
    pub result: Option<Val>,
}

/// Static type of an emitted expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ty {
    /// Leaves one value of this type on the stack
    Value(Val),
    /// Leaves nothing on the stack
    Unit,
    /// Never completes normally (`return`/`break`/`continue`)
    Never,
}

type Code = Vec<Instruction<'static>>;

fn unsupported<T>(what: impl Into<String>) -> Result<T, WasmError> {
    Err(WasmError::new(format!(
        "HIR emitter: unsupported {}",
        what.into()
    )))
}

/// Module-wide state shared by every HIR-emitted function: the closure
/// signature table and the lambdas lifted to top-level functions.
#[derive(Default)]
pub(crate) struct ModuleCtx {
    /// Interned closure signatures; signature `i` uses WASM type `type_base + i`
    sigs: Vec<ClosureSig>,
    /// Lifted lambdas by table slot: (signature index, body)
    lifted: Vec<Option<(u32, Function)>>,
    /// Index of the first closure type in the module's type section
    type_base: u32,
    /// Function index of the bump allocator, if the module has memory
    alloc: Option<u32>,
    /// Set when a capturing closure was rejected for lack of memory
    wants_memory: bool,
}

impl ModuleCtx {
    /// Create a context whose closure types start at `type_base` and whose
    /// allocator (if any) is function `alloc`.
    pub fn new(type_base: u32, alloc: Option<u32>) -> Self {
        Self {
            type_base,
            alloc,
            ..Self::default()
        }
    }

    /// Whether a capturing closure needed an allocator this module lacks.
    /// Re-run with memory enabled to route those functions through HIR.
    pub fn wants_memory(&self) -> bool {
        self.wants_memory
    }

    /// WASM types of the closure signatures, to append to the type section
    /// in order: `(env: i32, params...) -> result`.
    pub fn closure_types(&self) -> Vec<(Vec<ValType>, Vec<ValType>)> {
        self.sigs
            .iter()
            .map(|sig| {
                let mut params = vec![ValType::I32];
                params.extend(sig.params.iter().map(|p| p.wasm()));
                (params, sig.result.map(Val::wasm).into_iter().collect())
            })
            .collect()
    }

    /// Lifted lambdas in table-slot order: (WASM type index, body).
    pub fn into_lifted(self) -> Vec<(u32, Function)> {
        let base = self.type_base;
        self.lifted
            .into_iter()
            .map(|entry| {
                let (sig, function) = entry.expect("lifted lambdas are completed or rolled back");
                (base + sig, function)
            })
            .collect()
    }

    fn intern(&mut self, sig: ClosureSig) -> u32 {
        if let Some(i) = self.sigs.iter().position(|s| *s == sig) {
            return i as u32;
        }
        self.sigs.push(sig);
        (self.sigs.len() - 1) as u32
    }

    /// Map a HIR parameter/return type to its value type.
    ///
    /// Mirrors `WasmCompiler::dol_type_to_wasm` for the types this emitter
    /// supports; `None` means unit (`()`).
    fn val_type(&mut self, ty: &HirType, symbols: &SymbolTable) -> Result<Option<Val>, WasmError> {
        match ty {
            HirType::Tuple(items) if items.is_empty() => Ok(None),
            HirType::Named(named) if named.args.is_empty() => {
                let name = symbols.resolve(named.name).unwrap_or_default();
                let ty = match name.to_lowercase().as_str() {
                    "i32" | "i64" | "int" | "int32" | "int64" | "u64" | "uint64" => ValType::I64,
                    "f32" | "f64" | "float" | "float32" | "float64" => ValType::F64,
                    "bool" | "boolean" => ValType::I32,
                    other => return unsupported(format!("type `{}`", other)),
                };
                Ok(Some(Val::Wasm(ty)))
            }
            HirType::Function(func) => {
                let mut params = Vec::new();
                for param in &func.params {
                    match self.val_type(param, symbols)? {
                        Some(v) => params.push(v),
                        None => return unsupported("unit-typed closure parameter"),
                    }
                }
                let result = self.val_type(&func.ret, symbols)?;
                Ok(Some(Val::Closure(
                    self.intern(ClosureSig { params, result }),
                )))
            }
            other => unsupported(format!("type {:?}", other)),
        }
    }

    /// Signature of `func` as WASM function `index`.
    pub fn signature(
        &mut self,
        func: &HirFunctionDecl,
        symbols: &SymbolTable,
        index: u32,
    ) -> Result<FuncSig, WasmError> {
        let mut params = Vec::new();
        for param in &func.params {
            match self.val_type(&param.ty, symbols)? {
                Some(v) => params.push(v),
                None => return unsupported("unit-typed parameter"),
            }
        }
        Ok(FuncSig {
            index,
            params,
            result: self.val_type(&func.return_type, symbols)?,
        })
    }

    /// Emit a WASM function for `func`.
    ///
    /// * `sigs` — local functions callable by name (index + signature)
    /// * `globals` — names of module globals; referencing one is unsupported
    ///   (the AST emitter resolves globals before locals)
    ///
    /// On error, lambdas lifted while emitting `func` are discarded.
    pub fn emit_function(
        &mut self,
        func: &HirFunctionDecl,
        symbols: &SymbolTable,
        sigs: &HashMap<String, FuncSig>,
        globals: &HashSet<String>,
    ) -> Result<Function, WasmError> {
        let lifted = self.lifted.len();
        let result = self.emit_function_inner(func, symbols, sigs, globals);
        if result.is_err() {
            self.lifted.truncate(lifted);
        }
        result
    }

    fn emit_function_inner(
        &mut self,
        func: &HirFunctionDecl,
        symbols: &SymbolTable,
        sigs: &HashMap<String, FuncSig>,
        globals: &HashSet<String>,
    ) -> Result<Function, WasmError> {
        let body = match &func.body {
            Some(HirExpr::Block(block)) => block,
            Some(_) => return unsupported("non-block function body"),
            None => return unsupported("function without a body"),
        };
        let result = self.val_type(&func.return_type, symbols)?;

        let mut emitter = Emitter::new(self, symbols, sigs, globals, func.params.len() as u32);
        emitter.result = result;
        for (i, param) in func.params.iter().enumerate() {
            let HirPat::Var(sym) = param.pat else {
                return unsupported("non-variable parameter pattern");
            };
            let Some(ty) = emitter.ctx.val_type(&param.ty, symbols)? else {
                return unsupported("unit-typed parameter");
            };
            emitter.check_not_global(sym)?;
            emitter.scopes[0].insert(sym, (i as u32, ty));
        }

        let mut code = Code::new();
        emitter.emit_body(body, &mut code)?;
        code.push(Instruction::End);
        Ok(emitter.finish(&code))
    }
}

/// Break/continue targets of an enclosing loop, as absolute label depths.
#[derive(Debug, Clone, Copy)]
struct LoopLabels {
    break_depth: u32,
    continue_depth: u32,
}

struct Emitter<'a> {
    ctx: &'a mut ModuleCtx,
    symbols: &'a SymbolTable,
    sigs: &'a HashMap<String, FuncSig>,
    globals: &'a HashSet<String>,
    /// Declared return type of the function
    result: Option<Val>,
    /// The result type is not declared (unannotated lambda): take it from
    /// the body's tail expression
    infer_result: bool,
    param_count: u32,
    /// Types of non-parameter locals, in index order
    local_types: Vec<ValType>,
    /// Lexical scopes: symbol → (local index, type)
    scopes: Vec<HashMap<Symbol, (u32, Val)>>,
    /// Locals that may not be assigned (captured by a closure)
    readonly: HashSet<u32>,
    /// Number of currently open WASM labels (block/loop/if)
    depth: u32,
    /// Enclosing loops, innermost last
    loops: Vec<LoopLabels>,
}

impl<'a> Emitter<'a> {
    fn new(
        ctx: &'a mut ModuleCtx,
        symbols: &'a SymbolTable,
        sigs: &'a HashMap<String, FuncSig>,
        globals: &'a HashSet<String>,
        param_count: u32,
    ) -> Self {
        Emitter {
            ctx,
            symbols,
            sigs,
            globals,
            result: None,
            infer_result: false,
            param_count,
            local_types: Vec::new(),
            scopes: vec![HashMap::new()],
            readonly: HashSet::new(),
            depth: 0,
            loops: Vec::new(),
        }
    }

    /// Build the WASM function from the emitted body (which ends with `End`).
    fn finish(&self, code: &Code) -> Function {
        let mut grouped: Vec<(u32, ValType)> = Vec::new();
        for ty in &self.local_types {
            match grouped.last_mut() {
                Some((count, last)) if last == ty => *count += 1,
                _ => grouped.push((1, *ty)),
            }
        }
        let mut function = Function::new(grouped);
        for instruction in code {
            function.instruction(instruction);
        }
        function
    }

    fn name(&self, sym: Symbol) -> &str {
        self.symbols.resolve(sym).unwrap_or_default()
    }

    fn check_not_global(&self, sym: Symbol) -> Result<(), WasmError> {
        if self.globals.contains(self.name(sym)) {
            return unsupported(format!("reference to global `{}`", self.name(sym)));
        }
        Ok(())
    }

    fn find_local(&self, sym: Symbol) -> Option<(u32, Val)> {
        self.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(&sym).copied())
    }

    fn lookup(&self, sym: Symbol) -> Result<(u32, Val), WasmError> {
        self.check_not_global(sym)?;
        self.find_local(sym)
            .map_or_else(|| unsupported(format!("variable `{}`", self.name(sym))), Ok)
    }

    /// Allocate an anonymous local.
    fn temp(&mut self, ty: ValType) -> u32 {
        self.local_types.push(ty);
        self.param_count + self.local_types.len() as u32 - 1
    }

    fn declare(&mut self, sym: Symbol, ty: Val) -> Result<u32, WasmError> {
        self.check_not_global(sym)?;
        let index = self.temp(ty.wasm());
        self.scopes
            .last_mut()
            .expect("scope stack is never empty")
            .insert(sym, (index, ty));
        Ok(index)
    }

    /// Emit the top-level function (or lambda) body.
    ///
    /// Like the AST emitter, a trailing expression statement of a
    /// value-returning function is its result.
    fn emit_body(&mut self, body: &HirBlockExpr, code: &mut Code) -> Result<(), WasmError> {
        let returns_value = self.result.is_some() || self.infer_result;
        let tail = match (returns_value, body.expr.as_ref(), body.stmts.last()) {
            (_, Some(expr), _) => Some(expr),
            (true, None, Some(HirStmt::Expr(expr))) => Some(expr),
            _ => None,
        };
        let stmts = if tail.is_some() && body.expr.is_none() {
            &body.stmts[..body.stmts.len() - 1]
        } else {
            &body.stmts[..]
        };

        let mut diverged = false;
        for stmt in stmts {
            diverged |= self.emit_stmt(stmt, code)? == Ty::Never;
        }

        let tail_ty = match tail {
            Some(expr) => self.emit_expr(expr, code)?,
            None => Ty::Unit,
        };
        if self.infer_result {
            self.infer_result = false;
            self.result = match tail_ty {
                Ty::Value(v) => Some(v),
                Ty::Unit if !diverged => None,
                _ => return unsupported("lambda whose result type cannot be inferred"),
            };
            return Ok(());
        }
        match (self.result, tail_ty) {
            (_, Ty::Never) => {}
            (Some(want), Ty::Value(got)) if want == got => {}
            (Some(_), Ty::Value(got)) => {
                return unsupported(format!("result type mismatch ({:?})", got))
            }
            (None, Ty::Value(_)) => code.push(Instruction::Drop),
            (Some(_), Ty::Unit) if !diverged => code.push(Instruction::Unreachable),
            _ => {}
        }
        Ok(())
    }

    /// Emit a statement; returns `Never` if it unconditionally diverges.
    fn emit_stmt(&mut self, stmt: &HirStmt, code: &mut Code) -> Result<Ty, WasmError> {
        match stmt {
            HirStmt::Val(val) => self.emit_binding(&val.pat, &val.init, code),
            HirStmt::Var(var) => self.emit_binding(&var.pat, &var.init, code),
            HirStmt::Assign(assign) => {
                let HirExpr::Var(sym) = assign.lhs else {
                    return unsupported("assignment to a non-variable place");
                };
                let (index, ty) = self.lookup(sym)?;
                if self.readonly.contains(&index) {
                    return unsupported(format!(
                        "assignment to `{}`, which a closure captured",
                        self.name(sym)
                    ));
                }
                match self.emit_expr(&assign.rhs, code)? {
                    Ty::Value(got) if got == ty => {}
                    Ty::Never => return Ok(Ty::Never),
                    _ => return unsupported("assignment type mismatch"),
                }
                code.push(Instruction::LocalSet(index));
                Ok(Ty::Unit)
            }
            HirStmt::Expr(expr) => match self.emit_expr(expr, code)? {
                Ty::Value(_) => {
                    code.push(Instruction::Drop);
                    Ok(Ty::Unit)
                }
                ty => Ok(ty),
            },
            HirStmt::Return(value) => {
                if self.infer_result {
                    return unsupported("`return` in a lambda without a declared result type");
                }
                let ty = match value {
                    Some(expr) => self.emit_expr(expr, code)?,
                    None => Ty::Unit,
                };
                match (self.result, ty) {
                    (_, Ty::Never) | (None, Ty::Unit) => {}
                    (Some(want), Ty::Value(got)) if want == got => {}
                    _ => return unsupported("return type mismatch"),
                }
                code.push(Instruction::Return);
                Ok(Ty::Never)
            }
            HirStmt::Break(None) => {
                let Some(labels) = self.loops.last().copied() else {
                    return unsupported("`break` outside a loop");
                };
                code.push(Instruction::Br(self.depth - labels.break_depth));
                Ok(Ty::Never)
            }
            HirStmt::Break(Some(_)) => unsupported("`break` with a value"),
            HirStmt::Continue => {
                let Some(labels) = self.loops.last().copied() else {
                    return unsupported("`continue` outside a loop");
                };
                code.push(Instruction::Br(self.depth - labels.continue_depth));
                Ok(Ty::Never)
            }
        }
    }

    fn emit_binding(
        &mut self,
        pat: &HirPat,
        init: &HirExpr,
        code: &mut Code,
    ) -> Result<Ty, WasmError> {
        let HirPat::Var(sym) = *pat else {
            return unsupported("destructuring binding");
        };
        let ty = match self.emit_expr(init, code)? {
            Ty::Value(ty) => ty,
            Ty::Never => return Ok(Ty::Never),
            Ty::Unit => return unsupported("unit-valued binding"),
        };
        // Declare after the initializer so it sees any shadowed binding.
        let index = self.declare(sym, ty)?;
        code.push(Instruction::LocalSet(index));
        Ok(Ty::Unit)
    }

    fn emit_expr(&mut self, expr: &HirExpr, code: &mut Code) -> Result<Ty, WasmError> {
        match expr {
            HirExpr::Literal(lit) => Ok(match lit {
                HirLiteral::Int(v) => {
                    code.push(Instruction::I64Const(*v));
                    Ty::Value(Val::Wasm(ValType::I64))
                }
                HirLiteral::Float(v) => {
                    code.push(Instruction::F64Const(*v));
                    Ty::Value(Val::Wasm(ValType::F64))
                }
                HirLiteral::Bool(b) => {
                    code.push(Instruction::I32Const(i32::from(*b)));
                    Ty::Value(Val::Wasm(ValType::I32))
                }
                HirLiteral::Unit => Ty::Unit,
                HirLiteral::String(_) => return unsupported("string literal"),
            }),
            HirExpr::Var(sym) => {
                let (index, ty) = self.lookup(*sym)?;
                code.push(Instruction::LocalGet(index));
                Ok(Ty::Value(ty))
            }
            HirExpr::Unary(unary) => {
                let operand = match unary.op {
                    // `0 - x` for integers, as the AST emitter does
                    HirUnaryOp::Neg => {
                        let mut inner = Code::new();
                        let ty = self.emit_scalar(&unary.operand, &mut inner)?;
                        match ty {
                            ValType::I64 => {
                                code.push(Instruction::I64Const(0));
                                code.extend(inner);
                                code.push(Instruction::I64Sub);
                            }
                            ValType::F64 => {
                                code.extend(inner);
                                code.push(Instruction::F64Neg);
                            }
                            _ => return unsupported("negation of a boolean"),
                        }
                        return Ok(Ty::Value(Val::Wasm(ty)));
                    }
                    HirUnaryOp::Not => self.emit_scalar(&unary.operand, code)?,
                };
                match operand {
                    ValType::I32 => code.push(Instruction::I32Eqz),
                    ValType::I64 => code.push(Instruction::I64Eqz),
                    _ => return unsupported("`!` on a float"),
                }
                Ok(Ty::Value(Val::Wasm(ValType::I32)))
            }
            HirExpr::Binary(binary) => {
                let left = self.emit_scalar(&binary.left, code)?;
                let right = self.emit_scalar(&binary.right, code)?;
                if left != right {
                    return unsupported(format!("mixed operand types {:?}/{:?}", left, right));
                }
                binary_op(binary.op, left, code)
            }
            HirExpr::Call(call) => match call.func {
                HirExpr::Var(sym) if self.find_local(sym).is_none() => {
                    self.emit_direct_call(sym, &call.args, code)
                }
                _ => self.emit_indirect_call(&call.func, &call.args, code),
            },
            HirExpr::Block(block) => {
                self.scopes.push(HashMap::new());
                let result = self.emit_block(block, code);
                self.scopes.pop();
                result
            }
            HirExpr::If(if_expr) => {
                if self.emit_scalar(&if_expr.cond, code)? != ValType::I32 {
                    return unsupported("non-boolean `if` condition");
                }
                self.depth += 1;
                let mut then_code = Code::new();
                let then_ty = self.emit_expr(&if_expr.then_branch, &mut then_code);
                let mut else_code = Code::new();
                let else_ty = match &if_expr.else_branch {
                    Some(else_branch) => self.emit_expr(else_branch, &mut else_code),
                    None => Ok(Ty::Unit),
                };
                self.depth -= 1;
                let (then_ty, else_ty) = (then_ty?, else_ty?);

                let (block_type, ty) = match (then_ty, else_ty) {
                    (Ty::Value(a), Ty::Value(b)) if a == b && if_expr.else_branch.is_some() => {
                        (BlockType::Result(a.wasm()), Ty::Value(a))
                    }
                    (Ty::Value(a), Ty::Never) if if_expr.else_branch.is_some() => {
                        (BlockType::Result(a.wasm()), Ty::Value(a))
                    }
                    (Ty::Never, Ty::Value(b)) => (BlockType::Result(b.wasm()), Ty::Value(b)),
                    (Ty::Never, Ty::Never) if if_expr.else_branch.is_some() => {
                        (BlockType::Empty, Ty::Never)
                    }
                    _ => {
                        // Statement-position `if`: discard any branch value.
                        if matches!(then_ty, Ty::Value(_)) {
                            then_code.push(Instruction::Drop);
                        }
                        if matches!(else_ty, Ty::Value(_)) {
                            else_code.push(Instruction::Drop);
                        }
                        (BlockType::Empty, Ty::Unit)
                    }
                };
                code.push(Instruction::If(block_type));
                code.extend(then_code);
                if if_expr.else_branch.is_some() {
                    code.push(Instruction::Else);
                    code.extend(else_code);
                }
                code.push(Instruction::End);
                Ok(ty)
            }
            HirExpr::Loop(loop_expr) => {
                self.emit_loop(None, &loop_expr.body, code)?;
                Ok(Ty::Unit)
            }
            HirExpr::While(while_expr) => {
                self.emit_loop(Some(&while_expr.cond), &while_expr.body, code)?;
                Ok(Ty::Unit)
            }
            HirExpr::Lambda(lambda) => self.emit_lambda(lambda, code),
            HirExpr::MethodCall(_) => unsupported("method call"),
            HirExpr::Field(_) => unsupported("field access"),
            HirExpr::Index(_) => unsupported("index expression"),
            HirExpr::Match(_) => unsupported("match expression"),
            HirExpr::For(_) => unsupported("`for` loop"),
            HirExpr::Tuple(_) => unsupported("tuple"),
            HirExpr::List(_) => unsupported("list"),
        }
    }

    /// Emit an expression that must leave exactly one value.
    fn emit_value(&mut self, expr: &HirExpr, code: &mut Code) -> Result<Val, WasmError> {
        match self.emit_expr(expr, code)? {
            Ty::Value(ty) => Ok(ty),
            _ => unsupported("value-less expression in value position"),
        }
    }

    /// Emit an expression that must leave one scalar (non-closure) value.
    fn emit_scalar(&mut self, expr: &HirExpr, code: &mut Code) -> Result<ValType, WasmError> {
        match self.emit_value(expr, code)? {
            Val::Wasm(ty) => Ok(ty),
            Val::Closure(_) => unsupported("closure used as an operand"),
        }
    }

    /// Emit `args`, checking them against `params`.
    fn emit_args(
        &mut self,
        args: &[HirExpr],
        params: &[Val],
        callee: &str,
        code: &mut Code,
    ) -> Result<(), WasmError> {
        if params.len() != args.len() {
            return unsupported(format!("arity mismatch calling `{}`", callee));
        }
        for (arg, want) in args.iter().zip(params) {
            if self.emit_value(arg, code)? != *want {
                return unsupported(format!("argument type mismatch calling `{}`", callee));
            }
        }
        Ok(())
    }

    /// Call a module function by name.
    fn emit_direct_call(
        &mut self,
        sym: Symbol,
        args: &[HirExpr],
        code: &mut Code,
    ) -> Result<Ty, WasmError> {
        let name = self.name(sym).to_string();
        let Some(sig) = self.sigs.get(&name).cloned() else {
            return unsupported(format!("call to `{}`", name));
        };
        self.emit_args(args, &sig.params, &name, code)?;
        code.push(Instruction::Call(sig.index));
        Ok(sig.result.map_or(Ty::Unit, Ty::Value))
    }

    /// Call through a closure value:
    /// `callee; local.tee c; env(c); args...; slot(c); call_indirect`.
    fn emit_indirect_call(
        &mut self,
        callee: &HirExpr,
        args: &[HirExpr],
        code: &mut Code,
    ) -> Result<Ty, WasmError> {
        let Val::Closure(sig_index) = self.emit_value(callee, code)? else {
            return unsupported("call of a non-function value");
        };
        let sig = self.ctx.sigs[sig_index as usize].clone();
        // A fresh temporary per call site: arguments may contain indirect calls.
        let closure = self.temp(ValType::I64);
        code.push(Instruction::LocalTee(closure));
        code.push(Instruction::I64Const(32));
        code.push(Instruction::I64ShrU);
        code.push(Instruction::I32WrapI64);
        self.emit_args(args, &sig.params, "closure", code)?;
        code.push(Instruction::LocalGet(closure));
        code.push(Instruction::I32WrapI64);
        code.push(Instruction::CallIndirect {
            ty: self.ctx.type_base + sig_index,
            table: 0,
        });
        Ok(sig.result.map_or(Ty::Unit, Ty::Value))
    }

    /// Lift `lambda` to a top-level function and leave its closure value.
    fn emit_lambda(&mut self, lambda: &HirLambdaExpr, code: &mut Code) -> Result<Ty, WasmError> {
        let mut params = Vec::new();
        for param in &lambda.params {
            let HirPat::Var(sym) = param.pat else {
                return unsupported("non-variable lambda parameter pattern");
            };
            if param.ty == HirType::Error {
                return unsupported("lambda parameter without a type annotation");
            }
            let Some(ty) = self.ctx.val_type(&param.ty, self.symbols)? else {
                return unsupported("unit-typed lambda parameter");
            };
            params.push((sym, ty));
        }
        let declared = match &lambda.return_type {
            Some(ty) => Some(self.ctx.val_type(ty, self.symbols)?),
            None => None,
        };

        // Captures: free variables of the body bound to locals here.
        let mut bound: Vec<Symbol> = params.iter().map(|(sym, _)| *sym).collect();
        let mut free = Vec::new();
        free_vars(&lambda.body, &mut bound, &mut free);
        let captures: Vec<(Symbol, u32, Val)> = free
            .into_iter()
            .filter_map(|sym| self.find_local(sym).map(|(index, ty)| (sym, index, ty)))
            .collect();
        let alloc = match (captures.is_empty(), self.ctx.alloc) {
            (true, _) => None,
            (false, Some(alloc)) => Some(alloc),
            (false, None) => {
                self.ctx.wants_memory = true;
                return unsupported("capturing closure in a module without memory");
            }
        };

        // Reserve the table slot before the body lifts any nested lambdas.
        let slot = self.ctx.lifted.len() as u32;
        self.ctx.lifted.push(None);

        let (symbols, sigs, globals) = (self.symbols, self.sigs, self.globals);
        let mut inner = Emitter::new(self.ctx, symbols, sigs, globals, 1 + params.len() as u32);
        inner.result = declared.flatten();
        inner.infer_result = declared.is_none();
        for (i, (sym, ty)) in params.iter().enumerate() {
            inner.check_not_global(*sym)?;
            inner.scopes[0].insert(*sym, (1 + i as u32, *ty));
        }
        let mut body_code = Code::new();
        // Prologue: copy captures out of the environment (local 0).
        for (k, (sym, _, ty)) in captures.iter().enumerate() {
            let index = inner.declare(*sym, *ty)?;
            inner.readonly.insert(index);
            body_code.push(Instruction::LocalGet(0));
            body_code.push(load(*ty, env_offset(k)));
            body_code.push(Instruction::LocalSet(index));
        }
        match &lambda.body {
            HirExpr::Block(block) => inner.emit_body(block, &mut body_code)?,
            expr => {
                let block = HirBlockExpr {
                    stmts: Vec::new(),
                    expr: Some(expr.clone()),
                };
                inner.emit_body(&block, &mut body_code)?
            }
        }
        body_code.push(Instruction::End);
        let function = inner.finish(&body_code);
        let sig = ClosureSig {
            params: params.iter().map(|(_, ty)| *ty).collect(),
            result: inner.result,
        };
        let sig_index = self.ctx.intern(sig);
        self.ctx.lifted[slot as usize] = Some((sig_index, function));

        match alloc {
            None => code.push(Instruction::I64Const(i64::from(slot))),
            Some(alloc) => {
                let env = self.temp(ValType::I32);
                code.push(Instruction::I32Const(8 * captures.len() as i32));
                code.push(Instruction::I32Const(8));
                code.push(Instruction::Call(alloc));
                code.push(Instruction::LocalTee(env));
                // The bump allocator returns 0 when out of memory.
                code.push(Instruction::I32Eqz);
                code.push(Instruction::If(BlockType::Empty));
                code.push(Instruction::Unreachable);
                code.push(Instruction::End);
                for (k, (_, index, ty)) in captures.iter().enumerate() {
                    code.push(Instruction::LocalGet(env));
                    code.push(Instruction::LocalGet(*index));
                    code.push(store(*ty, env_offset(k)));
                    // Captured by value: later assignments would be invisible.
                    self.readonly.insert(*index);
                }
                code.push(Instruction::LocalGet(env));
                code.push(Instruction::I64ExtendI32U);
                code.push(Instruction::I64Const(32));
                code.push(Instruction::I64Shl);
                code.push(Instruction::I64Const(i64::from(slot)));
                code.push(Instruction::I64Or);
            }
        }
        Ok(Ty::Value(Val::Closure(sig_index)))
    }

    fn emit_block(&mut self, block: &HirBlockExpr, code: &mut Code) -> Result<Ty, WasmError> {
        let mut diverged = false;
        for stmt in &block.stmts {
            diverged |= self.emit_stmt(stmt, code)? == Ty::Never;
        }
        let ty = match &block.expr {
            Some(expr) => self.emit_expr(expr, code)?,
            None => Ty::Unit,
        };
        Ok(if diverged && ty == Ty::Unit {
            Ty::Never
        } else {
            ty
        })
    }

    /// `block { loop { [cond; i32.eqz; br_if 1;] body; br 0 } }`
    fn emit_loop(
        &mut self,
        cond: Option<&HirExpr>,
        body: &HirExpr,
        code: &mut Code,
    ) -> Result<(), WasmError> {
        code.push(Instruction::Block(BlockType::Empty));
        code.push(Instruction::Loop(BlockType::Empty));
        self.depth += 2;
        self.loops.push(LoopLabels {
            break_depth: self.depth - 1,
            continue_depth: self.depth,
        });
        let result = self.emit_loop_body(cond, body, code);
        self.loops.pop();
        self.depth -= 2;
        result?;
        code.push(Instruction::Br(0));
        code.push(Instruction::End);
        code.push(Instruction::End);
        Ok(())
    }

    fn emit_loop_body(
        &mut self,
        cond: Option<&HirExpr>,
        body: &HirExpr,
        code: &mut Code,
    ) -> Result<(), WasmError> {
        if let Some(cond) = cond {
            if self.emit_scalar(cond, code)? != ValType::I32 {
                return unsupported("non-boolean `while` condition");
            }
            code.push(Instruction::I32Eqz);
            code.push(Instruction::BrIf(1));
        }
        if let Ty::Value(_) = self.emit_expr(body, code)? {
            code.push(Instruction::Drop);
        }
        Ok(())
    }
}

/// Byte offset of the `k`th captured value in a closure environment.
fn env_offset(k: usize) -> u64 {
    8 * k as u64
}

fn mem_arg(offset: u64, ty: ValType) -> MemArg {
    MemArg {
        offset,
        align: if ty == ValType::I32 { 2 } else { 3 },
        memory_index: 0,
    }
}

fn load(ty: Val, offset: u64) -> Instruction<'static> {
    let arg = mem_arg(offset, ty.wasm());
    match ty.wasm() {
        ValType::I32 => Instruction::I32Load(arg),
        ValType::F64 => Instruction::F64Load(arg),
        _ => Instruction::I64Load(arg),
    }
}

fn store(ty: Val, offset: u64) -> Instruction<'static> {
    let arg = mem_arg(offset, ty.wasm());
    match ty.wasm() {
        ValType::I32 => Instruction::I32Store(arg),
        ValType::F64 => Instruction::F64Store(arg),
        _ => Instruction::I64Store(arg),
    }
}

/// Collect the variables `expr` reads that are not bound within it (in first
/// occurrence order, deduplicated). `bound` holds the symbols in scope.
///
/// Conservative for constructs the emitter rejects anyway: it may report a
/// name that is actually shadowed, which only causes an unneeded capture.
fn free_vars(expr: &HirExpr, bound: &mut Vec<Symbol>, out: &mut Vec<Symbol>) {
    let mut walk = |e: &HirExpr, bound: &mut Vec<Symbol>| free_vars(e, bound, out);
    match expr {
        HirExpr::Literal(_) => {}
        HirExpr::Var(sym) => {
            if !bound.contains(sym) && !out.contains(sym) {
                out.push(*sym);
            }
        }
        HirExpr::Binary(b) => {
            walk(&b.left, bound);
            walk(&b.right, bound);
        }
        HirExpr::Unary(u) => walk(&u.operand, bound),
        HirExpr::Call(c) => {
            walk(&c.func, bound);
            c.args.iter().for_each(|a| walk(a, bound));
        }
        HirExpr::MethodCall(m) => {
            walk(&m.receiver, bound);
            m.args.iter().for_each(|a| walk(a, bound));
        }
        HirExpr::Field(f) => walk(&f.base, bound),
        HirExpr::Index(i) => {
            walk(&i.base, bound);
            walk(&i.index, bound);
        }
        HirExpr::Block(block) => {
            let mark = bound.len();
            for stmt in &block.stmts {
                match stmt {
                    HirStmt::Val(v) => {
                        walk(&v.init, bound);
                        pat_vars(&v.pat, bound);
                    }
                    HirStmt::Var(v) => {
                        walk(&v.init, bound);
                        pat_vars(&v.pat, bound);
                    }
                    HirStmt::Assign(a) => {
                        walk(&a.lhs, bound);
                        walk(&a.rhs, bound);
                    }
                    HirStmt::Expr(e) | HirStmt::Return(Some(e)) | HirStmt::Break(Some(e)) => {
                        walk(e, bound)
                    }
                    HirStmt::Return(None) | HirStmt::Break(None) | HirStmt::Continue => {}
                }
            }
            if let Some(e) = &block.expr {
                walk(e, bound);
            }
            bound.truncate(mark);
        }
        HirExpr::If(i) => {
            walk(&i.cond, bound);
            walk(&i.then_branch, bound);
            if let Some(e) = &i.else_branch {
                walk(e, bound);
            }
        }
        HirExpr::Match(m) => {
            walk(&m.scrutinee, bound);
            for arm in &m.arms {
                let mark = bound.len();
                pat_vars(&arm.pat, bound);
                if let Some(g) = &arm.guard {
                    walk(g, bound);
                }
                walk(&arm.body, bound);
                bound.truncate(mark);
            }
        }
        HirExpr::Lambda(l) => {
            let mark = bound.len();
            l.params.iter().for_each(|p| pat_vars(&p.pat, bound));
            walk(&l.body, bound);
            bound.truncate(mark);
        }
        HirExpr::Loop(l) => walk(&l.body, bound),
        HirExpr::While(w) => {
            walk(&w.cond, bound);
            walk(&w.body, bound);
        }
        HirExpr::For(f) => {
            walk(&f.iter, bound);
            let mark = bound.len();
            pat_vars(&f.pat, bound);
            walk(&f.body, bound);
            bound.truncate(mark);
        }
        HirExpr::Tuple(items) | HirExpr::List(items) => {
            items.iter().for_each(|e| walk(e, bound));
        }
    }
}

/// Push the variables bound by `pat`.
fn pat_vars(pat: &HirPat, bound: &mut Vec<Symbol>) {
    match pat {
        HirPat::Var(sym) => bound.push(*sym),
        HirPat::Constructor(c) => c.fields.iter().for_each(|p| pat_vars(p, bound)),
        HirPat::Tuple(ps) | HirPat::Or(ps) => ps.iter().for_each(|p| pat_vars(p, bound)),
        HirPat::Wildcard | HirPat::Literal(_) => {}
    }
}

/// Emit a binary operator over two operands of type `ty`.
fn binary_op(op: HirBinaryOp, ty: ValType, code: &mut Code) -> Result<Ty, WasmError> {
    use HirBinaryOp::*;
    use Instruction as I;
    let (instruction, result) = match (op, ty) {
        (Add, ValType::I64) => (I::I64Add, ty),
        (Sub, ValType::I64) => (I::I64Sub, ty),
        (Mul, ValType::I64) => (I::I64Mul, ty),
        (Div, ValType::I64) => (I::I64DivS, ty),
        (Mod, ValType::I64) => (I::I64RemS, ty),
        (Add, ValType::F64) => (I::F64Add, ty),
        (Sub, ValType::F64) => (I::F64Sub, ty),
        (Mul, ValType::F64) => (I::F64Mul, ty),
        (Div, ValType::F64) => (I::F64Div, ty),
        (Eq, ValType::I64) => (I::I64Eq, ValType::I32),
        (Ne, ValType::I64) => (I::I64Ne, ValType::I32),
        (Lt, ValType::I64) => (I::I64LtS, ValType::I32),
        (Le, ValType::I64) => (I::I64LeS, ValType::I32),
        (Gt, ValType::I64) => (I::I64GtS, ValType::I32),
        (Ge, ValType::I64) => (I::I64GeS, ValType::I32),
        (Eq, ValType::F64) => (I::F64Eq, ValType::I32),
        (Ne, ValType::F64) => (I::F64Ne, ValType::I32),
        (Lt, ValType::F64) => (I::F64Lt, ValType::I32),
        (Le, ValType::F64) => (I::F64Le, ValType::I32),
        (Gt, ValType::F64) => (I::F64Gt, ValType::I32),
        (Ge, ValType::F64) => (I::F64Ge, ValType::I32),
        (Eq, ValType::I32) => (I::I32Eq, ty),
        (Ne, ValType::I32) => (I::I32Ne, ty),
        // Operands are booleans (0/1), so bitwise and/or match the AST emitter.
        (And, ValType::I32) => (I::I32And, ty),
        (Or, ValType::I32) => (I::I32Or, ty),
        _ => return unsupported(format!("operator {:?} on {:?}", op, ty)),
    };
    code.push(instruction);
    Ok(Ty::Value(Val::Wasm(result)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lower::LoweringContext;

    fn lower(source: &str) -> (HirFunctionDecl, LoweringContext) {
        let file = crate::parse_dol_file(source).expect("parse");
        let mut ctx = LoweringContext::new();
        let crate::ast::Declaration::Function(func) = &file.declarations[0] else {
            panic!("expected a function");
        };
        (ctx.lower_function_decl(func), ctx)
    }

    fn emit_with(source: &str, module: &mut ModuleCtx) -> Result<Function, WasmError> {
        let (func, ctx) = lower(source);
        module.emit_function(&func, &ctx.symbols, &HashMap::new(), &HashSet::new())
    }

    fn emit(source: &str) -> Result<Function, WasmError> {
        emit_with(source, &mut ModuleCtx::default())
    }

    #[test]
    fn emits_loop_function() {
        let source = "fun f(n: i64) -> i64 {\n let i: i64 = 0\n while i < n {\n i = i + 1\n }\n return i\n}\n";
        assert!(emit(source).is_ok());
    }

    #[test]
    fn rejects_match() {
        let source = "fun f(x: i64) -> i64 {\n match x {\n 0 => 1,\n _ => 2,\n }\n}\n";
        let err = emit(source).expect_err("match is outside the skeleton");
        assert!(err.message.contains("match"), "{}", err.message);
    }

    #[test]
    fn rejects_unknown_call_and_string() {
        assert!(emit("fun f() -> i64 {\n return g()\n}\n").is_err());
        assert!(emit("fun f() -> string {\n return \"s\"\n}\n").is_err());
    }

    #[test]
    fn rejects_globals() {
        let (func, ctx) = lower("fun f(x: i64) -> i64 {\n return x\n}\n");
        let globals: HashSet<String> = ["x".to_string()].into();
        assert!(ModuleCtx::default()
            .emit_function(&func, &ctx.symbols, &HashMap::new(), &globals)
            .is_err());
    }

    #[test]
    fn rejects_break_outside_loop() {
        assert!(emit("fun f() {\n break\n}\n").is_err());
    }

    #[test]
    fn lifts_non_capturing_lambda() {
        let mut module = ModuleCtx::default();
        let source = "fun f(x: i64) -> i64 {\n let g = |y: i64| y + 1\n return g(x)\n}\n";
        assert!(emit_with(source, &mut module).is_ok());
        assert!(!module.wants_memory());
        assert_eq!(
            module.closure_types(),
            vec![(vec![ValType::I32, ValType::I64], vec![ValType::I64])]
        );
        assert_eq!(module.into_lifted().len(), 1);
    }

    /// Negative oracle: a capturing closure without an allocator is rejected,
    /// flags the need for memory, and leaves no half-lifted lambda behind.
    #[test]
    fn capture_without_memory_requests_memory_and_rolls_back() {
        let mut module = ModuleCtx::default();
        let source = "fun f(x: i64) -> i64 {\n let g = |y: i64| y + x\n return g(1)\n}\n";
        assert!(emit_with(source, &mut module).is_err());
        assert!(module.wants_memory());
        assert!(module.into_lifted().is_empty());

        let mut module = ModuleCtx::new(0, Some(0));
        assert!(emit_with(source, &mut module).is_ok());
        assert_eq!(module.into_lifted().len(), 1);
    }

    /// Negative oracle: captured variables are immutable after capture.
    #[test]
    fn rejects_assignment_to_captured_variable() {
        let after = "fun f(x: i64) -> i64 {\n let g = |y: i64| y + x\n x = 2\n return g(1)\n}\n";
        let err = emit_with(after, &mut ModuleCtx::new(0, Some(0))).expect_err("assign");
        assert!(err.message.contains("captured"), "{}", err.message);
    }

    #[test]
    fn rejects_untyped_lambda_parameter_and_non_function_call() {
        assert!(emit("fun f() -> i64 {\n let g = |y| y\n return g(1)\n}\n").is_err());
        assert!(emit("fun f(x: i64) -> i64 {\n return x(1)\n}\n").is_err());
    }
}
