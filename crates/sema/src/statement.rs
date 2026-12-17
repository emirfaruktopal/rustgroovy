use rustgroovy_ast as ast;
use rustgroovy_diagnostics::{Diagnostic, Span};
use rustgroovy_runtime::Class;

use crate::expression::unboxed;
use crate::hir::{self, Stmt};
use crate::{Resolver, Result};

impl Resolver<'_> {
    pub(crate) fn statements(&mut self, statements: &[ast::Stmt]) -> Result<Vec<Stmt>> {
        let mut resolved = Vec::new();
        for statement in statements {
            self.statement(statement, None, &mut resolved)?;
        }
        Ok(resolved)
    }

    /// Resolves a statement that has a scope of its own.
    fn scoped(&mut self, statement: &ast::Stmt) -> Result<Vec<Stmt>> {
        let mark = self.scope.open();
        let mut resolved = Vec::new();
        match &statement.kind {
            ast::StmtKind::Block(statements) => resolved = self.statements(statements)?,
            _ => self.statement(statement, None, &mut resolved)?,
        }
        self.scope.close(&mark);
        Ok(resolved)
    }

    /// Resolves the body of a loop.
    fn loop_body(&mut self, body: &ast::Stmt, label: Option<&str>) -> Result<Vec<Stmt>> {
        self.scope.enter(label.map(str::to_owned), true);
        let body = self.scoped(body)?;
        self.scope.leave();
        Ok(body)
    }

    /// Resolves a statement with an optional label and adds it to `out`.
    fn statement(
        &mut self,
        statement: &ast::Stmt,
        label: Option<&str>,
        out: &mut Vec<Stmt>,
    ) -> Result<()> {
        use ast::StmtKind;

        let resolved = match &statement.kind {
            StmtKind::Empty => return Ok(()),
            StmtKind::Expr(expr) => Stmt::Expr(self.expression(expr)?),
            StmtKind::Declare(declaration) => return self.declaration(declaration, out),
            StmtKind::DeclareMany { variables, value } => {
                let value = self.expression(value)?;
                let mut declared = Vec::new();
                for variable in variables {
                    let class = Self::class(variable.ty.as_ref())?;
                    let is_final = variable.is_final;
                    let variable = self.declare(&variable.name, class, is_final, variable.span)?;
                    declared.push((variable, true));
                }
                Stmt::AssignMany {
                    variables: declared,
                    value,
                }
            }
            StmtKind::AssignMany { targets, value } => {
                let value = self.expression(value)?;
                let mut variables = Vec::new();
                for target in targets {
                    if !matches!(target.kind, ast::ExprKind::Name(_)) {
                        let feature = "multiple assignment to this";
                        return Err(Diagnostic::unsupported(feature, target.span));
                    }
                    variables.push((self.target_variable(target)?, false));
                }
                Stmt::AssignMany { variables, value }
            }
            StmtKind::Block(_) => Stmt::Block(self.scoped(statement)?),
            StmtKind::If {
                condition,
                then,
                otherwise,
            } => Stmt::If {
                condition: self.expression(condition)?,
                then: self.scoped(then)?,
                otherwise: match otherwise {
                    Some(otherwise) => self.scoped(otherwise)?,
                    None => Vec::new(),
                },
            },
            StmtKind::While { condition, body } => Stmt::Loop {
                before: Some(self.expression(condition)?),
                body: self.loop_body(body, label)?,
                update: Vec::new(),
                after: None,
            },
            StmtKind::DoWhile { body, condition } => Stmt::Loop {
                before: None,
                body: self.loop_body(body, label)?,
                update: Vec::new(),
                after: Some(self.expression(condition)?),
            },
            StmtKind::For {
                init,
                condition,
                update,
                body,
            } => {
                let mark = self.scope.open();
                let mut statements = self.statements(init)?;
                let before = match condition {
                    Some(condition) => Some(self.expression(condition)?),
                    None => None,
                };
                let update = self.expressions(update)?;
                let body = self.loop_body(body, label)?;
                self.scope.close(&mark);
                statements.push(Stmt::Loop {
                    before,
                    body,
                    update,
                    after: None,
                });
                Stmt::Block(statements)
            }
            StmtKind::ForIn {
                ty,
                name,
                name_span,
                iterable,
                body,
            } => {
                let class = Self::class(ty.as_ref())?;
                let items = match &iterable.kind {
                    ast::ExprKind::Range { .. } => hir::Items::Range(self.range(iterable)?),
                    _ => hir::Items::Value(self.expression(iterable)?),
                };
                let mark = self.scope.open();
                let variable = self.declare(name, class, false, *name_span)?;
                let (slot, shared) = match variable {
                    hir::Variable::Local(slot, _) => (slot, false),
                    hir::Variable::Shared(slot, _) => (slot, true),
                    hir::Variable::Global(_) => unreachable!("declared variables are local"),
                };
                let body = self.loop_body(body, label)?;
                self.scope.close(&mark);
                Stmt::ForIn {
                    slot,
                    class,
                    shared,
                    items,
                    body,
                }
            }
            StmtKind::Switch { subject, cases } => self.switch(subject, cases, label)?,
            StmtKind::Labeled(label, inner) => return self.statement(inner, Some(label), out),
            StmtKind::Break(label) => {
                Stmt::Break(self.jump(label.as_deref(), false, statement.span)?)
            }
            StmtKind::Continue(label) => {
                Stmt::Continue(self.jump(label.as_deref(), true, statement.span)?)
            }
            StmtKind::Return(value) => {
                let is_null = |value: &ast::Expr| {
                    matches!(value.kind, ast::ExprKind::Literal(ast::Literal::Null))
                };
                if let (Some(value), hir::Returns::Void) = (value, self.returns)
                    && !is_null(value)
                {
                    let message = "a void method cannot return a value";
                    return Err(Diagnostic::invalid(message, value.span));
                }
                Stmt::Return(match value {
                    Some(value) => {
                        let value = self.expression(value)?;
                        Some(match self.returns {
                            hir::Returns::Value(class) => self.converted(value, class),
                            hir::Returns::Void => value,
                        })
                    }
                    None => None,
                })
            }
            StmtKind::Assert { condition, message } => Stmt::Assert {
                condition: self.expression(condition)?,
                message: match message {
                    Some(message) => Some(self.expression(message)?),
                    None => None,
                },
            },
        };
        out.push(resolved);
        Ok(())
    }

    fn jump(&self, label: Option<&str>, needs_loop: bool, span: Span) -> Result<usize> {
        self.scope.level(label, needs_loop).ok_or_else(|| {
            let message = match label {
                Some(label) => format!("there is no loop labeled {label} here"),
                None if needs_loop => "`continue` is only allowed in a loop".into(),
                None => "`break` is only allowed in a loop or switch".into(),
            };
            Diagnostic::invalid(message, span)
        })
    }

    fn declaration(&mut self, declaration: &ast::Declaration, out: &mut Vec<Stmt>) -> Result<()> {
        let class = Self::class(declaration.ty.as_ref())?;
        if matches!(class, Class::Math) {
            let span = declaration.variables[0].span;
            return Err(Diagnostic::unsupported("variables of this type", span));
        }
        for variable in &declaration.variables {
            if declaration.is_final && variable.value.is_none() {
                return Err(Diagnostic::unsupported(
                    "final variables without a value",
                    variable.span,
                ));
            }
            let value = match &variable.value {
                Some(value) => {
                    let value = self.expression(value)?;
                    Some(Box::new(self.converted(value, class)))
                }
                None => None,
            };
            let span = value
                .as_ref()
                .map_or(variable.span, |value| variable.span.to(value.span));
            let is_final = declaration.is_final;
            let variable = self.declare(&variable.name, class, is_final, variable.span)?;
            out.push(Stmt::Expr(hir::Expr {
                kind: hir::ExprKind::Declare(variable, value),
                span,
            }));
        }
        Ok(())
    }

    fn switch(
        &mut self,
        subject: &ast::Expr,
        cases: &[ast::Case],
        label: Option<&str>,
    ) -> Result<Stmt> {
        let subject = self.expression(subject)?;
        self.scope.enter(label.map(str::to_owned), false);
        let mut resolved = Vec::new();
        for case in cases {
            let value = match &case.value {
                Some(value) => Some(self.expression(value)?),
                None => None,
            };
            let mark = self.scope.open();
            let body = self.statements(&case.body)?;
            self.scope.close(&mark);
            resolved.push(hir::Case { value, body });
        }
        self.scope.leave();
        Ok(Stmt::Switch {
            subject,
            cases: resolved,
        })
    }
}

/// Makes a method return the value of its last expression.
pub(crate) fn return_last_value(statements: &mut Vec<Stmt>, class: Class) {
    let Some(last) = statements.pop() else {
        return;
    };
    statements.push(match last {
        Stmt::Expr(expr) => Stmt::Return(Some(unboxed(expr, class, None))),
        Stmt::Block(mut block) => {
            return_last_value(&mut block, class);
            Stmt::Block(block)
        }
        Stmt::If {
            condition,
            mut then,
            mut otherwise,
        } => {
            return_last_value(&mut then, class);
            return_last_value(&mut otherwise, class);
            Stmt::If {
                condition,
                then,
                otherwise,
            }
        }
        Stmt::Switch { subject, mut cases } => {
            let last = cases.len();
            for (index, case) in cases.iter_mut().enumerate() {
                if let Some(Stmt::Break(_)) = case.body.last() {
                    // The value before a `break` at the end is returned too.
                    let jump = case.body.pop();
                    return_last_value(&mut case.body, class);
                    if !matches!(case.body.last(), Some(Stmt::Return(_))) {
                        case.body.extend(jump);
                    }
                } else if index + 1 == last {
                    return_last_value(&mut case.body, class);
                }
            }
            Stmt::Switch { subject, cases }
        }
        other => other,
    });
}
