//! Traits. As in Groovy, the code of a trait is copied into each class that
//! implements it, and the trait itself is an interface with its abstract
//! methods.

use std::collections::{BTreeMap, HashMap, HashSet};

use rustgroovy_ast::{self as ast, ClassKind, Member};
use rustgroovy_diagnostics::{Diagnostic, Span};

use crate::Result;

/// The classes of a script after traits are copied into their classes.
#[derive(Debug, Default)]
pub(crate) struct Expanded {
    pub(crate) classes: Vec<ast::Class>,
    /// The names of the traits of this piece.
    pub(crate) traits: HashSet<String>,
    /// For the name of each method and field that comes from a trait, the names
    /// of the fields of that trait.
    pub(crate) fields: HashMap<Span, Vec<String>>,
}

/// Copies the traits of a script, and those of the pieces before, into the
/// classes that implement them.
pub(crate) fn expand(classes: &[ast::Class], earlier: &[ast::Class]) -> Result<Expanded> {
    let traits: HashMap<&str, &ast::Class> = earlier
        .iter()
        .chain(classes)
        .filter(|class| class.kind == ClassKind::Trait)
        .map(|class| (class.name.as_str(), class))
        .collect();
    let own_traits = classes
        .iter()
        .filter(|class| class.kind == ClassKind::Trait);
    let mut expanded = Expanded {
        traits: own_traits.map(|class| class.name.clone()).collect(),
        ..Expanded::default()
    };
    for class in classes {
        let class = match class.kind {
            ClassKind::Trait => as_interface(class)?,
            _ => with_traits(class, &traits, &mut expanded.fields)?,
        };
        expanded.classes.push(class);
    }
    Ok(expanded)
}

/// The interface that stands for a trait in types and `instanceof`.
fn as_interface(class: &ast::Class) -> Result<ast::Class> {
    if !class.type_params.is_empty() {
        return unsupported("generic traits", class.name_span);
    }
    for member in &class.members {
        let span = match member {
            Member::Constructor(_, function) => function.name_span,
            Member::Class(inner) => inner.name_span,
            Member::Initializer { .. } => class.name_span,
            Member::Field { .. } | Member::Method(..) => continue,
        };
        return unsupported("constructors, initializers and classes in traits", span);
    }
    let abstract_methods = class
        .members
        .iter()
        .filter(|member| matches!(member, Member::Method(_, function) if function.body.is_none()));
    Ok(ast::Class {
        kind: ClassKind::Interface,
        members: abstract_methods.cloned().collect(),
        ..class.clone()
    })
}

/// A class with the fields and methods of the traits that it implements,
/// after its own. The methods of a later trait come before those of an earlier
/// one, and the class's own methods before those of its traits.
fn with_traits(
    class: &ast::Class,
    traits: &HashMap<&str, &ast::Class>,
    fields: &mut HashMap<Span, Vec<String>>,
) -> Result<ast::Class> {
    let mut class = class.clone();
    for member in &mut class.members {
        if let Member::Class(inner) = member {
            *inner = with_traits(inner, traits, fields)?;
        }
    }
    let mut applied = Vec::new();
    add_traits(&class.interfaces, traits, &mut applied, &mut Vec::new())?;
    if applied.is_empty() {
        return Ok(class);
    }

    let mut methods: HashSet<Signature> = class
        .members
        .iter()
        .filter_map(|member| match member {
            Member::Method(_, function) => Some(signature(function)),
            _ => None,
        })
        .collect();
    let mut field_names: Vec<&str> = class
        .members
        .iter()
        .filter_map(|member| match member {
            Member::Field { variable, .. } => Some(variable.name.as_str()),
            _ => None,
        })
        .collect();
    // Groovy gives the final fields of each trait their values first, in the
    // order of their names.
    let mut copied_fields = Vec::new();
    let mut copied_methods = Vec::new();
    for found in applied {
        let mut final_fields = BTreeMap::new();
        let mut other_fields = Vec::new();
        let names: Vec<String> = found
            .members
            .iter()
            .filter_map(|member| match member {
                Member::Field { variable, .. } => Some(variable.name.clone()),
                _ => None,
            })
            .collect();
        for member in &found.members {
            match member {
                Member::Field {
                    modifiers,
                    variable,
                    ..
                } => {
                    if field_names.contains(&variable.name.as_str()) {
                        let feature = "a field of a trait that the class or another trait also has";
                        return unsupported(feature, variable.span);
                    }
                    field_names.push(&variable.name);
                    fields.insert(variable.span, names.clone());
                    if modifiers.is_final {
                        final_fields.insert(&variable.name, member.clone());
                    } else {
                        other_fields.push(member.clone());
                    }
                }
                Member::Method(_, function) if function.body.is_some() => {
                    let key = signature(function);
                    if methods.insert(key) {
                        fields.insert(function.name_span, names.clone());
                        copied_methods.push(member.clone());
                    }
                }
                _ => {}
            }
        }
        copied_fields.extend(final_fields.into_values());
        copied_fields.extend(other_fields);
        class.names.extend(found.names.iter().cloned());
    }
    class.members.extend(copied_fields);
    class.members.extend(copied_methods);
    Ok(class)
}

/// Adds the traits among these interfaces, the last one first, and after each
/// the traits that it extends.
fn add_traits<'a>(
    interfaces: &[ast::TypeRef],
    traits: &HashMap<&str, &'a ast::Class>,
    applied: &mut Vec<&'a ast::Class>,
    path: &mut Vec<&'a str>,
) -> Result<()> {
    for ty in interfaces.iter().rev() {
        let Some(&found) = traits.get(ty.name.as_str()) else {
            continue;
        };
        if path.contains(&found.name.as_str()) {
            let message = format!("the trait {} extends itself", found.name);
            return Err(Diagnostic::invalid(message, found.name_span));
        }
        if applied.iter().any(|other| std::ptr::eq(*other, found)) {
            continue;
        }
        applied.push(found);
        path.push(&found.name);
        add_traits(&found.interfaces, traits, applied, path)?;
        path.pop();
    }
    Ok(())
}

/// The name of a method and the declared types of its parameters.
type Signature = (String, Vec<Option<String>>);

fn signature(function: &ast::Function) -> Signature {
    let params = function.params.iter();
    let types = params.map(|param| param.ty.as_ref().map(|ty| ty.name.clone()));
    (function.name.clone(), types.collect())
}

fn unsupported<T>(feature: &str, span: Span) -> Result<T> {
    Err(Diagnostic::unsupported(feature, span))
}
