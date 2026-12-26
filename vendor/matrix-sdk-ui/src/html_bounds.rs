// Made for smaltino on 2026-12-26, under the licence of the rest of this crate (Apache-2.0). See
// vendor/README.md and vendor/matrix-sdk-ui.patch in the smaltino repository.

//! Whether the HTML of a message can be read without harm.
//!
//! An event of 64 KB has room for twenty thousand elements inside each other.
//! ruma-html takes such a tree apart with a function that calls itself for
//! every level, which runs out of stack. And it has room for formatting that
//! HTML's rules repeat in every paragraph after it, which makes millions of
//! elements of it. So the tree is measured first, with the same parser and
//! without making it: all that is kept of it is what is inside what.

use std::{cell::RefCell, rc::Rc};

use html5ever::{
    Attribute, ExpandedName, LocalName, ParseOpts, QualName, ns, parse_fragment,
    tendril::{StrTendril, TendrilSink},
    tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink},
};
use ruma::events::room::message::MessageType;

/// How many elements may be inside each other. (The specification has clients
/// show a hundred; the sanitizer takes away what is deeper.)
const DEEPEST: usize = 500;

/// How many elements, attributes and pieces of text the tree may have. More
/// than an event has room for, where nothing is repeated.
const MOST: usize = 50_000;

/// How many bytes are read before the tree is measured again.
const STEP: usize = 256;

/// Takes the formatting off a message whose HTML is not [`bounded`]: its plain
/// text remains. To be called before the message is sanitized.
pub(crate) fn drop_unbounded(message: &mut MessageType) {
    let formatted = match message {
        MessageType::Emote(content) => &mut content.formatted,
        MessageType::Notice(content) => &mut content.formatted,
        MessageType::Text(content) => &mut content.formatted,
        _ => return,
    };
    if formatted.as_ref().is_some_and(|formatted| !bounded(&formatted.body)) {
        *formatted = None;
    }
}

/// Whether `html` makes a tree that is not too deep to be taken apart, nor too
/// large to be held. (Tested in crates/smaltino-core/src/timeline.rs.)
pub fn bounded(html: &str) -> bool {
    // Each tag puts at most one element in the tree, and has at most all of the
    // formatting before it repeated.
    let tags = html.bytes().filter(|byte| *byte == b'<').count();
    if tags * 2 < DEEPEST && (tags + 1).saturating_mul(html.len()) < MOST {
        return true;
    }
    let measured = Rc::new(RefCell::new(Measured::default()));
    let mut parser = parse_fragment(
        Measure(measured.clone()),
        ParseOpts::default(),
        QualName::new(None, ns!(html), LocalName::from("div")),
        Vec::new(),
        true,
    );
    let mut rest = html;
    while !rest.is_empty() {
        let (step, after) = rest.split_at(rest.ceil_char_boundary(STEP));
        parser.process(step.into());
        if !measured.borrow().is_bounded() {
            return false;
        }
        rest = after;
    }
    parser.finish();
    let bounded = measured.borrow().is_bounded();
    bounded
}

/// What is known of the tree so far.
#[derive(Default)]
struct Measured {
    /// Of each element, in the order in which they were made, the one it is in.
    parents: Vec<Option<usize>>,
    /// Of each element, whether the last thing in it is text.
    ends_in_text: Vec<bool>,
    /// How many elements, attributes and pieces of text were made.
    made: usize,
}

impl Measured {
    fn is_bounded(&self) -> bool {
        self.made <= MOST && self.depth() <= DEEPEST
    }

    fn depth(&self) -> usize {
        let mut depths = vec![0; self.parents.len()];
        let mut way_up = Vec::new();
        for element in 0..self.parents.len() {
            let mut at = Some(element);
            let mut depth = 0;
            while let Some(this) = at {
                if depths[this] > 0 {
                    depth = depths[this];
                    break;
                }
                way_up.push(this);
                at = self.parents[this];
            }
            while let Some(this) = way_up.pop() {
                depth += 1;
                depths[this] = depth;
            }
        }
        depths.into_iter().max().unwrap_or(0)
    }

    fn make(&mut self, attributes: usize) -> usize {
        self.made += 1 + attributes;
        self.parents.push(None);
        self.ends_in_text.push(false);
        self.parents.len() - 1
    }
}

/// An element: its place in what is [`Measured`], and its name.
#[derive(Clone)]
struct Element(Rc<(usize, QualName)>);

impl Element {
    fn place(&self) -> usize {
        self.0.0
    }
}

/// Measures the tree that the parser would have made.
struct Measure(Rc<RefCell<Measured>>);

impl Measure {
    fn make(&self, name: QualName, attributes: usize) -> Element {
        Element(Rc::new((self.0.borrow_mut().make(attributes), name)))
    }

    fn nameless(&self) -> Element {
        self.make(QualName::new(None, ns!(), LocalName::from("")), 0)
    }
}

impl TreeSink for Measure {
    type Handle = Element;
    type Output = ();
    type ElemName<'a> = ExpandedName<'a>;

    fn finish(self) {}

    fn parse_error(&self, _: std::borrow::Cow<'static, str>) {}

    fn get_document(&self) -> Element {
        self.nameless()
    }

    fn elem_name<'a>(&'a self, target: &'a Element) -> ExpandedName<'a> {
        target.0.1.expanded()
    }

    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, _: ElementFlags) -> Element {
        self.make(name, attrs.len())
    }

    fn create_comment(&self, _: StrTendril) -> Element {
        self.nameless()
    }

    fn create_pi(&self, _: StrTendril, _: StrTendril) -> Element {
        self.nameless()
    }

    fn append(&self, parent: &Element, child: NodeOrText<Element>) {
        let mut measured = self.0.borrow_mut();
        let is_text = matches!(child, NodeOrText::AppendText(_));
        let goes_on = std::mem::replace(&mut measured.ends_in_text[parent.place()], is_text);
        match child {
            NodeOrText::AppendNode(node) => {
                measured.parents[node.place()] = Some(parent.place());
            }
            NodeOrText::AppendText(_) if goes_on => {}
            NodeOrText::AppendText(_) => measured.made += 1,
        }
    }

    fn append_based_on_parent_node(
        &self,
        element: &Element,
        prev_element: &Element,
        child: NodeOrText<Element>,
    ) {
        let in_something = self.0.borrow().parents[element.place()].is_some();
        if in_something {
            self.append_before_sibling(element, child);
        } else {
            self.append(prev_element, child);
        }
    }

    fn append_doctype_to_document(&self, _: StrTendril, _: StrTendril, _: StrTendril) {}

    fn get_template_contents(&self, target: &Element) -> Element {
        target.clone()
    }

    fn same_node(&self, x: &Element, y: &Element) -> bool {
        x.place() == y.place()
    }

    fn set_quirks_mode(&self, _: QuirksMode) {}

    fn append_before_sibling(&self, sibling: &Element, new_node: NodeOrText<Element>) {
        let mut measured = self.0.borrow_mut();
        match new_node {
            NodeOrText::AppendNode(node) => {
                measured.parents[node.place()] = measured.parents[sibling.place()];
            }
            NodeOrText::AppendText(_) => measured.made += 1,
        }
    }

    fn add_attrs_if_missing(&self, _: &Element, attrs: Vec<Attribute>) {
        self.0.borrow_mut().made += attrs.len();
    }

    fn remove_from_parent(&self, target: &Element) {
        self.0.borrow_mut().parents[target.place()] = None;
    }

    fn reparent_children(&self, node: &Element, new_parent: &Element) {
        for parent in &mut self.0.borrow_mut().parents {
            if *parent == Some(node.place()) {
                *parent = Some(new_parent.place());
            }
        }
    }
}
