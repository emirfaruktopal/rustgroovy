//! `equals`, `canEqual` and `hashCode` of `@EqualsAndHashCode`, `@Canonical` and
//! `@Immutable`.

use rustgroovy_ast::{Access, BinaryOp, Declaration, Expr, ExprKind, Member, Stmt, StmtKind};

use super::arguments::Arguments;
use super::{Property, Writer, unsupported};
use crate::Result;

impl Writer<'_> {
    /// Those of the methods that the class does not declare.
    pub(super) fn equality(&self, options: &Arguments) -> Result<Vec<Member>> {
        let with_fields = options.is_set("includeFields");
        options.check(&self.names(with_fields), self.span)?;
        let calls_super = options.is_set("callSuper");
        if calls_super && self.class.superclass.is_none() {
            let name = &self.class.name;
            let problem = format!("callSuper=true but '{name}' has no super class.");
            return Err(options.error(&problem, self.span));
        }
        let mut parts = self.properties();
        if with_fields {
            parts.extend(self.fields());
        }
        parts.retain(|part| options.chooses(part.name));
        let mut methods = Vec::new();
        let other = || self.param(Some(self.ty("Object")), "other", None);
        let give = |value| self.ret(self.boolean(value));
        let super_call = |name: &str, args| self.call(Some(self.expr(ExprKind::Super)), name, args);
        let uses_can_equal = options.is_set("useCanEqual");
        if uses_can_equal && !self.declares("canEqual", 1) {
            let body = vec![self.ret(self.instance_of(false))];
            methods.push(self.method("boolean", "canEqual", vec![other()], body));
        }
        if !self.declares("equals", 1) {
            let is_null = self.binary(BinaryOp::Equal, self.name("other"), self.null());
            let mut body = vec![
                self.when(is_null, give(false)),
                self.when(self.is_this(self.name("other")), give(true)),
                self.when(self.instance_of(true), give(false)),
            ];
            if uses_can_equal {
                let can_equal = self.call(Some(self.name("other")), "canEqual", vec![self.this()]);
                body.push(self.when(self.not(can_equal), give(false)));
            }
            for part in &parts {
                body.push(self.compare(part)?);
            }
            if calls_super {
                let equal = super_call("equals", vec![self.name("other")]);
                body.push(self.when(self.not(equal), give(false)));
            }
            body.push(give(true));
            methods.push(self.method("boolean", "equals", vec![other()], body));
        }
        if !self.declares("hashCode", 0) {
            let declaration = Declaration {
                ty: Some(self.ty("int")),
                is_final: false,
                variables: vec![self.variable("hash", self.int(127))],
            };
            let mut body = vec![self.stmt(StmtKind::Declare(declaration))];
            // `equals` always uses the getters.
            if !options.is_set("useGetters") {
                parts.iter_mut().for_each(|part| part.getter = None);
            }
            for part in &parts {
                body.push(self.when(
                    self.not(self.is_this(self.get(None, part))),
                    self.update_hash(self.get(None, part)),
                ));
            }
            if calls_super {
                body.push(self.update_hash(super_call("hashCode", Vec::new())));
            }
            body.push(self.ret(self.name("hash")));
            methods.push(self.method("int", "hashCode", Vec::new(), body));
        }
        Ok(methods)
    }

    /// Returns `false` if a property of the two objects differs.
    fn compare(&self, part: &Property) -> Result<Stmt> {
        let own = || self.get(None, part);
        // For a field, a getter with its name counts, but only for the other object.
        let others = || match part.getter {
            Some(_) => self.get(Some(self.name("other")), part),
            None => self.expr(ExprKind::Property {
                object: Box::new(self.name("other")),
                name: part.name.to_owned(),
                access: Access::Plain,
            }),
        };
        let fail = || self.ret(self.boolean(false));
        let differs = self.binary(BinaryOp::NotEqual, own(), others());
        let differs = self.when(differs, fail());
        if !self.can_be_self(part.ty) {
            return Ok(differs);
        }
        if part.getter.is_none() {
            // The compiler of Groovy fails for them.
            return unsupported("a field that could be the object itself", self.span);
        }
        // An object that contains itself equals one that also does, and
        // otherwise only one that contains the same object.
        let other_is = |value| self.call(Some(self.name("other")), "is", vec![value]);
        let choose = |condition, then, otherwise| {
            self.stmt(StmtKind::If {
                condition,
                then: Box::new(then),
                otherwise: Some(Box::new(otherwise)),
            })
        };
        let is_neither = self.when(
            self.not(other_is(others())),
            self.when(self.not(self.is_this(others())), fail()),
        );
        Ok(choose(
            self.is_this(own()),
            is_neither,
            choose(
                other_is(others()),
                self.when(self.not(other_is(own())), fail()),
                differs,
            ),
        ))
    }

    /// What `HashCodeHelper.updateHash` does with a value.
    fn update_hash(&self, value_of: Expr) -> Stmt {
        let value = || self.name("value");
        let boolean = self.pick(value(), self.int(79), self.int(97));
        let is_boolean = self.expr(ExprKind::InstanceOf {
            value: Box::new(value()),
            ty: self.ty("Boolean"),
            negated: false,
        });
        // Arrays count with their items.
        let class = self.call(Some(value()), "getClass", Vec::new());
        let items = self.call(Some(value()), "toList", Vec::new());
        let hash = self.pick(
            self.call(Some(class), "isArray", Vec::new()),
            self.call(Some(items), "hashCode", Vec::new()),
            self.call(Some(value()), "hashCode", Vec::new()),
        );
        let not_null = self.pick(is_boolean, boolean, hash);
        let part = self.pick(
            self.binary(BinaryOp::Equal, value(), self.null()),
            self.int(0),
            not_null,
        );
        let shifted = self.binary(BinaryOp::Multiply, self.name("hash"), self.int(59));
        let sum = self.binary(BinaryOp::Add, shifted, part);
        let declaration = Declaration {
            ty: None,
            is_final: false,
            variables: vec![self.variable("value", value_of)],
        };
        self.stmt(StmtKind::Block(vec![
            self.stmt(StmtKind::Declare(declaration)),
            self.statement(self.assign(self.name("hash"), sum)),
        ]))
    }
}
