use rustgroovy_ast as ast;
use rustgroovy_diagnostics::{Diagnostic, Span};
use rustgroovy_runtime::Class;

use crate::assertion::{Assertion, name_text, names};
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
            StmtKind::Field {
                is_static,
                declaration,
                ..
            } => return self.script_field(*is_static, declaration),
            StmtKind::DeclareMany { variables, value } => {
                let value = self.expression(value)?;
                let mut declared = Vec::new();
                for variable in variables {
                    let class = self.class(variable.ty.as_ref())?;
                    let is_final = variable.is_final;
                    let declared_variable =
                        self.declare(&variable.name, class, is_final, variable.span)?;
                    if self.scope.is_captured(&variable.name) {
                        self.scope.mark_object();
                    }
                    declared.push((declared_variable, true));
                }
                Stmt::AssignMany {
                    variables: declared,
                    value,
                }
            }
            StmtKind::AssignMany { targets, value } => {
                for target in targets {
                    self.use_target(target);
                }
                let value = self.expression(value)?;
                let mut variables = Vec::new();
                for target in targets {
                    let variable = match &target.kind {
                        ast::ExprKind::Name(_) => self.target_variable(target)?,
                        _ => None,
                    };
                    let Some(variable) = variable else {
                        let feature = "multiple assignment to this";
                        return Err(Diagnostic::unsupported(feature, target.span));
                    };
                    variables.push((variable, false));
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
                let class = self.class(ty.as_ref())?;
                let items = match &iterable.kind {
                    ast::ExprKind::Range { .. } => hir::Items::Range(self.range(iterable)?),
                    _ => hir::Items::Value(self.expression(iterable)?),
                };
                let mark = self.scope.open();
                let variable = self.declare(name, class, false, *name_span)?;
                let (slot, shared) = match variable {
                    hir::Variable::Local(slot, _) => (slot, false),
                    hir::Variable::Shared(slot, _) => (slot, true),
                    _ => unreachable!("declared variables are local"),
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
            StmtKind::Return(_) if self.scope.value_level().is_some() => {
                let message = "switch expression does not support `return`";
                return Err(Diagnostic::invalid(message, statement.span));
            }
            StmtKind::Yield(value) => {
                let level = self.scope.value_level();
                let level = level.expect("the parser only takes it in a switch expression");
                Stmt::Yield(level, self.expression(value)?)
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
            StmtKind::Try {
                resources,
                body,
                catches,
                finally,
            } => self.try_statement(resources, body, catches, finally.as_deref())?,
            StmtKind::Throw(value) => Stmt::Throw(self.expression(value)?),
            StmtKind::Assert {
                condition,
                message,
                text,
            } => {
                let is_power = message.as_ref().is_none_or(|message| {
                    message.kind == ast::ExprKind::Literal(ast::Literal::Null)
                });
                let assertion =
                    is_power.then(|| Assertion::new(text, statement.span.start, self.current));
                let outer = std::mem::replace(&mut self.assertion, assertion);
                let resolved = self.expression(condition);
                let assertion = std::mem::replace(&mut self.assertion, outer);
                let mut values = Vec::new();
                let text = match assertion {
                    Some(assertion) => assertion.finish(),
                    None => {
                        for name in names(condition) {
                            let value = self.expression(name)?;
                            if !matches!(value.kind, crate::hir::ExprKind::Class(_)) {
                                values.push((name_text(name), value));
                            }
                        }
                        self.source_text(condition)
                            .ok_or("the message of a failed `assert` with this condition")
                    }
                };
                Stmt::Assert {
                    condition: resolved?,
                    message: match message {
                        Some(message) => Some(self.expression(message)?),
                        None => None,
                    },
                    text,
                    values,
                }
            }
        };
        out.push(resolved);
        Ok(())
    }

    /// Resolves statements that have a scope of their own.
    fn in_scope(&mut self, statements: &[ast::Stmt]) -> Result<Vec<Stmt>> {
        let mark = self.scope.open();
        let resolved = self.statements(statements)?;
        self.scope.close(&mark);
        Ok(resolved)
    }

    fn try_statement(
        &mut self,
        resources: &[ast::Stmt],
        body: &[ast::Stmt],
        catches: &[ast::Catch],
        finally: Option<&[ast::Stmt]>,
    ) -> Result<Stmt> {
        let mark = self.scope.open();
        let mut opened = Vec::new();
        for resource in resources {
            let mut declared = Vec::new();
            self.statement(resource, None, &mut declared)?;
            for statement in declared {
                let Stmt::Expr(declaration) = statement else {
                    return Err(Diagnostic::unsupported("this resource", resource.span));
                };
                let hir::ExprKind::Declare(variable, Some(_)) = declaration.kind else {
                    return Err(Diagnostic::unsupported("this resource", resource.span));
                };
                opened.push((variable, declaration));
            }
        }
        let mut body = self.in_scope(body)?;
        self.scope.close(&mark);
        for (resource, declaration) in opened.into_iter().rev() {
            body = vec![Stmt::With {
                resource,
                declaration,
                body,
            }];
        }
        let throwable = Class::find("java.lang.Throwable");
        let mut handlers = Vec::new();
        for catch in catches {
            let mut classes = Vec::new();
            for ty in &catch.types {
                let class = self.class(Some(ty))?;
                if !class.is_throwable() && class != Class::Object {
                    let message = "only exceptions can be caught";
                    return Err(Diagnostic::invalid(message, ty.span));
                }
                classes.push(class);
            }
            // `def` and no type mean `Exception`.
            if classes.is_empty() {
                classes.extend(Class::find("java.lang.Exception"));
            }
            for class in &mut classes {
                if *class == Class::Object {
                    *class = throwable.unwrap_or(*class);
                }
            }
            let mark = self.scope.open();
            let class = match classes[..] {
                [class] => class,
                _ => Class::Object,
            };
            let variable = self.declare(&catch.name, class, false, catch.span)?;
            let body = self.in_scope(&catch.body)?;
            self.scope.close(&mark);
            let (slot, shared) = match variable {
                hir::Variable::Local(slot, _) => (slot, false),
                hir::Variable::Shared(slot, _) => (slot, true),
                _ => unreachable!("declared variables are local"),
            };
            handlers.push(hir::Catch {
                classes,
                slot,
                shared,
                body,
            });
        }
        let finally = match finally {
            Some(finally) => self.in_scope(finally)?,
            None => Vec::new(),
        };
        if handlers.is_empty() && finally.is_empty() {
            return Ok(Stmt::Block(body));
        }
        Ok(Stmt::Try {
            body,
            catches: handlers,
            finally,
        })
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
        let class = self.class(declaration.ty.as_ref())?;
        if matches!(class, Class::Math | Class::System) {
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
            // Groovy keeps such a variable as an object, which can be null later.
            let is_object = class.is_primitive() && self.scope.is_captured(&variable.name);
            let own_class = if is_object { class.boxed() } else { class };
            let value = match &variable.value {
                Some(value) => Some(self.expression(value)?),
                None if is_object => Some(hir::Expr {
                    kind: hir::ExprKind::Integer(0),
                    span: variable.span,
                }),
                None => None,
            };
            let value = value.map(|value| {
                let is_constant = matches!(value.kind, hir::ExprKind::Null);
                if !is_object || !(is_constant || variable.value.is_none()) {
                    return Box::new(self.converted(value, own_class));
                }
                let span = value.span;
                let kind = hir::ExprKind::Cast(class, Box::new(value));
                Box::new(hir::Expr { kind, span })
            });
            let class = own_class;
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
        let cases = self.cases(cases)?;
        self.scope.leave();
        Ok(Stmt::Switch { subject, cases })
    }

    /// Resolves a `switch` that is a value.
    pub(crate) fn switch_value(
        &mut self,
        subject: &ast::Expr,
        cases: &[ast::Case],
    ) -> Result<Vec<Stmt>> {
        let span = subject.span;
        let mark = self.scope.open();
        let value = self.expression(subject)?;
        let variable = self.scope.add(SUBJECT, Class::Object, false, false);
        let expr = |kind| hir::Expr { kind, span };
        self.scope.enter_value();
        let mut resolved = self.cases(cases)?;
        self.scope.leave();
        if cases.iter().all(|case| case.value.is_some()) {
            let ast_expr = |kind| ast::Expr { kind, span };
            let text = "the switch expression does not cover the value ".to_owned();
            let message = ast::ExprKind::Binary(
                ast::BinaryOp::Add,
                Box::new(ast_expr(ast::ExprKind::Literal(ast::Literal::String(text)))),
                Box::new(ast_expr(ast::ExprKind::Name(SUBJECT.to_owned()))),
            );
            let error = ast::ExprKind::New {
                ty: ast::TypeRef {
                    name: "java.lang.IllegalStateException".to_owned(),
                    span,
                },
                args: vec![ast_expr(message)],
                body: None,
            };
            let error = self.expression(&ast_expr(error))?;
            resolved.push(hir::Case {
                value: None,
                body: vec![Stmt::Throw(error)],
            });
        }
        self.scope.close(&mark);
        Ok(vec![
            Stmt::Expr(expr(hir::ExprKind::Declare(
                variable,
                Some(Box::new(value)),
            ))),
            Stmt::Switch {
                subject: expr(hir::ExprKind::Read(variable)),
                cases: resolved,
            },
        ])
    }

    fn cases(&mut self, cases: &[ast::Case]) -> Result<Vec<hir::Case>> {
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
        Ok(resolved)
    }
}

/// The variable with the value that a switch expression matches. No variable
/// of a script can have this name.
const SUBJECT: &str = "switch";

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
        Stmt::Try {
            mut body,
            mut catches,
            finally,
        } => {
            return_last_value(&mut body, class);
            for catch in &mut catches {
                return_last_value(&mut catch.body, class);
            }
            Stmt::Try {
                body,
                catches,
                finally,
            }
        }
        Stmt::With {
            resource,
            declaration,
            mut body,
        } => {
            return_last_value(&mut body, class);
            Stmt::With {
                resource,
                declaration,
                body,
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
