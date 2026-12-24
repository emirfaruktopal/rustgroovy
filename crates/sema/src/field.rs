//! Variables of the script with `@Field`. All methods share them, like those
//! without a declaration, but they have a type and get their first values
//! before the script runs.

use rustgroovy_ast as ast;
use rustgroovy_diagnostics::{Diagnostic, Span};

use crate::hir::{self, Expr, ExprKind, Variable};
use crate::{Parent, Resolver, Result, transform};

/// Code that gives fields their first values.
#[derive(Debug, Default)]
pub(crate) struct Values {
    slots: usize,
    statements: Vec<hir::Stmt>,
}

/// The code for all fields. Java starts with the static ones.
pub(crate) fn initializer(statics: Values, others: Values) -> hir::Body {
    let mut statements = statics.statements;
    statements.extend(others.statements);
    hir::Body {
        number: 0,
        slots: statics.slots.max(others.slots),
        statements,
    }
}

impl Resolver<'_> {
    /// Finds the fields of the script, which its methods can use wherever they
    /// are declared.
    pub(crate) fn declare_fields(
        &mut self,
        script: &ast::Script,
        is_session: bool,
        imports: &[&str],
    ) -> Result<()> {
        for statement in &script.statements {
            let ast::StmtKind::Field {
                annotation,
                is_static,
                declaration,
            } = &statement.kind
            else {
                continue;
            };
            if annotation.name == "Field" {
                transform::check_imported("Field", imports, annotation.span)?;
            }
            if is_session {
                return Err(Diagnostic::unsupported(
                    "@Field in the REPL",
                    annotation.span,
                ));
            }
            let class = self.class(declaration.ty.as_ref())?.boxed();
            for variable in &declaration.variables {
                let name = variable.name.as_str();
                let global = self.global(name);
                if self.fields.iter().any(|field| field.global == global) {
                    return Err(exists(name, variable.span));
                }
                self.check_global(name, variable.span)?;
                if self.find_class(name).is_some()
                    || self.imported_property(name, variable.span).is_some()
                    || matches!(name, "args" | "delegate" | "it" | "owner")
                {
                    let feature = format!("a field with the name {name}");
                    return Err(Diagnostic::unsupported(feature, variable.span));
                }
                self.fields.push(hir::ScriptField {
                    global,
                    class,
                    is_final: declaration.is_final,
                    is_static: *is_static,
                });
            }
        }
        Ok(())
    }

    /// Resolves the first values of fields. Their names are in use from here on.
    pub(crate) fn script_field(
        &mut self,
        is_static: bool,
        declaration: &ast::Declaration,
    ) -> Result<()> {
        for variable in &declaration.variables {
            if self.scope.find(&variable.name).is_some() {
                return Err(exists(&variable.name, variable.span));
            }
            self.scope.fields.push(variable.name.clone());
            let Some(value) = &variable.value else {
                continue;
            };
            let scope = self.scope.beside();
            let outer = std::mem::replace(&mut self.scope, scope);
            let current = std::mem::replace(&mut self.current, Parent::Fields);
            self.in_static_field = is_static;
            let value = self.boxed(value);
            self.in_static_field = false;
            self.current = current;
            let slots = std::mem::replace(&mut self.scope, outer).slots();
            let global = Variable::Global(self.global(&variable.name));
            let values = match is_static {
                true => &mut self.static_values,
                false => &mut self.values,
            };
            values.slots = values.slots.max(slots);
            values.statements.push(hir::Stmt::Expr(Expr {
                kind: ExprKind::Declare(global, Some(value?)),
                span: variable.span,
            }));
        }
        Ok(())
    }

    /// Refuses what is not known in the first value of a static field.
    pub(crate) fn check_static_field(&self, what: &str, span: Span) -> Result<()> {
        match self.in_static_field {
            true => Err(Diagnostic::unsupported(
                format!("{what} in the first value of a static field of the script"),
                span,
            )),
            false => Ok(()),
        }
    }
}

fn exists(name: &str, span: Span) -> Diagnostic {
    Diagnostic::invalid(format!("the variable {name} already exists here"), span)
}
