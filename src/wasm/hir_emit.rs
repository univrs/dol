//! # HIR → WASM function-body emitter (skeleton)
//!
//! Lowers the body of a [`HirFunctionDecl`] to a WASM function. This is the
//! first piece of moving WASM emission off the AST: it covers literals,
//! variables, unary/binary operators, `if`, blocks, `loop`/`while` (with
//! `break`/`continue`), `return`, local bindings/assignment and direct calls.
//!
//! [`WasmCompiler::compile_file`](super::WasmCompiler::compile_file) routes
//! free functions (no gene context) through here. Anything outside the
//! subset — strings, match, `for`, fields, methods, globals, host imports,
//! collections, lambdas — makes [`emit_function`] return an error and the
//! caller falls back to the AST emitter for that function.
//!
//! Unlike the AST emitter, types are tracked per value rather than guessed,
//! `let` bindings are block-scoped (shadowing gets a fresh local), unused
//! values of expression statements are dropped, and a value-returning body
//! that can fall off its end is terminated with `unreachable`.

use super::WasmError;
use crate::hir::{
    HirBinaryOp, HirBlockExpr, HirExpr, HirFunctionDecl, HirLiteral, HirPat, HirStmt, HirType,
    HirUnaryOp, Symbol, SymbolTable,
};
use std::collections::{HashMap, HashSet};
use wasm_encoder::{BlockType, Function, Instruction, ValType};

/// Signature of a callable local function.
#[derive(Debug, Clone)]
pub(crate) struct FuncSig {
    /// WASM function index
    pub index: u32,
    /// Parameter types
    pub params: Vec<ValType>,
    /// Result type (`None` for void)
    pub result: Option<ValType>,
}

/// Static type of an emitted expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ty {
    /// Leaves one value of this type on the stack
    Value(ValType),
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

/// Map a HIR parameter/return type to its WASM value type.
///
/// Mirrors `WasmCompiler::dol_type_to_wasm` for the scalar types this emitter
/// supports; `None` means unit (`()`).
fn hir_type_to_val(ty: &HirType, symbols: &SymbolTable) -> Result<Option<ValType>, WasmError> {
    match ty {
        HirType::Tuple(items) if items.is_empty() => Ok(None),
        HirType::Named(named) if named.args.is_empty() => {
            let name = symbols.resolve(named.name).unwrap_or_default();
            match name.to_lowercase().as_str() {
                "i32" | "i64" | "int" | "int32" | "int64" | "u64" | "uint64" => {
                    Ok(Some(ValType::I64))
                }
                "f32" | "f64" | "float" | "float32" | "float64" => Ok(Some(ValType::F64)),
                "bool" | "boolean" => Ok(Some(ValType::I32)),
                other => unsupported(format!("type `{}`", other)),
            }
        }
        other => unsupported(format!("type {:?}", other)),
    }
}

/// Emit a WASM function for `func`.
///
/// * `sigs` — local functions callable by name (index + signature)
/// * `globals` — names of module globals; referencing one is unsupported
///   (the AST emitter resolves globals before locals)
pub(crate) fn emit_function(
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

    let mut emitter = Emitter {
        symbols,
        sigs,
        globals,
        result: hir_type_to_val(&func.return_type, symbols)?,
        param_count: func.params.len() as u32,
        local_types: Vec::new(),
        scopes: vec![HashMap::new()],
        depth: 0,
        loops: Vec::new(),
    };

    for (i, param) in func.params.iter().enumerate() {
        let HirPat::Var(sym) = param.pat else {
            return unsupported("non-variable parameter pattern");
        };
        let Some(ty) = hir_type_to_val(&param.ty, symbols)? else {
            return unsupported("unit-typed parameter");
        };
        emitter.check_not_global(sym)?;
        emitter.scopes[0].insert(sym, (i as u32, ty));
    }

    let mut code = Code::new();
    emitter.emit_body(body, &mut code)?;
    code.push(Instruction::End);

    let mut function = Function::new(emitter.grouped_locals());
    for instruction in &code {
        function.instruction(instruction);
    }
    Ok(function)
}

/// Break/continue targets of an enclosing loop, as absolute label depths.
#[derive(Debug, Clone, Copy)]
struct LoopLabels {
    break_depth: u32,
    continue_depth: u32,
}

struct Emitter<'a> {
    symbols: &'a SymbolTable,
    sigs: &'a HashMap<String, FuncSig>,
    globals: &'a HashSet<String>,
    /// Declared return type of the function
    result: Option<ValType>,
    param_count: u32,
    /// Types of non-parameter locals, in index order
    local_types: Vec<ValType>,
    /// Lexical scopes: symbol → (local index, type)
    scopes: Vec<HashMap<Symbol, (u32, ValType)>>,
    /// Number of currently open WASM labels (block/loop/if)
    depth: u32,
    /// Enclosing loops, innermost last
    loops: Vec<LoopLabels>,
}

impl Emitter<'_> {
    fn name(&self, sym: Symbol) -> &str {
        self.symbols.resolve(sym).unwrap_or_default()
    }

    fn check_not_global(&self, sym: Symbol) -> Result<(), WasmError> {
        if self.globals.contains(self.name(sym)) {
            return unsupported(format!("reference to global `{}`", self.name(sym)));
        }
        Ok(())
    }

    fn lookup(&self, sym: Symbol) -> Result<(u32, ValType), WasmError> {
        self.check_not_global(sym)?;
        self.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(&sym).copied())
            .map_or_else(|| unsupported(format!("variable `{}`", self.name(sym))), Ok)
    }

    fn declare(&mut self, sym: Symbol, ty: ValType) -> Result<u32, WasmError> {
        self.check_not_global(sym)?;
        let index = self.param_count + self.local_types.len() as u32;
        self.local_types.push(ty);
        self.scopes
            .last_mut()
            .expect("scope stack is never empty")
            .insert(sym, (index, ty));
        Ok(index)
    }

    fn grouped_locals(&self) -> Vec<(u32, ValType)> {
        let mut grouped: Vec<(u32, ValType)> = Vec::new();
        for ty in &self.local_types {
            match grouped.last_mut() {
                Some((count, last)) if last == ty => *count += 1,
                _ => grouped.push((1, *ty)),
            }
        }
        grouped
    }

    /// Emit the top-level function body.
    ///
    /// Like the AST emitter, a trailing expression statement of a
    /// value-returning function is its result.
    fn emit_body(&mut self, body: &HirBlockExpr, code: &mut Code) -> Result<(), WasmError> {
        let tail = match (self.result, body.expr.as_ref(), body.stmts.last()) {
            (_, Some(expr), _) => Some(expr),
            (Some(_), None, Some(HirStmt::Expr(expr))) => Some(expr),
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
                    Ty::Value(ValType::I64)
                }
                HirLiteral::Float(v) => {
                    code.push(Instruction::F64Const(*v));
                    Ty::Value(ValType::F64)
                }
                HirLiteral::Bool(b) => {
                    code.push(Instruction::I32Const(i32::from(*b)));
                    Ty::Value(ValType::I32)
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
                        let ty = self.emit_value(&unary.operand, &mut inner)?;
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
                        return Ok(Ty::Value(ty));
                    }
                    HirUnaryOp::Not => self.emit_value(&unary.operand, code)?,
                };
                match operand {
                    ValType::I32 => code.push(Instruction::I32Eqz),
                    ValType::I64 => code.push(Instruction::I64Eqz),
                    _ => return unsupported("`!` on a float"),
                }
                Ok(Ty::Value(ValType::I32))
            }
            HirExpr::Binary(binary) => {
                let left = self.emit_value(&binary.left, code)?;
                let right = self.emit_value(&binary.right, code)?;
                if left != right {
                    return unsupported(format!("mixed operand types {:?}/{:?}", left, right));
                }
                binary_op(binary.op, left, code)
            }
            HirExpr::Call(call) => {
                let HirExpr::Var(sym) = call.func else {
                    return unsupported("indirect call");
                };
                let name = self.name(sym).to_string();
                if self.scopes.iter().any(|s| s.contains_key(&sym)) {
                    return unsupported(format!("call through local `{}`", name));
                }
                let Some(sig) = self.sigs.get(&name).cloned() else {
                    return unsupported(format!("call to `{}`", name));
                };
                if sig.params.len() != call.args.len() {
                    return unsupported(format!("arity mismatch calling `{}`", name));
                }
                for (arg, want) in call.args.iter().zip(&sig.params) {
                    if self.emit_value(arg, code)? != *want {
                        return unsupported(format!("argument type mismatch calling `{}`", name));
                    }
                }
                code.push(Instruction::Call(sig.index));
                Ok(sig.result.map_or(Ty::Unit, Ty::Value))
            }
            HirExpr::Block(block) => {
                self.scopes.push(HashMap::new());
                let result = self.emit_block(block, code);
                self.scopes.pop();
                result
            }
            HirExpr::If(if_expr) => {
                if self.emit_value(&if_expr.cond, code)? != ValType::I32 {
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
                        (BlockType::Result(a), Ty::Value(a))
                    }
                    (Ty::Value(a), Ty::Never) if if_expr.else_branch.is_some() => {
                        (BlockType::Result(a), Ty::Value(a))
                    }
                    (Ty::Never, Ty::Value(b)) => (BlockType::Result(b), Ty::Value(b)),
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
            HirExpr::MethodCall(_) => unsupported("method call"),
            HirExpr::Field(_) => unsupported("field access"),
            HirExpr::Index(_) => unsupported("index expression"),
            HirExpr::Match(_) => unsupported("match expression"),
            HirExpr::Lambda(_) => unsupported("lambda"),
            HirExpr::For(_) => unsupported("`for` loop"),
            HirExpr::Tuple(_) => unsupported("tuple"),
            HirExpr::List(_) => unsupported("list"),
        }
    }

    /// Emit an expression that must leave exactly one value.
    fn emit_value(&mut self, expr: &HirExpr, code: &mut Code) -> Result<ValType, WasmError> {
        match self.emit_expr(expr, code)? {
            Ty::Value(ty) => Ok(ty),
            _ => unsupported("value-less expression in value position"),
        }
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
            if self.emit_value(cond, code)? != ValType::I32 {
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
    Ok(Ty::Value(result))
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

    fn emit(source: &str) -> Result<Function, WasmError> {
        let (func, ctx) = lower(source);
        emit_function(&func, &ctx.symbols, &HashMap::new(), &HashSet::new())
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
        assert!(emit_function(&func, &ctx.symbols, &HashMap::new(), &globals).is_err());
    }

    #[test]
    fn rejects_break_outside_loop() {
        assert!(emit("fun f() {\n break\n}\n").is_err());
    }
}
