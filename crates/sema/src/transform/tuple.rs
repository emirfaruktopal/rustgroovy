//! The constructors of `@TupleConstructor` and `@Canonical`.

use rustgroovy_ast::{ExprKind, Member, TypeRef};
use rustgroovy_diagnostics::Diagnostic;

use super::arguments::Arguments;
use super::{Property, Writer, takes_map, unsupported};
use crate::Result;

impl<'c> Writer<'c> {
    /// None if the class declares one, except with `force`.
    pub(super) fn tuple_constructor(&self, options: &Arguments) -> Result<Vec<Member>> {
        let inherited = match options.is_set("includeSuperProperties") {
            true => self.inherited()?,
            false => Vec::new(),
        };
        let with_fields = options.is_set("includeFields");
        let mut known = self.names(with_fields);
        known.extend(inherited.iter().map(|property| property.name.to_owned()));
        options.check(&known, self.span)?;
        if self.first_constructor().is_some() && !options.is_set("force") {
            return Ok(Vec::new());
        }
        let own = self.properties();
        let inherited: Vec<_> = inherited
            .iter()
            .filter(|property| options.chooses(property.name))
            .collect();
        let fields = match with_fields {
            true => self.fields(),
            false => Vec::new(),
        };
        let chosen: Vec<_> = own
            .iter()
            .filter(|_| options.is_set("includeProperties"))
            .chain(&fields)
            .filter(|part| options.chooses(part.name))
            .filter(|part| inherited.iter().all(|other| other.name != part.name))
            .collect();
        // If the first property could hold a map, Groovy adds a constructor
        // that takes a single map as the names of the properties instead.
        let takes_names = match (&inherited[..], &chosen[..]) {
            ([], [only]) => takes_map(only.ty) && !is_map(only.ty),
            ([], [first, ..]) => takes_map(first.ty),
            _ => false,
        };
        let mut parts = inherited.clone();
        let chosen_is_empty = chosen.is_empty();
        parts.extend(chosen);
        parts.sort_by_key(|part| options.place(part.name));

        let has_defaults = options.is_set("defaults");
        let mut params = Vec::new();
        for part in &parts {
            if !has_defaults && let Some(value) = part.value {
                let message = format!(
                    "Error during @TupleConstructor processing, default value processing \
                     disabled but default value found for '{}'",
                    part.name
                );
                return Err(Diagnostic::invalid(message, value.span));
            }
            let default = || {
                let value = part.value.cloned();
                value.unwrap_or_else(|| self.zero(part.ty))
            };
            let default = has_defaults.then(default);
            params.push(self.param(part.ty.cloned(), part.name, default));
        }
        let calls_super = options.is_set("callSuper");
        let is_passed = |name: &str| calls_super && inherited.iter().any(|p| p.name == name);
        let mut body = Vec::new();
        if calls_super {
            let args = inherited.iter().map(|property| self.name(property.name));
            body.push(self.statement(self.expr(ExprKind::CallConstructor {
                is_super: true,
                args: args.collect(),
            })));
        }
        let set = parts.iter().filter(|part| !is_passed(part.name));
        body.extend(set.map(|part| self.set(part.name, self.name(part.name))));

        let takes_names = takes_names && has_defaults;
        // The constructor of Groovy then ignores its parameters.
        if has_defaults && chosen_is_empty && inherited.first().is_some_and(|p| takes_map(p.ty)) {
            return unsupported("a constructor for only the properties above", self.span);
        }
        self.check_lengths(parts.len(), has_defaults, takes_names)?;
        let mut constructors = vec![self.constructor(params, body)];
        if takes_names {
            let known = self.known_names(self.classes)?;
            let mut body: Vec<_> = own
                .iter()
                .map(|property| {
                    let set = self.set(property.name, self.get_argument(property.name));
                    self.when(self.has_argument(property.name), set)
                })
                .collect();
            body.push(self.check_names(&known));
            let param = self.param(Some(self.ty("LinkedHashMap")), "args", None);
            constructors.push(self.constructor(vec![param], body));
        }
        Ok(constructors)
    }

    /// Refuses constructors of the class that could have the parameters of the
    /// new ones, which Groovy then leaves out.
    fn check_lengths(&self, length: usize, has_defaults: bool, takes_names: bool) -> Result<()> {
        let least = if has_defaults { 0 } else { length };
        for member in &self.class.members {
            let Member::Constructor(_, function) = member else {
                continue;
            };
            let params = &function.params;
            let needed = params.iter().filter(|p| p.default.is_none()).count();
            let overlaps = needed <= length && least <= params.len();
            if overlaps || takes_names && needed <= 1 && !params.is_empty() {
                let feature = "`force` with a constructor of a similar length";
                return unsupported(feature, function.name_span);
            }
        }
        Ok(())
    }

    /// The properties of the classes above, those of the highest first.
    fn inherited(&self) -> Result<Vec<Property<'c>>> {
        let mut properties: Vec<Property> = Vec::new();
        let mut superclass = self.class.superclass.as_ref();
        // At most one step for each class, which stops at a cycle.
        for _ in 0..self.classes.len() {
            let Some(ty) = superclass else { break };
            let Some(class) = self.classes.iter().find(|class| class.name == ty.name) else {
                return unsupported("the properties of this superclass", ty.span);
            };
            let writer = Writer { class, ..*self };
            let mut above = writer.properties();
            for property in &above {
                if properties.iter().any(|other| other.name == property.name) {
                    return unsupported("two properties with the same name", ty.span);
                }
            }
            above.append(&mut properties);
            properties = above;
            superclass = class.superclass.as_ref();
        }
        Ok(properties)
    }
}

/// Whether only a map fits.
fn is_map(ty: Option<&TypeRef>) -> bool {
    ty.is_some_and(|ty| !matches!(ty.name.as_str(), "Object" | "java.lang.Object"))
}
