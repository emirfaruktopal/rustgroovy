use rustgroovy_ast::{
    Case, Declaration, Expr, ExprKind, Function, Param, Script, Stmt, StmtKind, TypeRef, Variable,
};
use rustgroovy_diagnostics::Diagnostic;
use rustgroovy_lexer::{Keyword, Symbol, TokenKind};

use crate::{Parser, RECURSION, Result};

/// What can be declared with a type, `def` or a modifier.
enum Declared {
    Variables(Declaration),
    Function(Function),
}

impl Parser<'_> {
    pub(crate) fn script(&mut self) -> Result<Script> {
        let mut script = Script {
            statements: Vec::new(),
            functions: Vec::new(),
        };
        while self.token().kind != TokenKind::End {
            if self.eat(Symbol::Semicolon) {
                continue;
            }
            let start = self.span();
            match self.declaration()? {
                Some(Declared::Function(function)) => script.functions.push(function),
                Some(Declared::Variables(declaration)) => script.statements.push(Stmt {
                    kind: StmtKind::Declare(declaration),
                    span: self.span_since(start),
                }),
                None => script.statements.push(self.statement()?),
            }
            self.end_statement()?;
        }
        Ok(script)
    }

    fn end_statement(&mut self) -> Result<()> {
        let ended = self.eat(Symbol::Semicolon)
            || self.token().newline_before
            || self.is_symbol(Symbol::BraceClose)
            || self.token().kind == TokenKind::End;
        if ended {
            Ok(())
        } else {
            Err(self.unexpected())
        }
    }

    fn block(&mut self) -> Result<Vec<Stmt>> {
        self.expect(Symbol::BraceOpen)?;
        let statements = self.statements()?;
        self.expect(Symbol::BraceClose)?;
        Ok(statements)
    }

    /// Parses statements up to a `}` or the next `case` or `default`.
    fn statements(&mut self) -> Result<Vec<Stmt>> {
        let mut statements = Vec::new();
        loop {
            while self.eat(Symbol::Semicolon) {}
            let done = self.is_symbol(Symbol::BraceClose)
                || self.is_keyword(Keyword::Case)
                || self.is_keyword(Keyword::Default);
            if done {
                return Ok(statements);
            }
            if self.is_symbol(Symbol::Arrow) {
                return self.unsupported("closures");
            }
            statements.push(self.statement()?);
            if self.is_symbol(Symbol::Arrow) {
                return self.unsupported("closures");
            }
            self.end_statement()?;
        }
    }

    fn statement(&mut self) -> Result<Stmt> {
        let depth = self.depth;
        self.deepen(RECURSION)?;
        let start = self.span();
        let kind = self.statement_kind()?;
        self.depth = depth;
        Ok(Stmt {
            kind,
            span: self.span_since(start),
        })
    }

    fn nested_statement(&mut self) -> Result<Box<Stmt>> {
        self.statement().map(Box::new)
    }

    fn statement_kind(&mut self) -> Result<StmtKind> {
        let start = self.span();
        match self.declaration()? {
            Some(Declared::Variables(declaration)) => return Ok(StmtKind::Declare(declaration)),
            Some(Declared::Function(function)) => {
                return Err(Diagnostic::invalid(
                    "methods can only be declared at the top level",
                    start.to(function.name_span),
                ));
            }
            None => {}
        }
        let keyword = match self.token().kind {
            TokenKind::Keyword(keyword) => keyword,
            TokenKind::Symbol(Symbol::BraceOpen) if self.is_closure() => {
                return self.unsupported("closures");
            }
            TokenKind::Symbol(Symbol::BraceOpen) => return Ok(StmtKind::Block(self.block()?)),
            TokenKind::Symbol(Symbol::Semicolon) => {
                self.advance();
                return Ok(StmtKind::Empty);
            }
            TokenKind::Name(_) if self.is_symbol_ahead(1, Symbol::Colon) => {
                let (label, _) = self.expect_name()?;
                self.advance();
                return Ok(StmtKind::Labeled(label, self.nested_statement()?));
            }
            _ => return self.expression_statement(),
        };
        match keyword {
            Keyword::If => self.if_statement(),
            Keyword::While => {
                self.advance();
                let condition = self.condition()?;
                let body = self.nested_statement()?;
                Ok(StmtKind::While { condition, body })
            }
            Keyword::Do => {
                self.advance();
                let body = self.nested_statement()?;
                self.eat(Symbol::Semicolon);
                if !self.eat_keyword(Keyword::While) {
                    return Err(self.unexpected().with_help("expected `while`"));
                }
                let condition = self.condition()?;
                Ok(StmtKind::DoWhile { body, condition })
            }
            Keyword::For => self.for_statement(),
            Keyword::Switch => self.switch_statement(),
            Keyword::Break => {
                self.advance();
                Ok(StmtKind::Break(self.label()))
            }
            Keyword::Continue => {
                self.advance();
                Ok(StmtKind::Continue(self.label()))
            }
            Keyword::Return => {
                self.advance();
                let empty = self.token().newline_before
                    || self.is_symbol(Symbol::Semicolon)
                    || self.is_symbol(Symbol::BraceClose)
                    || self.token().kind == TokenKind::End;
                let value = if empty {
                    None
                } else {
                    Some(self.expression()?)
                };
                Ok(StmtKind::Return(value))
            }
            Keyword::Assert => {
                self.advance();
                let condition = self.expression()?;
                let parenthesized = self.is_parenthesized(&condition);
                if matches!(condition.kind, ExprKind::Assign { .. }) && !parenthesized {
                    return Err(Diagnostic::invalid(
                        "an assertion cannot be an assignment",
                        condition.span,
                    ));
                }
                let message = if self.eat(Symbol::Colon) || self.eat(Symbol::Comma) {
                    Some(self.expression()?)
                } else {
                    None
                };
                Ok(StmtKind::Assert { condition, message })
            }
            Keyword::Try => self.unsupported("`try`"),
            Keyword::Throw => self.unsupported("`throw`"),
            Keyword::Synchronized => self.unsupported("`synchronized`"),
            _ => self.expression_statement(),
        }
    }

    fn expression_statement(&mut self) -> Result<StmtKind> {
        let expr = self.statement_expression()?;
        if self.is_symbol(Symbol::Comma) && matches!(expr.kind, ExprKind::Call { .. }) {
            // `f (a), b` passes two arguments.
            return self.unsupported("calls that start with a parenthesized argument");
        }
        Ok(StmtKind::Expr(expr))
    }

    /// Whether the `{` here has closure parameters after it.
    fn is_closure(&self) -> bool {
        (1..)
            .map(|offset| self.ahead(offset))
            .take_while(|token| {
                !matches!(
                    token.kind,
                    TokenKind::End
                        | TokenKind::Symbol(
                            Symbol::BraceOpen | Symbol::BraceClose | Symbol::Semicolon
                        )
                )
            })
            .any(|token| token.kind == TokenKind::Symbol(Symbol::Arrow))
    }

    fn label(&mut self) -> Option<String> {
        if self.token().newline_before {
            return None;
        }
        let label = self.name_ahead(0)?.to_owned();
        self.advance();
        Some(label)
    }

    fn condition(&mut self) -> Result<Expr> {
        self.expect(Symbol::ParenOpen)?;
        let condition = self.statement_expression()?;
        self.expect(Symbol::ParenClose)?;
        Ok(condition)
    }

    fn if_statement(&mut self) -> Result<StmtKind> {
        self.advance();
        let condition = self.condition()?;
        let then = self.nested_statement()?;
        // `if (a) b; else c` is allowed.
        if self.is_symbol(Symbol::Semicolon) && self.is_keyword_ahead(1, Keyword::Else) {
            self.advance();
        }
        let otherwise = if self.eat_keyword(Keyword::Else) {
            Some(self.nested_statement()?)
        } else {
            None
        };
        Ok(StmtKind::If {
            condition,
            then,
            otherwise,
        })
    }

    fn for_statement(&mut self) -> Result<StmtKind> {
        self.advance();
        if self.name_ahead(0) == Some("await") {
            return self.unsupported("`for await`");
        }
        self.expect(Symbol::ParenOpen)?;
        if let Some(header) = self.for_in_header()? {
            let (ty, name, name_span) = header;
            let iterable = self.expression()?;
            self.expect(Symbol::ParenClose)?;
            return Ok(StmtKind::ForIn {
                ty,
                name,
                name_span,
                iterable,
                body: self.nested_statement()?,
            });
        }

        let mut init = Vec::new();
        if !self.is_symbol(Symbol::Semicolon) {
            let start = self.span();
            if let Some(declared) = self.declaration()? {
                let Declared::Variables(declaration) = declared else {
                    return Err(self.unexpected());
                };
                let span = self.span_since(start);
                let kind = StmtKind::Declare(declaration);
                init.push(Stmt { kind, span });
            } else {
                for expr in self.expressions()? {
                    let span = expr.span;
                    let kind = StmtKind::Expr(expr);
                    init.push(Stmt { kind, span });
                }
            }
        }
        self.expect(Symbol::Semicolon)?;
        let condition = if self.is_symbol(Symbol::Semicolon) {
            None
        } else {
            Some(self.expression()?)
        };
        self.expect(Symbol::Semicolon)?;
        let update = if self.is_symbol(Symbol::ParenClose) {
            Vec::new()
        } else {
            self.expressions()?
        };
        self.expect(Symbol::ParenClose)?;
        Ok(StmtKind::For {
            init,
            condition,
            update,
            body: self.nested_statement()?,
        })
    }

    fn expressions(&mut self) -> Result<Vec<Expr>> {
        let mut list = vec![self.expression()?];
        while self.eat(Symbol::Comma) {
            list.push(self.expression()?);
        }
        Ok(list)
    }

    /// Takes `[type] name in`, or nothing if this is another kind of loop.
    fn for_in_header(
        &mut self,
    ) -> Result<Option<(Option<TypeRef>, String, rustgroovy_diagnostics::Span)>> {
        let start = self.at;
        while self.is_keyword(Keyword::Final) || self.is_keyword(Keyword::Def) {
            self.advance();
        }
        if matches!(self.name_ahead(0), Some("var" | "val")) && self.name_ahead(1).is_some() {
            self.advance();
        }
        let length = if self.at_primitive(0) {
            1
        } else {
            self.qualified_name_length()
        };
        let ty = if length > 0 && self.name_ahead(length).is_some() {
            Some(self.type_ref()?)
        } else {
            None
        };
        let follows =
            self.is_keyword_ahead(1, Keyword::In) || self.is_symbol_ahead(1, Symbol::Colon);
        if self.name_ahead(0).is_some() && follows {
            let (name, span) = self.expect_name()?;
            self.advance();
            return Ok(Some((ty, name, span)));
        }
        if self.name_ahead(0).is_some() && self.is_symbol_ahead(1, Symbol::Comma) {
            let mut rest = (2..6).take_while(|&at| !self.is_symbol_ahead(at, Symbol::Assign));
            if rest.any(|at| self.is_keyword_ahead(at, Keyword::In)) {
                return self.unsupported("loops with an index variable");
            }
        }
        self.at = start;
        Ok(None)
    }

    fn switch_statement(&mut self) -> Result<StmtKind> {
        self.advance();
        let subject = self.condition()?;
        self.expect(Symbol::BraceOpen)?;
        let mut cases = Vec::new();
        let mut default = None;
        while !self.eat(Symbol::BraceClose) {
            let start = self.span();
            if let Some(span) = default {
                let second = self.is_keyword(Keyword::Default);
                let span = if second { start } else { span };
                return Err(Diagnostic::invalid("`default` must be the last case", span));
            }
            let value = if self.eat_keyword(Keyword::Case) {
                Some(self.expression()?)
            } else if self.eat_keyword(Keyword::Default) {
                default = Some(start);
                None
            } else {
                return Err(self.unexpected().with_help("expected `case`"));
            };
            if self.is_symbol(Symbol::Arrow) || self.is_symbol(Symbol::Comma) {
                return self.unsupported("switch with arrows");
            }
            self.expect(Symbol::Colon)?;
            let body = self.statements()?;
            cases.push(Case { value, body });
        }
        Ok(StmtKind::Switch { subject, cases })
    }

    /// Parses a declaration, or takes nothing if none starts here.
    fn declaration(&mut self) -> Result<Option<Declared>> {
        self.reject_unsupported_declarations()?;

        let start = self.at;
        let mut is_final = false;
        let mut has_visibility = false;
        loop {
            match self.token().kind {
                TokenKind::Keyword(Keyword::Final) => is_final = true,
                // In a script these change nothing for a method.
                TokenKind::Keyword(Keyword::Public | Keyword::Protected | Keyword::Private) => {
                    has_visibility = true
                }
                _ => break,
            }
            self.advance();
            self.reject_unsupported_declarations()?;
        }
        let untyped = if self.eat_keyword(Keyword::Def) {
            true
        } else if let Some(word @ ("var" | "val")) = self.name_ahead(0)
            && (self.name_ahead(1).is_some() || self.is_symbol_ahead(1, Symbol::ParenOpen))
            && !(self.is_symbol_ahead(1, Symbol::ParenOpen) && self.at == start)
        {
            is_final |= word == "val";
            self.advance();
            true
        } else {
            false
        };
        if untyped && self.is_symbol(Symbol::ParenOpen) {
            return self.unsupported("multiple assignment");
        }
        let modified = self.at > start;
        if modified && self.is_symbol(Symbol::Less) {
            return self.unsupported("generic types");
        }
        let ty = if self.type_starts(modified) {
            Some(self.type_ref()?)
        } else {
            None
        };
        if ty.is_none() && !modified {
            return Ok(None);
        }

        if matches!(self.token().kind, TokenKind::String(_)) {
            return self.unsupported("method names in quotes");
        }
        let (name, name_span) = self.expect_name()?;
        if self.is_symbol(Symbol::ParenOpen) && !self.token().newline_before {
            return self
                .function(name, name_span, ty)
                .map(|f| Some(Declared::Function(f)));
        }
        if has_visibility {
            return self.unsupported("modifiers on variables");
        }
        if let Some(ty) = &ty
            && ty.name == "void"
        {
            return Err(Diagnostic::invalid("a variable cannot be void", ty.span));
        }
        let mut variables = Vec::new();
        let (mut name, mut span) = (name, name_span);
        loop {
            let value = if self.eat(Symbol::Assign) {
                Some(self.statement_expression()?)
            } else {
                None
            };
            variables.push(Variable { name, span, value });
            if !modified && self.argument_starts() {
                return self.unsupported("chains of calls without parentheses");
            }
            if !self.eat(Symbol::Comma) {
                break;
            }
            (name, span) = self.expect_name()?;
        }
        Ok(Some(Declared::Variables(Declaration {
            ty,
            is_final,
            variables,
        })))
    }

    fn reject_unsupported_declarations(&self) -> Result<()> {
        let keyword = match &self.token().kind {
            TokenKind::Symbol(Symbol::At) => return self.unsupported("annotations"),
            TokenKind::Symbol(Symbol::Less) => return self.unsupported("generic types"),
            TokenKind::Keyword(keyword) => *keyword,
            // Words that are only special in front of another name.
            TokenKind::Name(name) => {
                let special = matches!(
                    name.as_str(),
                    "async" | "await" | "defer" | "record" | "sealed" | "trait" | "yield"
                );
                let next = self.ahead(1);
                let applies = !next.newline_before
                    && matches!(next.kind, TokenKind::Name(_) | TokenKind::Keyword(_))
                    && !self.is_keyword_ahead(1, Keyword::In)
                    && !self.is_keyword_ahead(1, Keyword::As)
                    && !self.is_keyword_ahead(1, Keyword::Instanceof);
                if special && applies {
                    return self.unsupported(&format!("`{name}`"));
                }
                return Ok(());
            }
            _ => return Ok(()),
        };
        match keyword {
            Keyword::Class | Keyword::Interface | Keyword::Enum | Keyword::Abstract => {
                self.unsupported("classes")
            }
            Keyword::Import => self.unsupported("imports"),
            Keyword::Package => self.unsupported("packages"),
            Keyword::Static
            | Keyword::Transient
            | Keyword::Volatile
            | Keyword::Native
            | Keyword::Strictfp
            | Keyword::Default => self.unsupported("this modifier"),
            Keyword::Synchronized if !self.is_symbol_ahead(1, Symbol::ParenOpen) => {
                self.unsupported("this modifier")
            }
            _ => Ok(()),
        }
    }

    /// Whether a type in front of a declared name starts here.
    fn type_starts(&self, modified: bool) -> bool {
        if self.is_keyword(Keyword::Void) {
            return true;
        }
        let length = if self.at_primitive(0) {
            1
        } else {
            self.qualified_name_length()
        };
        if length == 0 {
            return false;
        }
        let next = self.ahead(length);
        // `Type[] name` and `Type<...> name`, which `type_ref` reports.
        let array = self.is_symbol_ahead(length, Symbol::BracketOpen)
            && self.is_symbol_ahead(length + 1, Symbol::BracketClose);
        let capitalized = self
            .name_ahead(length - 1)
            .is_some_and(|name| name.starts_with(char::is_uppercase));
        let generic = self.after_type_arguments(length).is_some_and(|end| {
            matches!(
                self.ahead(end).kind,
                TokenKind::Name(_) | TokenKind::String(_)
            ) || (self.is_symbol_ahead(end, Symbol::BracketOpen)
                && self.is_symbol_ahead(end + 1, Symbol::BracketClose))
        });
        if array || generic {
            return true;
        }
        if next.newline_before {
            return false;
        }
        if let TokenKind::String(_) = next.kind {
            return modified || self.at_primitive(0);
        }
        if !matches!(next.kind, TokenKind::Name(_)) {
            return false;
        }
        if self.is_symbol_ahead(length + 1, Symbol::ParenOpen) && !modified {
            // `Type name(...) {` is a method, `call name(...)` is not.
            // `Type name()` without a body is a mistake, and reported as one.
            let empty = self.is_symbol_ahead(length + 2, Symbol::ParenClose);
            return self.at_primitive(0)
                || (capitalized && (empty || self.body_follows(length + 1)));
        }
        // `name other` is a call unless the first name looks like a type.
        modified
            || self.at_primitive(0)
            || capitalized
            || self.is_symbol_ahead(length + 1, Symbol::Assign)
    }

    /// Whether a `{` follows the parentheses that open at `offset`.
    fn body_follows(&self, offset: usize) -> bool {
        let mut open = 0;
        for at in offset.. {
            match self.ahead(at).kind {
                TokenKind::Symbol(Symbol::ParenOpen) => open += 1,
                TokenKind::Symbol(Symbol::ParenClose) => {
                    open -= 1;
                    if open == 0 {
                        return self.is_symbol_ahead(at + 1, Symbol::BraceOpen);
                    }
                }
                TokenKind::End => return false,
                _ => {}
            }
        }
        false
    }

    fn function(
        &mut self,
        name: String,
        name_span: rustgroovy_diagnostics::Span,
        return_type: Option<TypeRef>,
    ) -> Result<Function> {
        self.expect(Symbol::ParenOpen)?;
        let mut params = Vec::new();
        while !self.eat(Symbol::ParenClose) {
            if !params.is_empty() {
                self.expect(Symbol::Comma)?;
            }
            params.push(self.param()?);
        }
        if self.is_keyword(Keyword::Throws) {
            return self.unsupported("`throws`");
        }
        if !self.is_symbol(Symbol::BraceOpen) {
            return Err(Diagnostic::invalid("this method has no body", name_span));
        }
        let body = self.block()?;
        Ok(Function {
            name,
            name_span,
            params,
            return_type,
            body,
        })
    }

    fn param(&mut self) -> Result<Param> {
        if self.is_symbol(Symbol::At) {
            return self.unsupported("annotations");
        }
        let mut is_final = false;
        while self.is_keyword(Keyword::Final) || self.is_keyword(Keyword::Def) {
            is_final |= self.is_keyword(Keyword::Final);
            self.advance();
        }
        if self.is_symbol(Symbol::Ellipsis) {
            return self.unsupported("variable numbers of arguments");
        }
        let untyped = self.name_ahead(0).is_some()
            && !self.is_symbol_ahead(1, Symbol::Dot)
            && !self.is_symbol_ahead(1, Symbol::Less)
            && !self.is_symbol_ahead(1, Symbol::BracketOpen)
            && !self.is_symbol_ahead(1, Symbol::Ellipsis)
            && self.name_ahead(1).is_none();
        let ty = if untyped {
            None
        } else {
            Some(self.type_ref()?)
        };
        if self.is_symbol(Symbol::Ellipsis) {
            return self.unsupported("variable numbers of arguments");
        }
        let (name, span) = self.expect_name()?;
        let default = if self.eat(Symbol::Assign) {
            Some(self.expression()?)
        } else {
            None
        };
        Ok(Param {
            ty,
            is_final,
            name,
            span,
            default,
        })
    }
}
