//! Statement lowering
//!
//! Converts AST statements to HIR statements.
//! Handles val/var bindings with deprecation warnings for let/mut.
//!
//! # Desugaring Rules
//!
//! ## Bindings
//! - `let x = e` -> `HirStmt::Val` (deprecated, emits warning)
//! - `val x = e` -> `HirStmt::Val` (preferred in v0.3.0)
//! - `let mut x = e` -> `HirStmt::Var` (deprecated)
//! - `var x = e` -> `HirStmt::Var` (preferred in v0.3.0)
//!
//! ## Loops
//! - `for x in xs { body }` -> `loop { match iter.next() { Some(x) => body, None => break } }`
//! - `while cond { body }` -> `loop { if cond { body } else { break } }`

use super::LoweringContext;
use crate::hir::*;

impl LoweringContext {
    /// Lower a statement (placeholder)
    ///
    /// This will eventually convert AST statements to HIR statements,
    /// applying all desugaring rules including loop transformations.
    pub fn lower_stmt(&mut self) -> HirStmt {
        HirStmt::Expr(self.lower_expr())
    }

    /// Lower a DOL statement (from gene/trait bodies)
    pub fn lower_dol_statement(&mut self, stmt: &crate::ast::Statement) -> HirStatement {
        let id = self.fresh_id();
        let kind = match stmt {
            crate::ast::Statement::Uses { reference, .. } => {
                // For uses statements, we treat the reference as both subject and resource
                HirStatementKind::Uses {
                    subject: self.intern("self"),
                    resource: self.intern(reference),
                }
            }
            crate::ast::Statement::HasField(field) => HirStatementKind::Has {
                subject: self.intern("self"),
                property: self.intern(&field.name),
            },
            crate::ast::Statement::Function(func) => {
                // Functions in statement position become method declarations
                HirStatementKind::Has {
                    subject: self.intern("self"),
                    property: self.intern(&func.name),
                }
            }
        };

        HirStatement { id, kind }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast;

    #[test]
    fn test_lower_uses_statement() {
        let mut ctx = LoweringContext::new();
        let stmt = ast::Statement::Uses {
            reference: "container.exists".to_string(),
            span: ast::Span::default(),
        };

        let hir_stmt = ctx.lower_dol_statement(&stmt);
        match hir_stmt.kind {
            HirStatementKind::Uses { subject, resource } => {
                assert_eq!(ctx.resolve(subject), Some("self"));
                assert_eq!(ctx.resolve(resource), Some("container.exists"));
            }
            _ => panic!("Expected Uses statement"),
        }
    }
}
