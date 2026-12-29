use rustgroovy_ast::{
    Case, Catch, Closure, Declaration, Expr, ExprKind, Function, Import, Literal, Param, Script,
    Stmt, StmtKind, TypeRef, Variable,
};
use rustgroovy_diagnostics::Diagnostic;
use rustgroovy_lexer::{Keyword, Symbol, TokenKind};

use crate::{Names, Parser, RECURSION, Result, Yields};

/// What can be declared with a type, `def` or a modifier.
enum Declared {
    Variables(StmtKind),
    Function(Function),
}

impl Parser<'_> {
    pub(crate) fn script(&mut self) -> Result<Script> {
        let mut script = Script {
            statements: Vec::new(),
            functions: Vec::new(),
            classes: Vec::new(),
            captured: Default::default(),
            imports: Vec::new(),
            compilation: Vec::new(),
        };
        while self.token().kind != TokenKind::End {
            if self.eat(Symbol::Semicolon) {
                continue;
            }
            if self.class_starts() {
                script.classes.push(self.class()?);
                self.end_statement()?;
                continue;
            }
            if self.is_keyword(Keyword::Import) {
                script.imports.push(self.import()?);
                self.end_statement()?;
                continue;
            }
            let start = self.span();
            if self.field_starts() {
                let kind = self.field()?;
                let span = self.span_since(start);
                script.statements.push(Stmt { kind, span });
                self.end_statement()?;
                continue;
            }
            match self.declaration()? {
                Some(Declared::Function(function)) => script.functions.push(function),
                Some(Declared::Variables(kind)) => script.statements.push(Stmt {
                    kind,
                    span: self.span_since(start),
                }),
                None => script.statements.push(self.statement()?),
            }
            self.end_statement()?;
        }
        script.compilation = std::mem::take(&mut self.compilation);
        script.captured = self.names.pop().unwrap_or_default().captured;
        Ok(script)
    }

    /// Parses an import, which sema checks.
    fn import(&mut self) -> Result<Import> {
        let start = self.span();
        self.advance();
        let is_static = self.eat_keyword(Keyword::Static);
        let mut name = String::new();
        while let Some(part) = self.name_ahead(0) {
            name += part;
            self.advance();
            if !self.eat(Symbol::Dot) {
                break;
            }
            name.push('.');
            if self.eat(Symbol::Star) {
                name.push('*');
                break;
            }
        }
        let mut alias = None;
        if !name.ends_with('*') && self.eat_keyword(Keyword::As) {
            alias = Some(self.expect_name()?.0);
        }
        if is_static && !name.contains('.') {
            return Err(self.unexpected());
        }
        Ok(Import {
            name,
            is_static,
            alias,
            span: self.span_since(start),
        })
    }

    pub(crate) fn end_statement(&mut self) -> Result<()> {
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

    pub(crate) fn block(&mut self) -> Result<Vec<Stmt>> {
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
            statements.push(self.statement()?);
            if self.is_symbol(Symbol::Arrow) {
                return self.unsupported("this kind of closure parameters");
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
        if let Some(kind) = self.yield_statement()? {
            return Ok(kind);
        }
        match self.declaration()? {
            Some(Declared::Variables(kind)) => return Ok(kind),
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
                return self.expression_statement();
            }
            TokenKind::Symbol(Symbol::ParenOpen) if self.assigns_many() => {
                self.advance();
                let targets = self.expressions()?;
                self.expect(Symbol::ParenClose)?;
                self.expect(Symbol::Assign)?;
                let value = self.statement_expression()?;
                return Ok(StmtKind::AssignMany { targets, value });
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
            Keyword::Switch => {
                let (subject, cases) = self.switch(false)?;
                Ok(StmtKind::Switch { subject, cases })
            }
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
                let start = self.span().start;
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
                let end = message.as_ref().unwrap_or(&condition).span.end;
                let text = self.source[start as usize..end as usize].to_owned();
                Ok(StmtKind::Assert {
                    condition,
                    message,
                    text,
                })
            }
            Keyword::Try => self.try_statement(),
            Keyword::Throw => {
                self.advance();
                Ok(StmtKind::Throw(self.expression()?))
            }
            Keyword::Synchronized => self.unsupported("`synchronized`"),
            _ => self.expression_statement(),
        }
    }

    fn try_statement(&mut self) -> Result<StmtKind> {
        let start = self.span();
        self.advance();
        let mut resources = Vec::new();
        if self.eat(Symbol::ParenOpen) {
            while !self.eat(Symbol::ParenClose) {
                let start = self.span();
                let Some(Declared::Variables(kind)) = self.declaration()? else {
                    return self.unsupported("resources that are not declared here");
                };
                resources.push(Stmt {
                    kind,
                    span: self.span_since(start),
                });
                if !self.is_symbol(Symbol::ParenClose) && !self.token().newline_before {
                    self.expect(Symbol::Semicolon)?;
                }
            }
        }
        let body = self.block()?;
        let mut catches = Vec::new();
        while self.eat_keyword(Keyword::Catch) {
            self.expect(Symbol::ParenOpen)?;
            self.eat_keyword(Keyword::Final);
            self.eat_keyword(Keyword::Def);
            let mut types = Vec::new();
            if !self.is_symbol_ahead(1, Symbol::ParenClose) {
                types.push(self.type_ref()?);
                while self.eat(Symbol::BitOr) {
                    types.push(self.type_ref()?);
                }
            }
            let (name, span) = self.expect_name()?;
            self.use_name(&name);
            self.expect(Symbol::ParenClose)?;
            let body = self.block()?;
            catches.push(Catch {
                types,
                name,
                span,
                body,
            });
        }
        let finally = if self.eat_keyword(Keyword::Finally) {
            Some(self.block()?)
        } else {
            None
        };
        if catches.is_empty() && finally.is_none() && resources.is_empty() {
            let message = "`try` needs `catch` or `finally`";
            return Err(Diagnostic::invalid(message, start));
        }
        Ok(StmtKind::Try {
            resources,
            body,
            catches,
            finally,
        })
    }

    fn expression_statement(&mut self) -> Result<StmtKind> {
        let expr = self.statement_expression()?;
        if self.is_symbol(Symbol::Comma) && matches!(expr.kind, ExprKind::Call { .. }) {
            // `f (a), b` passes two arguments.
            return self.unsupported("calls that start with a parenthesized argument");
        }
        Ok(StmtKind::Expr(expr))
    }

    /// The offset of the bracket that closes the one at `offset`.
    pub(crate) fn closing(&self, offset: usize) -> Option<usize> {
        self.closing_from(self.at + offset).map(|at| at - self.at)
    }

    /// The index of the bracket that closes the one at `index`.
    pub(crate) fn closing_from(&self, index: usize) -> Option<usize> {
        let mut open = 0;
        for at in index.. {
            match self.tokens.get(at)?.kind {
                TokenKind::Symbol(
                    Symbol::ParenOpen | Symbol::BracketOpen | Symbol::SafeIndex | Symbol::BraceOpen,
                ) => open += 1,
                TokenKind::Symbol(
                    Symbol::ParenClose | Symbol::BracketClose | Symbol::BraceClose,
                ) => {
                    open -= 1;
                    if open == 0 {
                        return Some(at);
                    }
                }
                TokenKind::End => return None,
                _ => {}
            }
        }
        None
    }

    /// Whether the `{` here starts a closure: it has parameters, or it is
    /// called or asked for a member right away.
    fn is_closure(&self) -> bool {
        if self.closure_has_params() {
            return true;
        }
        self.closing(0).is_some_and(|end| {
            !self.ahead(end + 1).newline_before
                && (self.is_symbol_ahead(end + 1, Symbol::ParenOpen)
                    || self.is_symbol_ahead(end + 1, Symbol::Dot))
        })
    }

    /// Whether there are closure parameters after the `{` here.
    fn closure_has_params(&self) -> bool {
        let mut at = 1;
        let mut group = None;
        loop {
            let token = self.ahead(at);
            match token.kind {
                // In `f = (a, b) -> a + b`, the arrow belongs to a lambda.
                TokenKind::Symbol(Symbol::Arrow) => {
                    return group != Some(at - 1);
                }
                TokenKind::End | TokenKind::Symbol(Symbol::BraceClose | Symbol::Semicolon) => {
                    return false;
                }
                TokenKind::Symbol(Symbol::ParenOpen | Symbol::BracketOpen | Symbol::BraceOpen) => {
                    let is_list = self.is_symbol_ahead(at, Symbol::ParenOpen)
                        && matches!(self.ahead(at + 1).kind, TokenKind::Name(_))
                        && self.is_symbol_ahead(at + 2, Symbol::Comma);
                    match self.closing(at) {
                        Some(end) => at = end,
                        None => return false,
                    }
                    if is_list {
                        group = Some(at);
                    }
                }
                _ if at > 1
                    && token.newline_before
                    && !self.is_symbol_ahead(at - 1, Symbol::Comma)
                    && !self.is_symbol_ahead(at - 1, Symbol::Assign) =>
                {
                    return false;
                }
                _ => {}
            }
            at += 1;
        }
    }

    /// Parses a closure from its `{` on.
    pub(crate) fn closure(&mut self) -> Result<Closure> {
        let has_params = self.closure_has_params();
        self.names.push(Names::default());
        self.expect(Symbol::BraceOpen)?;
        let params = if has_params {
            let mut params = Vec::new();
            while !self.eat(Symbol::Arrow) {
                if !params.is_empty() {
                    self.expect(Symbol::Comma)?;
                }
                params.push(self.param()?);
                if !self.is_symbol(Symbol::Arrow) && !self.is_symbol(Symbol::Comma) {
                    // Groovy takes `{ f = (x) -> x }` for a closure with `f`.
                    return self.unsupported("a lambda at the start of a closure");
                }
            }
            Some(params)
        } else {
            None
        };
        let body = self.statements()?;
        self.expect(Symbol::BraceClose)?;
        Ok(self.finish_closure(params, body))
    }

    /// Parses `x -> ...` or `(x, y) -> ...`.
    pub(crate) fn lambda(&mut self) -> Result<Closure> {
        self.names.push(Names::default());
        let mut params = Vec::new();
        if self.eat(Symbol::ParenOpen) {
            while !self.eat(Symbol::ParenClose) {
                if !params.is_empty() {
                    self.expect(Symbol::Comma)?;
                }
                params.push(self.param()?);
            }
        } else {
            params.push(self.param()?);
        }
        self.expect(Symbol::Arrow)?;
        let body = if self.is_symbol(Symbol::BraceOpen) {
            self.block()?
        } else {
            let expr = self.expression()?;
            let span = expr.span;
            let kind = StmtKind::Expr(expr);
            vec![Stmt { kind, span }]
        };
        Ok(self.finish_closure(Some(params), body))
    }

    /// Passes the names of a closure on to the code around it.
    fn finish_closure(&mut self, params: Option<Vec<Param>>, body: Vec<Stmt>) -> Closure {
        let Names {
            mut used, captured, ..
        } = self.names.pop().unwrap_or_default();
        used.extend(captured.iter().cloned());
        if params.is_none() {
            // This is always the closure's own parameter.
            used.remove("it");
        }
        if let Some(outer) = self.names.last_mut() {
            outer.captured.extend(used.iter().cloned());
        }
        Closure {
            params,
            body,
            names: used,
            captured,
        }
    }

    /// Whether this is `(a, b) = ...`.
    fn assigns_many(&self) -> bool {
        self.closing(0).is_some_and(|end| {
            self.is_symbol_ahead(end + 1, Symbol::Assign)
                && (1..end).any(|at| self.is_symbol_ahead(at, Symbol::Comma))
        })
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
                let Declared::Variables(kind) = declared else {
                    return Err(self.unexpected());
                };
                let span = self.span_since(start);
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
        let length = self.after_dimensions(length);
        let ty = if length > 0 && self.name_ahead(length).is_some() {
            Some(self.type_ref()?)
        } else {
            None
        };
        let follows =
            self.is_keyword_ahead(1, Keyword::In) || self.is_symbol_ahead(1, Symbol::Colon);
        if self.name_ahead(0).is_some() && follows {
            let (name, span) = self.expect_name()?;
            self.use_name(&name);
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

    /// Parses a `switch` as a value or as a statement.
    pub(crate) fn switch(&mut self, is_value: bool) -> Result<(Expr, Vec<Case>)> {
        let depth = self.depth;
        self.deepen(RECURSION)?;
        self.advance();
        let subject = self.condition()?;
        let open = self.span();
        self.expect(Symbol::BraceOpen)?;
        let mut cases: Vec<Case> = Vec::new();
        let mut default = None;
        let mut has_arrows = None;
        while !self.eat(Symbol::BraceClose) {
            let start = self.span();
            if let Some(span) = default {
                let second = self.is_keyword(Keyword::Default);
                let span = if second { start } else { span };
                return Err(Diagnostic::invalid("`default` must be the last case", span));
            }
            let mut values = Vec::new();
            if self.eat_keyword(Keyword::Case) {
                let arrow = self.arrow_of_case();
                let outer = std::mem::replace(&mut self.case_arrow, arrow);
                values.push(self.expression()?);
                while self.eat(Symbol::Comma) {
                    values.push(self.expression()?);
                }
                self.case_arrow = outer;
            } else if self.eat_keyword(Keyword::Default) {
                default = Some(start);
            } else {
                return Err(self.unexpected().with_help("expected `case`"));
            }
            let is_arrow = self.is_symbol(Symbol::Arrow);
            if *has_arrows.get_or_insert(is_arrow) != is_arrow {
                let message = "`->` and `:` cannot be used together";
                return Err(Diagnostic::invalid(message, self.span()));
            }
            let body = if is_arrow {
                self.advance();
                self.switch_arm(is_value)?
            } else {
                self.expect(Symbol::Colon)?;
                if is_value {
                    self.yielding(Yields::Value, Self::statements)?
                } else {
                    self.statements()?
                }
            };
            if is_value && is_arrow && !completes(&body) {
                return Err(Diagnostic::invalid("`yield` or `throw` is expected", start));
            }
            // All values but the last have no body and go on with the next one.
            let mut values: Vec<_> = values.into_iter().map(Some).collect();
            let last = values.pop().flatten();
            cases.extend(values.into_iter().map(|value| Case {
                value,
                body: Vec::new(),
            }));
            cases.push(Case { value: last, body });
        }
        if is_value && !cases.last().is_some_and(|case| completes(&case.body)) {
            let message = if cases.is_empty() {
                "`case` or `default` branches are expected"
            } else {
                "`yield` or `throw` is expected"
            };
            return Err(Diagnostic::invalid(message, open));
        }
        self.depth = depth;
        Ok((subject, cases))
    }

    /// Parses what follows `->` in a `switch`.
    fn switch_arm(&mut self, is_value: bool) -> Result<Vec<Stmt>> {
        let yields = if is_value {
            Yields::Value
        } else {
            Yields::Last(self.depth + RECURSION)
        };
        let mut body = if self.is_symbol(Symbol::BraceOpen) && !self.is_closure() {
            self.yielding(yields, Self::block)?
        } else if is_value && self.is_keyword(Keyword::Switch) {
            let value = self.expression()?;
            let span = value.span;
            let kind = StmtKind::Expr(value);
            self.end_statement()?;
            vec![Stmt { kind, span }]
        } else {
            let statement = self.yielding(yields, Self::statement)?;
            self.end_statement()?;
            vec![statement]
        };
        while self.eat(Symbol::Semicolon) {}
        if is_value {
            if let [Stmt { kind, .. }] = &mut body[..]
                && let StmtKind::Expr(value) = kind
            {
                *kind = StmtKind::Yield(value.clone());
            }
            return Ok(body);
        }
        let ends = body.last().is_some_and(|last| {
            matches!(
                last.kind,
                StmtKind::Break(_)
                    | StmtKind::Continue(_)
                    | StmtKind::Return(_)
                    | StmtKind::Throw(_)
            )
        });
        if !ends {
            let kind = StmtKind::Break(None);
            let span = self.span();
            body.push(Stmt { kind, span });
        }
        Ok(body)
    }

    /// Parses code in which `yield` has this meaning.
    fn yielding<T>(
        &mut self,
        yields: Yields,
        parse: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let swap = |parser: &mut Self, yields| {
            let names = parser.names.last_mut();
            names.map_or(yields, |names| std::mem::replace(&mut names.yields, yields))
        };
        let outer = swap(self, yields);
        let parsed = parse(self);
        swap(self, outer);
        parsed
    }

    /// Parses `yield value`, or takes nothing if `yield` is a name here.
    fn yield_statement(&mut self) -> Result<Option<StmtKind>> {
        let yields = self.names.last().map(|names| names.yields);
        let yields = yields.unwrap_or_default();
        let next = self.ahead(1);
        let has_value = !next.newline_before
            && match next.kind {
                TokenKind::Symbol(symbol) => matches!(
                    symbol,
                    Symbol::ParenOpen
                        | Symbol::BracketOpen
                        | Symbol::BraceOpen
                        | Symbol::Minus
                        | Symbol::Plus
                        | Symbol::Not
                        | Symbol::BitNot
                ),
                TokenKind::Keyword(Keyword::In | Keyword::As | Keyword::Instanceof)
                | TokenKind::End => false,
                _ => true,
            };
        if matches!(yields, Yields::Nothing) || self.name_ahead(0) != Some("yield") || !has_value {
            return Ok(None);
        }
        if let Yields::Last(depth) = yields
            && depth != self.depth
        {
            return self.unsupported("`yield` at this place in a switch statement");
        }
        self.advance();
        let value = self.expression()?;
        if let Yields::Last(_) = yields {
            let mut after = 0;
            while self.is_symbol_ahead(after, Symbol::Semicolon) {
                after += 1;
            }
            if !self.is_symbol_ahead(after, Symbol::BraceClose) && !self.token().newline_before {
                return self.unsupported("code after `yield` in a switch statement");
            }
            return Ok(Some(StmtKind::Expr(value)));
        }
        Ok(Some(StmtKind::Yield(value)))
    }

    /// The token `->` that follows the values of a `case`, or 0.
    fn arrow_of_case(&self) -> usize {
        let mut at = 0;
        let mut conditions = 0;
        loop {
            match self.ahead(at).kind {
                TokenKind::Symbol(Symbol::Arrow) => return self.at + at,
                TokenKind::Symbol(Symbol::Question) => conditions += 1,
                TokenKind::Symbol(Symbol::Colon) if conditions > 0 => conditions -= 1,
                TokenKind::End | TokenKind::Symbol(Symbol::Colon | Symbol::Semicolon) => return 0,
                TokenKind::Symbol(Symbol::ParenOpen | Symbol::BracketOpen | Symbol::BraceOpen) => {
                    match self.closing(at) {
                        Some(end) => at = end,
                        None => return 0,
                    }
                }
                _ => {}
            }
            at += 1;
        }
    }

    /// Whether `@Field` comes next.
    fn field_starts(&self) -> bool {
        let is_name = |at, name| self.name_ahead(at) == Some(name);
        self.is_symbol(Symbol::At)
            && (is_name(1, "Field")
                || is_name(1, "groovy") && is_name(3, "transform") && is_name(5, "Field"))
    }

    /// Parses a declaration with `@Field`.
    fn field(&mut self) -> Result<StmtKind> {
        let start = self.at;
        let span = self.span();
        let Some(annotation) = self.annotation()? else {
            unreachable!("only called for `@Field`")
        };
        self.harmless_annotations()?;
        let mut is_static = false;
        let mut is_final = false;
        loop {
            match self.token().kind {
                TokenKind::Keyword(Keyword::Static) => is_static = true,
                TokenKind::Keyword(Keyword::Final) => is_final = true,
                TokenKind::Keyword(Keyword::Public | Keyword::Protected | Keyword::Private) => {}
                _ => break,
            }
            self.advance();
        }
        match self.declaration_since(start)? {
            Some(Declared::Variables(StmtKind::Declare(mut declaration))) => {
                declaration.is_final |= is_final;
                Ok(StmtKind::Field {
                    annotation: annotation.ty,
                    is_static,
                    declaration,
                })
            }
            _ => Err(Diagnostic::invalid(
                "@Field needs a declaration of variables",
                span,
            )),
        }
    }

    /// Parses a declaration, or takes nothing if none starts here.
    fn declaration(&mut self) -> Result<Option<Declared>> {
        self.declaration_since(self.at)
    }

    /// Parses a declaration whose first tokens, from `start` on, may be taken.
    fn declaration_since(&mut self, start: usize) -> Result<Option<Declared>> {
        self.harmless_annotations()?;
        self.reject_unsupported_declarations()?;

        let mut is_final = false;
        let mut has_visibility = false;
        let mut is_private = false;
        loop {
            match self.token().kind {
                TokenKind::Keyword(Keyword::Final) => is_final = true,
                // In a script only `private` matters for a method, beside categories.
                TokenKind::Keyword(Keyword::Public | Keyword::Protected | Keyword::Private) => {
                    has_visibility = true;
                    is_private = self.is_keyword(Keyword::Private);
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
            return self
                .declare_many(is_final)
                .map(|kind| Some(Declared::Variables(kind)));
        }
        let modified = self.at > start;
        let type_params = if modified {
            self.type_params()?
        } else {
            Vec::new()
        };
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
            let mut function = self.function(name, name_span, ty, type_params)?;
            if function.body.is_none() {
                return Err(Diagnostic::invalid("this method has no body", name_span));
            }
            function.is_private = is_private;
            return Ok(Some(Declared::Function(function)));
        }
        if !type_params.is_empty() {
            return Err(self.unexpected());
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
            self.use_name(&name);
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
        Ok(Some(Declared::Variables(StmtKind::Declare(Declaration {
            ty,
            is_final,
            variables,
        }))))
    }

    /// Parses `(a, int b) = value`.
    fn declare_many(&mut self, is_final: bool) -> Result<StmtKind> {
        self.expect(Symbol::ParenOpen)?;
        let mut variables = Vec::new();
        loop {
            if self.is_symbol(Symbol::Star) {
                return self.unsupported("a variable for the rest of a list");
            }
            let mut variable = self.param()?;
            let is_rest = self.tokens[self.at - 2].kind == TokenKind::Symbol(Symbol::Ellipsis);
            if variable.default.is_some() || is_rest {
                return Err(Diagnostic::invalid("expected a name", variable.span));
            }
            variable.is_final |= is_final;
            variables.push(variable);
            if self.eat(Symbol::ParenClose) {
                break;
            }
            self.expect(Symbol::Comma)?;
        }
        self.expect(Symbol::Assign)?;
        let value = self.statement_expression()?;
        Ok(StmtKind::DeclareMany { variables, value })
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
                Err(Diagnostic::invalid(
                    "classes can only be declared at the top level and in other classes",
                    self.span(),
                ))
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
    pub(crate) fn type_starts(&self, modified: bool) -> bool {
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
        // `Type[] name` and `Type<...> name`
        let dimensions = self.after_dimensions(length);
        let array = dimensions > length
            && matches!(
                self.ahead(dimensions).kind,
                TokenKind::Name(_) | TokenKind::String(_)
            );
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

    pub(crate) fn param(&mut self) -> Result<Param> {
        self.harmless_annotations()?;
        let mut is_final = false;
        while self.is_keyword(Keyword::Final) || self.is_keyword(Keyword::Def) {
            is_final |= self.is_keyword(Keyword::Final);
            self.advance();
        }
        let untyped = self.name_ahead(0).is_some()
            && !self.is_symbol_ahead(1, Symbol::Dot)
            && !self.is_symbol_ahead(1, Symbol::Less)
            && !self.is_symbol_ahead(1, Symbol::BracketOpen)
            && !self.is_symbol_ahead(1, Symbol::Ellipsis)
            && self.name_ahead(1).is_none();
        let start = self.span();
        let ty = if untyped || self.is_symbol(Symbol::Ellipsis) {
            None
        } else {
            Some(self.type_ref()?)
        };
        let is_rest = self.eat(Symbol::Ellipsis);
        let ty = match (ty, is_rest) {
            (ty, false) => ty,
            (ty, true) => {
                let element = ty.map_or("Object".into(), |ty: TypeRef| ty.name);
                let name = format!("{element}[]");
                let span = self.span_since(start);
                Some(TypeRef { name, span })
            }
        };
        let (name, span) = self.expect_name()?;
        self.use_name(&name);
        let default = if self.eat(Symbol::Assign) {
            Some(self.expression()?)
        } else {
            None
        };
        if is_rest && !self.is_symbol(Symbol::ParenClose) && !self.is_symbol(Symbol::Arrow) {
            let message = "only the last parameter can take any number of arguments";
            return Err(Diagnostic::invalid(message, span));
        }
        Ok(Param {
            ty,
            is_final,
            name,
            span,
            default,
        })
    }
}

/// Whether a body of a switch expression always ends with a value or an
/// exception.
fn completes(body: &[Stmt]) -> bool {
    let Some(last) = body.last() else {
        return false;
    };
    match &last.kind {
        StmtKind::Yield(_) | StmtKind::Throw(_) => true,
        StmtKind::Block(body) => completes(body),
        StmtKind::If {
            then,
            otherwise: Some(otherwise),
            ..
        } => completes(std::slice::from_ref(then)) && completes(std::slice::from_ref(otherwise)),
        StmtKind::While { condition, .. } => {
            condition.kind == ExprKind::Literal(Literal::Boolean(true))
        }
        StmtKind::Switch { cases, .. } => cases
            .last()
            .is_some_and(|case| case.value.is_none() && completes(&case.body)),
        StmtKind::Try {
            body,
            catches,
            finally,
            ..
        } => {
            finally.as_deref().is_some_and(completes)
                || completes(body) && catches.iter().all(|catch| completes(&catch.body))
        }
        _ => false,
    }
}
