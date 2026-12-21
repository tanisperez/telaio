//! What the types of a file extend and implement, for go to implementations (ted #217): Java,
//! TypeScript, JavaScript and Rust. Only what the file says with `extends`, `implements` or
//! `impl Trait for Type`: no anonymous classes, no lambdas, no `derive`, and no TypeScript object
//! that merely has the shape of an interface.

use std::ops::Range;

use tree_sitter::Node;

use crate::Language;
use crate::symbols::{Reference, ReferenceKind, text_of};

/// One type that extends or implements another, as its file writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Supertype {
    /// The simple name of the type that extends or implements.
    pub subtype: String,
    /// Byte range of that name: in its declaration, or in the `impl` in Rust.
    pub subtype_range: Range<usize>,
    /// Line of that name, 0 based.
    pub line: usize,
    /// Byte range of the declaration, or of the `impl` in Rust: the members in it are those of
    /// the type.
    pub body: Range<usize>,
    /// The type it extends or implements, to resolve as any other reference of the file.
    pub supertype: Reference,
}

/// The type declarations that can have supertypes, `impl_item` included.
const DECLARATIONS: [&str; 7] = [
    "class_declaration",
    "abstract_class_declaration",
    "class",
    "interface_declaration",
    "enum_declaration",
    "record_declaration",
    "impl_item",
];

/// Every supertype written under `root`, in the order of the file.
pub(crate) fn supertypes_in(language: Language, root: Node, text: &str) -> Vec<Supertype> {
    if !matches!(
        language,
        Language::Java
            | Language::TypeScript
            | Language::Tsx
            | Language::JavaScript
            | Language::Rust
    ) {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if DECLARATIONS.contains(&node.kind()) {
            declaration(node, text, &mut found);
        }
        let mut walker = node.walk();
        stack.extend(node.named_children(&mut walker));
    }
    found.sort_by_key(|supertype| (supertype.body.start, supertype.supertype.range.start));
    found
}

fn declaration(node: Node, text: &str, found: &mut Vec<Supertype>) {
    let (name, supers) = if node.kind() == "impl_item" {
        // `impl Trait for Type`; an inherent `impl Type` has no trait.
        let (Some(of), Some(name)) = (
            node.child_by_field_name("trait"),
            node.child_by_field_name("type"),
        ) else {
            return;
        };
        (type_name(name), vec![of])
    } else {
        let mut supers = Vec::new();
        let mut walker = node.walk();
        for child in node.named_children(&mut walker) {
            match child.kind() {
                // Java's `extends A`, `implements A, B`, an interface's `extends A, B`, and
                // TypeScript's interface.
                "superclass"
                | "super_interfaces"
                | "extends_interfaces"
                | "extends_type_clause" => types_under(child, &mut supers),
                "class_heritage" => {
                    let mut inner = child.walk();
                    let clauses: Vec<Node> = child.named_children(&mut inner).collect();
                    // JavaScript's grammar holds the expression itself, with no clause.
                    if clauses.iter().any(|clause| {
                        matches!(clause.kind(), "extends_clause" | "implements_clause")
                    }) {
                        for clause in clauses {
                            types_under(clause, &mut supers);
                        }
                    } else {
                        types_under(child, &mut supers);
                    }
                }
                _ => {}
            }
        }
        (node.child_by_field_name("name"), supers)
    };
    let Some(name) = name else {
        return;
    };
    for written in supers {
        let Some(supertype) = type_name(written) else {
            continue;
        };
        found.push(Supertype {
            subtype: text_of(name, text).to_string(),
            subtype_range: name.byte_range(),
            line: name.start_position().row,
            body: node.byte_range(),
            supertype: Reference {
                name: text_of(supertype, text).to_string(),
                range: supertype.byte_range(),
                kind: ReferenceKind::Type,
                local: None,
                qualifier: qualifier_of(supertype, text),
            },
        });
    }
}

/// The types a clause lists: its children, those of Java's `type_list`, never the type arguments
/// (`extends Base<Order>` has `Order` in a node of its own in TypeScript).
fn types_under<'tree>(clause: Node<'tree>, found: &mut Vec<Node<'tree>>) {
    let mut walker = clause.walk();
    for child in clause.named_children(&mut walker) {
        match child.kind() {
            "type_list" => types_under(child, found),
            "type_arguments" | "comment" | "line_comment" | "block_comment" | "arguments" => {}
            _ => found.push(child),
        }
    }
}

/// The node with the simple name of a type as written: `Repo` in `ns.Repo<Order>`, in
/// `crate::store::Repo<T>` and in `&'a mut Repo`. `None` for what is not a named type (a tuple, a
/// call that returns a class).
fn type_name(node: Node) -> Option<Node> {
    match node.kind() {
        "type_identifier" | "identifier" | "property_identifier" | "primitive_type" => Some(node),
        // Rust and TypeScript name the parts; Java's children are in order, the name last, with
        // annotations and type arguments among them.
        "generic_type" => node
            .child_by_field_name("type")
            .or_else(|| node.child_by_field_name("name"))
            .or_else(|| node.named_child(0))
            .and_then(type_name),
        "scoped_type_identifier" | "nested_type_identifier" => {
            node.child_by_field_name("name").or_else(|| {
                let mut walker = node.walk();
                node.named_children(&mut walker)
                    .filter(|child| child.kind() == "type_identifier")
                    .last()
            })
        }
        "member_expression" => node.child_by_field_name("property"),
        "reference_type" => node.child_by_field_name("type").and_then(type_name),
        _ => None,
    }
}

/// What a supertype is written behind, when it may be a module: `crate::store` in Rust, `ns` in
/// TypeScript. Java's qualified names are matched by the simple one.
fn qualifier_of(name: Node, text: &str) -> Option<String> {
    let parent = name.parent()?;
    let field = match parent.kind() {
        "scoped_type_identifier" => "path",
        "nested_type_identifier" => "module",
        "member_expression" => "object",
        _ => return None,
    };
    parent
        .child_by_field_name(field)
        .map(|path| text_of(path, text).split_whitespace().collect())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::file_symbols;
    use pretty_assertions::assert_eq;

    /// `subtype < supertype` pairs, with the qualifier in front.
    fn pairs(language: Language, text: &str) -> Vec<String> {
        file_symbols(language, text)
            .unwrap()
            .supertypes
            .iter()
            .map(|found| {
                assert_eq!(text[found.subtype_range.clone()], found.subtype);
                assert_eq!(text[found.supertype.range.clone()], found.supertype.name);
                let qualifier = found
                    .supertype
                    .qualifier
                    .as_ref()
                    .map(|qualifier| format!("[{qualifier}]"))
                    .unwrap_or_default();
                format!("{} < {qualifier}{}", found.subtype, found.supertype.name)
            })
            .collect()
    }

    #[test]
    fn java() {
        let text = r#"
public class Jdbc extends Base<Order> implements Repo<Order, Long>, shop.util.Closer {
    static class Inner implements Runnable {}
}
interface Sub extends Repo<Order, Long>, Other {}
enum Color implements Named { RED }
record Point(int x) implements Shape {}
class Plain {}
"#;
        assert_eq!(
            pairs(Language::Java, text),
            [
                "Jdbc < Base",
                "Jdbc < Repo",
                "Jdbc < Closer",
                "Inner < Runnable",
                "Sub < Repo",
                "Sub < Other",
                "Color < Named",
                "Point < Shape",
            ]
        );
    }

    #[test]
    fn typescript() {
        let text = r#"
export class Jdbc extends Base<Order> implements Repo<Order>, store.Closer {}
abstract class Half implements Repo<Order> {}
export interface Sub extends Repo<Order>, Other {}
class Plain {}
"#;
        assert_eq!(
            pairs(Language::TypeScript, text),
            [
                "Jdbc < Base",
                "Jdbc < Repo",
                "Jdbc < [store]Closer",
                "Half < Repo",
                "Sub < Repo",
                "Sub < Other",
            ]
        );
        assert_eq!(
            pairs(
                Language::JavaScript,
                "class A extends B {}\nclass C extends ns.D {}\n"
            ),
            ["A < B", "C < [ns]D"]
        );
    }

    #[test]
    fn rust() {
        let text = r#"
impl Repo for Jdbc { fn save(&self) {} }
impl<T: Clone> store::Repo<T> for Memory<T> {}
impl From<Error> for crate::Failure {}
impl<'a> Repo for &'a Jdbc {}
impl Jdbc { fn new() {} }
"#;
        assert_eq!(
            pairs(Language::Rust, text),
            [
                "Jdbc < Repo",
                "Memory < [store]Repo",
                "Failure < From",
                "Jdbc < Repo",
            ]
        );
    }

    #[test]
    fn a_trait_declares_its_methods() {
        let text = "pub trait Repo {\n    fn save(&self, order: Order);\n}\n";
        let symbols = file_symbols(Language::Rust, text).unwrap().symbols;
        let save = symbols.iter().find(|symbol| symbol.name == "save").unwrap();
        assert_eq!(save.container.as_deref(), Some("Repo"));
        assert_eq!(save.signature, "save(&self, order: Order)");
    }

    #[test]
    fn the_body_holds_the_members() {
        let text = "impl Repo for Jdbc { fn save(&self) {} }\nimpl Jdbc { fn save(&self) {} }\n";
        let symbols = file_symbols(Language::Rust, text).unwrap();
        let body = symbols.supertypes[0].body.clone();
        let inside: Vec<bool> = symbols
            .symbols
            .iter()
            .filter(|symbol| symbol.name == "save")
            .map(|symbol| body.contains(&symbol.name_range.start))
            .collect();
        assert_eq!(inside, [true, false]);
    }
}
