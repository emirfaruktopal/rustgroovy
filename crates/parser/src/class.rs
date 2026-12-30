//! Classes, interfaces and enums.

use rustgroovy_ast::{
    Annotation, Class, ClassKind, EnumConstant, Expr, Function, Member, Modifiers, Record,
    TypeParam, TypeRef, Variable, Visibility,
};
use rustgroovy_diagnostics::{Diagnostic, Span};
use rustgroovy_lexer::{Keyword, Symbol, TokenKind};

use crate::{Names, Parser, RECURSION, Result};

/// A type parameter and everything else in front of the body of a class.
type Header = (Vec<TypeParam>, Option<TypeRef>, Vec<TypeRef>);

impl Parser<'_> {
    /// Whether a class is declared here.
    pub(crate) fn class_starts(&self) -> bool {
        use Keyword::{
            Abstract, Class, Enum, Final, Interface, Private, Protected, Public, Static,
        };
        let mut at = 0;
        while self.is_symbol_ahead(at, Symbol::At) && self.name_ahead(at + 1).is_some() {
            at += 2;
            while self.is_symbol_ahead(at, Symbol::Dot) && self.name_ahead(at + 1).is_some() {
                at += 2;
            }
            if self.is_symbol_ahead(at, Symbol::ParenOpen) {
                at = self.closing(at).map_or(at, |end| end + 1);
            }
        }
        loop {
            match self.ahead(at).kind {
                TokenKind::Keyword(Class | Interface | Enum) => return true,
                TokenKind::Name(ref name) if name == "record" => return self.record_starts(at),
                TokenKind::Name(ref name) if name == "trait" => {
                    return matches!(self.ahead(at + 1).kind, TokenKind::Name(_));
                }
                TokenKind::Keyword(Abstract | Final | Private | Protected | Public | Static) => {
                    at += 1;
                }
                _ => return false,
            }
        }
    }

    /// Whether the name at `offset` declares a record.
    fn record_starts(&self, offset: usize) -> bool {
        self.name_ahead(offset) == Some("record")
            && self.name_ahead(offset + 1).is_some()
            && (self.is_symbol_ahead(offset + 2, Symbol::ParenOpen)
                || self.is_symbol_ahead(offset + 2, Symbol::Less))
    }

    /// Takes annotations that do not change what the code does. Others are
    /// not supported here.
    pub(crate) fn harmless_annotations(&mut self) -> Result<()> {
        while self.is_symbol(Symbol::At) {
            let start = self.at;
            if self.annotation()?.is_some() {
                self.at = start;
                return self.unsupported("annotations");
            }
        }
        Ok(())
    }

    /// Takes an annotation. Returns it if it could change its class.
    pub(crate) fn annotation(&mut self) -> Result<Option<Annotation>> {
        self.expect(Symbol::At)?;
        let ty = self.type_ref()?;
        let name = ty.name.strip_prefix("java.lang.").unwrap_or(&ty.name);
        let name = name.strip_prefix("groovy.transform.").unwrap_or(name);
        let is_compilation = matches!(name, "CompileStatic" | "CompileDynamic" | "TypeChecked");
        let is_harmless = matches!(
            name,
            "DelegatesTo"
                | "Deprecated"
                | "FunctionalInterface"
                | "SafeVarargs"
                | "SuppressWarnings"
        );
        if !is_compilation && !is_harmless {
            let mut args = Vec::new();
            if self.is_symbol(Symbol::ParenOpen) {
                if !matches!(name, "ToString" | "EqualsAndHashCode" | "TupleConstructor") {
                    return self.unsupported("the arguments of this annotation");
                }
                self.advance();
                while !self.eat(Symbol::ParenClose) {
                    if !args.is_empty() {
                        self.expect(Symbol::Comma)?;
                    }
                    let (name, _) = self.expect_name()?;
                    self.expect(Symbol::Assign)?;
                    args.push((name, self.expression()?));
                }
            }
            return Ok(Some(Annotation { ty, args }));
        }
        if self.is_symbol(Symbol::ParenOpen)
            && let Some(end) = self.closing(0)
        {
            self.at += end + 1;
        }
        if is_compilation {
            self.compilation.push(ty);
        }
        Ok(None)
    }

    /// Takes the modifiers in front of a class or member.
    fn modifiers(&mut self) -> Result<Modifiers> {
        let mut modifiers = Modifiers::default();
        loop {
            let visibility = match self.token().kind {
                TokenKind::Symbol(Symbol::At) if self.name_ahead(1) == Some("Override") => {
                    self.advance();
                    self.advance();
                    modifiers.overrides = true;
                    continue;
                }
                TokenKind::Symbol(Symbol::At) if !self.is_keyword_ahead(1, Keyword::Interface) => {
                    self.harmless_annotations()?;
                    continue;
                }
                TokenKind::Keyword(Keyword::Public) => Visibility::Public,
                TokenKind::Keyword(Keyword::Protected) => Visibility::Protected,
                TokenKind::Keyword(Keyword::Private) => Visibility::Private,
                TokenKind::Keyword(
                    keyword @ (Keyword::Static
                    | Keyword::Final
                    | Keyword::Abstract
                    | Keyword::Default),
                ) => {
                    let modifier = match keyword {
                        Keyword::Static => &mut modifiers.is_static,
                        Keyword::Final => &mut modifiers.is_final,
                        Keyword::Abstract => &mut modifiers.is_abstract,
                        _ => &mut modifiers.is_default,
                    };
                    if std::mem::replace(modifier, true) {
                        return Err(self.unexpected());
                    }
                    self.advance();
                    continue;
                }
                TokenKind::Keyword(
                    Keyword::Synchronized
                    | Keyword::Transient
                    | Keyword::Volatile
                    | Keyword::Native
                    | Keyword::Strictfp,
                ) => return self.unsupported("this modifier"),
                _ => return Ok(modifiers),
            };
            if modifiers.visibility.is_some() {
                return Err(self.unexpected());
            }
            modifiers.visibility = Some(visibility);
            self.advance();
        }
    }

    /// Parses a class with its annotations and modifiers.
    pub(crate) fn class(&mut self) -> Result<Class> {
        let mut annotations = Vec::new();
        while self.is_symbol(Symbol::At) && !self.is_keyword_ahead(1, Keyword::Interface) {
            annotations.extend(self.annotation()?);
        }
        let modifiers = self.modifiers()?;
        let mut class = self.class_after(modifiers)?;
        class.annotations = annotations;
        Ok(class)
    }

    fn class_after(&mut self, modifiers: Modifiers) -> Result<Class> {
        let is_record = self.record_starts(0);
        let kind = match self.advance().kind {
            TokenKind::Name(_) if is_record => ClassKind::Class,
            TokenKind::Keyword(Keyword::Interface) => ClassKind::Interface,
            TokenKind::Keyword(Keyword::Enum) => ClassKind::Enum,
            TokenKind::Name(_) => ClassKind::Trait,
            _ => ClassKind::Class,
        };
        let (name, name_span) = self.expect_name()?;
        let mut early_params = Vec::new();
        let mut record = None;
        if is_record {
            if modifiers.is_abstract {
                let message = format!("Record '{name}' must not be abstract");
                return Err(Diagnostic::invalid(message, name_span));
            }
            early_params = self.type_params()?;
            let mut components = Vec::new();
            self.names.push(Names::default());
            self.expect(Symbol::ParenOpen)?;
            while !self.eat(Symbol::ParenClose) {
                if !components.is_empty() {
                    self.expect(Symbol::Comma)?;
                }
                components.push(self.param()?);
            }
            self.leave_code();
            record = Some(Record {
                components,
                compact: None,
            });
        }
        let (mut type_params, superclass, interfaces) = self.class_header(kind)?;
        if is_record {
            type_params = early_params;
            if let Some(ty) = superclass {
                let message = "No extends clause allowed for record declaration";
                return Err(Diagnostic::invalid(message, ty.span));
            }
        }
        let class = Class {
            kind,
            modifiers,
            name,
            name_span,
            type_params,
            superclass,
            interfaces,
            constants: Vec::new(),
            members: Vec::new(),
            names: Default::default(),
            annotations: Vec::new(),
            record,
        };
        self.class_body(class)
    }

    fn class_header(&mut self, kind: ClassKind) -> Result<Header> {
        let type_params = self.type_params()?;
        let mut superclass = None;
        let mut interfaces = Vec::new();
        loop {
            // Like Groovy, a trait has the one after `extends` last.
            let mut at = interfaces.len();
            let list = if self.eat_keyword(Keyword::Extends) {
                if kind == ClassKind::Class && superclass.is_none() {
                    superclass = Some(self.type_ref()?);
                    continue;
                }
                matches!(kind, ClassKind::Interface | ClassKind::Trait)
            } else if self.eat_keyword(Keyword::Implements) {
                at = 0;
                kind != ClassKind::Interface
            } else {
                break;
            };
            // A trait lists other traits after `extends` and interfaces after
            // `implements`.
            if !list || (!interfaces.is_empty() && kind != ClassKind::Trait) {
                return Err(self.unexpected());
            }
            interfaces.insert(at, self.type_ref()?);
            while self.eat(Symbol::Comma) {
                at += 1;
                interfaces.insert(at, self.type_ref()?);
            }
        }
        if self.name_ahead(0) == Some("permits") {
            return self.unsupported("sealed classes");
        }
        Ok((type_params, superclass, interfaces))
    }

    /// Parses type parameters such as `<K, V extends List<K>>`, if there are
    /// any.
    pub(crate) fn type_params(&mut self) -> Result<Vec<TypeParam>> {
        let mut params = Vec::new();
        if !self.eat(Symbol::Less) {
            return Ok(params);
        }
        loop {
            let name = self.expect_name()?.0;
            let mut bound = None;
            if self.eat_keyword(Keyword::Extends) {
                bound = Some(self.type_ref()?);
                while self.eat(Symbol::BitAnd) {
                    self.type_ref()?;
                }
            }
            params.push(TypeParam { name, bound });
            if self.eat(Symbol::Greater) {
                return Ok(params);
            }
            self.expect(Symbol::Comma)?;
        }
    }

    /// Parses the body of an anonymous class.
    pub(crate) fn anonymous_class(&mut self, span: Span) -> Result<Class> {
        // Its name is its number in the class around it.
        let count = self.anonymous.last_mut().expect("the script has a count");
        *count += 1;
        let name = count.to_string();
        let class = self.class_body(Class {
            kind: ClassKind::Class,
            modifiers: Modifiers::default(),
            name,
            name_span: span,
            type_params: Vec::new(),
            superclass: None,
            interfaces: Vec::new(),
            constants: Vec::new(),
            members: Vec::new(),
            names: Default::default(),
            annotations: Vec::new(),
            record: None,
        })?;
        // It shares the variables around it like a closure.
        if let Some(outer) = self.names.last_mut() {
            outer.captured.extend(class.names.iter().cloned());
        }
        Ok(class)
    }

    fn class_body(&mut self, mut class: Class) -> Result<Class> {
        let depth = self.depth;
        self.deepen(RECURSION)?;
        self.names.push(Names::default());
        self.anonymous.push(0);
        self.expect(Symbol::BraceOpen)?;
        if class.kind == ClassKind::Enum {
            class.constants = self.enum_constants()?;
        }
        loop {
            while self.eat(Symbol::Semicolon) {}
            if self.eat(Symbol::BraceClose) {
                break;
            }
            if let Some(record) = &mut class.record
                && self.name_ahead(0) == Some(&class.name)
                && self.is_symbol_ahead(1, Symbol::BraceOpen)
            {
                self.advance();
                let end = self.closing(0).map_or(self.at, |end| self.at + end);
                let code = &self.tokens[self.at..end];
                if code
                    .iter()
                    .any(|t| t.kind == TokenKind::Keyword(Keyword::Return))
                {
                    return self.unsupported("`return` in this kind of constructor");
                }
                if record.compact.is_some() {
                    return Err(self.unexpected());
                }
                self.names.push(Names::default());
                let body = self.block()?;
                record.compact = Some((body, self.leave_code()));
                continue;
            }
            self.class_member(&class.name, &mut class.members)?;
        }
        self.anonymous.pop();
        let Names {
            mut used, captured, ..
        } = self.names.pop().unwrap_or_default();
        used.extend(captured);
        class.names = used;
        self.depth = depth;
        Ok(class)
    }

    fn enum_constants(&mut self) -> Result<Vec<EnumConstant>> {
        let mut constants = Vec::new();
        loop {
            self.harmless_annotations()?;
            let next_ends = matches!(
                self.ahead(1).kind,
                TokenKind::Symbol(
                    Symbol::Comma
                        | Symbol::Semicolon
                        | Symbol::BraceClose
                        | Symbol::BraceOpen
                        | Symbol::ParenOpen
                )
            ) || self.ahead(1).newline_before;
            if self.name_ahead(0).is_none() || !next_ends {
                return Ok(constants);
            }
            let (name, span) = self.expect_name()?;
            let args = if self.is_symbol(Symbol::ParenOpen) {
                self.arguments()?
            } else {
                Vec::new()
            };
            let body = if self.is_symbol(Symbol::BraceOpen) {
                Some(Box::new(self.anonymous_class(span)?))
            } else {
                None
            };
            constants.push(EnumConstant {
                name,
                span,
                args,
                body,
            });
            if !self.eat(Symbol::Comma) {
                if !self.is_symbol(Symbol::BraceClose) && !self.token().newline_before {
                    self.expect(Symbol::Semicolon)?;
                }
                return Ok(constants);
            }
        }
    }

    /// Parses a member and adds it, or several for `def a, b`.
    fn class_member(&mut self, class: &str, members: &mut Vec<Member>) -> Result<()> {
        let start = self.at;
        let modifiers = self.modifiers()?;
        if self.is_symbol(Symbol::BraceOpen) {
            let mut plain = modifiers;
            plain.is_static = false;
            if plain != Modifiers::default() {
                return Err(self.unexpected());
            }
            self.names.push(Names::default());
            let body = self.block()?;
            members.push(Member::Initializer {
                is_static: modifiers.is_static,
                body,
                captured: self.leave_code(),
            });
            return Ok(());
        }
        match &self.token().kind {
            TokenKind::Keyword(Keyword::Class | Keyword::Interface | Keyword::Enum) => {
                let inner = self.class_after(modifiers)?;
                members.push(Member::Class(inner));
                return self.end_statement();
            }
            TokenKind::Symbol(Symbol::At) => return self.unsupported("annotations"),
            TokenKind::Name(_) if self.record_starts(0) => {
                let inner = self.class_after(modifiers)?;
                members.push(Member::Class(inner));
                return self.end_statement();
            }
            TokenKind::Name(name)
                if matches!(name.as_str(), "record" | "trait" | "sealed")
                    && self.name_ahead(1).is_some() =>
            {
                let name = name.clone();
                return self.unsupported(&format!("`{name}`"));
            }
            _ => {}
        }
        if self.name_ahead(0) == Some(class) && self.is_symbol_ahead(1, Symbol::ParenOpen) {
            let (name, name_span) = self.expect_name()?;
            let constructor = self.function(name, name_span, None, Vec::new())?;
            if constructor.body.is_none() {
                return Err(Diagnostic::invalid(
                    "this constructor has no body",
                    name_span,
                ));
            }
            members.push(Member::Constructor(modifiers, constructor));
            return self.end_statement();
        }
        let is_def = self.eat_keyword(Keyword::Def)
            || (self.name_ahead(0) == Some("var") && self.name_ahead(1).is_some() && {
                self.advance();
                true
            });
        let type_params = self.type_params()?;
        let has_prefix = self.at > start;
        let ty = if self.type_starts(true) {
            Some(self.type_ref()?)
        } else {
            None
        };
        if ty.is_none() && !has_prefix {
            return Err(self.unexpected().with_help("expected a field or method"));
        }
        if is_def && ty.is_some() && type_params.is_empty() {
            return Err(self.unexpected());
        }
        if matches!(self.token().kind, TokenKind::String(_)) {
            return self.unsupported("method names in quotes");
        }
        let (mut name, mut span) = self.expect_name()?;
        if self.is_symbol(Symbol::ParenOpen) {
            let method = self.function(name, span, ty, type_params)?;
            members.push(Member::Method(modifiers, method));
            return self.end_statement();
        }
        if let Some(ty) = &ty
            && ty.name == "void"
        {
            return Err(Diagnostic::invalid("a field cannot be void", ty.span));
        }
        loop {
            let value = if self.eat(Symbol::Assign) {
                Some(self.statement_expression()?)
            } else {
                None
            };
            members.push(Member::Field {
                modifiers,
                ty: ty.clone(),
                variable: Variable { name, span, value },
            });
            if !self.eat(Symbol::Comma) {
                return self.end_statement();
            }
            (name, span) = self.expect_name()?;
        }
    }

    /// Parses a method or constructor from its parameters on.
    pub(crate) fn function(
        &mut self,
        name: String,
        name_span: Span,
        return_type: Option<TypeRef>,
        type_params: Vec<TypeParam>,
    ) -> Result<Function> {
        self.names.push(Names::default());
        self.expect(Symbol::ParenOpen)?;
        let mut params = Vec::new();
        while !self.eat(Symbol::ParenClose) {
            if !params.is_empty() {
                self.expect(Symbol::Comma)?;
            }
            params.push(self.param()?);
        }
        let mut throws = Vec::new();
        if self.eat_keyword(Keyword::Throws) {
            throws.push(self.type_ref()?);
            while self.eat(Symbol::Comma) {
                throws.push(self.type_ref()?);
            }
        }
        // `default` on the next line starts another method.
        if self.is_keyword(Keyword::Default) && !self.token().newline_before {
            return self.unsupported("annotations");
        }
        let body = if self.is_symbol(Symbol::BraceOpen) {
            Some(self.block()?)
        } else {
            None
        };
        Ok(Function {
            is_private: false,
            name,
            name_span,
            params,
            return_type,
            type_params,
            throws,
            body,
            captured: self.leave_code(),
        })
    }

    /// Leaves the code of a method. Returns the names that its closures use,
    /// and passes all names on to the class around it.
    fn leave_code(&mut self) -> std::collections::BTreeSet<String> {
        let Names { used, captured, .. } = self.names.pop().unwrap_or_default();
        if let Some(outer) = self.names.last_mut() {
            outer.used.extend(used);
            outer.used.extend(captured.iter().cloned());
        }
        captured
    }

    /// Parses what follows `new`.
    pub(crate) fn creation(&mut self) -> Result<rustgroovy_ast::ExprKind> {
        self.advance();
        if self.is_symbol(Symbol::At) {
            return self.unsupported("annotations");
        }
        let length = if self.at_primitive(0) {
            1
        } else {
            self.qualified_name_length()
        };
        let arguments = if self.is_symbol_ahead(length, Symbol::Less) {
            self.after_type_arguments(length).unwrap_or(length)
        } else {
            length
        };
        if self.is_symbol_ahead(arguments, Symbol::BracketOpen) {
            return self.new_array();
        }
        let ty = self.type_ref()?;
        let args: Vec<Expr> = self.arguments()?;
        let body = if self.is_symbol(Symbol::BraceOpen) {
            if self.token().newline_before {
                return self.unsupported("the body of a class on the line after `new`");
            }
            Some(Box::new(self.anonymous_class(ty.span)?))
        } else {
            None
        };
        Ok(rustgroovy_ast::ExprKind::New { ty, args, body })
    }

    /// Parses `Type[size]` or `Type[]{ items }` after `new`.
    fn new_array(&mut self) -> Result<rustgroovy_ast::ExprKind> {
        let mut ty = self.type_ref()?;
        if ty.name.ends_with("[]") {
            if !self.is_symbol(Symbol::BraceOpen) {
                return Err(self.unexpected().with_help("expected `{` or a size"));
            }
            let items = Box::new(self.array_items(&ty)?);
            return Ok(rustgroovy_ast::ExprKind::Cast(ty, items));
        }
        let mut sizes = Vec::new();
        while self.is_symbol(Symbol::BracketOpen) && !self.token().newline_before {
            if self.is_symbol_ahead(1, Symbol::BracketClose) {
                break;
            }
            self.advance();
            sizes.push(self.expression()?);
            self.expect(Symbol::BracketClose)?;
            ty.name += "[]";
        }
        for _ in 0..self.after_dimensions(0) / 2 {
            self.advance();
            self.advance();
            ty.name += "[]";
        }
        Ok(rustgroovy_ast::ExprKind::NewArray { ty, sizes })
    }

    /// Parses the items of an array in braces as a list.
    fn array_items(&mut self, ty: &TypeRef) -> Result<Expr> {
        let start = self.span();
        self.expect(Symbol::BraceOpen)?;
        let mut items = Vec::new();
        while !self.is_symbol(Symbol::BraceClose) {
            items.push(if self.is_symbol(Symbol::BraceOpen) {
                let element = ty.name.strip_suffix("[]").unwrap_or_default();
                if !element.ends_with("[]") {
                    return self.unsupported("braces as an item of this array");
                }
                self.deepen(1)?;
                let element = TypeRef {
                    name: element.to_owned(),
                    span: ty.span,
                };
                let items = self.array_items(&element)?;
                self.depth -= 1;
                items
            } else {
                self.expression()?
            });
            if !self.eat(Symbol::Comma) {
                break;
            }
        }
        self.expect(Symbol::BraceClose)?;
        Ok(Expr {
            kind: rustgroovy_ast::ExprKind::List(items),
            span: self.span_since(start),
        })
    }
}
