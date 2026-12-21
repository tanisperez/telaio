//! The definitions of a file and the reference under a cursor, for go to definition (ted #168).
//! No index here: an app parses every file with [`file_symbols`] (blocking, meant for background
//! threads), keeps what it needs and resolves a [`Reference`] against it.
//!
//! Java is the first language: its definitions, its package and imports, and for the reference
//! under the cursor the declared type of the receiver of a call (`orders.save(order)` with a
//! field `OrderRepository orders` gives `OrderRepository`) and the local declaration of a name.

use std::ops::Range;

use tree_sitter::{Node, Parser, Query, QueryCursor, StreamingIterator, Tree};

use crate::Language;
use crate::grammar::grammar;
use crate::references::{family, package_and_imports, reference_in};
use crate::supertypes::{Supertype, supertypes_in};

/// What a definition declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SymbolKind {
    Class,
    Interface,
    Enum,
    Record,
    Annotation,
    Method,
    Constructor,
    Field,
    Constant,
    /// A function outside a type (Rust, Python, JavaScript, Kotlin, shell).
    Function,
    /// A module or a namespace.
    Module,
    /// Any other type: a Rust struct or trait, a TypeScript type alias.
    Type,
    /// A Rust macro.
    Macro,
    /// A dependency of a Maven POM (ted #177).
    Dependency,
    /// A plugin of a Maven POM.
    Plugin,
    /// A variable: a property of a POM, a variable of a pipeline.
    Variable,
    /// A stage of a GitLab CI pipeline (ted #178).
    Stage,
    /// A job of a pipeline.
    Job,
    /// A hidden job of a pipeline (`.base`) or a YAML anchor (`&base`), to extend or reuse.
    Template,
}

impl SymbolKind {
    /// Whether it declares a type: a class, an interface, an enum, a record or an annotation.
    pub fn is_type(self) -> bool {
        matches!(
            self,
            SymbolKind::Class
                | SymbolKind::Interface
                | SymbolKind::Enum
                | SymbolKind::Record
                | SymbolKind::Annotation
                | SymbolKind::Type
        )
    }
}

/// One definition of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    pub kind: SymbolKind,
    /// Byte range of the name in the file.
    pub name_range: Range<usize>,
    /// Line of the name, 0 based.
    pub line: usize,
    /// The type it is declared in, for members and nested types.
    pub container: Option<String>,
    /// The name with its parameters for methods and constructors (`save(Order order)`), the name
    /// alone otherwise.
    pub signature: String,
}

/// An `import` of a file.
///
/// In Java and Kotlin `path` is the qualified name of what is imported (`a.b.Order`) and `name`
/// is `None`. In TypeScript, JavaScript, Python and Rust `path` is the module as written
/// (`./orders/store`, `.store`, `orders.util`, `crate::orders`) and `name` what is taken from
/// it, `None` when the module itself is imported (`import orders.util`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Import {
    /// The dotted path, without the `.*` of a wildcard import.
    pub path: String,
    /// `import a.b.*;`, `from a import *`, `use a::*;`, or a namespace import
    /// (`import * as util from './util'`, with its `alias`).
    pub wildcard: bool,
    /// `import static a.b.C.method;`
    pub is_static: bool,
    /// The name taken from the module: `load` in `from .store import load`. `default` for the
    /// default import of a script module.
    pub name: Option<String>,
    /// The local name it is bound to: `l` in `import { load as l }`.
    pub alias: Option<String>,
}

/// What [`file_symbols`] finds in a file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileSymbols {
    pub package: Option<String>,
    pub imports: Vec<Import>,
    pub symbols: Vec<Symbol>,
    /// What its types extend and implement (ted #217): Java, TypeScript, JavaScript and Rust.
    pub supertypes: Vec<Supertype>,
}

/// What the identifier under a cursor is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReferenceKind {
    /// A type name: `Order`, `new Order(...)`, `extends Base`.
    Type,
    /// A method call or a method reference. `receiver_type` is the declared type of what it is
    /// called on when the file says it (a field, a parameter, a local, or a type name for a static
    /// call), `None` for a call without receiver or an unknown one. `has_receiver` tells the two
    /// apart.
    Call {
        receiver_type: Option<String>,
        has_receiver: bool,
    },
    /// Any other name: a field, a variable, a constant.
    Name,
}

/// The identifier under a cursor and what it refers to, as far as its own file tells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    pub name: String,
    /// Byte range of the identifier.
    pub range: Range<usize>,
    pub kind: ReferenceKind,
    /// The declaration of the name in the same file, when it is a parameter or a local variable
    /// of the enclosing method, or the identifier is itself a declaration: byte range of the
    /// declared name.
    pub local: Option<Range<usize>>,
    /// What the name is accessed on, as written, when it may be a module or a type: `util` in
    /// `util.load()`, `crate::orders` in `crate::orders::load()`. `None` in Java, on `this` and
    /// `self`, and on anything that is not a plain path.
    pub qualifier: Option<String>,
}

/// Whether [`file_symbols`] and [`reference_at`] know `language`: Java, and TypeScript,
/// JavaScript, Python, Kotlin and Rust with their definitions query.
pub fn has_symbols(language: Language) -> bool {
    match language {
        Language::Java => language.has_grammar(),
        _ => family(language).is_some() && tags_query(language).is_some(),
    }
}

const JAVA_DEFINITIONS: &str = r#"
(class_declaration name: (identifier) @name) @class
(interface_declaration name: (identifier) @name) @interface
(enum_declaration name: (identifier) @name) @enum
(record_declaration name: (identifier) @name) @record
(annotation_type_declaration name: (identifier) @name) @annotation
(method_declaration name: (identifier) @name) @method
(constructor_declaration name: (identifier) @name) @constructor
(field_declaration declarator: (variable_declarator name: (identifier) @name)) @field
(constant_declaration declarator: (variable_declarator name: (identifier) @name)) @field
(enum_constant name: (identifier) @name) @constant
"#;

fn java_query() -> Option<&'static Query> {
    static QUERY: std::sync::OnceLock<Option<Query>> = std::sync::OnceLock::new();
    QUERY
        .get_or_init(|| {
            let grammar = grammar(Language::Java)?;
            Query::new(&grammar.language, JAVA_DEFINITIONS).ok()
        })
        .as_ref()
}

pub(crate) fn parse(language: Language, text: &str) -> Option<Tree> {
    let grammar = grammar(language)?;
    let mut parser = Parser::new();
    parser.set_language(&grammar.language).ok()?;
    parser.parse(text, None)
}

pub(crate) fn text_of<'a>(node: Node, text: &'a str) -> &'a str {
    text.get(node.byte_range()).unwrap_or("")
}

/// The definitions, package and imports of `text`, a file in `language`. `None` when the language
/// has no symbols ([`has_symbols`]). Blocking: a parse of the whole file.
pub fn file_symbols(language: Language, text: &str) -> Option<FileSymbols> {
    if !has_symbols(language) {
        return None;
    }
    if let Some(family) = family(language) {
        let query = tags_query(language)?;
        let tree = parse(language, text)?;
        let (package, imports) = package_and_imports(family, tree.root_node(), text);
        return Some(FileSymbols {
            package,
            imports,
            symbols: tags_in(query, tree.root_node(), text),
            supertypes: supertypes_in(language, tree.root_node(), text),
        });
    }
    let query = java_query()?;
    let tree = parse(language, text)?;
    let root = tree.root_node();
    let mut result = FileSymbols {
        supertypes: supertypes_in(language, root, text),
        ..FileSymbols::default()
    };

    let mut walker = root.walk();
    for child in root.children(&mut walker) {
        match child.kind() {
            "package_declaration" => {
                result.package = named_path(child, text);
            }
            "import_declaration" => {
                if let Some(path) = named_path(child, text) {
                    let mut inner = child.walk();
                    let children: Vec<Node> = child.children(&mut inner).collect();
                    result.imports.push(Import {
                        path,
                        wildcard: children.iter().any(|node| node.kind() == "asterisk"),
                        is_static: children.iter().any(|node| node.kind() == "static"),
                        ..Import::default()
                    });
                }
            }
            _ => {}
        }
    }

    let name_index = query.capture_index_for_name("name");
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, root, text.as_bytes());
    while let Some(found) = matches.next() {
        let Some(name) = found
            .captures()
            .iter()
            .find(|capture| Some(capture.index) == name_index)
        else {
            continue;
        };
        let Some(definition) = found
            .captures()
            .iter()
            .find(|capture| Some(capture.index) != name_index)
        else {
            continue;
        };
        let kind = match query.capture_names()[definition.index as usize] {
            "class" => SymbolKind::Class,
            "interface" => SymbolKind::Interface,
            "enum" => SymbolKind::Enum,
            "record" => SymbolKind::Record,
            "annotation" => SymbolKind::Annotation,
            "method" => SymbolKind::Method,
            "constructor" => SymbolKind::Constructor,
            "field" => SymbolKind::Field,
            _ => SymbolKind::Constant,
        };
        let node = name.node;
        let name = text_of(node, text).to_string();
        let signature = match definition.node.child_by_field_name("parameters") {
            Some(parameters) => format!("{name}{}", squash(text_of(parameters, text))),
            None => name.clone(),
        };
        result.symbols.push(Symbol {
            name,
            kind,
            name_range: node.byte_range(),
            line: node.start_position().row,
            container: container_of(definition.node, text),
            signature,
        });
    }
    result.symbols.sort_by_key(|symbol| symbol.name_range.start);
    Some(result)
}

/// The dotted name a package or import declaration holds.
fn named_path(node: Node, text: &str) -> Option<String> {
    let mut walker = node.walk();
    node.children(&mut walker)
        .find(|child| matches!(child.kind(), "scoped_identifier" | "identifier"))
        .map(|child| text_of(child, text).split_whitespace().collect())
}

/// Whitespace runs as one space, for a signature on one line.
pub(crate) fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

const TYPE_DECLARATIONS: [&str; 5] = [
    "class_declaration",
    "interface_declaration",
    "enum_declaration",
    "record_declaration",
    "annotation_type_declaration",
];

/// The name of the type a definition is declared in.
fn container_of(node: Node, text: &str) -> Option<String> {
    let mut parent = node.parent();
    while let Some(current) = parent {
        if TYPE_DECLARATIONS.contains(&current.kind()) {
            return current
                .child_by_field_name("name")
                .map(|name| text_of(name, text).to_string());
        }
        parent = current.parent();
    }
    None
}

/// A type as written, down to its simple name: `java.util.List<Order>[]` gives `List`.
fn simple_type(written: &str) -> String {
    let base = written.split('<').next().unwrap_or(written);
    let base = base.trim_end_matches("[]").trim();
    base.rsplit('.').next().unwrap_or(base).to_string()
}

/// The identifier under `offset` in `text` and what it refers to. `None` when the language has no
/// symbols or there is no identifier there. Blocking: a parse of the whole file.
pub fn reference_at(language: Language, text: &str, offset: usize) -> Option<Reference> {
    if !has_symbols(language) {
        return None;
    }
    let tree = parse(language, text)?;
    let root = tree.root_node();
    if let Some(family) = family(language) {
        return reference_in(family, root, text, offset);
    }
    let node = identifier_node(root, offset)?;
    let name = text_of(node, text).to_string();
    let parent = node.parent();
    let parent_kind = parent.map(|parent| parent.kind()).unwrap_or("");

    // A declaration: the cursor is on the name being declared.
    let declares = parent.is_some_and(|parent| {
        parent
            .child_by_field_name("name")
            .is_some_and(|declared| declared.id() == node.id())
            && (TYPE_DECLARATIONS.contains(&parent_kind)
                || matches!(
                    parent_kind,
                    "method_declaration"
                        | "constructor_declaration"
                        | "variable_declarator"
                        | "formal_parameter"
                        | "enum_constant"
                ))
    });

    let kind = if node.kind() == "type_identifier" {
        ReferenceKind::Type
    } else if parent_kind == "method_invocation"
        && parent
            .and_then(|parent| parent.child_by_field_name("name"))
            .is_some_and(|called| called.id() == node.id())
    {
        let object = parent.and_then(|parent| parent.child_by_field_name("object"));
        ReferenceKind::Call {
            receiver_type: object.and_then(|object| receiver_type(object, text, offset, root)),
            has_receiver: object.is_some(),
        }
    } else if parent_kind == "method_reference" {
        let object = parent.and_then(|parent| parent.named_child(0));
        ReferenceKind::Call {
            receiver_type: object.and_then(|object| receiver_type(object, text, offset, root)),
            has_receiver: object.is_some(),
        }
    } else if name.starts_with(|c: char| c.is_ascii_uppercase())
        && !name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c == '_' || c.is_ascii_digit())
        && parent_kind != "field_access"
    {
        // `Order.from(...)`: an identifier used as a type, a static call's receiver.
        ReferenceKind::Type
    } else {
        ReferenceKind::Name
    };

    let local = if declares {
        Some(node.byte_range())
    } else if kind == ReferenceKind::Name && parent_kind != "field_access" {
        local_declaration(&name, node, text).map(|declared| declared.byte_range())
    } else {
        None
    };

    Some(Reference {
        name,
        range: node.byte_range(),
        kind,
        local,
        qualifier: None,
    })
}

/// The identifier at `offset`, or just before it (a cursor at the end of a word).
fn identifier_node(root: Node, offset: usize) -> Option<Node> {
    let is_identifier = |node: &Node| matches!(node.kind(), "identifier" | "type_identifier");
    let at = root.descendant_for_byte_range(offset, offset)?;
    if is_identifier(&at) {
        return Some(at);
    }
    let before =
        root.descendant_for_byte_range(offset.saturating_sub(1), offset.saturating_sub(1))?;
    is_identifier(&before).then_some(before)
}

/// The declared type of `object`, the receiver of a call: a type name itself (a static call), or
/// the type of a local, a parameter or a field of that name, `this.field` included.
fn receiver_type(object: Node, text: &str, offset: usize, root: Node) -> Option<String> {
    let name_node = match object.kind() {
        "identifier" => object,
        "field_access" => {
            let base = object.child_by_field_name("object")?;
            if base.kind() != "this" {
                return None;
            }
            object.child_by_field_name("field")?
        }
        // `this.save()`, `this::save`: the type it is in.
        "this" => return container_of(object, text),
        "type_identifier" | "scoped_type_identifier" => {
            return Some(simple_type(text_of(object, text)));
        }
        _ => return None,
    };
    let name = text_of(name_node, text);
    if object.kind() == "identifier"
        && let Some(declared) = local_declaration(name, name_node, text)
        && let Some(written) = declared_type(declared, text)
    {
        return Some(written);
    }
    if let Some(field) = field_type(name, offset, root, text) {
        return Some(field);
    }
    // A capitalized name that is not a variable: a type, `Orders.create()`.
    name.starts_with(|c: char| c.is_ascii_uppercase())
        .then(|| name.to_string())
}

/// The simple type of the declaration whose name is `declared`.
fn declared_type(declared: Node, text: &str) -> Option<String> {
    let parent = declared.parent()?;
    let typed = match parent.kind() {
        "variable_declarator" => parent.parent()?,
        "formal_parameter" | "catch_formal_parameter" | "spread_parameter" => parent,
        _ => return None,
    };
    let written = typed.child_by_field_name("type").or_else(|| {
        // `catch (IOException e)`: the type is a child without a field name.
        let mut walker = typed.walk();
        typed
            .named_children(&mut walker)
            .find(|child| child.kind().ends_with("type") || child.kind() == "catch_type")
    })?;
    let written = text_of(written, text);
    (written != "var").then(|| simple_type(written))
}

/// The parameter or local variable named `name` declared before `usage` in its enclosing method
/// or lambda: the name node of its declaration.
fn local_declaration<'tree>(name: &str, usage: Node<'tree>, text: &str) -> Option<Node<'tree>> {
    let mut scope = usage.parent();
    while let Some(current) = scope {
        if matches!(
            current.kind(),
            "method_declaration" | "constructor_declaration" | "lambda_expression"
        ) {
            return find_declaration(current, name, usage.start_byte(), text);
        }
        if TYPE_DECLARATIONS.contains(&current.kind()) {
            return None;
        }
        scope = current.parent();
    }
    None
}

/// The last declaration of `name` inside `scope` that starts before `before`.
fn find_declaration<'tree>(
    scope: Node<'tree>,
    name: &str,
    before: usize,
    text: &str,
) -> Option<Node<'tree>> {
    let mut found = None;
    let mut stack = vec![scope];
    while let Some(node) = stack.pop() {
        if node.start_byte() >= before {
            continue;
        }
        let declares = match node.kind() {
            "variable_declarator" | "formal_parameter" | "catch_formal_parameter" => {
                node.child_by_field_name("name")
            }
            "spread_parameter" => {
                let mut walker = node.walk();
                node.named_children(&mut walker)
                    .find(|child| child.kind() == "variable_declarator")
                    .and_then(|declarator| declarator.child_by_field_name("name"))
            }
            "lambda_expression" if node.id() != scope.id() => None,
            _ => None,
        };
        if let Some(declared) = declares
            && text_of(declared, text) == name
            && found.is_none_or(|previous: Node| previous.start_byte() < declared.start_byte())
        {
            found = Some(declared);
        }
        // Not into nested types or other lambdas' bodies beyond the usage.
        if TYPE_DECLARATIONS.contains(&node.kind()) && node.id() != scope.id() {
            continue;
        }
        let mut walker = node.walk();
        stack.extend(node.children(&mut walker));
    }
    found
}

/// The simple type of the field `name` of the type that encloses `offset`.
fn field_type(name: &str, offset: usize, root: Node, text: &str) -> Option<String> {
    let mut node = root.descendant_for_byte_range(offset, offset)?;
    loop {
        if TYPE_DECLARATIONS.contains(&node.kind()) {
            let body = node.child_by_field_name("body")?;
            let mut walker = body.walk();
            for member in body.named_children(&mut walker) {
                if member.kind() != "field_declaration" {
                    continue;
                }
                let mut inner = member.walk();
                for declarator in member.children_by_field_name("declarator", &mut inner) {
                    if declarator
                        .child_by_field_name("name")
                        .is_some_and(|declared| text_of(declared, text) == name)
                    {
                        let written = member.child_by_field_name("type")?;
                        return Some(simple_type(text_of(written, text)));
                    }
                }
            }
        }
        node = node.parent()?;
    }
}

/// Whether [`file_tags`] knows `language`: it has a grammar with a query of its definitions.
pub fn has_tags(language: Language) -> bool {
    language == Language::Java && language.has_grammar()
        || matches!(language, Language::Maven | Language::GitLabCi)
        || tags_query(language).is_some()
}

/// Kotlin's grammar ships no `tags.scm`: its definitions, written here.
#[cfg(feature = "kotlin")]
const KOTLIN_TAGS: &str = r#"
(class_declaration (type_identifier) @name) @definition.class
(object_declaration (type_identifier) @name) @definition.class
(function_declaration (simple_identifier) @name) @definition.function
(source_file (property_declaration (variable_declaration (simple_identifier) @name)) @definition.field)
(class_body (property_declaration (variable_declaration (simple_identifier) @name)) @definition.field)
(class_parameter (binding_pattern_kind) (simple_identifier) @name) @definition.field
"#;

/// The shell grammar ships no `tags.scm` either.
#[cfg(feature = "bash")]
const SHELL_TAGS: &str = r#"
(function_definition name: (word) @name) @definition.function
"#;

/// The query of the definitions of `language`, from its grammar's `tags.scm` where it has one.
/// Java is not here: [`file_tags`] takes its definitions from [`file_symbols`].
fn tags_query(language: Language) -> Option<&'static Query> {
    type Cell = std::sync::OnceLock<Option<Query>>;
    fn build(
        cell: &'static Cell,
        language: Language,
        source: impl FnOnce() -> String,
    ) -> Option<&'static Query> {
        cell.get_or_init(|| {
            let grammar = grammar(language)?;
            // A query that does not compile leaves the language without tags: the tests
            // compile every one.
            Query::new(&grammar.language, &source()).ok()
        })
        .as_ref()
    }
    match language {
        #[cfg(feature = "rust")]
        Language::Rust => {
            static CELL: Cell = Cell::new();
            // Its tags leave out the methods a trait declares with no body.
            build(&CELL, language, || {
                format!(
                    "{}\n(function_signature_item name: (identifier) @name) @definition.method",
                    tree_sitter_rust::TAGS_QUERY
                )
            })
        }
        #[cfg(feature = "python")]
        Language::Python => {
            static CELL: Cell = Cell::new();
            build(&CELL, language, || {
                tree_sitter_python::TAGS_QUERY.to_string()
            })
        }
        #[cfg(feature = "javascript")]
        Language::JavaScript => {
            static CELL: Cell = Cell::new();
            build(&CELL, language, || {
                tree_sitter_javascript::TAGS_QUERY.to_string()
            })
        }
        // TypeScript's own tags only add what JavaScript lacks, as its highlights do.
        #[cfg(feature = "typescript")]
        Language::TypeScript => {
            static CELL: Cell = Cell::new();
            build(&CELL, language, || {
                format!(
                    "{}\n{}",
                    tree_sitter_javascript::TAGS_QUERY,
                    tree_sitter_typescript::TAGS_QUERY
                )
            })
        }
        #[cfg(feature = "typescript")]
        Language::Tsx => {
            static CELL: Cell = Cell::new();
            build(&CELL, language, || {
                format!(
                    "{}\n{}",
                    tree_sitter_javascript::TAGS_QUERY,
                    tree_sitter_typescript::TAGS_QUERY
                )
            })
        }
        #[cfg(feature = "kotlin")]
        Language::Kotlin => {
            static CELL: Cell = Cell::new();
            build(&CELL, language, || KOTLIN_TAGS.to_string())
        }
        #[cfg(feature = "bash")]
        Language::Shell => {
            static CELL: Cell = Cell::new();
            build(&CELL, language, || SHELL_TAGS.to_string())
        }
        _ => None,
    }
}

/// The nodes a definition can be nested in, for its container: classes, impls, traits, modules.
const CONTAINERS: [&str; 14] = [
    "class_declaration",
    "abstract_class_declaration",
    "class_definition",
    "class",
    "interface_declaration",
    "object_declaration",
    "impl_item",
    "trait_item",
    "mod_item",
    "module",
    "internal_module",
    "enum_declaration",
    "record_declaration",
    "struct_item",
];

/// The name of the class, impl or module `node` is nested in, for [`file_tags`].
fn tag_container(node: Node, text: &str) -> Option<String> {
    let mut parent = node.parent();
    while let Some(current) = parent {
        if CONTAINERS.contains(&current.kind()) {
            let name = current
                .child_by_field_name("name")
                .or_else(|| current.child_by_field_name("type"))
                .or_else(|| {
                    let mut walker = current.walk();
                    current
                        .named_children(&mut walker)
                        .find(|child| child.kind() == "type_identifier")
                });
            if let Some(name) = name {
                return Some(squash(text_of(name, text)));
            }
        }
        parent = current.parent();
    }
    None
}

/// The definitions of `text`, a file in `language`, by name only: what its grammar's definitions
/// query finds, with no package, imports nor references. For go to definition by name (ted #168)
/// in every language [`has_tags`] knows. `None` when it knows none. Blocking: a parse of the whole
/// file.
pub fn file_tags(language: Language, text: &str) -> Option<Vec<Symbol>> {
    if language == Language::Java {
        return file_symbols(language, text).map(|symbols| symbols.symbols);
    }
    if matches!(language, Language::Maven | Language::GitLabCi) {
        return Some(crate::config::config_symbols(language, text));
    }
    let query = tags_query(language)?;
    let tree = parse(language, text)?;
    Some(tags_in(query, tree.root_node(), text))
}

/// What a definitions query finds under `root`.
fn tags_in(query: &Query, root: Node, text: &str) -> Vec<Symbol> {
    let names = query.capture_names();
    let name_index = query.capture_index_for_name("name");
    let mut symbols = Vec::new();
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, root, text.as_bytes());
    while let Some(found) = matches.next() {
        let Some(definition) = found
            .captures()
            .iter()
            .find(|capture| names[capture.index as usize].starts_with("definition."))
        else {
            continue;
        };
        let Some(name) = found
            .captures()
            .iter()
            .find(|capture| Some(capture.index) == name_index)
        else {
            continue;
        };
        let kind = match &names[definition.index as usize]["definition.".len()..] {
            "class" => SymbolKind::Class,
            "interface" => SymbolKind::Interface,
            "enum" => SymbolKind::Enum,
            "method" => SymbolKind::Method,
            "field" | "property" => SymbolKind::Field,
            "constant" => SymbolKind::Constant,
            "module" => SymbolKind::Module,
            "macro" => SymbolKind::Macro,
            "type" | "trait" | "struct" | "union" => SymbolKind::Type,
            _ => SymbolKind::Function,
        };
        let node = name.node;
        let name = text_of(node, text).to_string();
        if name.is_empty() {
            continue;
        }
        let parameters = definition
            .node
            .child_by_field_name("parameters")
            .or_else(|| {
                let mut walker = definition.node.walk();
                definition
                    .node
                    .named_children(&mut walker)
                    .find(|child| child.kind() == "function_value_parameters")
            });
        let signature = match parameters {
            Some(parameters) => format!("{name}{}", squash(text_of(parameters, text))),
            None => name.clone(),
        };
        symbols.push(Symbol {
            name,
            kind,
            name_range: node.byte_range(),
            line: node.start_position().row,
            container: tag_container(definition.node, text),
            signature,
        });
    }
    symbols.sort_by_key(|symbol| symbol.name_range.start);
    // A tags query can match one name twice (a method and a function pattern).
    symbols.dedup_by(|a, b| a.name_range == b.name_range);
    symbols
}

#[cfg(test)]
#[cfg(feature = "java")]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    const SERVICE: &str = r#"package codes.tanis.orders;

import java.util.List;
import codes.tanis.payments.*;
import static codes.tanis.Checks.require;

public class OrderService {
    private final OrderRepository repository;
    private static final int MAX = 10;

    public OrderService(OrderRepository repository) {
        this.repository = repository;
    }

    public Order place(Cart cart, int count) {
        Order order = Order.from(cart);
        repository.save(order);
        this.repository.flush();
        List<Order> all = repository.findAll();
        process(order);
        return order;
    }

    private void process(Order order) {}

    enum State { OPEN, CLOSED }
}
"#;

    fn offset_of(needle: &str, nth: usize) -> usize {
        SERVICE
            .match_indices(needle)
            .nth(nth)
            .map(|(at, _)| at)
            .unwrap()
            + 1
    }

    #[test]
    fn java_definitions_package_and_imports() {
        let found = file_symbols(Language::Java, SERVICE).unwrap();
        assert_eq!(found.package.as_deref(), Some("codes.tanis.orders"));
        assert_eq!(
            found.imports,
            vec![
                Import {
                    path: "java.util.List".into(),
                    wildcard: false,
                    is_static: false,
                    ..Import::default()
                },
                Import {
                    path: "codes.tanis.payments".into(),
                    wildcard: true,
                    is_static: false,
                    ..Import::default()
                },
                Import {
                    path: "codes.tanis.Checks.require".into(),
                    wildcard: false,
                    is_static: true,
                    ..Import::default()
                },
            ]
        );
        let summary: Vec<(String, SymbolKind, Option<String>, String)> = found
            .symbols
            .iter()
            .map(|symbol| {
                (
                    symbol.name.clone(),
                    symbol.kind,
                    symbol.container.clone(),
                    symbol.signature.clone(),
                )
            })
            .collect();
        let service = Some("OrderService".to_string());
        assert_eq!(
            summary,
            vec![
                (
                    "OrderService".into(),
                    SymbolKind::Class,
                    None,
                    "OrderService".into()
                ),
                (
                    "repository".into(),
                    SymbolKind::Field,
                    service.clone(),
                    "repository".into()
                ),
                (
                    "MAX".into(),
                    SymbolKind::Field,
                    service.clone(),
                    "MAX".into()
                ),
                (
                    "OrderService".into(),
                    SymbolKind::Constructor,
                    service.clone(),
                    "OrderService(OrderRepository repository)".into()
                ),
                (
                    "place".into(),
                    SymbolKind::Method,
                    service.clone(),
                    "place(Cart cart, int count)".into()
                ),
                (
                    "process".into(),
                    SymbolKind::Method,
                    service.clone(),
                    "process(Order order)".into()
                ),
                ("State".into(), SymbolKind::Enum, service, "State".into()),
                (
                    "OPEN".into(),
                    SymbolKind::Constant,
                    Some("State".into()),
                    "OPEN".into()
                ),
                (
                    "CLOSED".into(),
                    SymbolKind::Constant,
                    Some("State".into()),
                    "CLOSED".into()
                ),
            ]
        );
        assert_eq!(found.symbols[0].line, 6);
    }

    #[test]
    fn a_call_on_a_field_knows_the_fields_type() {
        let reference = reference_at(Language::Java, SERVICE, offset_of("save(", 0)).unwrap();
        assert_eq!(reference.name, "save");
        assert_eq!(
            reference.kind,
            ReferenceKind::Call {
                receiver_type: Some("OrderRepository".into()),
                has_receiver: true
            }
        );
        let flush = reference_at(Language::Java, SERVICE, offset_of("flush", 0)).unwrap();
        assert_eq!(
            flush.kind,
            ReferenceKind::Call {
                receiver_type: Some("OrderRepository".into()),
                has_receiver: true
            }
        );
    }

    #[test]
    fn a_static_call_and_a_call_without_receiver() {
        let from = reference_at(Language::Java, SERVICE, offset_of("from(", 0)).unwrap();
        assert_eq!(
            from.kind,
            ReferenceKind::Call {
                receiver_type: Some("Order".into()),
                has_receiver: true
            }
        );
        let process =
            reference_at(Language::Java, SERVICE, offset_of("process(order)", 0)).unwrap();
        assert_eq!(
            process.kind,
            ReferenceKind::Call {
                receiver_type: None,
                has_receiver: false
            }
        );
    }

    #[test]
    fn types_and_locals() {
        let order_type =
            reference_at(Language::Java, SERVICE, offset_of("Order order =", 0)).unwrap();
        assert_eq!(
            (order_type.name.as_str(), &order_type.kind),
            ("Order", &ReferenceKind::Type)
        );
        let static_receiver =
            reference_at(Language::Java, SERVICE, offset_of("Order.from", 0)).unwrap();
        assert_eq!(static_receiver.kind, ReferenceKind::Type);

        // `order` in `repository.save(order)` is the local declared on the line above.
        let usage = offset_of("save(order", 0) + "save(".len();
        let local = reference_at(Language::Java, SERVICE, usage).unwrap();
        assert_eq!(local.kind, ReferenceKind::Name);
        let declared = local.local.unwrap();
        assert_eq!(&SERVICE[declared.clone()], "order");
        assert_eq!(declared.start, SERVICE.find("order = Order").unwrap());

        // A parameter.
        let cart = offset_of("from(cart", 0) + "from(".len();
        let parameter = reference_at(Language::Java, SERVICE, cart)
            .unwrap()
            .local
            .unwrap();
        assert_eq!(parameter.start, SERVICE.find("cart, int").unwrap());
    }

    #[test]
    fn simple_types_drop_packages_generics_and_arrays() {
        assert_eq!(simple_type("java.util.List<Order>"), "List");
        assert_eq!(simple_type("Order[]"), "Order");
        assert_eq!(simple_type("Map<String, List<Order>>"), "Map");
    }
}

#[cfg(test)]
#[cfg(feature = "all-languages")]
#[allow(clippy::unwrap_used)]
mod tag_tests {
    use super::*;

    fn names(language: Language, text: &str) -> Vec<(String, SymbolKind, Option<String>)> {
        file_tags(language, text)
            .unwrap()
            .into_iter()
            .map(|symbol| (symbol.name, symbol.kind, symbol.container))
            .collect()
    }

    #[test]
    fn every_tags_language_finds_its_definitions() {
        let python = names(
            Language::Python,
            "class Order:\n    def total(self, tax):\n        return 1\n\ndef load(path):\n    pass\n",
        );
        assert!(python.contains(&("Order".into(), SymbolKind::Class, None)));
        assert!(python.contains(&("total".into(), SymbolKind::Function, Some("Order".into()))));
        assert!(python.contains(&("load".into(), SymbolKind::Function, None)));

        let typescript = names(
            Language::TypeScript,
            "export class Cart {\n  add(item: Item): void {}\n}\ninterface Item { id: string }\nfunction total(cart: Cart) { return 0 }\n",
        );
        for name in ["Cart", "add", "Item", "total"] {
            assert!(
                typescript.iter().any(|(found, _, _)| found == name),
                "{name}: {typescript:?}"
            );
        }

        let rust = names(
            Language::Rust,
            "struct Buffer;\nimpl Buffer {\n    fn len(&self) -> usize { 0 }\n}\nfn main() {}\nmacro_rules! log { () => {} }\n",
        );
        for name in ["Buffer", "len", "main", "log"] {
            assert!(
                rust.iter().any(|(found, _, _)| found == name),
                "{name}: {rust:?}"
            );
        }

        let kotlin = names(
            Language::Kotlin,
            "class Repo {\n    val size = 1\n    fun save(order: Order) {}\n}\nobject Registry\nfun main() {}\n",
        );
        for name in ["Repo", "size", "save", "Registry", "main"] {
            assert!(
                kotlin.iter().any(|(found, _, _)| found == name),
                "{name}: {kotlin:?}"
            );
        }

        let shell = names(
            Language::Shell,
            "deploy() {\n  echo hi\n}\nfunction build {\n  :\n}\n",
        );
        assert_eq!(
            shell
                .iter()
                .map(|(name, _, _)| name.as_str())
                .collect::<Vec<_>>(),
            ["deploy", "build"]
        );
        assert!(has_tags(Language::Java));
        assert!(!has_tags(Language::Json));
    }

    #[test]
    fn a_signature_keeps_the_parameters() {
        let symbols = file_tags(
            Language::Python,
            "def load(path, *, strict=False):\n    pass\n",
        )
        .unwrap();
        assert_eq!(symbols[0].signature, "load(path, *, strict=False)");
    }
}
