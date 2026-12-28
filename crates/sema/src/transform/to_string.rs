//! The method `toString` of `@ToString`, `@Canonical` and `@Immutable`.

use rustgroovy_ast::{BinaryOp, ClassKind, Declaration, Expr, ExprKind, Member, StmtKind, TypeRef};
use rustgroovy_runtime::decapitalized;

use super::arguments::Arguments;
use super::{Writer, unsupported};
use crate::Result;

/// Something that the text shows.
struct Part {
    name: String,
    value: Expr,
    /// Whether it could be the object itself because of its type.
    can_be_self: bool,
}

impl Writer<'_> {
    pub(super) fn to_string(&self, options: &Arguments) -> Result<Member> {
        let parts = self.parts(options)?;
        let mut start = self.string(&format!("{}(", self.class.name));
        if self.class.kind == ClassKind::Enum {
            let name = self.call(Some(self.this()), "name", Vec::new());
            start = self.binary(BinaryOp::Add, name, self.string("("));
        }
        let label = |part: &Part| {
            if options.is_set("includeNames") {
                format!("{}:", part.name)
            } else {
                String::new()
            }
        };
        let shown = |part: &Part| {
            if part.can_be_self {
                self.pick(
                    self.is_this(part.value.clone()),
                    self.string("(this)"),
                    part.value.clone(),
                )
            } else {
                part.value.clone()
            }
        };
        let body = if options.is_set("ignoreNulls") {
            let declare = |name: &str, value| {
                self.stmt(StmtKind::Declare(Declaration {
                    ty: None,
                    is_final: false,
                    variables: vec![self.variable(name, value)],
                }))
            };
            let add = |value| {
                let sum = self.binary(BinaryOp::Add, self.name("text"), value);
                self.statement(self.assign(self.name("text"), sum))
            };
            let mut body = vec![
                declare("text", start),
                declare("separator", self.string("")),
            ];
            for part in &parts {
                let is_null = self.binary(BinaryOp::Equal, part.value.clone(), self.null());
                let show = vec![
                    add(self.name("separator")),
                    self.statement(self.assign(self.name("separator"), self.string(", "))),
                    add(self.string(&label(part))),
                    add(shown(part)),
                ];
                body.push(self.when(self.not(is_null), self.stmt(StmtKind::Block(show))));
            }
            let text = self.binary(BinaryOp::Add, self.name("text"), self.string(")"));
            body.push(self.ret(text));
            body
        } else {
            let mut text = start;
            for (number, part) in parts.iter().enumerate() {
                let separator = if number > 0 { ", " } else { "" };
                let label = self.string(&format!("{separator}{}", label(part)));
                text = self.binary(BinaryOp::Add, text, label);
                text = self.binary(BinaryOp::Add, text, shown(part));
            }
            vec![self.ret(self.binary(BinaryOp::Add, text, self.string(")")))]
        };
        Ok(self.method("String", "toString", Vec::new(), body))
    }

    /// Everything that the options choose, in order.
    fn parts(&self, options: &Arguments) -> Result<Vec<Part>> {
        let mut parts: Vec<_> = self
            .properties()
            .iter()
            .map(|property| Part {
                name: property.name.to_owned(),
                value: self.get(None, property),
                can_be_self: self.can_be_self(property.ty),
            })
            .collect();
        parts.extend(self.getters()?);
        for member in &self.class.members {
            if let Member::Field {
                modifiers,
                ty,
                variable,
            } = member
                && options.is_set("includeFields")
                && modifiers.visibility.is_some()
                && !modifiers.is_static
                && parts.iter().all(|part| part.name != variable.name)
            {
                parts.push(Part {
                    name: variable.name.clone(),
                    value: self.own(&variable.name),
                    can_be_self: self.can_be_self(ty.as_ref()),
                });
            }
        }
        // Names with `$` exist, but are never shown.
        let hidden = self.class.members.iter().filter_map(|member| match member {
            Member::Field {
                modifiers,
                variable,
                ..
            } if modifiers.visibility.is_none()
                && !modifiers.is_static
                && variable.name.contains('$') =>
            {
                Some(variable.name.clone())
            }
            _ => None,
        });
        let known: Vec<_> = parts
            .iter()
            .map(|part| part.name.clone())
            .chain(hidden)
            .collect();
        parts.retain(|part| !part.name.contains('$'));
        options.check(&known, self.span)?;
        parts.retain(|part| options.chooses(&part.name));
        let mut place = parts.len();
        if let Some(includes) = &options.includes {
            let is_included = includes.iter().any(|name| name == "super");
            if is_included && !options.is_set("includeSuper") {
                return unsupported("`super` without `includeSuper`", self.span);
            }
            parts.sort_by_key(|part| options.place(&part.name));
            let before = includes.iter().take_while(|name| *name != "super");
            let before: Vec<_> = before.collect();
            place = if is_included {
                parts.iter().filter(|p| before.contains(&&p.name)).count()
            } else {
                0
            };
        }
        if options.is_set("includeSuper") {
            if self.class.superclass.is_none() {
                let name = &self.class.name;
                let problem = format!("includeSuper=true but '{name}' has no super class.");
                return Err(options.error(&problem, self.span));
            }
            let part = Part {
                name: "super".into(),
                value: self.call(Some(self.expr(ExprKind::Super)), "toString", Vec::new()),
                can_be_self: false,
            };
            parts.insert(place, part);
        }
        Ok(parts)
    }

    /// The properties that only have a getter. If there is also a field with
    /// the name, Groovy shows that.
    fn getters(&self) -> Result<Vec<Part>> {
        let mut parts: Vec<Part> = Vec::new();
        for member in &self.class.members {
            let Member::Method(modifiers, function) = member else {
                continue;
            };
            if modifiers.is_static || !function.params.is_empty() {
                continue;
            }
            let returns = function.return_type.as_ref();
            let is_boolean = returns.is_some_and(|ty| ty.name == "boolean");
            let rest = match function.name.strip_prefix("get") {
                Some(rest) => rest,
                None if is_boolean => function.name.strip_prefix("is").unwrap_or_default(),
                None => "",
            };
            if rest.is_empty() {
                continue;
            }
            let name = decapitalized(rest);
            let field = self.class.members.iter().find_map(|member| match member {
                Member::Field {
                    modifiers,
                    variable,
                    ..
                } if variable.name == name => Some(modifiers),
                _ => None,
            });
            if field.is_some_and(|modifiers| modifiers.visibility.is_none()) {
                continue;
            }
            if returns.is_some_and(|ty| ty.name == "void")
                || field.is_some_and(|modifiers| modifiers.is_static)
                || parts.iter().any(|part| part.name == name)
            {
                let feature = format!("the method {}() in the text of a class", function.name);
                return unsupported(&feature, function.name_span);
            }
            parts.push(Part {
                value: match field {
                    Some(_) => self.own(&name),
                    None => self.call(None, &function.name, Vec::new()),
                },
                name,
                can_be_self: self.can_be_self(returns),
            });
        }
        Ok(parts)
    }

    /// `this.@name`
    fn own(&self, name: &str) -> Expr {
        self.expr(ExprKind::Attribute {
            object: Box::new(self.this()),
            name: name.to_owned(),
            access: rustgroovy_ast::Access::Plain,
        })
    }

    /// Whether a type is this class or one below it.
    pub(super) fn can_be_self(&self, ty: Option<&TypeRef>) -> bool {
        let mut name = ty.map(|ty| ty.name.as_str());
        // At most one step for each class, which stops at a cycle.
        for _ in 0..=self.classes.len() {
            if name == Some(self.class.name.as_str()) {
                return true;
            }
            let class = self.classes.iter().find(|class| Some(&*class.name) == name);
            name = class
                .and_then(|class| class.superclass.as_ref())
                .map(|ty| ty.name.as_str());
        }
        false
    }
}
