//! Imports and the reference under a cursor for TypeScript, JavaScript, Python, Kotlin and Rust
//! (ted #168): the same model as Java's in `symbols.rs`. What the identifier is, the declared
//! type of the receiver of a call (a typed local or parameter, a field of the enclosing class,
//! `self` and `this`, a constructor call), the local declaration of a name, and the path it is
//! qualified with when that may be a module (`util.load()`, `crate::orders::load()`).
//!
//! It reads the source alone: no inference beyond what a declaration writes, no inheritance.

use tree_sitter::Node;

use crate::Language;
use crate::symbols::{Import, Reference, ReferenceKind, text_of};

/// The languages that share these rules, by the shape of their trees.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Family {
    /// TypeScript, TSX and JavaScript.
    Script,
    Python,
    Kotlin,
    Rust,
}

/// The family of `language`, `None` for Java and the languages without a full resolution.
pub(crate) fn family(language: Language) -> Option<Family> {
    match language {
        Language::TypeScript | Language::Tsx | Language::JavaScript => Some(Family::Script),
        Language::Python => Some(Family::Python),
        Language::Kotlin => Some(Family::Kotlin),
        Language::Rust => Some(Family::Rust),
        _ => None,
    }
}

/// `text` without whitespace: a path written over several lines.
fn compact(text: &str) -> String {
    text.split_whitespace().collect()
}

fn named_children<'tree>(node: Node<'tree>) -> Vec<Node<'tree>> {
    let mut walker = node.walk();
    node.named_children(&mut walker).collect()
}

fn first_named<'tree>(node: Node<'tree>, kinds: &[&str]) -> Option<Node<'tree>> {
    named_children(node)
        .into_iter()
        .find(|child| kinds.contains(&child.kind()))
}

/// Whether `node` is the `field` child of `parent`.
fn is_field(parent: Node, field: &str, node: Node) -> bool {
    parent
        .child_by_field_name(field)
        .is_some_and(|child| child.id() == node.id())
}

/// A name that reads as a type: capitalized, and not a constant in capitals.
fn is_type_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_uppercase())
        && !name
            .chars()
            .all(|c| c.is_uppercase() || c == '_' || c.is_ascii_digit())
}

// Imports.

/// The package (Kotlin) and the imports of a file.
pub(crate) fn package_and_imports(
    family: Family,
    root: Node,
    text: &str,
) -> (Option<String>, Vec<Import>) {
    let mut package = None;
    let mut imports = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        match (family, node.kind()) {
            (Family::Script, "import_statement") => script_import(node, text, &mut imports),
            (Family::Script, "lexical_declaration" | "variable_declaration") => {
                script_require(node, text, &mut imports);
            }
            (Family::Python, "import_statement" | "import_from_statement") => {
                python_import(node, text, &mut imports);
            }
            (Family::Rust, "use_declaration") => {
                if let Some(argument) = node.child_by_field_name("argument") {
                    rust_use(argument, "", text, &mut imports);
                }
            }
            (Family::Kotlin, "package_header") => {
                package =
                    first_named(node, &["identifier"]).map(|path| compact(text_of(path, text)));
            }
            (Family::Kotlin, "import_header") => kotlin_import(node, text, &mut imports),
            // Imports sit at the top of a script or Kotlin file; Python and Rust import anywhere.
            (Family::Script | Family::Kotlin, _) if node.id() != root.id() => {
                if node.kind() == "import_list" {
                    stack.extend(named_children(node).into_iter().rev());
                }
            }
            _ => stack.extend(named_children(node).into_iter().rev()),
        }
    }
    (package, imports)
}

fn script_import(node: Node, text: &str, imports: &mut Vec<Import>) {
    let Some(source) = node.child_by_field_name("source") else {
        return;
    };
    let path = text_of(source, text)
        .trim_matches(|c| matches!(c, '"' | '\'' | '`'))
        .to_string();
    let Some(clause) = first_named(node, &["import_clause"]) else {
        return;
    };
    for part in named_children(clause) {
        match part.kind() {
            "identifier" => imports.push(Import {
                path: path.clone(),
                name: Some("default".to_string()),
                alias: Some(text_of(part, text).to_string()),
                ..Import::default()
            }),
            "namespace_import" => imports.push(Import {
                path: path.clone(),
                wildcard: true,
                alias: first_named(part, &["identifier"])
                    .map(|alias| text_of(alias, text).to_string()),
                ..Import::default()
            }),
            "named_imports" => {
                for specifier in named_children(part) {
                    if specifier.kind() != "import_specifier" {
                        continue;
                    }
                    let Some(name) = specifier.child_by_field_name("name") else {
                        continue;
                    };
                    imports.push(Import {
                        path: path.clone(),
                        name: Some(text_of(name, text).to_string()),
                        alias: specifier
                            .child_by_field_name("alias")
                            .map(|alias| text_of(alias, text).to_string()),
                        ..Import::default()
                    });
                }
            }
            _ => {}
        }
    }
}

/// CommonJS: `const store = require('./store')` as a default import, `const { a, b: c } =
/// require('./x')` as named ones, and `const load = require('./store').load`.
fn script_require(node: Node, text: &str, imports: &mut Vec<Import>) {
    for declarator in named_children(node) {
        if declarator.kind() != "variable_declarator" {
            continue;
        }
        let (Some(binding), Some(mut value)) = (
            declarator.child_by_field_name("name"),
            declarator.child_by_field_name("value"),
        ) else {
            continue;
        };
        let mut member = None;
        if value.kind() == "member_expression" {
            member = value
                .child_by_field_name("property")
                .map(|property| text_of(property, text).to_string());
            let Some(object) = value.child_by_field_name("object") else {
                continue;
            };
            value = object;
        }
        let Some(path) = required_path(value, text) else {
            continue;
        };
        match binding.kind() {
            "identifier" => imports.push(Import {
                path,
                name: Some(member.unwrap_or_else(|| "default".to_string())),
                alias: Some(text_of(binding, text).to_string()),
                ..Import::default()
            }),
            "object_pattern" if member.is_none() => {
                for property in named_children(binding) {
                    let (name, alias) = match property.kind() {
                        "shorthand_property_identifier_pattern" => (property, None),
                        "pair_pattern" => {
                            let (Some(key), Some(value)) = (
                                property.child_by_field_name("key"),
                                property.child_by_field_name("value"),
                            ) else {
                                continue;
                            };
                            if value.kind() != "identifier" {
                                continue;
                            }
                            (key, Some(text_of(value, text).to_string()))
                        }
                        _ => continue,
                    };
                    imports.push(Import {
                        path: path.clone(),
                        name: Some(text_of(name, text).to_string()),
                        alias,
                        ..Import::default()
                    });
                }
            }
            _ => {}
        }
    }
}

/// Whether `name`, a declared name, is bound by a CommonJS require: `store` in `const store =
/// require('./store')`, `a` in `const { a } = require('./x')`.
fn is_required(name: Node, text: &str) -> bool {
    let mut node = name;
    while let Some(parent) = node.parent() {
        match parent.kind() {
            "object_pattern" | "pair_pattern" | "shorthand_property_identifier_pattern" => {
                node = parent;
            }
            "variable_declarator" => {
                let Some(mut value) = parent.child_by_field_name("value") else {
                    return false;
                };
                if value.kind() == "member_expression"
                    && let Some(object) = value.child_by_field_name("object")
                {
                    value = object;
                }
                return required_path(value, text).is_some();
            }
            _ => return false,
        }
    }
    false
}

/// The module of `require('./x')`.
fn required_path(call: Node, text: &str) -> Option<String> {
    if call.kind() != "call_expression" {
        return None;
    }
    let function = call.child_by_field_name("function")?;
    if function.kind() != "identifier" || text_of(function, text) != "require" {
        return None;
    }
    let argument = named_children(call.child_by_field_name("arguments")?)
        .into_iter()
        .next()?;
    (argument.kind() == "string").then(|| {
        text_of(argument, text)
            .trim_matches(|c| matches!(c, '"' | '\'' | '`'))
            .to_string()
    })
}

fn python_import(node: Node, text: &str, imports: &mut Vec<Import>) {
    let mut walker = node.walk();
    let names: Vec<Node> = node.children_by_field_name("name", &mut walker).collect();
    // `(name, alias)` of a `dotted_name` or an `aliased_import`.
    let split = |child: Node| -> Option<(String, Option<String>)> {
        match child.kind() {
            "dotted_name" => Some((compact(text_of(child, text)), None)),
            "aliased_import" => Some((
                compact(text_of(child.child_by_field_name("name")?, text)),
                child
                    .child_by_field_name("alias")
                    .map(|alias| text_of(alias, text).to_string()),
            )),
            _ => None,
        }
    };
    if node.kind() == "import_statement" {
        for (path, alias) in names.into_iter().filter_map(split) {
            imports.push(Import {
                path,
                alias,
                ..Import::default()
            });
        }
        return;
    }
    let Some(module) = node.child_by_field_name("module_name") else {
        return;
    };
    let path = compact(text_of(module, text));
    if first_named(node, &["wildcard_import"]).is_some() {
        imports.push(Import {
            path: path.clone(),
            wildcard: true,
            ..Import::default()
        });
    }
    for (name, alias) in names.into_iter().filter_map(split) {
        imports.push(Import {
            path: path.clone(),
            name: Some(name),
            alias,
            ..Import::default()
        });
    }
}

fn rust_use(node: Node, prefix: &str, text: &str, imports: &mut Vec<Import>) {
    let join = |written: &str| {
        if prefix.is_empty() {
            written.to_string()
        } else {
            format!("{prefix}::{written}")
        }
    };
    match node.kind() {
        "scoped_identifier" | "identifier" | "crate" | "self" | "super" => {
            rust_import(join(&compact(text_of(node, text))), None, imports);
        }
        "use_as_clause" => {
            if let Some(path) = node.child_by_field_name("path") {
                let alias = node
                    .child_by_field_name("alias")
                    .map(|alias| text_of(alias, text).to_string());
                rust_import(join(&compact(text_of(path, text))), alias, imports);
            }
        }
        "use_wildcard" => {
            let path = match node.named_child(0) {
                Some(inner) => join(&compact(text_of(inner, text))),
                None => prefix.to_string(),
            };
            imports.push(Import {
                path,
                wildcard: true,
                ..Import::default()
            });
        }
        "scoped_use_list" => {
            let path = match node.child_by_field_name("path") {
                Some(path) => join(&compact(text_of(path, text))),
                None => prefix.to_string(),
            };
            if let Some(list) = node.child_by_field_name("list") {
                rust_use(list, &path, text, imports);
            }
        }
        "use_list" => {
            for child in named_children(node) {
                rust_use(child, prefix, text, imports);
            }
        }
        _ => {}
    }
}

/// `a::b::C` as the module `a::b` and the name `C`; `a::b::{self}` as `a` and `b`.
fn rust_import(full: String, alias: Option<String>, imports: &mut Vec<Import>) {
    let split = |full: &str| match full.rsplit_once("::") {
        Some((path, name)) => (path.to_string(), name.to_string()),
        None => (String::new(), full.to_string()),
    };
    let (mut path, mut name) = split(&full);
    if name == "self" {
        (path, name) = split(&path);
    }
    imports.push(Import {
        path,
        name: Some(name),
        alias,
        ..Import::default()
    });
}

fn kotlin_import(node: Node, text: &str, imports: &mut Vec<Import>) {
    let Some(path) = first_named(node, &["identifier"]) else {
        return;
    };
    imports.push(Import {
        path: compact(text_of(path, text)),
        wildcard: first_named(node, &["wildcard_import"]).is_some(),
        alias: first_named(node, &["import_alias"])
            .and_then(|alias| first_named(alias, &["type_identifier", "simple_identifier"]))
            .map(|alias| text_of(alias, text).to_string()),
        ..Import::default()
    });
}

// The reference under the cursor.

/// The identifier under `offset` and what it refers to.
pub(crate) fn reference_in(
    family: Family,
    root: Node,
    text: &str,
    offset: usize,
) -> Option<Reference> {
    let node = identifier_at(family, root, offset)?;
    let name = text_of(node, text).to_string();
    let access = access_of(family, node);
    let object = access.map(|(object, _)| object);
    let callee = access.map_or(node, |(_, access)| access);
    let called = is_called(family, callee);

    let kind = if node.kind() == "type_identifier"
        || (is_type_name(&name) && !(called && object.is_some()))
    {
        ReferenceKind::Type
    } else if called {
        ReferenceKind::Call {
            receiver_type: object.and_then(|object| receiver_type(family, object, root, text)),
            has_receiver: object.is_some(),
        }
    } else {
        ReferenceKind::Name
    };

    let local = if is_declaration(family, node) {
        Some(node.byte_range())
    } else if object.is_none() && kind != ReferenceKind::Type {
        find_local(family, &name, node, text).map(|declared| declared.byte_range())
    } else {
        None
    };

    // A module or a type: not `self`, not a Rust value (`a.b`), not a local variable.
    let qualifier = object
        .filter(|object| !is_self(family, *object, text))
        .filter(|_| !(family == Family::Rust && callee.kind() == "field_expression"))
        .filter(|object| {
            !(matches!(object.kind(), "identifier" | "simple_identifier")
                && find_local(family, text_of(*object, text), *object, text).is_some())
        })
        .map(|object| compact(text_of(object, text)))
        .filter(|written| {
            !written.is_empty()
                && written
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | ':' | '$'))
        });

    Some(Reference {
        name,
        range: node.byte_range(),
        kind,
        local,
        qualifier,
    })
}

const SCRIPT_IDENTIFIERS: [&str; 5] = [
    "identifier",
    "type_identifier",
    "property_identifier",
    "shorthand_property_identifier",
    "shorthand_property_identifier_pattern",
];

/// The identifier at `offset`, or just before it (a cursor at the end of a word).
fn identifier_at(family: Family, root: Node, offset: usize) -> Option<Node> {
    let kinds: &[&str] = match family {
        Family::Script => &SCRIPT_IDENTIFIERS,
        Family::Python => &["identifier"],
        Family::Kotlin => &["simple_identifier", "type_identifier"],
        Family::Rust => &[
            "identifier",
            "type_identifier",
            "field_identifier",
            "shorthand_field_identifier",
        ],
    };
    [offset, offset.saturating_sub(1)]
        .into_iter()
        .find_map(|at| {
            root.descendant_for_byte_range(at, at)
                .filter(|node| kinds.contains(&node.kind()))
        })
}

/// When `node` is the member of an access (`a.b`, `a::b`), the object it is accessed on and the
/// access expression.
fn access_of(family: Family, node: Node) -> Option<(Node, Node)> {
    let parent = node.parent()?;
    let object = match (family, parent.kind()) {
        (Family::Script, "member_expression") if is_field(parent, "property", node) => {
            parent.child_by_field_name("object")?
        }
        (Family::Script, "nested_type_identifier") if is_field(parent, "name", node) => {
            parent.child_by_field_name("module")?
        }
        (Family::Python, "attribute") if is_field(parent, "attribute", node) => {
            parent.child_by_field_name("object")?
        }
        (Family::Kotlin, "navigation_suffix") => {
            let access = parent.parent()?;
            if access.kind() != "navigation_expression" {
                return None;
            }
            return Some((access.named_child(0)?, access));
        }
        (Family::Rust, "field_expression") if is_field(parent, "field", node) => {
            parent.child_by_field_name("value")?
        }
        (Family::Rust, "scoped_identifier" | "scoped_type_identifier")
            if is_field(parent, "name", node) =>
        {
            parent.child_by_field_name("path")?
        }
        _ => return None,
    };
    Some((object, parent))
}

/// The object and the member name node of an access expression: `this.repo`, `self.repo`.
fn access_parts(family: Family, access: Node) -> Option<(Node, Node)> {
    match (family, access.kind()) {
        (Family::Script, "member_expression") => Some((
            access.child_by_field_name("object")?,
            access.child_by_field_name("property")?,
        )),
        (Family::Python, "attribute") => Some((
            access.child_by_field_name("object")?,
            access.child_by_field_name("attribute")?,
        )),
        (Family::Rust, "field_expression") => Some((
            access.child_by_field_name("value")?,
            access.child_by_field_name("field")?,
        )),
        (Family::Kotlin, "navigation_expression") => {
            let suffix = first_named(access, &["navigation_suffix"])?;
            Some((
                access.named_child(0)?,
                first_named(suffix, &["simple_identifier"])?,
            ))
        }
        _ => None,
    }
}

/// Whether `callee` (the name, or the access that ends in it) is what a call calls.
fn is_called(family: Family, callee: Node) -> bool {
    let Some(parent) = callee.parent() else {
        return false;
    };
    match family {
        Family::Script => {
            parent.kind() == "call_expression" && is_field(parent, "function", callee)
        }
        Family::Python => parent.kind() == "call" && is_field(parent, "function", callee),
        Family::Kotlin => {
            parent.kind() == "call_expression"
                && parent
                    .named_child(0)
                    .is_some_and(|first| first.id() == callee.id())
        }
        Family::Rust => {
            (parent.kind() == "call_expression" && is_field(parent, "function", callee))
                || (parent.kind() == "macro_invocation" && is_field(parent, "macro", callee))
                || (parent.kind() == "generic_function"
                    && is_field(parent, "function", callee)
                    && is_called(family, parent))
        }
    }
}

/// `this` and `self`.
fn is_self(family: Family, node: Node, text: &str) -> bool {
    match family {
        Family::Script => node.kind() == "this",
        Family::Python => {
            node.kind() == "identifier" && matches!(text_of(node, text), "self" | "cls")
        }
        Family::Kotlin => node.kind() == "this_expression",
        Family::Rust => node.kind() == "self",
    }
}

/// The nodes that declare a class, a function or another definition by their `name` field.
const DEFINITIONS: [&str; 20] = [
    "class_declaration",
    "abstract_class_declaration",
    "interface_declaration",
    "type_alias_declaration",
    "enum_declaration",
    "function_declaration",
    "generator_function_declaration",
    "method_definition",
    "class_definition",
    "function_definition",
    "function_item",
    "struct_item",
    "enum_item",
    "trait_item",
    "type_item",
    "mod_item",
    "const_item",
    "static_item",
    "union_item",
    "macro_definition",
];

/// Whether `node` is the name being declared: a definition or a local.
fn is_declaration(family: Family, node: Node) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    if DEFINITIONS.contains(&parent.kind()) && is_field(parent, "name", node) {
        return true;
    }
    if family == Family::Kotlin
        && matches!(
            parent.kind(),
            "class_declaration" | "object_declaration" | "function_declaration"
        )
        && first_named(parent, &["type_identifier", "simple_identifier"])
            .is_some_and(|name| name.id() == node.id())
    {
        return true;
    }
    let mut ancestor = Some(parent);
    for _ in 0..4 {
        let Some(current) = ancestor else {
            break;
        };
        if declared_names(family, current)
            .iter()
            .any(|declared| declared.id() == node.id())
        {
            return true;
        }
        ancestor = current.parent();
    }
    false
}

/// Whether `kind` opens a scope of locals: a function, a lambda, a module.
fn is_scope(family: Family, kind: &str) -> bool {
    match family {
        Family::Script => matches!(
            kind,
            "function_declaration"
                | "function_expression"
                | "function"
                | "arrow_function"
                | "method_definition"
                | "generator_function_declaration"
                | "generator_function"
                | "program"
        ),
        Family::Python => matches!(kind, "function_definition" | "lambda" | "module"),
        Family::Kotlin => matches!(
            kind,
            "function_declaration"
                | "anonymous_function"
                | "lambda_literal"
                | "secondary_constructor"
                | "getter"
                | "setter"
        ),
        Family::Rust => matches!(kind, "function_item" | "closure_expression"),
    }
}

/// Whether `kind` declares a class, whose members are not locals.
fn is_class(family: Family, kind: &str) -> bool {
    match family {
        Family::Script => matches!(
            kind,
            "class_declaration" | "class" | "abstract_class_declaration"
        ),
        Family::Python => kind == "class_definition",
        Family::Kotlin => matches!(kind, "class_declaration" | "object_declaration"),
        Family::Rust => matches!(kind, "impl_item" | "trait_item" | "mod_item"),
    }
}

/// The parameter or local variable named `name` declared before `usage`, in its scope or an
/// enclosing one: the name node of its declaration.
fn find_local<'tree>(
    family: Family,
    name: &str,
    usage: Node<'tree>,
    text: &str,
) -> Option<Node<'tree>> {
    let mut scope = usage.parent();
    while let Some(current) = scope {
        if is_scope(family, current.kind())
            && let Some(found) = declaration_in(family, current, name, usage.start_byte(), text)
        {
            // `const store = require('./store')` binds an import, as `import store from`.
            if family == Family::Script && is_required(found, text) {
                return None;
            }
            return Some(found);
        }
        scope = current.parent();
    }
    None
}

/// The last declaration of `name` in `scope`, not in its nested scopes, that starts before
/// `before`.
fn declaration_in<'tree>(
    family: Family,
    scope: Node<'tree>,
    name: &str,
    before: usize,
    text: &str,
) -> Option<Node<'tree>> {
    let mut found: Option<Node> = None;
    let mut stack = vec![scope];
    while let Some(node) = stack.pop() {
        if node.start_byte() >= before {
            continue;
        }
        let nested = node.id() != scope.id()
            && (is_scope(family, node.kind()) || is_class(family, node.kind()));
        if nested {
            continue;
        }
        for declared in declared_names(family, node) {
            if declared.start_byte() < before
                && text_of(declared, text) == name
                && found.is_none_or(|previous| previous.start_byte() < declared.start_byte())
            {
                found = Some(declared);
            }
        }
        stack.extend(named_children(node));
    }
    found
}

/// The names `node` declares as locals: a variable, the parameters of a function, the variable
/// of a loop.
fn declared_names(family: Family, node: Node) -> Vec<Node> {
    let field = |name: &str| node.child_by_field_name(name);
    match (family, node.kind()) {
        (Family::Script, "variable_declarator") => pattern_names(field("name")),
        (Family::Script, "required_parameter" | "optional_parameter") => {
            pattern_names(field("pattern"))
        }
        (Family::Script, "formal_parameters") => named_children(node)
            .into_iter()
            .filter(|child| {
                matches!(
                    child.kind(),
                    "identifier" | "object_pattern" | "array_pattern" | "assignment_pattern"
                )
            })
            .flat_map(|child| match child.kind() {
                "assignment_pattern" => pattern_names(child.child_by_field_name("left")),
                _ => pattern_names(Some(child)),
            })
            .collect(),
        (Family::Script, "arrow_function") => field("parameter").into_iter().collect(),
        (Family::Script, "catch_clause") => pattern_names(field("parameter")),
        (Family::Script, "for_in_statement") => pattern_names(field("left")),
        (Family::Python, "assignment") => pattern_names(field("left")),
        (Family::Python, "for_statement" | "for_in_clause") => pattern_names(field("left")),
        (Family::Python, "named_expression") => field("name").into_iter().collect(),
        (Family::Python, "as_pattern") => pattern_names(field("alias")),
        (Family::Python, "parameters" | "lambda_parameters") => named_children(node)
            .into_iter()
            .filter_map(|parameter| match parameter.kind() {
                "identifier" => Some(parameter),
                "default_parameter" | "typed_default_parameter" => {
                    parameter.child_by_field_name("name")
                }
                "typed_parameter" | "list_splat_pattern" | "dictionary_splat_pattern" => {
                    first_named(parameter, &["identifier"])
                }
                _ => None,
            })
            .collect(),
        (Family::Kotlin, "variable_declaration" | "parameter" | "catch_block") => {
            first_named(node, &["simple_identifier"])
                .into_iter()
                .collect()
        }
        (Family::Rust, "let_declaration" | "for_expression" | "let_condition" | "match_arm") => {
            pattern_names(field("pattern"))
        }
        (Family::Rust, "parameter") => pattern_names(field("pattern")),
        (Family::Rust, "closure_parameters") => named_children(node)
            .into_iter()
            .flat_map(|parameter| match parameter.kind() {
                "parameter" => pattern_names(parameter.child_by_field_name("pattern")),
                _ => pattern_names(Some(parameter)),
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The names a pattern binds: `x`, `(a, b)`, `{ a, b: c }`, `Some(x)`.
fn pattern_names(pattern: Option<Node>) -> Vec<Node> {
    let mut names = Vec::new();
    let mut stack: Vec<Node> = pattern.into_iter().collect();
    while let Some(node) = stack.pop() {
        match node.kind() {
            "identifier"
            | "simple_identifier"
            | "shorthand_property_identifier_pattern"
            | "shorthand_field_identifier" => names.push(node),
            // Not what a pattern holds besides names: attributes, paths, types, defaults.
            "attribute" | "subscript" | "member_expression" | "scoped_identifier"
            | "type_annotation" => {}
            _ => {
                let skipped: Vec<usize> = ["type", "right", "default", "key"]
                    .iter()
                    .filter_map(|field| node.child_by_field_name(field))
                    .map(|child| child.id())
                    .collect();
                stack.extend(
                    named_children(node)
                        .into_iter()
                        .filter(|child| !skipped.contains(&child.id())),
                );
            }
        }
    }
    names
}

// Types.

/// The simple name of a type as written: `: Box<Repo>` and `Optional[Repo]` give `Repo`,
/// `shop.Order?` gives `Order`.
fn plain_type(written: &str) -> Option<String> {
    let mut written = written.trim().trim_start_matches(':').trim();
    loop {
        let before = written;
        written = written.trim_start_matches('&').trim_start();
        for prefix in ["mut ", "dyn ", "impl ", "Optional[", "readonly "] {
            written = written.strip_prefix(prefix).unwrap_or(written).trim_start();
        }
        if written.starts_with('\'') {
            written = written.split_once(' ').map_or("", |(_, rest)| rest);
        }
        // A wrapper of one value: the value's type.
        if let Some((outer, inner)) = written.split_once('<') {
            let outer = outer.rsplit("::").next().unwrap_or(outer);
            if matches!(
                outer,
                "Box"
                    | "Rc"
                    | "Arc"
                    | "Option"
                    | "RefCell"
                    | "Cell"
                    | "Mutex"
                    | "RwLock"
                    | "Promise"
            ) {
                written = inner;
            }
        }
        if written == before {
            break;
        }
    }
    let base = written
        .split(['<', '[', '(', '|', ',', '>', ']'])
        .next()
        .unwrap_or(written)
        .trim()
        .trim_end_matches('?');
    let simple = base.rsplit("::").next().unwrap_or(base);
    let simple = simple.rsplit('.').next().unwrap_or(simple).trim();
    is_type_name(simple).then(|| simple.to_string())
}

/// The type a value is built as: `Repo()`, `new Repo()`, `Repo::new()`, `Repo { .. }`.
fn value_type(family: Family, value: Node, text: &str) -> Option<String> {
    match (family, value.kind()) {
        (Family::Script, "new_expression") => {
            plain_type(text_of(value.child_by_field_name("constructor")?, text))
        }
        (Family::Script, "await_expression") => value_type(family, value.named_child(0)?, text),
        (Family::Python, "call") => {
            let function = value.child_by_field_name("function")?;
            let name = match function.kind() {
                "attribute" => function.child_by_field_name("attribute")?,
                _ => function,
            };
            plain_type(text_of(name, text))
        }
        (Family::Kotlin, "call_expression") => {
            let callee = value.named_child(0)?;
            (callee.kind() == "simple_identifier")
                .then(|| plain_type(text_of(callee, text)))
                .flatten()
        }
        (Family::Rust, "call_expression") => {
            let function = value.child_by_field_name("function")?;
            match function.kind() {
                "scoped_identifier" => {
                    plain_type(text_of(function.child_by_field_name("path")?, text))
                }
                "identifier" => plain_type(text_of(function, text)),
                _ => None,
            }
        }
        (Family::Rust, "struct_expression") => {
            plain_type(text_of(value.child_by_field_name("name")?, text))
        }
        (Family::Rust, "try_expression" | "reference_expression") => {
            value_type(family, value.named_child(0)?, text)
        }
        _ => None,
    }
}

/// The simple type a local or a parameter is declared with, written or built.
fn declared_type(family: Family, declared: Node, text: &str) -> Option<String> {
    let parent = declared.parent()?;
    let typed = |node: Node| {
        node.child_by_field_name("type")
            .and_then(|written| plain_type(text_of(written, text)))
    };
    match (family, parent.kind()) {
        (Family::Script, "variable_declarator") if is_field(parent, "name", declared) => {
            typed(parent).or_else(|| value_type(family, parent.child_by_field_name("value")?, text))
        }
        (Family::Script, "required_parameter" | "optional_parameter") => typed(parent),
        (Family::Python, "assignment") if is_field(parent, "left", declared) => {
            typed(parent).or_else(|| value_type(family, parent.child_by_field_name("right")?, text))
        }
        (Family::Python, "typed_parameter" | "typed_default_parameter") => typed(parent),
        (Family::Kotlin, "variable_declaration" | "parameter" | "class_parameter") => {
            let written = first_named(parent, &["user_type", "nullable_type"])
                .and_then(|written| plain_type(text_of(written, text)));
            written.or_else(|| {
                let property = parent.parent()?;
                (property.kind() == "property_declaration")
                    .then(|| named_children(property).into_iter().last())
                    .flatten()
                    .and_then(|value| value_type(family, value, text))
            })
        }
        (Family::Rust, "let_declaration") if is_field(parent, "pattern", declared) => {
            typed(parent).or_else(|| value_type(family, parent.child_by_field_name("value")?, text))
        }
        (Family::Rust, "parameter") if is_field(parent, "pattern", declared) => typed(parent),
        _ => None,
    }
}

/// The class, object or impl `node` is in: its name and its node.
fn enclosing_class<'tree>(
    family: Family,
    node: Node<'tree>,
    text: &str,
) -> Option<(String, Node<'tree>)> {
    let mut current = node.parent();
    while let Some(class) = current {
        if is_class(family, class.kind()) && class.kind() != "mod_item" {
            let name = match family {
                Family::Kotlin => first_named(class, &["type_identifier"]),
                Family::Rust if class.kind() == "impl_item" => class.child_by_field_name("type"),
                _ => class.child_by_field_name("name"),
            };
            return Some((plain_type(text_of(name?, text))?, class));
        }
        current = class.parent();
    }
    None
}

/// The declared type of the receiver of a call: `this` and `self`, a field of the enclosing
/// class (`this.repo`, `self.repo`), a typed local or parameter, a constructor call, or a type
/// name itself (a static call).
fn receiver_type(family: Family, object: Node, root: Node, text: &str) -> Option<String> {
    if is_self(family, object, text) {
        return enclosing_class(family, object, text).map(|(name, _)| name);
    }
    if let Some((inner, member)) = access_parts(family, object) {
        if !is_self(family, inner, text) {
            return None;
        }
        let (class_name, class) = enclosing_class(family, object, text)?;
        return field_type(
            family,
            class,
            &class_name,
            text_of(member, text),
            root,
            text,
        );
    }
    match object.kind() {
        "identifier" | "simple_identifier" => {
            let name = text_of(object, text);
            if name == "Self" {
                return enclosing_class(family, object, text).map(|(name, _)| name);
            }
            if let Some(declared) = find_local(family, name, object, text) {
                return declared_type(family, declared, text);
            }
            if family == Family::Kotlin
                && let Some((class_name, class)) = enclosing_class(family, object, text)
                && let Some(field) = field_type(family, class, &class_name, name, root, text)
            {
                return Some(field);
            }
            is_type_name(name).then(|| name.to_string())
        }
        "type_identifier" | "scoped_identifier" | "scoped_type_identifier" | "generic_type" => {
            plain_type(text_of(object, text))
        }
        _ => value_type(family, object, text),
    }
}

/// The declared type of the field `name` of `class`.
fn field_type(
    family: Family,
    class: Node,
    class_name: &str,
    name: &str,
    root: Node,
    text: &str,
) -> Option<String> {
    let plain = |written: Node| plain_type(text_of(written, text));
    match family {
        Family::Script => {
            for member in named_children(class.child_by_field_name("body")?) {
                match member.kind() {
                    "public_field_definition" | "field_definition"
                        if member
                            .child_by_field_name("name")
                            .or_else(|| member.child_by_field_name("property"))
                            .is_some_and(|field| text_of(field, text) == name) =>
                    {
                        return member
                            .child_by_field_name("type")
                            .and_then(plain)
                            .or_else(|| {
                                value_type(family, member.child_by_field_name("value")?, text)
                            });
                    }
                    // `constructor(private repo: Repo)`
                    "method_definition"
                        if member
                            .child_by_field_name("name")
                            .is_some_and(|method| text_of(method, text) == "constructor") =>
                    {
                        let parameters = member.child_by_field_name("parameters")?;
                        for parameter in named_children(parameters) {
                            if parameter
                                .child_by_field_name("pattern")
                                .is_some_and(|pattern| text_of(pattern, text) == name)
                                && first_named(parameter, &["accessibility_modifier"]).is_some()
                            {
                                return parameter.child_by_field_name("type").and_then(plain);
                            }
                        }
                    }
                    _ => {}
                }
            }
            None
        }
        Family::Python => {
            // `repo: Repo` in the class body, or `self.repo = Repo()` in a method.
            let mut stack = vec![class];
            while let Some(node) = stack.pop() {
                if node.kind() == "assignment"
                    && let Some(left) = node.child_by_field_name("left")
                {
                    let matches = match left.kind() {
                        "identifier" => text_of(left, text) == name,
                        "attribute" => {
                            left.child_by_field_name("object")
                                .is_some_and(|object| is_self(family, object, text))
                                && left
                                    .child_by_field_name("attribute")
                                    .is_some_and(|attribute| text_of(attribute, text) == name)
                        }
                        _ => false,
                    };
                    let found = matches
                        .then(|| {
                            node.child_by_field_name("type")
                                .and_then(plain)
                                .or_else(|| {
                                    value_type(family, node.child_by_field_name("right")?, text)
                                })
                        })
                        .flatten();
                    if found.is_some() {
                        return found;
                    }
                }
                if node.id() != class.id() && node.kind() == "class_definition" {
                    continue;
                }
                stack.extend(named_children(node));
            }
            None
        }
        Family::Kotlin => {
            for part in named_children(class) {
                match part.kind() {
                    "primary_constructor" => {
                        for parameter in named_children(part) {
                            if first_named(parameter, &["simple_identifier"])
                                .is_some_and(|field| text_of(field, text) == name)
                            {
                                return first_named(parameter, &["user_type", "nullable_type"])
                                    .and_then(plain);
                            }
                        }
                    }
                    "class_body" => {
                        for member in named_children(part) {
                            if member.kind() != "property_declaration" {
                                continue;
                            }
                            let Some(declared) = first_named(member, &["variable_declaration"])
                                .and_then(|variable| first_named(variable, &["simple_identifier"]))
                            else {
                                continue;
                            };
                            if text_of(declared, text) == name {
                                return declared_type(family, declared, text);
                            }
                        }
                    }
                    _ => {}
                }
            }
            None
        }
        Family::Rust => {
            // The struct of the impl, anywhere in the file.
            let mut stack = vec![root];
            while let Some(node) = stack.pop() {
                if node.kind() == "struct_item"
                    && node
                        .child_by_field_name("name")
                        .is_some_and(|struct_name| text_of(struct_name, text) == class_name)
                {
                    for field in named_children(node.child_by_field_name("body")?) {
                        if field
                            .child_by_field_name("name")
                            .is_some_and(|field| text_of(field, text) == name)
                        {
                            return field.child_by_field_name("type").and_then(plain);
                        }
                    }
                    return None;
                }
                if matches!(node.kind(), "source_file" | "mod_item" | "declaration_list") {
                    stack.extend(named_children(node));
                }
            }
            None
        }
    }
}

#[cfg(test)]
#[cfg(feature = "all-languages")]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::symbols::{file_symbols, reference_at};
    use pretty_assertions::assert_eq;

    fn import(path: &str, name: Option<&str>, alias: Option<&str>) -> Import {
        Import {
            path: path.to_string(),
            name: name.map(str::to_string),
            alias: alias.map(str::to_string),
            ..Import::default()
        }
    }

    fn wildcard(path: &str, alias: Option<&str>) -> Import {
        Import {
            wildcard: true,
            ..import(path, None, alias)
        }
    }

    /// The reference at the `nth` match of `needle`, one byte in.
    fn at(language: Language, text: &str, needle: &str, nth: usize) -> Reference {
        let offset = text.match_indices(needle).nth(nth).unwrap().0 + 1;
        reference_at(language, text, offset).unwrap()
    }

    fn call(receiver: Option<&str>, has_receiver: bool) -> ReferenceKind {
        ReferenceKind::Call {
            receiver_type: receiver.map(str::to_string),
            has_receiver,
        }
    }

    const TS: &str = "import { load as l, Repo } from './orders/store';
import * as util from '../util';
import def from 'x';
class Cart {
  private repo: Repo;
  constructor(private store: Store) {}
  add(item: Item): void {
    const x: Repo = make();
    const y = new Store();
    this.repo.save(item);
    this.store.put(item);
    l(1);
    util.f();
    x.go();
    y.go();
    this.add(item);
  }
}
";

    #[test]
    fn typescript_imports() {
        let symbols = file_symbols(Language::TypeScript, TS).unwrap();
        assert_eq!(
            symbols.imports,
            vec![
                import("./orders/store", Some("load"), Some("l")),
                import("./orders/store", Some("Repo"), None),
                wildcard("../util", Some("util")),
                import("x", Some("default"), Some("def")),
            ]
        );
        assert!(symbols.symbols.iter().any(|symbol| symbol.name == "add"));
    }

    #[test]
    fn javascript_requires() {
        let text = "const store = require('./store');\nconst { load, save: s } = require(\"./orders\");\nvar boot = require('./lib').boot;\nfunction f() {\n  const late = require('./late');\n}\nconst x = other('./no');\n";
        let symbols = file_symbols(Language::JavaScript, text).unwrap();
        assert_eq!(
            symbols.imports,
            vec![
                import("./store", Some("default"), Some("store")),
                import("./orders", Some("load"), None),
                import("./orders", Some("save"), Some("s")),
                import("./lib", Some("boot"), Some("boot")),
            ]
        );
        // A required module qualifies a call as an imported one does, and its names are no
        // locals.
        let used = "const store = require('./store');\nconst { load } = require('./x');\nstore.save();\nload();\n";
        let save = at(Language::JavaScript, used, "save()", 0);
        assert_eq!(save.qualifier.as_deref(), Some("store"));
        assert_eq!(at(Language::JavaScript, used, "load()", 0).local, None);
    }

    #[test]
    fn typescript_receivers() {
        let ts = Language::TypeScript;
        assert_eq!(at(ts, TS, "save(", 0).kind, call(Some("Repo"), true));
        assert_eq!(at(ts, TS, "put(", 0).kind, call(Some("Store"), true));
        assert_eq!(at(ts, TS, "go(", 0).kind, call(Some("Repo"), true));
        assert_eq!(at(ts, TS, "go(", 1).kind, call(Some("Store"), true));
        assert_eq!(at(ts, TS, "add(item);", 0).kind, call(Some("Cart"), true));
        let qualified = at(ts, TS, "f();", 0);
        assert_eq!(qualified.kind, call(None, true));
        assert_eq!(qualified.qualifier.as_deref(), Some("util"));
        let aliased = at(ts, TS, "l(1)", 0);
        assert_eq!(aliased.kind, call(None, false));
        assert_eq!(aliased.local, None);
        let local = at(ts, TS, "x.go", 0);
        assert_eq!(local.local.clone().map(|range| &TS[range]), Some("x"));
        assert_ne!(local.local, Some(local.range));
        assert_eq!(at(ts, TS, "Repo = make", 0).kind, ReferenceKind::Type);
    }

    const PY: &str = "from .store import load as l, Repo
import orders.util as u
import os
from shop.models import *


class Cart:
    repo: Repo

    def __init__(self):
        self.store = Store()

    def add(self, item: Item, n=1):
        x: Repo = make()
        y = Store()
        self.repo.save(item)
        self.store.put(item)
        self.add(item)
        u.f(n)
        x.go()
        y.go()
        l(item)
";

    #[test]
    fn python_imports() {
        let symbols = file_symbols(Language::Python, PY).unwrap();
        assert_eq!(
            symbols.imports,
            vec![
                import(".store", Some("load"), Some("l")),
                import(".store", Some("Repo"), None),
                import("orders.util", None, Some("u")),
                import("os", None, None),
                wildcard("shop.models", None),
            ]
        );
    }

    #[test]
    fn python_receivers() {
        let py = Language::Python;
        assert_eq!(at(py, PY, "save(", 0).kind, call(Some("Repo"), true));
        assert_eq!(at(py, PY, "put(", 0).kind, call(Some("Store"), true));
        assert_eq!(at(py, PY, "add(item)", 0).kind, call(Some("Cart"), true));
        assert_eq!(at(py, PY, "go(", 0).kind, call(Some("Repo"), true));
        assert_eq!(at(py, PY, "go(", 1).kind, call(Some("Store"), true));
        assert_eq!(at(py, PY, "f(n)", 0).qualifier.as_deref(), Some("u"));
        let parameter = at(py, PY, "n)", 0);
        assert_eq!(parameter.kind, ReferenceKind::Name);
        assert_eq!(parameter.local.map(|range| &PY[range]), Some("n"));
        assert_eq!(at(py, PY, "l(item)", 0).kind, call(None, false));
    }

    const KT: &str = "package shop.orders

import shop.util.Checks
import shop.util.*
import shop.x.Y as Z

class Cart(private val repo: Repo) {
    val store: Store = Store()
    fun add(item: Item) {
        val x: Repo = make()
        val y = Store()
        repo.save(item)
        store.put(item)
        this.add(item)
        Checks.require(x)
        x.go()
        y.go()
        load(item)
    }
}
";

    #[test]
    fn kotlin_package_and_imports() {
        let symbols = file_symbols(Language::Kotlin, KT).unwrap();
        assert_eq!(symbols.package.as_deref(), Some("shop.orders"));
        assert_eq!(
            symbols.imports,
            vec![
                import("shop.util.Checks", None, None),
                wildcard("shop.util", None),
                import("shop.x.Y", None, Some("Z")),
            ]
        );
        // Locals are not definitions.
        assert!(!symbols.symbols.iter().any(|symbol| symbol.name == "x"));
        assert!(symbols.symbols.iter().any(|symbol| symbol.name == "repo"));
    }

    #[test]
    fn kotlin_receivers() {
        let kt = Language::Kotlin;
        assert_eq!(at(kt, KT, "save(", 0).kind, call(Some("Repo"), true));
        assert_eq!(at(kt, KT, "put(", 0).kind, call(Some("Store"), true));
        assert_eq!(at(kt, KT, "add(item)", 0).kind, call(Some("Cart"), true));
        assert_eq!(at(kt, KT, "require(", 0).kind, call(Some("Checks"), true));
        assert_eq!(at(kt, KT, "go(", 0).kind, call(Some("Repo"), true));
        assert_eq!(at(kt, KT, "go(", 1).kind, call(Some("Store"), true));
        assert_eq!(at(kt, KT, "load(", 0).kind, call(None, false));
    }

    const RS: &str = "use crate::orders::{Repo, store::load as l};
use super::util;
use std::io::*;

struct Cart {
    repo: Box<Repo>,
}

impl Cart {
    fn add(&self, item: &Item) {
        let x: Repo = make();
        let y = Store::new();
        self.repo.save(item);
        self.add(item);
        l(1);
        util::f();
        crate::orders::g();
        Repo::new();
        x.go();
        y.go();
        Self::new();
    }
}
";

    #[test]
    fn rust_imports() {
        let symbols = file_symbols(Language::Rust, RS).unwrap();
        assert_eq!(
            symbols.imports,
            vec![
                import("crate::orders", Some("Repo"), None),
                import("crate::orders::store", Some("load"), Some("l")),
                import("super", Some("util"), None),
                wildcard("std::io", None),
            ]
        );
    }

    #[test]
    fn rust_receivers() {
        let rs = Language::Rust;
        assert_eq!(at(rs, RS, "save(", 0).kind, call(Some("Repo"), true));
        assert_eq!(at(rs, RS, "add(item)", 0).kind, call(Some("Cart"), true));
        assert_eq!(at(rs, RS, "new();", 1).kind, call(Some("Repo"), true));
        assert_eq!(at(rs, RS, "go(", 0).kind, call(Some("Repo"), true));
        assert_eq!(at(rs, RS, "go(", 1).kind, call(Some("Store"), true));
        assert_eq!(at(rs, RS, "new();", 2).kind, call(Some("Cart"), true));
        let module = at(rs, RS, "f();", 0);
        assert_eq!(module.kind, call(None, true));
        assert_eq!(module.qualifier.as_deref(), Some("util"));
        assert_eq!(
            at(rs, RS, "g();", 0).qualifier.as_deref(),
            Some("crate::orders")
        );
        let parameter = at(rs, RS, "item);", 0);
        assert_eq!(parameter.local.map(|range| &RS[range]), Some("item"));
    }

    #[test]
    fn plain_types() {
        assert_eq!(plain_type(": Box<Repo>").as_deref(), Some("Repo"));
        assert_eq!(plain_type("&mut shop::Repo").as_deref(), Some("Repo"));
        assert_eq!(plain_type("Optional[Repo]").as_deref(), Some("Repo"));
        assert_eq!(plain_type("shop.Order?").as_deref(), Some("Order"));
        assert_eq!(plain_type("List<Order>").as_deref(), Some("List"));
        assert_eq!(plain_type("str"), None);
    }
}
